//! 校园网客户端：探测网络状态、登录、下线与查询运营商。
//!
//! `CampusClient` 无会话状态、可并发使用；构造时若传入 `portal` 则使用探测得到的认证服务器，
//! 否则降级使用固定的门户地址。

use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::{Client, StatusCode, Url, header, redirect::Policy};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::crypto::{PortalEncryption, encode_field};
use crate::portal::PortalInfo;
use crate::session::CampusSession;
use crate::{CONNECT_TEST, CONNECT_TEXT, RESPONSE_LIMIT};

/// 固定降级用的认证服务器（探测失败时使用）。
const FALLBACK_PORTAL_SERVER: &str = "https://portal1.zzu.edu.cn:802";
/// 登录接口路径。
const LOGIN_PATH: &str = "/eportal/portal/login";
/// 下线接口路径。
const LOGOUT_PATH: &str = "/eportal/portal/logout";
/// 拉取门户配置（运营商列表）路径。
const LOAD_CONFIG_PATH: &str = "/eportal/portal/page/loadConfig";
/// 查询账号在线终端列表路径。
const ONLINE_LIST_PATH: &str = "/eportal/portal/online_list";

/// 在线终端查询的候选门户地址：已在线时探测拿不到重定向，按序尝试这些已知入口。
const PORTAL_CANDIDATES: [&str; 4] = [
    "https://portal0.zzu.edu.cn:802",
    "https://portal1.zzu.edu.cn:802",
    "http://172.16.0.114:801",
    "http://172.16.4.14:801",
];

/// 当前网络状态。
#[derive(Debug)]
pub enum NetworkState {
    /// 已连通。
    Online,
    /// 需要认证，携带终端会话。
    LoginRequired(CampusSession),
    /// 探测到其他门户（非郑大）。
    OtherPortal,
    /// 网络不可用。
    Unavailable,
}

/// 门户返回的认证/下线结果。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortalAuth {
    /// 是否成功（`result == 1`）。
    pub is_success: bool,
    /// 原始结果码。
    pub result: i64,
    /// 服务端说明消息。
    pub message: String,
}

#[derive(Deserialize)]
struct RawAuth {
    result: i64,
    #[serde(rename = "msg", default)]
    message: String,
}

/// 门户提供的运营商选项。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IspInfo {
    /// 显示名称。
    pub name: String,
    /// 账号后缀（如 `@cmcc`，普通校园网为空）。
    pub suffix: String,
}

/// 门户会话表中的一条在线终端记录。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineSession {
    /// 会话 ID。
    pub session_id: u64,
    /// 账号。
    pub account: String,
    /// 终端 IP。
    pub ip: String,
    /// 终端 MAC（小写、无分隔符）。
    pub mac: String,
    /// 上线时间（服务端原文）。
    pub online_since: String,
    /// 已在线秒数。
    pub online_seconds: u64,
    /// 上行字节数。
    pub uplink_bytes: u64,
    /// 下行字节数。
    pub downlink_bytes: u64,
    /// 是否为发起查询的终端。
    pub is_owner: bool,
}

/// 校园网认证客户端。
#[derive(Clone)]
pub struct CampusClient {
    client: Client,
    probe_url: Url,
    login_url: Url,
}

impl CampusClient {
    /// 使用默认探测地址创建客户端。
    pub fn new(interface: Option<&str>) -> Result<Self, crate::CampusError> {
        Self::with_portal(None, interface)
    }

