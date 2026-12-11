//! 自助服务（`/Self`）客户端：登录后查询在线设备、踢设备下线、退出登录。
//!
//! 协议参考 libzzu `crates/zzu/src/network.rs` 的 `SelfServiceClient`：
//! 1. `GET /Self/login/` 取隐藏域 `checkcode`；
//! 2. `GET /Self/login/randomCode?t=<rand>` 刷新验证码；
//! 3. `POST /Self/login/verify`（表单 `foo`/`bar`/`checkcode`/`account`/`password`/`code`）登录；
//!    若响应最终 URL 不含 `dashboard`，判定登录失败；
//! 4. `GET /Self/dashboard/getOnlineList?...` 列在线设备；
//! 5. `GET /Self/dashboard/tooffline?sessionid=...` 踢指定会话下线；
//! 6. `GET /Self/login/logout` 退出自助服务会话。
//!
//! 本客户端与门户认证客户端共用同一个 `reqwest::Client`（连接池与超时一致），
//! 但登录态（Cookie）由 `Client` 自身的 cookie store 维护。

use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use reqwest::{Client, StatusCode, Url};
use serde::Serialize;

use crate::CampusError;

static CHECKCODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"name=["']checkcode["']\s+value=["']([^"']*)["']"#)
        .expect("static checkcode pattern")
});

/// 自助服务中的一台在线设备。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineDevice {
    /// 会话 ID（踢下线用）。
    pub session_id: String,
    /// 终端 IP。
    pub ip: String,
    /// 终端 MAC。
    pub mac: String,
    /// 上线时间（服务端原始文本）。
    pub login_time: String,
    /// 登录地点 / 接入点描述。
    pub location: String,
}

/// 自助服务客户端。
#[derive(Clone)]
pub struct SelfServiceClient {
    client: Client,
    base: Url,
}

impl SelfServiceClient {
    /// 以门户服务器地址创建自助服务客户端。`base` 一般为 `PortalInfo::portal_server_url`。
    pub fn new(portal_server_url: &Url) -> Result<Self, CampusError> {
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::limited(10))
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| CampusError::ProbeUnavailable)?;
        Ok(Self {
            client,
            base: portal_server_url.clone(),
        })
    }

    fn path(&self, path: &str) -> Result<Url, CampusError> {
        self.base
            .join(path)
            .map_err(|_| CampusError::PortalParseFailed)
    }

    /// 使用账号密码登录自助服务。成功后可用 [`Self::online_devices`] 等查询。
    pub async fn login(&self, account: &str, password: &str) -> Result<(), CampusError> {
        let login_page = self
            .client
            .get(self.path("/Self/login/")?)
            .send()
            .await
            .map_err(|_| CampusError::PortalUnavailable)?
            .text()
            .await
            .unwrap_or_default();
        let checkcode = CHECKCODE
            .captures(&login_page)
            .and_then(|captures| captures.get(1))
            .map(|m| m.as_str().to_owned())
            .unwrap_or_default();
        let random = format!(
            "/Self/login/randomCode?t={}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        );
        let _ = self.client.get(self.path(&random)?).send().await;

        let form = [
            ("foo", ""),
            ("bar", ""),
            ("checkcode", checkcode.as_str()),
            ("account", account),
            ("password", password),
            ("code", ""),
        ];
        let response = self
            .client
            .post(self.path("/Self/login/verify")?)
            .form(&form)
            .send()
            .await
            .map_err(|_| CampusError::PortalUnavailable)?;
        if response.status() != StatusCode::OK {
            return Err(CampusError::PortalUnavailable);
        }
        let final_url = response.url().clone();
        if !final_url.as_str().contains("dashboard") {
            return Err(CampusError::LoginRejected);
        }
        Ok(())
    }

    /// 查询当前账号下的在线设备列表。
    pub async fn online_devices(&self) -> Result<Vec<OnlineDevice>, CampusError> {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let url = self.path(&format!(
            "/Self/dashboard/getOnlineList?t={timestamp}&order=asc&_={timestamp}"
        ))?;
        let body = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|_| CampusError::PortalUnavailable)?
            .text()
            .await
            .unwrap_or_default();
        parse_online_devices(&body)
    }

    /// 将指定会话踢下线。
    pub async fn kick_device(&self, session_id: &str) -> Result<(), CampusError> {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let url = self.path(&format!(
            "/Self/dashboard/tooffline?t={timestamp}&sessionid={session_id}"
        ))?;
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|_| CampusError::PortalUnavailable)?;
        if !response.status().is_success() {
            return Err(CampusError::PortalUnavailable);
        }
        Ok(())
    }

    /// 退出自助服务会话。
    pub async fn logout(&self) -> Result<(), CampusError> {
        let response = self
            .client
            .get(self.path("/Self/login/logout")?)
            .send()
            .await
            .map_err(|_| CampusError::PortalUnavailable)?;
        if !response.status().is_success() {
            return Err(CampusError::PortalUnavailable);
        }
        Ok(())
    }
}

/// 解析 `/Self/dashboard/getOnlineList` 返回的 JSON（数组或 `{data:[...]}`）。
fn parse_online_devices(body: &str) -> Result<Vec<OnlineDevice>, CampusError> {
    let value: serde_json::Value =
        serde_json::from_str(body.trim()).map_err(|_| CampusError::InvalidReply)?;
    let rows = value
        .as_array()
        .cloned()
        .or_else(|| value.get("data").and_then(|d| d.as_array()).cloned())
        .or_else(|| value.get("rows").and_then(|d| d.as_array()).cloned())
        .ok_or(CampusError::InvalidReply)?;
    let text = |row: &serde_json::Value, keys: &[&str]| -> String {
        keys.iter()
            .find_map(|key| row.get(key).and_then(|v| v.as_str()))
            .unwrap_or_default()
            .to_owned()
    };
    let mut devices = Vec::with_capacity(rows.len());
    for row in &rows {
        devices.push(OnlineDevice {
            session_id: text(row, &["sessionid", "sessionId", "session_id"]),
            ip: text(row, &["ip", "userIp", "wlanuserip", "onlineIp"]),
            mac: text(row, &["mac", "macAddress", "wlanmac"]),
            login_time: text(row, &["loginTime", "time", "onlineTime", "login_time"]),
            location: text(row, &["location", "address", "place", "wlanacname"]),
        });
    }
    Ok(devices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_checkcode() {
        let html = r#"<input type="hidden" name="checkcode" value="ab12" />"#;
        // 复用 login 中的正则逻辑（此处直接验证正则匹配）。
        let captured = CHECKCODE
            .captures(html)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_owned());
        assert_eq!(captured.as_deref(), Some("ab12"));
    }

    #[test]
    fn parses_array_payload() {
        let body = r#"[{"sessionid":"s1","ip":"10.0.0.2","mac":"aa:bb","loginTime":"09:00","location":"宿舍"}]"#;
        let devices = parse_online_devices(body).unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].session_id, "s1");
        assert_eq!(devices[0].ip, "10.0.0.2");
    }

    #[test]
    fn parses_wrapped_payload() {
        let body = r#"{"data":[{"sessionId":"s2","userIp":"10.0.0.3","macAddress":"cc:dd"}]}"#;
        let devices = parse_online_devices(body).unwrap();
        assert_eq!(devices[0].session_id, "s2");
        assert_eq!(devices[0].ip, "10.0.0.3");
    }
}
