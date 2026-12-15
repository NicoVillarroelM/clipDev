use std::{
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

const RELEASE_API: &str = "https://api.github.com/repos/NicoVillarroelM/clipDev/releases/latest";
const RELEASE_PAGE: &str = "https://github.com/NicoVillarroelM/clipDev/releases";

#[derive(Clone, Default, Serialize)]
#[serde(
    tag = "status",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    Available {
        version: String,
    },
    Downloading {
        version: String,
        percent: u64,
    },
    Downloaded {
        version: String,
    },
    NotAvailable {
        current_version: String,
    },
    ManualDownload {
        version: String,
        download_url: String,
    },
    Error {
        message: String,
    },
}

#[derive(Default)]
pub struct Updates {
    status: Status,
    installer: Option<(Update, Vec<u8>)>,
}

fn is_signed_build(app: &AppHandle) -> bool {
    !cfg!(debug_assertions) && app.config().plugins.0.contains_key("updater")
}

pub fn schedule(app: AppHandle) {
    if !is_signed_build(&app) {
        return;
    }
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(4));
        loop {
            let handle = app.clone();
            tauri::async_runtime::spawn(async move { check(handle, true).await });
            thread::sleep(Duration::from_secs(4 * 60 * 60));
        }
    });
}

fn publish(app: &AppHandle, next: Status) {
    let state = app.state::<Mutex<Updates>>();
    state.lock().unwrap().status = next.clone();
    let _ = app.emit_to("main", "clipdev:update", &next);
    if let Some(item) = app.try_state::<tauri::menu::MenuItem<tauri::Wry>>() {
        let (label, enabled) = match next {
            Status::Checking | Status::Available { .. } => {
                ("Buscando actualizaciones…".into(), false)
            }
            Status::Downloading { percent, .. } => {
                (format!("Descargando actualización ({percent}%)"), false)
            }
            Status::Downloaded { version } => {
                (format!("Reiniciar y actualizar (v{version})"), true)
            }
            Status::ManualDownload { version, .. } => {
                (format!("Descargar nueva versión (v{version})"), true)
            }
            _ => ("Buscar actualizaciones".into(), true),
        };
        let _ = item.set_text(label);
        let _ = item.set_enabled(enabled);
    }
}

#[tauri::command]
pub fn update_status(state: State<'_, Mutex<Updates>>) -> Status {
    state.lock().unwrap().status.clone()
}

#[tauri::command]
pub async fn check_updates(app: AppHandle) -> Status {
    check(app, false).await
}

pub async fn check(app: AppHandle, silent: bool) -> Status {
    {
        let state = app.state::<Mutex<Updates>>();
        let mut updates = state.lock().unwrap();
        if matches!(
            updates.status,
            Status::Checking
                | Status::Available { .. }
                | Status::Downloading { .. }
                | Status::Downloaded { .. }
        ) {
            return updates.status.clone();
        }
        updates.status = Status::Checking;
    }
    publish(&app, Status::Checking);
    let result = if is_signed_build(&app) {
        check_signed(&app).await
    } else {
        check_github(&app).await
    };
    let next = match result {
        Ok(next) => next,
        Err(_) if silent => Status::Idle,
        Err(message) => Status::Error { message },
    };
    publish(&app, next.clone());
    next
}

async fn check_signed(app: &AppHandle) -> Result<Status, String> {
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|error| error.to_string())?;
    let Some(update) = updater.check().await.map_err(|error| error.to_string())? else {
        return Ok(Status::NotAvailable {
            current_version: app.package_info().version.to_string(),
        });
    };
    let version = update.version.clone();
    publish(
        app,
        Status::Available {
            version: version.clone(),
        },
    );
    let mut received = 0;
    let mut last_report = Instant::now();
    let bytes = update
        .download(
            |chunk, size| {
                received += chunk as u64;
                if last_report.elapsed() >= Duration::from_millis(250) {
                    let percent = size
                        .filter(|total| *total > 0)
                        .map_or(0, |total| (100 * received / total).min(100));
                    publish(
                        app,
                        Status::Downloading {
                            version: version.clone(),
                            percent,
                        },
                    );
                    last_report = Instant::now();
                }
            },
            || {},
        )
        .await
        .map_err(|error| error.to_string())?;
    app.state::<Mutex<Updates>>().lock().unwrap().installer = Some((update, bytes));
    Ok(Status::Downloaded { version })
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

async fn check_github(app: &AppHandle) -> Result<Status, String> {
    let current = &app.package_info().version;
    let release = reqwest::Client::new()
        .get(RELEASE_API)
        .timeout(Duration::from_secs(15))
        .header(reqwest::header::USER_AGENT, "ClipDev")
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| error.to_string())?
        .json::<Release>()
        .await
        .map_err(|error| error.to_string())?;
    let version = semver::Version::parse(release.tag_name.trim_start_matches(['v', 'V']))
        .map_err(|error| error.to_string())?;
    Ok(if version > *current {
        Status::ManualDownload {
            version: version.to_string(),
            download_url: format!("{RELEASE_PAGE}/tag/{}", release.tag_name),
        }
    } else {
        Status::NotAvailable {
            current_version: current.to_string(),
        }
    })
}

pub fn install(app: &AppHandle) {
    let state = app.state::<Mutex<Updates>>();
    let installer = state.lock().unwrap().installer.take();
    if let Some((update, bytes)) = installer {
        if let Err(error) = update.install(bytes) {
            publish(
                app,
                Status::Error {
                    message: error.to_string(),
                },
            );
        }
    }
}
