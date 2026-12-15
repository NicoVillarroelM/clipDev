use std::{borrow::Cow, sync::Mutex, thread, time::Duration};

use arboard::{Clipboard, Error, ImageData};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
    imageops::FilterType,
    ColorType, DynamicImage, ImageEncoder, RgbaImage,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::storage::split_image_url;

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Entry {
    Text {
        content: String,
    },
    Image {
        content: String,
        width: u32,
        height: u32,
        #[serde(rename = "sizeLabel")]
        size_label: String,
    },
}

#[derive(Default)]
pub struct ClipboardMonitor {
    sequence: Option<u32>,
    latest: Option<Entry>,
}

impl ClipboardMonitor {
    fn refresh(&mut self) -> Result<bool, String> {
        let sequence = sequence_number();
        if self.sequence == Some(sequence) {
            return Ok(false);
        }
        self.latest = read()?;
        self.sequence = Some(sequence);
        Ok(true)
    }

    fn skip_write(&mut self) {
        self.sequence = Some(sequence_number());
        self.latest = None;
    }
}

fn sequence_number() -> u32 {
    // Win32 exposes this counter without opening or decoding the clipboard.
    unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

pub fn watch(app: AppHandle) {
    thread::spawn(move || loop {
        {
            let state = app.state::<Mutex<ClipboardMonitor>>();
            if let Ok(mut monitor) = state.lock() {
                if monitor.refresh() == Ok(true) {
                    if let Some(entry) = &monitor.latest {
                        let _ = app.emit_to("main", "clipdev:clipboard", entry);
                    }
                }
            };
        }
        thread::sleep(Duration::from_millis(150));
    });
}

fn read() -> Result<Option<Entry>, String> {
    let mut clipboard = Clipboard::new().map_err(|error| error.to_string())?;
    match clipboard.get_text() {
        Ok(content) if !content.trim().is_empty() => return Ok(Some(Entry::Text { content })),
        Ok(_) | Err(Error::ContentNotAvailable) => {}
        Err(error) => return Err(error.to_string()),
    }
    match clipboard.get_image() {
        Ok(image) => encode_image(image).map(Some),
        Err(Error::ContentNotAvailable | Error::ConversionFailure) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn encode_image(image: ImageData<'_>) -> Result<Entry, String> {
    let width = u32::try_from(image.width).map_err(|e| e.to_string())?;
    let height = u32::try_from(image.height).map_err(|e| e.to_string())?;
    let size_label = format!("{width} × {height} px");
    let pixels = RgbaImage::from_raw(width, height, image.bytes.into_owned())
        .filter(|_| width > 0 && height > 0)
        .ok_or("Invalid clipboard image")?;
    let image = DynamicImage::ImageRgba8(pixels);
    let image = if width > 1280 || height > 1280 {
        image.resize(1280, 1280, FilterType::Lanczos3)
    } else {
        image
    };
    let mut bytes = Vec::new();
    let mime = if image
        .as_rgba8()
        .is_some_and(|pixels| pixels.pixels().any(|px| px[3] < 250))
    {
        PngEncoder::new(&mut bytes)
            .write_image(
                image.as_bytes(),
                image.width(),
                image.height(),
                ColorType::Rgba8.into(),
            )
            .map_err(|error| error.to_string())?;
        "image/png"
    } else {
        JpegEncoder::new_with_quality(&mut bytes, 85)
            .encode_image(&image.to_rgb8())
            .map_err(|error| error.to_string())?;
        "image/jpeg"
    };
    Ok(Entry::Image {
        content: format!("data:{mime};base64,{}", STANDARD.encode(bytes)),
        width: image.width(),
        height: image.height(),
        size_label,
    })
}

#[tauri::command]
pub async fn clipboard_current(
    state: State<'_, Mutex<ClipboardMonitor>>,
) -> Result<Option<Entry>, String> {
    let mut monitor = state.lock().map_err(|error| error.to_string())?;
    monitor.refresh()?;
    Ok(monitor.latest.clone())
}

#[derive(Deserialize)]
pub struct TextPayload {
    text: String,
    html: Option<String>,
}

#[tauri::command]
pub async fn clipboard_write_text(
    state: State<'_, Mutex<ClipboardMonitor>>,
    payload: TextPayload,
) -> Result<(), String> {
    let mut monitor = state.lock().map_err(|error| error.to_string())?;
    let mut clipboard = Clipboard::new().map_err(|error| error.to_string())?;
    if let Some(html) = payload.html.filter(|html| !html.is_empty()) {
        if clipboard
            .set_html(html.as_str(), Some(payload.text.as_str()))
            .is_ok()
        {
            monitor.skip_write();
            return Ok(());
        }
    }
    clipboard
        .set_text(payload.text)
        .map_err(|error| error.to_string())?;
    monitor.skip_write();
    Ok(())
}

#[tauri::command]
pub async fn clipboard_write_image(
    state: State<'_, Mutex<ClipboardMonitor>>,
    data_url: String,
) -> Result<(), String> {
    let (_, encoded) = split_image_url(&data_url).ok_or("Invalid image data URL")?;
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|error| error.to_string())?;
    let image = image::load_from_memory(&bytes)
        .map_err(|error| error.to_string())?
        .into_rgba8();
    let mut monitor = state.lock().map_err(|error| error.to_string())?;
    Clipboard::new()
        .and_then(|mut clipboard| {
            clipboard.set_image(ImageData {
                width: image.width() as usize,
                height: image.height() as usize,
                bytes: Cow::Owned(image.into_raw()),
            })
        })
        .map_err(|error| error.to_string())?;
    monitor.skip_write();
    Ok(())
}
