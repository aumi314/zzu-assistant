use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, State, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_autostart::ManagerExt;
use zzu_campus::{
    CHECK_INTERVAL, CampusClient, CampusError, Credentials, NetworkState, OnlineDevice,
    PortalEncryption, PortalInfo, REJECTION_COOLDOWN, SelfServiceClient,
};
use zzu_cas::{CasClient, CasError, MfaStatus, PersonalInfo, SmsChallenge};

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
    use_xor: bool,
    operator_suffix: String,
    detail: Option<String>,
}

struct AppState {
    snapshot: Mutex<Snapshot>,
    connection: CampusClient,
    config_file: PathBuf,
    operation: tokio::sync::Mutex<()>,
    last_rejected: Mutex<Option<Instant>>,
    last_portal: Mutex<Option<PortalInfo>>,
    has_tray: AtomicBool,
    /// 已登录的 CAS 客户端（惰性建立，登录成功后缓存令牌到凭据库）。
    cas: Mutex<Option<CasClient>>,
    /// CAS 设备 ID（首次生成后持久化）。
    cas_device_id: String,
    /// 校园卡/电控客户端（惰性建立，共享 CAS 会话）。
    ecard: Mutex<Option<zzu_cas::EcardClient>>,
    /// 已签发但尚未兑换的资金写操作票据。
    pending_writes: Mutex<std::collections::HashMap<String, PendingWrite>>,
    /// 读命令的数据域快照缓存。
    cache: crate::cache::DataCache,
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
                use_xor: preferences.use_xor,
                operator_suffix: preferences.operator_suffix,
                detail,
            }),
            connection: CampusClient::new(None)?,
            config_file: config_file.clone(),
            operation: tokio::sync::Mutex::new(()),
            last_rejected: Mutex::new(None),
            last_portal: Mutex::new(None),
            has_tray: AtomicBool::new(false),
            cas: Mutex::new(None),
            cas_device_id: storage::cas_device_id(&config_file)
                .unwrap_or_else(|_| "00000000000000000000000000000000".to_owned()),
            ecard: Mutex::new(None),
            pending_writes: Mutex::new(std::collections::HashMap::new()),
            cache: crate::cache::DataCache::new(),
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
    let snapshot = state.snapshot();
    let encryption = if snapshot.use_xor {
        PortalEncryption::Xor
    } else {
        PortalEncryption::Plain
    };
    let suffix = snapshot.operator_suffix.clone();
    match state
        .connection
        .authenticate_with_suffix(session, &credentials, encryption, &suffix)
        .await
    {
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
    let current = state.snapshot();
    Preferences {
        auto_reconnect: enabled,
        use_xor: current.use_xor,
        operator_suffix: current.operator_suffix.clone(),
    }
    .save(&state.config_file)
    .map_err(|_| "无法保存自动重连设置。".to_owned())?;
    let current = state.update(&app, |current| current.auto_reconnect = enabled);
    if enabled {
        tauri::async_runtime::spawn(async move { check(&app, Check::Background).await });
    }
    Ok(current)
}

/// 在保存前解析当前终端门户信息（用于运营商列表与自助服务）；失败时回退固定地址。
async fn resolve_portal(state: &AppState) -> Option<PortalInfo> {
    match zzu_campus::discover_portal_info().await {
        Ok(info) => {
            *state.last_portal.lock().expect("portal lock") = Some(info.clone());
            Some(info)
        }
        Err(_) => state.last_portal.lock().expect("portal lock").clone(),
    }
}

/// 查询当前网络下门户支持的运营商列表。
#[tauri::command]
async fn list_isps(app: AppHandle) -> Result<Vec<zzu_campus::IspInfo>, String> {
    let portal = resolve_portal(app.state::<AppState>().inner()).await;
    let client = CampusClient::with_portal(portal.as_ref(), None).map_err(|e| e.to_string())?;
    let user_ip = portal
        .as_ref()
        .map(|info| info.user_ip.to_string())
        .unwrap_or_else(|| "0.0.0.0".to_owned());
    client.isps_for(&user_ip).await.map_err(|e| e.to_string())
}

/// 下拉查询当前终端在线设备（需已保存凭据）。
#[tauri::command]
async fn list_online_devices(app: AppHandle) -> Result<Vec<OnlineDevice>, String> {
    let state = app.state::<AppState>();
    let portal = resolve_portal(state.inner())
        .await
        .ok_or_else(|| "未探测到校园网门户，请先连接校园网。".to_owned())?;
    let credentials = blocking(storage::credentials)
        .await?
        .ok_or_else(|| "尚未保存校园网账号密码。".to_owned())?;
    let service = SelfServiceClient::new(&portal.portal_server_url).map_err(|e| e.to_string())?;
    service
        .login(credentials.account(), credentials.password())
        .await
        .map_err(|e| e.to_string())?;
    let devices = service.online_devices().await.map_err(|e| e.to_string())?;
    let _ = service.logout().await;
    Ok(devices)
}

/// 踢指定会话下线。
#[tauri::command]
async fn kick_online_device(app: AppHandle, session_id: String) -> Result<(), String> {
    let state = app.state::<AppState>();
    let portal = resolve_portal(state.inner())
        .await
        .ok_or_else(|| "未探测到校园网门户，请先连接校园网。".to_owned())?;
    let credentials = blocking(storage::credentials)
        .await?
        .ok_or_else(|| "尚未保存校园网账号密码。".to_owned())?;
    let service = SelfServiceClient::new(&portal.portal_server_url).map_err(|e| e.to_string())?;
    service
        .login(credentials.account(), credentials.password())
        .await
        .map_err(|e| e.to_string())?;
    let result = service
        .kick_device(&session_id)
        .await
        .map_err(|e| e.to_string());
    let _ = service.logout().await;
    result
}

