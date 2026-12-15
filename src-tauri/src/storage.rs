use std::{
    collections::HashSet,
    error::Error,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::{params, Connection, Transaction, TransactionBehavior};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    id: String,
    content: String,
    #[serde(rename = "type")]
    kind: String,
    created_at: i64,
    #[serde(default)]
    pinned: bool,
    image_width: Option<u32>,
    image_height: Option<u32>,
    #[serde(alias = "imageSizeLabel")]
    image_size: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    id: String,
    title: String,
    content: String,
    #[serde(default)]
    color: Option<String>,
    updated_at: i64,
}

#[derive(Serialize)]
pub struct Snapshot {
    clips: Vec<Clip>,
    notes: Option<Vec<Note>>,
}

pub struct Database {
    connection: Connection,
}

impl Database {
    pub fn open(directory: PathBuf) -> Result<Self> {
        fs::create_dir_all(&directory)?;
        let file = directory.join("clipdev.db");
        let mut connection = Connection::open(file)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.execute_batch(include_str!("schema.sql"))?;

        migrate_json(&mut connection, &directory, "clips", write_clips)?;
        migrate_json(&mut connection, &directory, "notes", write_notes)?;
        Ok(Self { connection })
    }

    pub fn load(&self) -> Result<Snapshot> {
        let clips = self
            .connection
            .prepare(
                "SELECT id, content, image_blob, mime_type, type, created_at, pinned,
                        image_width, image_height, image_size_label
                 FROM clips ORDER BY sort_order",
            )?
            .query_map([], |row| {
                let blob: Option<Vec<u8>> = row.get(2)?;
                let mime: Option<String> = row.get(3)?;
                let content = match (blob, mime) {
                    (Some(blob), Some(mime)) => {
                        format!("data:{mime};base64,{}", STANDARD.encode(blob))
                    }
                    _ => row.get(1)?,
                };
                let image_width = row.get(7)?;
                let image_height = row.get(8)?;
                let image_size = row.get::<_, Option<String>>(9)?.or_else(|| {
                    let (width, height) = (image_width?, image_height?);
                    Some(format!("{width} × {height} px"))
                });
                Ok(Clip {
                    id: row.get(0)?,
                    content,
                    kind: row.get(4)?,
                    created_at: row.get(5)?,
                    pinned: row.get(6)?,
                    image_width,
                    image_height,
                    image_size,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;

        let notes: Vec<Note> = self
            .connection
            .prepare("SELECT id, title, content, color, updated_at FROM notes ORDER BY sort_order")?
            .query_map([], |row| {
                Ok(Note {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    content: row.get(2)?,
                    color: row.get(3)?,
                    updated_at: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let initialized = has_marker(&self.connection, "saved-notes")?;
        Ok(Snapshot {
            clips,
            notes: (initialized || !notes.is_empty()).then_some(notes),
        })
    }

    pub fn save_clips(&mut self, clips: &[Clip]) -> Result<()> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        write_clips(&tx, clips)?;
        tx.commit()?;
        Ok(())
    }

    pub fn save_notes(&mut self, notes: &[Note]) -> Result<()> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        write_notes(&tx, notes)?;
        tx.commit()?;
        Ok(())
    }
}

fn has_marker(db: &Connection, key: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM clipdev_metadata WHERE key = ?)",
        [key],
        |row| row.get(0),
    )
}

fn mark(db: &Connection, key: &str) -> rusqlite::Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO clipdev_metadata (key) VALUES (?)",
        [key],
    )?;
    Ok(())
}

fn migrate_json<T: DeserializeOwned>(
    db: &mut Connection,
    directory: &Path,
    table: &str,
    write: fn(&Transaction<'_>, &[T]) -> Result<()>,
) -> Result<()> {
    let path = directory.join(format!("{table}.json"));
    let marker = format!("imported-{table}-json");
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if !has_marker(&tx, &marker)? {
        let has_rows: bool = tx.query_row(
            &format!("SELECT EXISTS (SELECT 1 FROM {table})"),
            [],
            |row| row.get(0),
        )?;
        if !has_rows {
            match fs::read_to_string(&path) {
                Ok(text) => {
                    let text = text.trim_start_matches('\u{feff}').trim();
                    if !text.is_empty() {
                        let items = serde_json::from_str::<Option<Vec<T>>>(text)
                            .map_err(|error| format!("{}: {error}", path.display()))?;
                        if let Some(items) = items {
                            write(&tx, &items)?;
                        }
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        mark(&tx, &marker)?;
    }
    tx.commit()?;
    Ok(())
}

fn sync_ids(
    tx: &Transaction<'_>,
    table: &str,
    incoming: HashSet<&str>,
) -> rusqlite::Result<HashSet<String>> {
    let existing: HashSet<String> = tx
        .prepare(&format!("SELECT id FROM {table}"))?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut delete = tx.prepare(&format!("DELETE FROM {table} WHERE id = ?"))?;
    for id in &existing {
        if !incoming.contains(id.as_str()) {
            delete.execute([id])?;
        }
    }
    Ok(existing)
}

pub fn split_image_url(content: &str) -> Option<(&str, &str)> {
    let (mime, encoded) = content.strip_prefix("data:")?.split_once(";base64,")?;
    let subtype = mime.strip_prefix("image/")?;
    (!subtype.is_empty()
        && subtype
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b)))
    .then_some((mime, encoded))
}

fn write_clips(tx: &Transaction<'_>, clips: &[Clip]) -> Result<()> {
    let existing = sync_ids(
        tx,
        "clips",
        clips.iter().map(|clip| clip.id.as_str()).collect(),
    )?;
    let mut update = tx.prepare(
        "UPDATE clips SET pinned = ?1, created_at = ?2, sort_order = ?3
         WHERE id = ?4 AND (pinned != ?1 OR created_at != ?2 OR sort_order != ?3)",
    )?;
    let mut insert = tx.prepare(
        "INSERT INTO clips (id, content, image_blob, mime_type, type, created_at, pinned,
                            image_width, image_height, image_size_label, sort_order)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )?;

    for (order, clip) in clips.iter().enumerate() {
        if existing.contains(&clip.id) {
            update.execute(params![clip.pinned, clip.created_at, order, clip.id])?;
            continue;
        }
        let (content, blob, mime) = match split_image_url(&clip.content) {
            Some((mime, encoded)) if clip.kind == "image" => {
                ("", Some(STANDARD.decode(encoded)?), Some(mime))
            }
            _ => (clip.content.as_str(), None, None),
        };
        insert.execute(params![
            clip.id,
            content,
            blob,
            mime,
            clip.kind,
            clip.created_at,
            clip.pinned,
            clip.image_width,
            clip.image_height,
            clip.image_size,
            order
        ])?;
    }
    Ok(())
}

fn write_notes(tx: &Transaction<'_>, notes: &[Note]) -> Result<()> {
    sync_ids(
        tx,
        "notes",
        notes.iter().map(|note| note.id.as_str()).collect(),
    )?;
    let mut upsert = tx.prepare(
        "INSERT INTO notes (id, title, content, color, updated_at, sort_order)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET
            title = excluded.title, content = excluded.content, color = excluded.color,
            updated_at = excluded.updated_at, sort_order = excluded.sort_order
         WHERE notes.updated_at != excluded.updated_at OR notes.sort_order != excluded.sort_order
            OR notes.title != excluded.title OR notes.content != excluded.content OR notes.color != excluded.color",
    )?;
    for (order, note) in notes.iter().enumerate() {
        upsert.execute(params![
            note.id,
            note.title,
            note.content,
            note.color.as_deref().unwrap_or("zinc"),
            note.updated_at,
            order
        ])?;
    }
    mark(tx, "saved-notes")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_electron_rows_and_keeps_image_blob_when_reordering() -> Result<()> {
        let connection = Connection::open_in_memory()?;
        connection.execute_batch(include_str!("schema.sql"))?;
        connection.execute_batch(
            "INSERT INTO clips VALUES ('img', '', x'010203', 'image/png', 'image', 10, 0, 12, 8, NULL, 0);
             INSERT INTO notes VALUES ('note', 'Title', '<b>Text</b>', 'amber', 10, 0);",
        )?;
        let mut db = Database { connection };
        let mut clips = db.load()?.clips;
        assert_eq!(clips[0].content, "data:image/png;base64,AQID");
        assert_eq!(clips[0].image_size.as_deref(), Some("12 × 8 px"));
        assert_eq!(db.load()?.notes.unwrap()[0].content, "<b>Text</b>");
        clips[0].pinned = true;
        db.save_clips(&clips)?;
        assert!(db.load()?.clips[0].pinned);
        let blob: Vec<u8> = db
            .connection
            .query_row("SELECT image_blob FROM clips", [], |row| row.get(0))?;
        assert_eq!(blob, [1, 2, 3]);
        db.save_notes(&[])?;
        assert!(db.load()?.notes.unwrap().is_empty());
        Ok(())
    }

    #[test]
    fn failed_image_write_rolls_back_deletions() -> Result<()> {
        let connection = Connection::open_in_memory()?;
        connection.execute_batch(include_str!("schema.sql"))?;
        connection.execute_batch(
            "INSERT INTO clips (id, content, type, created_at) VALUES ('old', 'text', 'text', 10);",
        )?;
        let mut db = Database { connection };
        let invalid = serde_json::from_str(
            r#"{"id":"invalid","content":"data:image/png;base64,%%%","type":"image","createdAt":11}"#,
        )?;
        assert!(db.save_clips(&[invalid]).is_err());
        assert_eq!(db.load()?.clips[0].id, "old");
        Ok(())
    }
}