    /// 创建客户端；`portal` 为 `None` 时使用固定降级地址。
    pub fn with_portal(
        portal: Option<&PortalInfo>,
        interface: Option<&str>,
    ) -> Result<Self, crate::CampusError> {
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
            return Err(crate::CampusError::UnsupportedInterface);
        }
        let server = match portal {
            Some(info) => info.portal_server_url.clone(),
            None => Url::parse(FALLBACK_PORTAL_SERVER).expect("valid static URL"),
        };
        let login_url = server
            .join(LOGIN_PATH)
            .map_err(|_| crate::CampusError::PortalParseFailed)?;
        Ok(Self {
            client: builder
                .build()
                .map_err(|_| crate::CampusError::ProbeUnavailable)?,
            probe_url: Url::parse(CONNECT_TEST).expect("valid static URL"),
            login_url,
        })
    }

    /// 覆盖探测与登录地址（测试用）。
    #[cfg(test)]
    pub(crate) fn set_urls(&mut self, probe: Url, login: Url) {
        self.probe_url = probe;
        self.login_url = login;
    }

    /// 探测当前网络状态。
    pub async fn probe(&self) -> Result<NetworkState, crate::CampusError> {
        let response = self
            .client
            .get(self.probe_url.clone())
            .send()
            .await
            .map_err(|_| crate::CampusError::ProbeUnavailable)?;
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
            .ok_or(crate::CampusError::ProbeUnavailable)?;
        Ok(if body.trim() == CONNECT_TEXT {
            NetworkState::Online
        } else {
            NetworkState::Unavailable
        })
    }

    /// 向门户发起终端上线认证，成功后以连通性复验确认。
    pub async fn authenticate(
        &self,
        session: CampusSession,
        credentials: &crate::Credentials,
        encryption: PortalEncryption,
    ) -> Result<(), crate::CampusError> {
        self.authenticate_with_suffix(session, credentials, encryption, "")
            .await
    }

    /// 同 [`Self::authenticate`]，但允许附加运营商账号后缀（如 `@cmcc`）。
    pub async fn authenticate_with_suffix(
        &self,
        session: CampusSession,
        credentials: &crate::Credentials,
        encryption: PortalEncryption,
        operator_suffix: &str,
    ) -> Result<(), crate::CampusError> {
        let user_ip = session.user_ip().to_string();
        let encode = |text: &str| encode_field(&user_ip, encryption, text);
        let account = Zeroizing::new(format!(
            ",0,{}",
            credentials.account_with_suffix(operator_suffix)
        ));
        let password = Zeroizing::new(STANDARD.encode(credentials.password()));
        let encrypt_flag = (encryption == PortalEncryption::Xor).then_some("1");
        let query = [
            ("callback", encode("dr1003")?),
            ("login_method", encode("1")?),
            ("user_account", encode(account.as_str())?),
            ("user_password", encode(password.as_str())?),
            ("wlan_user_ip", encode(&user_ip)?),
            ("wlan_user_ipv6", String::new()),
            ("wlan_user_mac", encode("000000000000")?),
            ("wlan_vlan_id", encode("0")?),
            ("wlan_ac_ip", encode(&session.ac_ip.to_string())?),
            ("wlan_ac_name", encode(&session.ac_name)?),
            ("jsVersion", encode("4.2.2")?),
            ("terminal_type", encode("3")?),
            ("lang", encode("zh-cn")?),
        ];
        let mut request = self.client.get(self.login_url.clone()).query(&query);
        if let Some(flag) = encrypt_flag {
            request = request.query(&[("encrypt", flag)]);
        }
        let response = request
            .send()
            .await
            .map_err(|_| crate::CampusError::PortalUnavailable)?;
        if !response.status().is_success() {
            return Err(crate::CampusError::PortalUnavailable);
        }
        let body = limited_text(response)
            .await
            .ok_or(crate::CampusError::InvalidReply)?;
        let reply = parse_portal_reply(&body)?;
        if !reply.is_success {
            return Err(crate::CampusError::LoginRejected);
        }
        for attempt in 0..3 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            if matches!(self.probe().await, Ok(NetworkState::Online)) {
                return Ok(());
            }
        }
        Err(crate::CampusError::AccessNotRestored)
    }

    /// 注销当前终端（`session.user_ip`）的在线会话。无需账号密码。
    pub async fn logout(
        &self,
        session: &CampusSession,
        encryption: PortalEncryption,
    ) -> Result<PortalAuth, crate::CampusError> {
        let user_ip = session.user_ip().to_string();
        let encode = |text: &str| encode_field(&user_ip, encryption, text);
        let encrypt_flag = (encryption == PortalEncryption::Xor).then_some("1");
        let query = [
            ("callback", encode("dr1004")?),
            ("login_method", encode("1")?),
            ("user_account", encode("drcom")?),
            ("user_password", encode("123")?),
            ("ac_logout", encode("1")?),
            ("register_mode", encode("1")?),
            ("wlan_user_ip", encode(&user_ip)?),
            ("wlan_user_ipv6", String::new()),
            ("wlan_vlan_id", encode("0")?),
            ("wlan_user_mac", encode("000000000000")?),
            ("wlan_ac_ip", String::new()),
            ("wlan_ac_name", String::new()),
            ("jsVersion", encode("4.2.2")?),
            ("lang", encode("zh-cn")?),
        ];
        let url = self
            .login_url
            .join(LOGOUT_PATH)
            .map_err(|_| crate::CampusError::PortalParseFailed)?;
        let mut request = self.client.get(url).query(&query);
        if let Some(flag) = encrypt_flag {
            request = request.query(&[("encrypt", flag)]);
        }
        let response = request
            .send()
            .await
            .map_err(|_| crate::CampusError::PortalUnavailable)?;
        if !response.status().is_success() {
            return Err(crate::CampusError::PortalUnavailable);
        }
        let body = limited_text(response)
            .await
            .ok_or(crate::CampusError::InvalidReply)?;
        parse_portal_reply(&body)
    }

    /// 查询门户提供的运营商列表。
    pub async fn isps(&self) -> Result<Vec<IspInfo>, crate::CampusError> {
        self.isps_for("0.0.0.0").await
    }

    /// 查询门户运营商列表，`user_ip` 用于门户识别终端（应传真实终端 IP）。
    pub async fn isps_for(&self, user_ip: &str) -> Result<Vec<IspInfo>, crate::CampusError> {
        let config_url = self
            .login_url
            .join(LOAD_CONFIG_PATH)
            .map_err(|_| crate::CampusError::PortalParseFailed)?;
        let query = [
            ("callback", "dr1001".to_owned()),
            ("wlan_user_ip", STANDARD.encode(user_ip)),
            ("wlan_user_ipv6", String::new()),
            ("wlan_user_mac", "000000000000".to_owned()),
            ("wlan_vlan_id", "0".to_owned()),
            ("wlan_ac_ip", String::new()),
            ("wlan_ac_name", String::new()),
            ("jsVersion", "4.X".to_owned()),
            ("terminal_type", "3".to_owned()),
            ("lang", "zh".to_owned()),
        ];
        let response = self
            .client
            .get(config_url)
            .query(&query)
            .send()
            .await
            .map_err(|_| crate::CampusError::PortalUnavailable)?;
        if !response.status().is_success() {
            return Err(crate::CampusError::PortalUnavailable);
        }
        let body = limited_text(response)
            .await
            .ok_or(crate::CampusError::InvalidReply)?;
        parse_isp_options(&body)
    }

    /// 查询账号的在线终端列表。
    ///
    /// `account` 为空时只返回 `user_ip` 对应终端的会话；两者都为空时返回本终端记录。
    pub async fn online_sessions(
        &self,
        account: Option<&str>,
        user_ip: Option<&str>,
    ) -> Result<Vec<OnlineSession>, crate::CampusError> {
        let ip = user_ip.map(|ip| STANDARD.encode(ip)).unwrap_or_default();
        let query = [
            ("callback", "dr1005".to_owned()),
            ("user_account", account.unwrap_or_default().to_owned()),
            ("user_password", String::new()),
            ("wlan_user_mac", String::new()),
            ("wlan_user_ip", ip),
            ("wlan_user_ipv6", String::new()),
            ("jsVersion", "4.2.2".to_owned()),
            ("lang", "zh".to_owned()),
        ];
        let mut candidates = vec![self.login_url.clone()];
        for base in PORTAL_CANDIDATES {
            if let Ok(base) = Url::parse(base)
                && let Ok(url) = base.join(ONLINE_LIST_PATH)
            {
                candidates.push(url);
            }
        }
        let mut failure = crate::CampusError::PortalUnavailable;
        let mut collected: Vec<OnlineSession> = Vec::new();
        for url in candidates {
            let Ok(response) = self.client.get(url).query(&query).send().await else {
                continue;
            };
            if !response.status().is_success() {
                continue;
            }
            let Some(body) = limited_text(response).await else {
                continue;
            };
            match parse_online_sessions(&body) {
                Ok(sessions) => {
                    for session in sessions {
                        if !collected
                            .iter()
                            .any(|known| known.session_id == session.session_id)
                        {
                            collected.push(session);
                        }
                    }
                }
                Err(error) => failure = error,
            }
        }
        if collected.is_empty() {
            return Err(failure);
        }
        if let Some(ip) = user_ip {
            for session in &mut collected {
                session.is_owner = session.ip == ip;
            }
        }
        collected.sort_by_key(|session| session.session_id);
        Ok(collected)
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

fn parse_portal_reply(body: &str) -> Result<PortalAuth, crate::CampusError> {
    let body = body.trim().trim_end_matches(';').trim_end();
    let json = body
        .split_once('(')
        .and_then(|(_, rest)| rest.strip_suffix(')'))
        .unwrap_or(body);
    let raw: RawAuth = serde_json::from_str(json).map_err(|_| crate::CampusError::InvalidReply)?;
    Ok(PortalAuth {
        is_success: raw.result == 1,
        result: raw.result,
        message: raw.message,
    })
}

pub(crate) fn parse_online_sessions(body: &str) -> Result<Vec<OnlineSession>, crate::CampusError> {
    let trimmed = body.trim().trim_end_matches(';').trim_end();
    let json = trimmed
        .split_once('(')
        .and_then(|(_, rest)| rest.strip_suffix(')'))
        .unwrap_or(trimmed);
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|_| crate::CampusError::InvalidReply)?;
    if value.get("result").and_then(serde_json::Value::as_i64) != Some(1) {
        return Err(crate::CampusError::InvalidReply);
    }
    let list = value
        .get("list")
        .and_then(serde_json::Value::as_array)
        .ok_or(crate::CampusError::InvalidReply)?;
    let text = |item: &serde_json::Value, key: &str| {
        item.get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let number = |item: &serde_json::Value, key: &str| {
        item.get(key)
            .and_then(|value| {
                value
                    .as_u64()
                    .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
            })
            .unwrap_or_default()
    };
    Ok(list
        .iter()
        .map(|item| OnlineSession {
            session_id: number(item, "online_session"),
            account: text(item, "user_account"),
            ip: text(item, "online_ip"),
            mac: text(item, "online_mac"),
            online_since: text(item, "online_time"),
            online_seconds: number(item, "time_long"),
            uplink_bytes: number(item, "uplink_bytes"),
            downlink_bytes: number(item, "downlink_bytes"),
            is_owner: number(item, "is_owner_ip") == 1,
        })
        .collect())
}

fn parse_isp_options(body: &str) -> Result<Vec<IspInfo>, crate::CampusError> {
    use scraper::{Html, Selector};
    let json = body
        .trim()
        .trim_end_matches(';')
        .trim_end()
        .split_once('(')
        .and_then(|(_, rest)| rest.strip_suffix(')'))
        .ok_or(crate::CampusError::InvalidReply)?;
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|_| crate::CampusError::InvalidReply)?;
    let html = value
        .get("data")
        .and_then(|data| data.get("bodyContent"))
        .or_else(|| value.get("bodyContent"))
        .and_then(|v| v.as_str());
    let Some(html) = html else {
        return Ok(Vec::new());
    };
    let selector = Selector::parse(r#"select[name="ISP_select"] option"#)
        .map_err(|_| crate::CampusError::InvalidReply)?;
    let document = Html::parse_document(html);
    let mut isps = Vec::new();
    for element in document.select(&selector) {
        let Some(suffix) = element.value().attr("value") else {
            continue;
        };
        if suffix == "-1" {
            continue;
        }
        let name = element.text().collect::<String>().trim().to_owned();
        if name.is_empty() {
            continue;
        }
        isps.push(IspInfo {
            name,
            suffix: suffix.to_owned(),
        });
    }
    Ok(isps)
}