/// 注销当前终端（当前 user_ip）的在线会话。
#[tauri::command]
async fn portal_logout(app: AppHandle) -> Result<Snapshot, String> {
    let state = app.state::<AppState>();
    let portal = resolve_portal(state.inner())
        .await
        .ok_or_else(|| "未探测到校园网门户，请先连接校园网。".to_owned())?;
    let client = CampusClient::with_portal(Some(&portal), None).map_err(|e| e.to_string())?;
    let snapshot = state.snapshot();
    // 用一个合成的会话仅携带 user_ip 完成下线（logout 不校验账号密码）。
    let session = zzu_campus::CampusSession::from_redirect(&format!(
        "http://172.16.4.14/a79.htm?wlanuserip={}&wlanacip=0.0.0.0&mac=000000000000",
        portal.user_ip
    ))
    .map_err(|e| e.to_string())?
    .ok_or_else(|| "无法构造下线会话。".to_owned())?;
    let encryption = if snapshot.use_xor {
        PortalEncryption::Xor
    } else {
        PortalEncryption::Plain
    };
    client
        .logout(&session, encryption)
        .await
        .map_err(|e| e.to_string())?;
    Ok(state.update(&app, |current| {
        current.status = Status::LoginRequired;
        current.detail = Some("已注销当前终端，需要重新登录。".to_owned());
    }))
}

/// 保存运营商后缀与 XOR 开关（下次认证生效）。
#[tauri::command]
fn set_operator(
    app: AppHandle,
    operator_suffix: String,
    use_xor: bool,
) -> Result<Snapshot, String> {
    let state = app.state::<AppState>();
    let current = state.snapshot();
    Preferences {
        auto_reconnect: current.auto_reconnect,
        use_xor,
        operator_suffix: operator_suffix.clone(),
    }
    .save(&state.config_file)
    .map_err(|_| "无法保存运营商设置。".to_owned())?;
    Ok(state.update(&app, |current| {
        current.operator_suffix = operator_suffix;
        current.use_xor = use_xor;
    }))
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

// ===================== CAS 统一身份认证 =====================

/// CAS 登录结果的统一返回给前端。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CasSnapshot {
    logged_in: bool,
    detail: Option<String>,
    user_info: Option<PersonalInfo>,
    mfa: Option<MfaStatus>,
}

fn cas_snapshot(logged_in: bool, detail: Option<String>) -> CasSnapshot {
    CasSnapshot {
        logged_in,
        detail,
        user_info: None,
        mfa: None,
    }
}

/// 读命令的缓存包装：先读未过期快照，抓取失败时回退到旧快照，免得断网整块白掉。
/// `force` 为真时强制刷新并覆盖快照。
async fn cached_json<F, Fut>(
    app: &AppHandle,
    key: String,
    ttl_secs: u64,
    force: bool,
    fetch: F,
) -> Result<serde_json::Value, String>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<serde_json::Value, String>>,
{
    let state = app.state::<AppState>();
    if !force && let Some(value) = state.cache.fresh(&key, Duration::from_secs(ttl_secs)) {
        return Ok(value);
    }
    match fetch().await {
        Ok(value) => {
            state.cache.put(&key, value.clone());
            Ok(value)
        }
        Err(error) => state.cache.stale(&key).ok_or_else(|| grade_error(&error)),
    }
}

/// 把读命令的底层错误归成「网络不通 / 登录态过期 / 其它」三类，并附上可操作提示。
/// 只改写给用户看的文案，不动原始错误内容。
fn grade_error(error: &str) -> String {
    let lower = error.to_ascii_lowercase();
    let network = lower.contains("error sending request")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("connection")
        || lower.contains("dns error")
        || error.contains("网络请求失败");
    if network {
        return format!("网络请求失败，请确认已连上校园网后重试。（{error}）");
    }
    let auth = lower.contains("unauthorized")
        || lower.contains("token expired")
        || error.contains("userToken")
        || error.contains("登录")
        || error.contains("未授权");
    if auth {
        return format!("登录状态可能已过期，请到「统一认证」页重新登录。（{error}）");
    }
    error.to_owned()
}

/// 各数据域最近一次成功抓取的时间（Unix 秒），供界面显示数据新鲜度。
#[tauri::command]
fn cache_stamps(app: AppHandle) -> std::collections::HashMap<String, u64> {
    app.state::<AppState>().cache.stamps()
}

/// 从已保存的凭据库取账号密码构建（或复用）CAS 客户端。未保存凭据时报错。
async fn ensure_cas(app: &AppHandle) -> Result<CasClient, String> {
    let state = app.state::<AppState>();
    if let Some(client) = state.cas.lock().expect("cas lock").clone() {
        return Ok(client);
    }
    let credentials = blocking(storage::credentials)
        .await?
        .ok_or_else(|| "请先保存统一身份认证账号密码。".to_owned())?;
    let client = CasClient::new(
        credentials.account().to_owned(),
        credentials.password().to_owned(),
        state.cas_device_id.clone(),
    )
    .map_err(|e| e.to_string())?;
    // 复用已持久化的令牌（若有），避免每次冷启动都重新密码登录挤掉手机端。
    if let Ok(Some(tokens)) = storage::cas_tokens() {
        let _ = client.set_tokens(tokens).await;
    }
    *state.cas.lock().expect("cas lock") = Some(client.clone());
    Ok(client)
}

