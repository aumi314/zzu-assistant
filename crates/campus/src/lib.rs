use std::{net::Ipv4Addr, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Client, StatusCode, Url, header, redirect::Policy};
use serde::Deserialize;
use thiserror::Error;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const CONNECT_TEST: &str = "http://www.msftconnecttest.com/connecttest.txt";
const CONNECT_TEXT: &str = "Microsoft Connect Test";
const PORTAL_LOGIN: &str = "https://portal1.zzu.edu.cn:802/eportal/portal/login";
const RESPONSE_LIMIT: usize = 8 * 1024;

pub const CHECK_INTERVAL: Duration = Duration::from_secs(5 * 60);
pub const REJECTION_COOLDOWN: Duration = Duration::from_secs(60 * 60);

#[derive(Zeroize, ZeroizeOnDrop)]
pub struct Credentials {
    account: String,
    password: String,
}

impl Credentials {
    pub fn new(account: String, password: String) -> Result<Self, CampusError> {
        let credentials = Self { account, password };
        if credentials.account.is_empty()
            || credentials.account.len() > 32
            || !credentials
                .account
                .bytes()
                .all(|byte| byte.is_ascii_digit())
            || credentials.password.is_empty()
            || credentials.password.len() > 512
        {
            return Err(CampusError::InvalidCredentials);
        }
        Ok(credentials)
    }

    pub fn from_json(secret: &str) -> Result<Self, CampusError> {
        let (account, password) =
            serde_json::from_str(secret).map_err(|_| CampusError::InvalidCredentials)?;
        Self::new(account, password)
    }

    pub fn to_json(&self) -> Zeroizing<String> {
        Zeroizing::new(
            serde_json::to_string(&(&self.account, &self.password))
                .expect("serializing two strings cannot fail"),
        )
    }
}

#[derive(Debug, Error)]
pub enum CampusError {
    #[error("请输入数字格式的校园网账号和有效密码。")]
    InvalidCredentials,
    #[error("当前平台不支持按接口名称绑定网络。")]
    UnsupportedInterface,
    #[error("探测校园网时连接失败，请检查当前网络。")]
    ProbeUnavailable,
    #[error("郑大认证跳转缺少有效的设备会话信息。")]
    InvalidSession,
    #[error("无法通过 HTTPS 连接郑大认证门户。")]
    PortalUnavailable,
    #[error("郑大认证门户返回了无法识别的响应。")]
    InvalidReply,
    #[error("郑大认证门户拒绝登录，请检查校园网账号和密码。")]
    LoginRejected,
    #[error("门户已接受登录，连通性仍待恢复。")]
    AccessNotRestored,
}

#[derive(Debug)]
pub enum NetworkState {
    Online,
    LoginRequired(CampusSession),
    OtherPortal,
    Unavailable,
}

#[derive(Debug, Deserialize)]
struct SessionQuery {
    wlanuserip: Ipv4Addr,
    wlanacip: Ipv4Addr,
    mac: String,
    #[serde(default)]
    wlanacname: String,
}

#[derive(Debug)]
pub struct CampusSession {
    user_ip: Ipv4Addr,
    ac_ip: Ipv4Addr,
    mac: String,
    ac_name: String,
}

impl CampusSession {
    fn from_redirect(location: &str) -> Result<Option<Self>, CampusError> {
        let Ok(url) = Url::parse(location) else {
            return Ok(None);
        };
        if url.scheme() != "http"
            || url.host_str() != Some("172.16.4.14")
            || url.port_or_known_default() != Some(80)
            || url.path() != "/a79.htm"
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Ok(None);
        }
        let fields = serde_urlencoded::from_str::<SessionQuery>(url.query().unwrap_or_default())
            .map_err(|_| CampusError::InvalidSession)?;
        let mac = fields.mac.replace(['-', ':'], "");
        if mac.len() != 12 || !mac.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(CampusError::InvalidSession);
        }
        Ok(Some(Self {
            user_ip: fields.wlanuserip,
            ac_ip: fields.wlanacip,
            mac,
            ac_name: fields.wlanacname,
        }))
    }
}

