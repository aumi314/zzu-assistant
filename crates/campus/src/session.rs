//! 从强制门户重定向中解析终端会话信息。
//!
//! Dr.COM 会把未认证请求重定向到一个形如
//! `http://<gateway>/a79.htm?wlanuserip=<ip>&wlanacip=<ac>&mac=<mac>&wlanacname=<name>`
//! 的地址。这里只信任 `http`、无用户凭据、且查询参数齐全的重定向；解析出的 MAC 去分隔符后
//! 必须是 12 位十六进制。

use std::net::Ipv4Addr;

use serde::Deserialize;
use url::Url;

use crate::CampusError;

#[derive(Debug, Deserialize)]
struct SessionQuery {
    wlanuserip: Ipv4Addr,
    wlanacip: Ipv4Addr,
    mac: String,
    #[serde(default)]
    wlanacname: String,
}

/// 一次待认证的终端会话。
#[derive(Debug, Clone)]
pub struct CampusSession {
    pub(crate) user_ip: Ipv4Addr,
    pub(crate) ac_ip: Ipv4Addr,
    pub(crate) mac: String,
    pub(crate) ac_name: String,
}

impl CampusSession {
    /// 从重定向 `Location` 解析会话；不是匹配的门户重定向时返回 `Ok(None)`，
    /// 是门户但查询参数损坏时返回 [`CampusError::InvalidSession`]。
    pub fn from_redirect(location: &str) -> Result<Option<Self>, CampusError> {
        let Ok(url) = Url::parse(location) else {
            return Ok(None);
        };
        if url.scheme() != "http"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/a79.htm"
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

    /// 终端 IP。
    pub fn user_ip(&self) -> Ipv4Addr {
        self.user_ip
    }

    /// 终端 MAC（去分隔符的小写十六进制）。
    pub fn mac(&self) -> &str {
        &self.mac
    }
}