/// 统一身份认证登录。`save` 成功后把凭据写入系统凭据库。
#[tauri::command]
async fn cas_login(
    app: AppHandle,
    account: Option<String>,
    password: Option<String>,
) -> Result<CasSnapshot, String> {
    let state = app.state::<AppState>();
    // 传入新账号密码则先保存。
    if let (Some(account), Some(password)) = (account.clone(), password.clone()) {
        let credentials = Credentials::new(account, password).map_err(|e| e.to_string())?;
        blocking(move || storage::save_credentials(credentials)).await?;
        // 让下次 ensure_cas 用新凭据重建客户端。
        *state.cas.lock().expect("cas lock") = None;
    }
    let client = ensure_cas(&app).await?;
    match client.login().await {
        Ok(()) => {
            if let Some(tokens) = client.tokens().await {
                let _ = blocking(move || storage::save_cas_tokens(&tokens)).await;
            }
            let info = client.user_info().await.ok();
            state.cache.invalidate();
            Ok(CasSnapshot {
                logged_in: true,
                detail: Some("统一身份认证登录成功。".to_owned()),
                user_info: info,
                mfa: None,
            })
        }
        Err(CasError::Authentication {
            kind: zzu_cas::AuthErrorKind::MfaRequired,
            ..
        }) => {
            let mfa = client.detect_mfa().await.ok();
            Ok(CasSnapshot {
                logged_in: false,
                detail: Some("该账号需要短信二次验证。".to_owned()),
                user_info: None,
                mfa,
            })
        }
        Err(error) => Err(error.to_string()),
    }
}

/// 查询 CAS 登录状态 + 已登录时的个人信息。
#[tauri::command]
async fn cas_status(app: AppHandle) -> Result<CasSnapshot, String> {
    let state = app.state::<AppState>();
    let Some(client) = state.cas.lock().expect("cas lock").clone() else {
        return Ok(cas_snapshot(
            false,
            Some("尚未登录统一身份认证。".to_owned()),
        ));
    };
    if !client.is_logged_in().await {
        return Ok(cas_snapshot(
            false,
            Some("尚未登录统一身份认证。".to_owned()),
        ));
    }
    let info = client.user_info().await.ok();
    Ok(CasSnapshot {
        logged_in: true,
        detail: Some("已登录统一身份认证。".to_owned()),
        user_info: info,
        mfa: None,
    })
}

/// 探测 MFA 要求。
#[tauri::command]
async fn cas_detect_mfa(app: AppHandle) -> Result<MfaStatus, String> {
    let client = ensure_cas(&app).await?;
    client.detect_mfa().await.map_err(|e| e.to_string())
}

/// 初始化短信 MFA（返回脱敏手机号），不发送短信。
#[tauri::command]
async fn cas_prepare_sms(app: AppHandle) -> Result<SmsChallenge, String> {
    let client = ensure_cas(&app).await?;
    client.prepare_sms().await.map_err(|e| e.to_string())
}

/// 发送短信验证码。
#[tauri::command]
async fn cas_send_sms(app: AppHandle) -> Result<SmsChallenge, String> {
    let client = ensure_cas(&app).await?;
    client.send_sms().await.map_err(|e| e.to_string())
}

/// 校验短信验证码完成登录。
#[tauri::command]
async fn cas_verify_sms(app: AppHandle, code: String) -> Result<CasSnapshot, String> {
    let state = app.state::<AppState>();
    let client = ensure_cas(&app).await?;
    client.verify_sms(&code).await.map_err(|e| e.to_string())?;
    if let Some(tokens) = client.tokens().await {
        let _ = blocking(move || storage::save_cas_tokens(&tokens)).await;
    }
    let info = client.user_info().await.ok();
    // 登录成功后可清除挂起的 MFA 客户端引用以便复用登录态。
    let _ = &state;
    Ok(CasSnapshot {
        logged_in: true,
        detail: Some("二次验证通过，已登录统一身份认证。".to_owned()),
        user_info: info,
        mfa: None,
    })
}

/// 退出统一身份认证并清除持久化令牌。
#[tauri::command]
async fn cas_logout(app: AppHandle) -> Result<CasSnapshot, String> {
    let state = app.state::<AppState>();
    let existing = state.cas.lock().expect("cas lock").clone();
    if let Some(client) = existing {
        client.logout().await;
    }
    let _ = blocking(storage::clear_cas_tokens).await;
    *state.cas.lock().expect("cas lock") = None;
    // 校园卡客户端共享 CAS 会话，一并失效。
    *state.ecard.lock().expect("ecard lock") = None;
    state.cache.invalidate();
    Ok(cas_snapshot(false, Some("已退出统一身份认证。".to_owned())))
}

// ===================== 校园卡 / 电控 =====================

/// 校园卡余额查询结果。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EcardBalance {
    balance: f64,
}

/// 建立（或复用）校园卡客户端：须先登录 CAS，共享其会话。
async fn ensure_ecard(app: &AppHandle) -> Result<zzu_cas::EcardClient, String> {
    let state = app.state::<AppState>();
    if let Some(client) = state.ecard.lock().expect("ecard lock").clone() {
        return Ok(client);
    }
    let cas = ensure_cas(app).await?;
    if !cas.is_logged_in().await {
        return Err("请先登录统一身份认证后再使用校园卡功能。".to_owned());
    }
    let client = zzu_cas::EcardClient::new(cas).map_err(|e| e.to_string())?;
    client.login().await.map_err(|e| e.to_string())?;
    *state.ecard.lock().expect("ecard lock") = Some(client.clone());
    Ok(client)
}