#[derive(Clone)]
pub struct CampusClient {
    client: Client,
    probe_url: Url,
    login_url: Url,
}

impl CampusClient {
    pub fn new(interface: Option<&str>) -> Result<Self, CampusError> {
        let builder = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(8))
            .pool_max_idle_per_host(0);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let builder = match interface {
            Some(interface) => builder.interface(interface),
            None => builder,
        };
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        if interface.is_some() {
            return Err(CampusError::UnsupportedInterface);
        }
        Ok(Self {
            client: builder.build().map_err(|_| CampusError::ProbeUnavailable)?,
            probe_url: Url::parse(CONNECT_TEST).expect("valid static URL"),
            login_url: Url::parse(PORTAL_LOGIN).expect("valid static URL"),
        })
    }

    pub async fn probe(&self) -> Result<NetworkState, CampusError> {
        let response = self
            .client
            .get(self.probe_url.clone())
            .send()
            .await
            .map_err(|_| CampusError::ProbeUnavailable)?;
        if response.status().is_redirection() {
            let location = response
                .headers()
                .get(header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default();
            return Ok(match CampusSession::from_redirect(location)? {
                Some(session) => NetworkState::LoginRequired(session),
                None => NetworkState::OtherPortal,
            });
        }
        if response.status() != StatusCode::OK {
            return Ok(NetworkState::Unavailable);
        }
        let body = limited_text(response)
            .await
            .ok_or(CampusError::ProbeUnavailable)?;
        Ok(if body.trim() == CONNECT_TEXT {
            NetworkState::Online
        } else {
            NetworkState::Unavailable
        })
    }

    pub async fn authenticate(
        &self,
        session: CampusSession,
        credentials: &Credentials,
    ) -> Result<(), CampusError> {
        let account = Zeroizing::new(format!(",0,{}", credentials.account));
        let password = Zeroizing::new(STANDARD.encode(&credentials.password));
        let response = self
            .client
            .get(self.login_url.clone())
            .query(&[
                ("callback", "dr1003"),
                ("login_method", "1"),
                ("user_account", account.as_str()),
                ("user_password", password.as_str()),
                ("wlan_user_ip", &session.user_ip.to_string()),
                ("wlan_user_mac", &session.mac),
                ("wlan_ac_ip", &session.ac_ip.to_string()),
                ("wlan_ac_name", &session.ac_name),
                ("wlan_user_ipv6", ""),
                ("jsVersion", "4.1.3"),
                ("terminal_type", "1"),
            ])
            .send()
            .await
            .map_err(|_| CampusError::PortalUnavailable)?;
        if !response.status().is_success() {
            return Err(CampusError::PortalUnavailable);
        }
        let body = limited_text(response)
            .await
            .ok_or(CampusError::InvalidReply)?;
        parse_login_reply(&body)?;
        for attempt in 0..3 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            if matches!(self.probe().await, Ok(NetworkState::Online)) {
                return Ok(());
            }
        }
        Err(CampusError::AccessNotRestored)
    }
}

async fn limited_text(mut response: reqwest::Response) -> Option<String> {
    let mut body = Vec::new();
    while let Some(bytes) = response.chunk().await.ok()? {
        if body.len() + bytes.len() > RESPONSE_LIMIT {
            return None;
        }
        body.extend_from_slice(&bytes);
    }
    String::from_utf8(body).ok()
}

fn parse_login_reply(body: &str) -> Result<(), CampusError> {
    let body = body.trim().trim_end_matches(';').trim_end();
    let json = body
        .strip_prefix("dr1003(")
        .and_then(|body| body.strip_suffix(')'))
        .unwrap_or(body);
    let reply: serde_json::Value =
        serde_json::from_str(json).map_err(|_| CampusError::InvalidReply)?;
    match reply.get("result") {
        Some(value) if value.as_u64() == Some(1) || value.as_str() == Some("1") => Ok(()),
        Some(serde_json::Value::Number(_) | serde_json::Value::String(_)) => {
            Err(CampusError::LoginRejected)
        }
        _ => Err(CampusError::InvalidReply),
    }
}

#[cfg(test)]
mod tests;
