#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clipboard;
mod storage;
mod updates;

use std::{fs, path::Path, sync::Mutex, thread, time::Duration};

use serde::Serialize;
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::{NewWindowResponse, PermissionResponse},
    window::{Effect, EffectsBuilder},
    App, AppHandle, Emitter, Manager, State, Url, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_opener::OpenerExt;

type Storage = Mutex<Result<storage::Database, String>>;

#[tauri::command]
async fn load_storage(state: State<'_, Storage>) -> Result<storage::Snapshot, String> {
    let db = state.lock().map_err(|error| error.to_string())?;
    db.as_ref()
        .map_err(Clone::clone)?
        .load()
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn save_clips(state: State<'_, Storage>, clips: Vec<storage::Clip>) -> Result<(), String> {
    let mut db = state.lock().map_err(|error| error.to_string())?;
    db.as_mut()
        .map_err(|error| error.clone())?
        .save_clips(&clips)
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn save_notes(state: State<'_, Storage>, notes: Vec<storage::Note>) -> Result<(), String> {
    let mut db = state.lock().map_err(|error| error.to_string())?;
    db.as_mut()
        .map_err(|error| error.clone())?
        .save_notes(&notes)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn set_zoom(window: WebviewWindow, factor: f64) -> Result<(), String> {
    if !(1.0..=1.25).contains(&factor) {
        return Err("Invalid zoom factor".into());
    }
    window.set_zoom(factor).map_err(|error| error.to_string())
}

#[tauri::command]
fn set_glass(window: WebviewWindow, enabled: bool) -> Result<(), String> {
    let effects = enabled.then(|| EffectsBuilder::new().effect(Effect::Acrylic).build());
    window
        .set_effects(effects)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn minimize_window(window: WebviewWindow) -> Result<(), String> {
    window.minimize().map_err(|error| error.to_string())
}

#[tauri::command]
fn hide_window(window: WebviewWindow) -> Result<(), String> {
    window.hide().map_err(|error| error.to_string())
}

#[tauri::command]
fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

fn open_web_url(app: &AppHandle, url: &Url) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return Err("Only HTTP and HTTPS links are supported".into());
    }
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn open_external(app: AppHandle, url: String) -> Result<(), String> {
    let url = Url::parse(&url).map_err(|error| error.to_string())?;
    open_web_url(&app, &url)
}

#[derive(Serialize, Clone)]
pub struct AutoLaunch {
    enabled: bool,
    supported: bool,
}

fn autostart_supported() -> bool {
    !cfg!(debug_assertions) && !tauri::is_dev()
}

#[tauri::command]
fn get_auto_launch(app: AppHandle) -> AutoLaunch {
    AutoLaunch {
        enabled: autostart_supported() && app.autolaunch().is_enabled().unwrap_or(false),
        supported: autostart_supported(),
    }
}

#[tauri::command]
fn set_auto_launch(app: AppHandle, enabled: bool) -> AutoLaunch {
    if autostart_supported() {
        let manager = app.autolaunch();
        let result = if enabled {
            manager.enable()
        } else {
            manager.disable()
        };
        if let Err(error) = result {
            eprintln!("Autostart: {error}");
        }
    }
    let actual = get_auto_launch(app.clone());
    if let Some(tray_item) = app.try_state::<CheckMenuItem<tauri::Wry>>() {
        let _ = tray_item.set_checked(actual.enabled);
    }
    let _ = app.emit_to("main", "clipdev:autostart", &actual);
    actual
}

fn initialize_autostart(
    app: &AppHandle,
    directory: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    if !autostart_supported() {
        return Ok(());
    }
    let marker = directory.join("autostart-tauri");
    if marker.exists() {
        return Ok(());
    }
    let initialized_by_electron = fs::read_to_string(directory.join("app-prefs.json"))
        .ok()
        .and_then(|prefs| serde_json::from_str::<serde_json::Value>(&prefs).ok())
        .is_some_and(|prefs| prefs["autoLaunchInitialized"] == true);
    let manager = app.autolaunch();
    if !initialized_by_electron || manager.is_enabled()? {
        manager.enable()?;
    }
    fs::create_dir_all(directory)?;
    fs::write(marker, "")?;
    Ok(())
}

#[derive(Clone, Copy)]
enum ExitAction {
    Quit,
    Install,
}

#[derive(Default)]
struct ExitRequest {
    next_id: u64,
    pending: Option<(u64, ExitAction)>,
}

fn request_exit(app: &AppHandle, action: ExitAction) {
    let id = {
        let state = app.state::<Mutex<ExitRequest>>();
        let mut exit = state.lock().unwrap();
        if exit.pending.is_some() {
            return;
        }
        exit.next_id += 1;
        let id = exit.next_id;
        exit.pending = Some((id, action));
        id
    };
    let _ = app.emit_to("main", "clipdev:flush", id);
    let app = app.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(5));
        finish_exit(app, id, matches!(action, ExitAction::Quit));
    });
}