/// 查询校园卡余额（元）。
#[tauri::command]
async fn ecard_balance(app: AppHandle, force: Option<bool>) -> Result<serde_json::Value, String> {
    let handle = app.clone();
    cached_json(
        &app,
        "ecard.balance".to_owned(),
        120,
        force.unwrap_or(false),
        move || async move {
            let client = ensure_ecard(&handle).await?;
            let balance = client.balance().await.map_err(|e| e.to_string())?;
            serde_json::to_value(EcardBalance { balance }).map_err(|e| e.to_string())
        },
    )
    .await
}

/// 逐级检索电控位置目录。`parent` 为空串查区域，`area`/`area-building`/`area-building--level` 逐级下钻。
#[tauri::command]
async fn ecard_locations(
    app: AppHandle,
    parent: Option<String>,
) -> Result<BTreeMap<String, String>, String> {
    let client = ensure_ecard(&app).await?;
    client
        .locations(parent.as_deref().unwrap_or(""))
        .await
        .map_err(|e| e.to_string())
}

/// 查询电控账户详情；`room` 省略时用默认房间。
#[tauri::command]
async fn ecard_energy(
    app: AppHandle,
    room: Option<String>,
    force: Option<bool>,
) -> Result<serde_json::Value, String> {
    let handle = app.clone();
    let key = format!("ecard.energy.{room:?}");
    cached_json(&app, key, 120, force.unwrap_or(false), move || async move {
        let client = ensure_ecard(&handle).await?;
        let value = client
            .energy_account(room.as_deref())
            .await
            .map_err(|e| e.to_string())?;
        serde_json::to_value(value).map_err(|e| e.to_string())
    })
    .await
}

/// 写操作二次确认票据的有效期（秒）。
const CONFIRM_TTL_SECONDS: u64 = 120;

/// 待确认的资金写操作。
#[derive(Clone, Debug)]
enum PendingWrite {
    /// 电费充值：房间号、金额（元）、支付密码、签发时刻。
    EnergyRecharge {
        room: String,
        amount: f64,
        password: String,
        issued_at: u64,
    },
}

impl PendingWrite {
    fn is_expired(&self, now: u64) -> bool {
        let issued = match self {
            Self::EnergyRecharge { issued_at, .. } => *issued_at,
        };
        now.saturating_sub(issued) > CONFIRM_TTL_SECONDS
    }
}

/// 写操作确认票据（前端持有，兑换时须原样回传）。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WriteTicket {
    /// 一次性票据。
    ticket: String,
    /// 票据有效期（秒）。
    expires_in: u64,
    /// 人类可读的操作摘要，供二次确认弹窗展示。
    summary: String,
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// 生成一个不可预测的票据号。
fn new_ticket() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u64(now_epoch());
    hasher.write_u128(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default(),
    );
    format!("{:016x}{:016x}", hasher.finish(), now_epoch())
}

/// 登记一笔待确认的写操作，返回票据。
fn stage_write(app: &AppHandle, write: PendingWrite, summary: String) -> WriteTicket {
    let state = app.state::<AppState>();
    let ticket = new_ticket();
    state
        .pending_writes
        .lock()
        .expect("pending writes lock")
        .insert(ticket.clone(), write);
    WriteTicket {
        ticket,
        expires_in: CONFIRM_TTL_SECONDS,
        summary,
    }
}

/// 取出票据对应的写操作；不存在或已过期时返回错误（票据一律作废）。
fn take_write(app: &AppHandle, ticket: &str) -> Result<PendingWrite, String> {
    let state = app.state::<AppState>();
    let pending = state
        .pending_writes
        .lock()
        .expect("pending writes lock")
        .remove(ticket)
        .ok_or_else(|| "确认票据无效或已被使用，请重新发起。".to_owned())?;
    if pending.is_expired(now_epoch()) {
        return Err("确认票据已过期，请重新发起。".to_owned());
    }
    Ok(pending)
}

/// 第一步：校验参数并签发「电费充值」确认票据（不扣款）。
#[tauri::command]
async fn ecard_prepare_energy_recharge(
    app: AppHandle,
    room: String,
    amount: f64,
    password: String,
) -> Result<WriteTicket, String> {
    if password.trim().is_empty() {
        return Err("支付密码不能为空。".to_owned());
    }
    if !amount.is_finite() || amount <= 0.0 {
        return Err("充值金额必须大于 0。".to_owned());
    }
    // 先查一次账户，确认房间可读，避免对无效房间发起扣款。
    let client = ensure_ecard(&app).await?;
    let account = client
        .energy_account(Some(&room))
        .await
        .map_err(|e| e.to_string())?;
    let summary = format!(
        "为房间 {} 充值 {:.2} 元电费，将从校园卡余额扣款（当前卡余额约 {} 元）",
        account.room_name.as_deref().unwrap_or(&room),
        amount,
        account
            .card_balance
            .map_or_else(|| "未知".to_owned(), |b| format!("{b:.2}"))
    );
    Ok(stage_write(
        &app,
        PendingWrite::EnergyRecharge {
            room,
            amount,
            password,
            issued_at: now_epoch(),
        },
        summary,
    ))
}

/// 第二步：兑换票据并真正扣款。
#[tauri::command]
async fn ecard_confirm_energy_recharge(
    app: AppHandle,
    ticket: String,
) -> Result<zzu_cas::EnergyRecharge, String> {
    let PendingWrite::EnergyRecharge {
        room,
        amount,
        password,
        ..
    } = take_write(&app, &ticket)?;
    let client = ensure_ecard(&app).await?;
    client
        .recharge_energy(&password, amount, &room)
        .await
        .map_err(|e| match e {
            zzu_cas::CasError::PaymentUncertain(message) => {
                format!("{message}。请先刷新余额或查看账单后再决定是否重试。")
            }
            other => other.to_string(),
        })
}

