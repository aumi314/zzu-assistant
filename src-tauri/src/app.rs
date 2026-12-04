use std::{
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, State, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_autostart::ManagerExt;
use zzu_campus::{
    CHECK_INTERVAL, CampusClient, CampusError, Credentials, NetworkState, REJECTION_COOLDOWN,
};

use crate::storage::{self, Preferences};

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Idle,
    Checking,
    Online,
    LoginRequired,
    Authenticating,
    Reconnected,
    Unavailable,
    OtherPortal,
    MissingCredentials,
    Rejected,
    Cooldown,
    Error,
}

#[derive(Clone, Serialize)]
struct Snapshot {
    status: Status,
    last_checked: Option<u64>,
    auto_reconnect: bool,
    autostart: bool,
    has_credentials: bool,
    detail: Option<String>,
}

struct AppState {
    snapshot: Mutex<Snapshot>,
    connection: CampusClient,
    config_file: PathBuf,
    operation: tokio::sync::Mutex<()>,
    last_rejected: Mutex<Option<Instant>>,
    has_tray: AtomicBool,
}

impl AppState {
    fn new(config_file: PathBuf) -> Result<Self, CampusError> {
        let preferences = Preferences::load(&config_file);
        let (preferences, detail) = match preferences {
            Ok(preferences) => (preferences, None),
            Err(_) => (
                Preferences::default(),
                Some("无法读取本机设置，可重新保存自动重连选项。".to_owned()),
            ),
        };
        Ok(Self {
            snapshot: Mutex::new(Snapshot {
                status: Status::Idle,
                last_checked: None,
                auto_reconnect: preferences.auto_reconnect,
                autostart: false,
                has_credentials: false,
                detail,
            }),
            connection: CampusClient::new(None)?,
            config_file,
            operation: tokio::sync::Mutex::new(()),
            last_rejected: Mutex::new(None),
            has_tray: AtomicBool::new(false),
        })
    }

    fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().expect("snapshot lock").clone()
    }

    fn update(&self, app: &AppHandle, change: impl FnOnce(&mut Snapshot)) -> Snapshot {
        let mut current = self.snapshot.lock().expect("snapshot lock");
        change(&mut current);
        let _ = app.emit_to("main", "campus-status", &*current);
        current.clone()
    }
}

#[derive(Clone, Copy)]
enum Check {
    Only,
    ManualLogin,
    Background,
}

fn now() -> Option<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|time| time.as_secs())
}

async fn check(app: &AppHandle, mode: Check) -> Snapshot {
    let state = app.state::<AppState>();
    let Ok(_operation) = state.operation.try_lock() else {
        return state.snapshot();
    };
    state.update(app, |current| {
        current.status = Status::Checking;
        current.detail = None;
    });

    let result = match state.connection.probe().await {
        Ok(NetworkState::Online) => (Status::Online, None),
        Ok(NetworkState::Unavailable) => (Status::Unavailable, None),
        Ok(NetworkState::OtherPortal) => (Status::OtherPortal, None),
        Ok(NetworkState::LoginRequired(session)) => authenticate(app, &state, mode, session).await,
        Err(error @ CampusError::ProbeUnavailable) => {
            (Status::Unavailable, Some(error.to_string()))
        }
        Err(error) => (Status::Error, Some(error.to_string())),
    };

    state.update(app, |current| {
        (current.status, current.detail) = result;
        current.last_checked = now();
    })
}

async fn authenticate(
    app: &AppHandle,
    state: &AppState,
    mode: Check,
    session: zzu_campus::CampusSession,
) -> (Status, Option<String>) {
    if matches!(mode, Check::Only)
        || (matches!(mode, Check::Background) && !state.snapshot().auto_reconnect)
    {
        return (Status::LoginRequired, None);
    }
    if matches!(mode, Check::Background)
        && state
            .last_rejected
            .lock()
            .expect("rejection lock")
            .is_some_and(|time| time.elapsed() < REJECTION_COOLDOWN)
    {
        return (Status::Cooldown, None);
    }
    let credentials = blocking(storage::credentials).await;
    let credentials = match credentials {
        Ok(Some(credentials)) => credentials,
        Ok(None) => {
            state.update(app, |current| current.has_credentials = false);
            return (Status::MissingCredentials, None);
        }
        Err(error) => return (Status::Error, Some(error)),
    };
    if matches!(mode, Check::Background) && !state.snapshot().auto_reconnect {
        return (Status::LoginRequired, None);
    }
    state.update(app, |current| {
        current.has_credentials = true;
        current.status = Status::Authenticating;
    });
    match state.connection.authenticate(session, &credentials).await {
        Ok(()) => {
            *state.last_rejected.lock().expect("rejection lock") = None;
            (Status::Reconnected, None)
        }
        Err(error @ CampusError::LoginRejected) => {
            *state.last_rejected.lock().expect("rejection lock") = Some(Instant::now());
            (Status::Rejected, Some(error.to_string()))
        }
        Err(error) => (Status::Error, Some(error.to_string())),
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| "本机服务响应失败。".to_owned())?
}