#[tauri::command]
fn finish_exit(app: AppHandle, id: u64, saved: bool) {
    let action = {
        let state = app.state::<Mutex<ExitRequest>>();
        let mut exit = state.lock().unwrap();
        match exit.pending {
            Some((pending_id, action)) if pending_id == id => {
                exit.pending = None;
                action
            }
            _ => return,
        }
    };
    if saved {
        match action {
            ExitAction::Quit => app.exit(0),
            ExitAction::Install => updates::install(&app),
        }
    }
}

#[tauri::command]
fn install_update(app: AppHandle) {
    request_exit(&app, ExitAction::Install);
}

fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn toggle_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        if window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false) {
            let _ = window.hide();
        } else {
            show_window(app);
        }
    }
}

fn create_tray(app: &App) -> tauri::Result<()> {
    let open = MenuItem::with_id(
        app,
        "open",
        "Abrir ClipDev (Ctrl+Shift+V)",
        true,
        None::<&str>,
    )?;
    let launch = CheckMenuItem::with_id(
        app,
        "autostart",
        "Iniciar con Windows",
        autostart_supported(),
        get_auto_launch(app.handle().clone()).enabled,
        None::<&str>,
    )?;
    let update = MenuItem::with_id(app, "updates", "Buscar actualizaciones", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Salir de ClipDev", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &PredefinedMenuItem::separator(app)?,
            &launch,
            &update,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    app.manage(launch);
    app.manage(update);

    let mut tray = TrayIconBuilder::new()
        .tooltip(format!("ClipDev v{}", app.package_info().version))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                toggle_window(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_window(app),
            "autostart" => {
                set_auto_launch(app.clone(), !get_auto_launch(app.clone()).enabled);
            }
            "updates" => {
                let status = updates::update_status(app.state());
                match status {
                    updates::Status::Downloaded { .. } => install_update(app.clone()),
                    updates::Status::ManualDownload { download_url, .. } => {
                        let _ = open_external(app.clone(), download_url);
                    }
                    _ => {
                        show_window(app);
                        let app = app.clone();
                        tauri::async_runtime::spawn(
                            async move { updates::check(app, false).await },
                        );
                    }
                }
            }
            "quit" => request_exit(app, ExitAction::Quit),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    if app.config().plugins.0.contains_key("updater") {
        app.handle()
            .plugin(tauri_plugin_updater::Builder::new().build())?;
    }
    // Electron used %APPDATA%/clipDev, while Tauri defaults to a directory named after the app identifier.
    let directory = app.path().data_dir()?.join("clipDev");
    if let Err(error) = initialize_autostart(app.handle(), &directory) {
        eprintln!("Autostart: {error}");
    }
    let database = storage::Database::open(directory).map_err(|error| error.to_string());
    app.manage(Mutex::new(database));
    create_tray(app)?;

    let config = app
        .config()
        .app
        .windows
        .first()
        .ok_or("Missing main window configuration")?;
    let dev_origin = tauri::is_dev()
        .then(|| app.config().build.dev_url.as_ref().map(Url::origin))
        .flatten();
    let opener = app.handle().clone();
    let popup_opener = opener.clone();
    let hidden = std::env::args().any(|arg| arg == "--hidden");
    WebviewWindowBuilder::from_config(app, config)?
        .disable_drag_drop_handler()
        .on_navigation(move |url| {
            let local = if let Some(origin) = &dev_origin {
                url.origin() == *origin
            } else {
                url.scheme() == "http"
                    && url.host_str() == Some("tauri.localhost")
                    && url.port().is_none()
            };
            if !local {
                let _ = open_web_url(&opener, url);
            }
            local
        })
        .on_new_window(move |url, _| {
            let _ = open_web_url(&popup_opener, &url);
            NewWindowResponse::Deny
        })
        .on_permission_request(|_, _| PermissionResponse::Deny)
        .on_page_load(move |window, event| {
            if !hidden && matches!(event.event(), tauri::webview::PageLoadEvent::Finished) {
                let _ = window.show();
            }
        })
        .build()?;

    if let Err(error) = app
        .global_shortcut()
        .on_shortcut("Ctrl+Shift+V", |app, _, event| {
            if event.state == ShortcutState::Pressed {
                toggle_window(app);
            }
        })
    {
        eprintln!("Ctrl+Shift+V: {error}");
    }
    clipboard::watch(app.handle().clone());
    updates::schedule(app.handle().clone());
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show_window(app)
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name("ClipDev")
                .args(["--hidden"])
                .build(),
        )
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .manage(Mutex::new(clipboard::ClipboardMonitor::default()))
        .manage(Mutex::new(updates::Updates::default()))
        .manage(Mutex::new(ExitRequest::default()))
        .setup(setup)
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            app_version,
            get_auto_launch,
            set_auto_launch,
            open_external,
            set_zoom,
            set_glass,
            minimize_window,
            hide_window,
            load_storage,
            save_clips,
            save_notes,
            install_update,
            finish_exit,
            clipboard::clipboard_current,
            clipboard::clipboard_write_text,
            clipboard::clipboard_write_image,
            updates::update_status,
            updates::check_updates,
        ])
        .run(tauri::generate_context!())
        .expect("ClipDev failed to start");
}