/// 查询账单流水（`startDate`/`endDate` 为 `YYYY-MM-DD`）。
#[tauri::command]
async fn ecard_transactions(
    app: AppHandle,
    start_date: String,
    end_date: String,
    kind: Option<String>,
    page: Option<u32>,
    page_size: Option<u32>,
) -> Result<Vec<zzu_cas::Transaction>, String> {
    let kind = match kind.as_deref() {
        None | Some("") => None,
        Some("consumption") => Some(zzu_cas::TransactionKind::Consumption),
        Some("recharge") => Some(zzu_cas::TransactionKind::Recharge),
        Some("subsidy") => Some(zzu_cas::TransactionKind::Subsidy),
        Some(other) => return Err(format!("未知的交易类别：{other}")),
    };
    let client = ensure_ecard(&app).await?;
    client
        .transactions(&start_date, &end_date, kind, page.unwrap_or(1), page_size)
        .await
        .map_err(|e| e.to_string())
}

/// 查询在线校园码（动态付款码）。
#[tauri::command]
async fn ecard_payment_code(app: AppHandle) -> Result<zzu_cas::PaymentCode, String> {
    let client = ensure_ecard(&app).await?;
    client.payment_code().await.map_err(|e| e.to_string())
}

/// 查询网页充值面额与开放状态。
#[tauri::command]
async fn ecard_recharge_config(app: AppHandle) -> Result<zzu_cas::RechargeConfig, String> {
    let client = ensure_ecard(&app).await?;
    client.recharge_config().await.map_err(|e| e.to_string())
}

/// 创建网页充值订单（不扣校园卡余额，仅生成收银台订单）。
#[tauri::command]
async fn ecard_create_recharge_order(
    app: AppHandle,
    amount: f64,
) -> Result<zzu_cas::RechargeOrder, String> {
    let client = ensure_ecard(&app).await?;
    client
        .create_recharge_order(amount)
        .await
        .map_err(|e| e.to_string())
}

/// 查询订单可用支付渠道。
#[tauri::command]
async fn ecard_payment_channels(
    app: AppHandle,
    order: zzu_cas::RechargeOrder,
) -> Result<Vec<zzu_cas::PaymentChannel>, String> {
    let client = ensure_ecard(&app).await?;
    client
        .payment_channels(&order)
        .await
        .map_err(|e| e.to_string())
}

/// 预支付，返回拉起第三方支付的跳转链接或表单。
#[tauri::command]
async fn ecard_prepare_payment(
    app: AppHandle,
    order: zzu_cas::RechargeOrder,
    channel: zzu_cas::PaymentChannel,
) -> Result<zzu_cas::PaymentAction, String> {
    let client = ensure_ecard(&app).await?;
    client
        .prepare_payment(&order, &channel, zzu_cas::PaymentDevice::Android)
        .await
        .map_err(|e| e.to_string())
}

// ===================== 教务（EAS） =====================

/// 建立教务客户端：须先登录 CAS，直接复用其 `user_token`。
async fn ensure_eas(app: &AppHandle) -> Result<zzu_cas::EasClient, String> {
    let cas = ensure_cas(app).await?;
    if !cas.is_logged_in().await {
        return Err("请先登录统一身份认证后再使用教务功能。".to_owned());
    }
    zzu_cas::EasClient::new(cas).map_err(|e| e.to_string())
}

/// 列出可见学期（最新在前）。
#[tauri::command]
async fn eas_semesters(app: AppHandle, force: Option<bool>) -> Result<serde_json::Value, String> {
    let handle = app.clone();
    cached_json(
        &app,
        "eas.semesters".to_owned(),
        3600,
        force.unwrap_or(false),
        move || async move {
            let client = ensure_eas(&handle).await?;
            let value = client.semesters().await.map_err(|e| e.to_string())?;
            serde_json::to_value(value).map_err(|e| e.to_string())
        },
    )
    .await
}

/// 查询课表；`semester` 省略时取当前学期，`week` 省略时不按周过滤。
#[tauri::command]
async fn eas_timetable(
    app: AppHandle,
    semester: Option<i64>,
    week: Option<u32>,
    experiments: Option<bool>,
    force: Option<bool>,
) -> Result<serde_json::Value, String> {
    let handle = app.clone();
    let key = format!("eas.timetable.{semester:?}.{week:?}.{experiments:?}");
    cached_json(&app, key, 600, force.unwrap_or(false), move || async move {
        let client = ensure_eas(&handle).await?;
        let mut sessions = client
            .timetable(semester, experiments.unwrap_or(false))
            .await
            .map_err(|e| e.to_string())?;
        if let Some(week) = week {
            sessions.retain(|session| session.week_index == Some(week));
        }
        serde_json::to_value(sessions).map_err(|e| e.to_string())
    })
    .await
}

/// 查询成绩；`semester` 为学期名称关键词过滤。
#[tauri::command]
async fn eas_grades(
    app: AppHandle,
    semester: Option<String>,
    force: Option<bool>,
) -> Result<serde_json::Value, String> {
    let handle = app.clone();
    let key = format!("eas.grades.{semester:?}");
    cached_json(&app, key, 900, force.unwrap_or(false), move || async move {
        let client = ensure_eas(&handle).await?;
        let mut grades = client.grades().await.map_err(|e| e.to_string())?;
        if let Some(keyword) = semester.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
            grades.retain(|grade| {
                grade
                    .semester
                    .as_deref()
                    .is_some_and(|name| name.contains(keyword))
            });
        }
        serde_json::to_value(grades).map_err(|e| e.to_string())
    })
    .await
}