#[tauri::command]
fn snapshot(state: State<'_, AppState>) -> Snapshot {
    state.snapshot()
}

#[tauri::command]
async fn check_now(app: AppHandle) -> Snapshot {
    check(&app, Check::Only).await
}

#[tauri::command]
async fn reconnect_now(app: AppHandle) -> Snapshot {
    check(&app, Check::ManualLogin).await
}

#[tauri::command]
fn set_auto_reconnect(app: AppHandle, enabled: bool) -> Result<Snapshot, String> {
    let state = app.state::<AppState>();
    Preferences {
        auto_reconnect: enabled,
    }
    .save(&state.config_file)
    .map_err(|_| "无法保存自动重连设置。".to_owned())?;
    let current = state.update(&app, |current| current.auto_reconnect = enabled);
    if enabled {
        tauri::async_runtime::spawn(async move { check(&app, Check::Background).await });
    }
    Ok(current)
}

#[tauri::command]
async fn set_autostart(app: AppHandle, enabled: bool) -> Result<Snapshot, String> {
    let handle = app.clone();
    blocking(move || {
        let manager = handle.autolaunch();
        let result = if enabled {
            manager.enable()
        } else {
            manager.disable()
        };
        result.map_err(|_| "无法更新系统开机启动设置。".to_owned())
    })
    .await?;
    Ok(app
        .state::<AppState>()
        .update(&app, |current| current.autostart = enabled))
}

#[tauri::command]
async fn save_credentials(
    app: AppHandle,
    account: String,
    password: String,
) -> Result<Snapshot, String> {
    let credential = Credentials::new(account, password).map_err(|error| error.to_string())?;
    let state = app.state::<AppState>();
    let _operation = state.operation.lock().await;
    blocking(move || storage::save_credentials(credential)).await?;
    *state.last_rejected.lock().expect("rejection lock") = None;
    Ok(state.update(&app, |current| {
        current.has_credentials = true;
        if matches!(
            current.status,
            Status::Rejected | Status::Cooldown | Status::MissingCredentials
        ) {
            current.status = Status::LoginRequired;
            current.detail = None;
        }
    }))
}

#[tauri::command]
async fn clear_credentials(app: AppHandle) -> Result<Snapshot, String> {
    let state = app.state::<AppState>();
    let _operation = state.operation.lock().await;
    blocking(storage::clear_credentials).await?;
    *state.last_rejected.lock().expect("rejection lock") = None;
    Ok(state.update(&app, |current| current.has_credentials = false))
}

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn install_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "打开校园网助手", true, None::<&str>)?;
    let reconnect = MenuItem::with_id(app, "reconnect", "检查并重连", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &reconnect, &quit])?;
    let mut tray = TrayIconBuilder::with_id("campus")
        .tooltip("郑大助手")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show(app),
            "reconnect" => {
                show(app);
                let app = app.clone();
                tauri::async_runtime::spawn(async move { check(&app, Check::ManualLogin).await });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

async fn background(app: AppHandle) {
    let state = app.state::<AppState>();
    let handle = app.clone();
    let autostart = blocking(move || {
        handle
            .autolaunch()
            .is_enabled()
            .map_err(|_| "无法读取系统开机启动设置。".to_owned())
    })
    .await;
    let has_credentials = blocking(storage::credentials).await;
    state.update(&app, |current| {
        current.autostart = autostart.unwrap_or(false);
        current.has_credentials = has_credentials.is_ok_and(|credential| credential.is_some());
    });
    loop {
        check(&app, Check::Background).await;
        tokio::time::sleep(CHECK_INTERVAL).await;
    }
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name("ZZU Campus")
                .args(["--background"])
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            snapshot,
            check_now,
            reconnect_now,
            set_auto_reconnect,
            set_autostart,
            save_credentials,
            clear_credentials
        ])
        .setup(|app| {
            let handle = app.handle();
            let config = storage::preferences_file(handle.path().app_config_dir()?);
            let state = AppState::new(config)?;
            let has_tray = install_tray(handle).is_ok();
            state.has_tray.store(has_tray, Ordering::Relaxed);
            app.manage(state);
            if !has_tray || !std::env::args().any(|arg| arg == "--background") {
                show(handle);
            }
            tauri::async_runtime::spawn(background(handle.clone()));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                if state.has_tray.load(Ordering::Relaxed) && window.hide().is_ok() {
                    api.prevent_close();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("无法启动郑大助手");
    app.run(|_handle, _event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen { .. } = _event {
            show(_handle);
        }
    });
}