/// 查询待考安排。
#[tauri::command]
async fn eas_exams(app: AppHandle, force: Option<bool>) -> Result<serde_json::Value, String> {
    let handle = app.clone();
    cached_json(
        &app,
        "eas.exams".to_owned(),
        900,
        force.unwrap_or(false),
        move || async move {
            let client = ensure_eas(&handle).await?;
            let value = client.exams().await.map_err(|e| e.to_string())?;
            serde_json::to_value(value).map_err(|e| e.to_string())
        },
    )
    .await
}

// ===================== 空教室 / 培养方案 =====================

/// 教室查询的可选条件（校区、楼栋、房型、楼层、节次）。
#[tauri::command]
async fn eas_classroom_catalog(app: AppHandle) -> Result<zzu_cas::ClassroomCatalog, String> {
    let client = ensure_eas(&app).await?;
    client.classroom_catalog().await.map_err(|e| e.to_string())
}

/// 空教室查询；`date` 省略时取东八区今天，`all` 为真时抓取全部页。
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn eas_classrooms(
    app: AppHandle,
    date: Option<String>,
    campus: Option<i64>,
    buildings: Option<Vec<i64>>,
    room_types: Option<Vec<i64>>,
    floors: Option<Vec<i32>>,
    min_seats: Option<u32>,
    max_seats: Option<u32>,
    free: Option<bool>,
    all: Option<bool>,
    page: Option<u32>,
    size: Option<u32>,
) -> Result<zzu_cas::ClassroomPage, String> {
    let client = ensure_eas(&app).await?;
    let mut query = zzu_cas::ClassroomQuery::new(date.unwrap_or_else(zzu_cas::today));
    query.campus_id = campus;
    query.building_ids = buildings.unwrap_or_default();
    query.room_type_ids = room_types.unwrap_or_default();
    query.floors = floors.unwrap_or_default();
    query.min_seats = min_seats;
    query.max_seats = max_seats;
    query.page = page.unwrap_or(1);
    query.page_size = size.unwrap_or(zzu_cas::DEFAULT_CLASSROOM_PAGE_SIZE);

    let (items, total_items, total_pages, page_size) = if all.unwrap_or(false) {
        let items = client
            .classroom_occupancies_all(&query)
            .await
            .map_err(|e| e.to_string())?;
        let count = u32::try_from(items.len()).unwrap_or_default();
        (items, count, 1, count.max(1))
    } else {
        let result = client
            .classroom_occupancies(&query)
            .await
            .map_err(|e| e.to_string())?;
        (
            result.items,
            result.total_items,
            result.total_pages,
            result.page_size,
        )
    };
    let items = if free.unwrap_or(false) {
        items
            .into_iter()
            .filter(zzu_cas::Classroom::is_free)
            .collect()
    } else {
        items
    };
    Ok(zzu_cas::ClassroomPage {
        items,
        page: query.page,
        page_size,
        total_items,
        total_pages,
    })
}

/// 培养方案完成情况（按培养类别展开）。
#[tauri::command]
async fn eas_plan(app: AppHandle, force: Option<bool>) -> Result<serde_json::Value, String> {
    let handle = app.clone();
    cached_json(
        &app,
        "eas.plan".to_owned(),
        3600,
        force.unwrap_or(false),
        move || async move {
            let client = ensure_eas(&handle).await?;
            let value = client
                .program_completion()
                .await
                .map_err(|e| e.to_string())?;
            serde_json::to_value(value).map_err(|e| e.to_string())
        },
    )
    .await
}

/// 完整成绩单：按学期归并的成绩、累计绩点与专业年级排名。
#[tauri::command]
async fn eas_transcript(app: AppHandle) -> Result<zzu_cas::Transcript, String> {
    let client = ensure_eas(&app).await?;
    client.transcript().await.map_err(|e| e.to_string())
}

/// 生成课表 iCalendar 文本。
#[tauri::command]
async fn eas_ics(app: AppHandle, semester: Option<i64>) -> Result<String, String> {
    let client = ensure_eas(&app).await?;
    client
        .timetable_ics(semester)
        .await
        .map_err(|e| e.to_string())
}

/// 把课表写入下载目录，返回文件路径。
#[tauri::command]
async fn eas_export_ics(app: AppHandle, semester: Option<i64>) -> Result<String, String> {
    let text = eas_ics(app.clone(), semester).await?;
    let dir = app
        .path()
        .download_dir()
        .map_err(|e| format!("找不到下载目录：{e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建下载目录：{e}"))?;
    let name = match semester {
        Some(id) => format!("zzu-timetable-{id}.ics"),
        None => "zzu-timetable.ics".to_owned(),
    };
    let path = dir.join(name);
    std::fs::write(&path, text).map_err(|e| format!("写入失败：{e}"))?;
    Ok(path.display().to_string())
}

/// 生成 HTML 成绩单文本（可直接打印或另存为 PDF）。
#[tauri::command]
async fn eas_transcript_html(app: AppHandle) -> Result<String, String> {
    let transcript = eas_transcript(app).await?;
    Ok(transcript.render_html("郑州大学本科成绩单", &zzu_cas::today()))
}

/// 把成绩单导出为 html 或 csv，返回写入的文件路径。
#[tauri::command]
async fn eas_export_transcript(app: AppHandle, format: String) -> Result<String, String> {
    let format = format.trim().to_ascii_lowercase();
    if format != "html" && format != "csv" {
        return Err(format!("不支持的导出格式：{format}（可选 html/csv）"));
    }
    let transcript = eas_transcript(app.clone()).await?;
    let text = if format == "html" {
        transcript.render_html("郑州大学本科成绩单", &zzu_cas::today())
    } else {
        transcript.render_csv()
    };
    let dir = app
        .path()
        .download_dir()
        .map_err(|e| format!("找不到下载目录：{e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建下载目录：{e}"))?;
    let path = dir.join(format!("zzu-transcript-{}.{format}", zzu_cas::today()));
    std::fs::write(&path, text).map_err(|e| format!("写入失败：{e}"))?;
    Ok(path.display().to_string())
}

// ===================== 邮箱 =====================

/// 建立邮箱客户端：须先登录 CAS。
async fn ensure_mail(app: &AppHandle) -> Result<zzu_cas::MailClient, String> {
    let cas = ensure_cas(app).await?;
    if !cas.is_logged_in().await {
        return Err("请先登录统一身份认证后再使用邮箱功能。".to_owned());
    }
    zzu_cas::MailClient::new(cas).map_err(|e| e.to_string())
}

/// 收件箱未读数。
#[tauri::command]
async fn mail_unread(app: AppHandle, force: Option<bool>) -> Result<serde_json::Value, String> {
    let handle = app.clone();
    cached_json(
        &app,
        "mail.unread".to_owned(),
        30,
        force.unwrap_or(false),
        move || async move {
            let client = ensure_mail(&handle).await?;
            let value = client.unread_count().await.map_err(|e| e.to_string())?;
            serde_json::to_value(value).map_err(|e| e.to_string())
        },
    )
    .await
}

/// 收件箱摘要（按到达时间倒序）。
#[tauri::command]
async fn mail_messages(
    app: AppHandle,
    page: Option<u32>,
    size: Option<u32>,
    force: Option<bool>,
) -> Result<serde_json::Value, String> {
    let handle = app.clone();
    let key = format!("mail.messages.{page:?}.{size:?}");
    cached_json(&app, key, 30, force.unwrap_or(false), move || async move {
        let client = ensure_mail(&handle).await?;
        let value = client
            .messages(page.unwrap_or(1), size)
            .await
            .map_err(|e| e.to_string())?;
        serde_json::to_value(value).map_err(|e| e.to_string())
    })
    .await
}

/// 网页版邮箱免登录入口（含会话凭据）。
#[tauri::command]
async fn mail_webmail_url(app: AppHandle) -> Result<String, String> {
    let client = ensure_mail(&app).await?;
    client.webmail_url().await.map_err(|e| e.to_string())
}

/// 图书馆客户端（复用统一身份认证令牌换取 uaslib 会话）。
async fn ensure_library(app: &AppHandle) -> Result<zzu_cas::LibraryClient, String> {
    let cas = ensure_cas(app).await?;
    if !cas.is_logged_in().await {
        return Err("请先登录统一身份认证后再查看图书馆借阅。".to_owned());
    }
    let credentials = blocking(storage::credentials)
        .await?
        .ok_or_else(|| "请先保存统一身份认证账号密码。".to_owned())?;
    let library =
        zzu_cas::LibraryClient::new(credentials.account(), "").map_err(|e| e.to_string())?;
    library
        .login_with_token(&cas)
        .await
        .map_err(|e| e.to_string())?;
    Ok(library)
}

/// 借阅历史（分页，含未还）。
#[tauri::command]
async fn library_borrow(
    app: AppHandle,
    page: Option<u32>,
    size: Option<u32>,
    force: Option<bool>,
) -> Result<serde_json::Value, String> {
    let handle = app.clone();
    let key = format!("library.borrow.{page:?}.{size:?}");
    cached_json(&app, key, 300, force.unwrap_or(false), move || async move {
        let library = ensure_library(&handle).await?;
        let value = library
            .borrow_history(page.unwrap_or(1), size)
            .await
            .map_err(|e| e.to_string())?;
        serde_json::to_value(value).map_err(|e| e.to_string())
    })
    .await
}

/// 借阅统计。
#[tauri::command]
async fn library_stats(app: AppHandle, force: Option<bool>) -> Result<serde_json::Value, String> {
    let handle = app.clone();
    cached_json(
        &app,
        "library.stats".to_owned(),
        300,
        force.unwrap_or(false),
        move || async move {
            let library = ensure_library(&handle).await?;
            library.loan_stats().await.map_err(|e| e.to_string())
        },
    )
    .await
}

/// 读取单封邮件正文与附件列表。
#[tauri::command]
async fn mail_detail(
    app: AppHandle,
    folder: Option<i64>,
    id: String,
) -> Result<zzu_cas::MailDetail, String> {
    let client = ensure_mail(&app).await?;
    client
        .message(folder.unwrap_or(1), &id)
        .await
        .map_err(|e| e.to_string())
}

/// 附件下载结果。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadedAttachment {
    path: String,
    filename: String,
    content_type: String,
    bytes: usize,
}

/// 下载附件到系统下载目录。
#[tauri::command]
async fn mail_download(
    app: AppHandle,
    folder: Option<i64>,
    id: String,
    attachment: i64,
) -> Result<DownloadedAttachment, String> {
    let client = ensure_mail(&app).await?;
    let (meta, bytes) = client
        .attachment(folder.unwrap_or(1), &id, attachment)
        .await
        .map_err(|e| e.to_string())?;
    let directory = app
        .path()
        .download_dir()
        .or_else(|_| app.path().app_data_dir())
        .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let safe_name: String = meta
        .filename
        .chars()
        .map(|ch| {
            if ch.is_control() || "/\\:*?\"<>|".contains(ch) {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let path = directory.join(if safe_name.trim().is_empty() {
        format!("attachment-{attachment}")
    } else {
        safe_name
    });
    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    Ok(DownloadedAttachment {
        path: path.display().to_string(),
        filename: meta.filename,
        content_type: meta.content_type,
        bytes: bytes.len(),
    })
}

/// 发送邮件（真实投递，界面须先让用户确认）。
#[tauri::command]
async fn mail_send(
    app: AppHandle,
    to: Vec<String>,
    cc: Vec<String>,
    subject: String,
    body: String,
    html: bool,
) -> Result<zzu_cas::MailSendReceipt, String> {
    let draft = zzu_cas::MailDraft {
        to,
        cc,
        subject,
        body_text: body,
        html,
    };
    draft.validate().map_err(|e| e.to_string())?;
    let client = ensure_mail(&app).await?;
    client.send(&draft).await.map_err(|e| e.to_string())
}

// ===================== 业务系统单点登录 =====================

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServiceEntry {
    key: &'static str,
    label: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServiceLink {
    key: &'static str,
    label: &'static str,
    url: String,
}

/// 可免登录跳转的业务系统清单。
#[tauri::command]
fn service_list() -> Vec<ServiceEntry> {
    zzu_cas::Service::ALL
        .iter()
        .map(|service| ServiceEntry {
            key: service.key(),
            label: service.label(),
        })
        .collect()
}

/// 生成指定业务系统的免登录地址。
#[tauri::command]
async fn service_link(app: AppHandle, service: String) -> Result<ServiceLink, String> {
    let service =
        zzu_cas::Service::from_key(&service).ok_or_else(|| format!("未知业务系统：{service}"))?;
    let cas = ensure_cas(&app).await?;
    if !cas.is_logged_in().await {
        return Err("请先登录统一身份认证后再跳转业务系统。".to_owned());
    }
    let url = cas.service_url(service).await.map_err(|e| e.to_string())?;
    Ok(ServiceLink {
        key: service.key(),
        label: service.label(),
        url,
    })
}

/// 教务单页应用清单（学业预警、学籍等只在单页应用里提供）。
#[tauri::command]
fn eas_app_list() -> Vec<ServiceEntry> {
    zzu_cas::EasApp::ALL
        .iter()
        .map(|app| ServiceEntry {
            key: app.key(),
            label: app.label(),
        })
        .collect()
}

/// 生成教务单页应用的免登录地址。
#[tauri::command]
async fn eas_app_link(app: AppHandle, app_key: String) -> Result<ServiceLink, String> {
    let target =
        zzu_cas::EasApp::from_key(&app_key).ok_or_else(|| format!("未知教务页面：{app_key}"))?;
    let cas = ensure_cas(&app).await?;
    if !cas.is_logged_in().await {
        return Err("请先登录统一身份认证后再打开教务页面。".to_owned());
    }
    let url = cas.eas_app_url(target).await.map_err(|e| e.to_string())?;
    Ok(ServiceLink {
        key: target.key(),
        label: target.label(),
        url,
    })
}

/// 用系统默认浏览器打开外链（仅 http/https）。
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    let target = url.trim();
    if !(target.starts_with("https://") || target.starts_with("http://")) {
        return Err("只支持 http/https 链接。".to_owned());
    }
    #[cfg(target_os = "linux")]
    let mut command = std::process::Command::new("xdg-open");
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = std::process::Command::new("cmd");
    #[cfg(target_os = "windows")]
    command.args(["/C", "start", ""]);
    command.arg(target);
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("无法打开浏览器：{error}"))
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
            set_operator,
            list_isps,
            list_online_devices,
            kick_online_device,
            portal_logout,
            save_credentials,
            clear_credentials,
            cas_login,
            cas_status,
            cas_detect_mfa,
            cas_prepare_sms,
            cas_send_sms,
            cas_verify_sms,
            cas_logout,
            ecard_balance,
            ecard_locations,
            ecard_energy,
            ecard_prepare_energy_recharge,
            ecard_confirm_energy_recharge,
            ecard_transactions,
            ecard_payment_code,
            ecard_recharge_config,
            ecard_create_recharge_order,
            ecard_payment_channels,
            ecard_prepare_payment,
            eas_semesters,
            eas_timetable,
            eas_grades,
            eas_exams,
            eas_classroom_catalog,
            eas_classrooms,
            eas_plan,
            eas_transcript,
            eas_transcript_html,
            eas_export_transcript,
            eas_ics,
            eas_export_ics,
            mail_unread,
            mail_messages,
            mail_webmail_url,
            mail_send,
            mail_detail,
            mail_download,
            library_borrow,
            library_stats,
            cache_stamps,
            service_list,
            service_link,
            eas_app_list,
            eas_app_link,
            open_url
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

#[cfg(test)]
mod grade_tests {
    use super::grade_error;

    #[test]
    fn network_errors_get_retry_hint() {
        let message =
            grade_error("网络请求失败：error sending request for url (https://jwxt.zzu.edu.cn/x)");
        assert!(message.starts_with("网络请求失败"));
        assert!(message.contains("校园网"));
    }

    #[test]
    fn auth_errors_get_relogin_hint() {
        let message = grade_error("TokenExpired: userToken 已失效");
        assert!(message.contains("重新登录"));
    }

    #[test]
    fn other_errors_pass_through() {
        assert_eq!(grade_error("数据格式不对"), "数据格式不对");
    }
}
