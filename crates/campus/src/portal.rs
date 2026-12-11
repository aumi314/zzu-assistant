//! 强制门户探测与 `a41.js` 解析。
//!
//! 流程（对齐 libzzu 的实现）：
//! 1. `GET http://www.bilibili.com`，跟随有限跳转；
//! 2. 若最终仍停在 `https://www.bilibili.com`，说明未被拦截、已联网，返回 [`CampusError::NoPortal`]；
//! 3. 否则从最终 URL（或其 `a[href]`）的查询参数取 `userip` / `wlanuserip` 作为终端 IP；
//! 4. 拉取 `{origin}/a41.js`（UTF-8 失败退 GBK），用正则取 `domainName` 覆盖主机名；
//! 5. 从 `a41.js` 的 `var x = <num>;` 中读 `enableHttps` 与各端口，推导认证服务器 `scheme://host:port`。

use std::net::IpAddr;
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use reqwest::{Client, Url, redirect::Policy};
use serde::Serialize;

use crate::CampusError;

/// 门户探测结果。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortalInfo {
    /// 认证页面根地址（门户资源、静态脚本）。
    pub auth_url: Url,
    /// `eportal` 登录接口服务地址（含协议与端口）。
    pub portal_server_url: Url,
    /// 门户识别的终端 IP（终端在 NAT 后时为路由器 WAN 地址）。
    pub user_ip: IpAddr,
}

static DOMAIN_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\bvar\s+domainName\s*=\s*(?:"([^"]+)"|'([^']+)')\s*;"#)
        .expect("static domainName pattern")
});
static ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"var\s+(\w+)\s*=\s*(\d+)\s*;").expect("static assignment pattern")
});

/// 探测当前网络下的强制门户参数。
///
/// 探测请求只连接 IPv4 地址。
pub async fn discover_portal_info() -> Result<PortalInfo, CampusError> {
    let client = Client::builder()
        .no_proxy()
        .redirect(Policy::limited(10))
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(10))
        .pool_max_idle_per_host(0)
        .build()
        .map_err(|_| CampusError::ProbeUnavailable)?;

    let response = client
        .get(crate::PORTAL_PROBE)
        .send()
        .await
        .map_err(|_| CampusError::ProbeUnavailable)?;
    if response.url().scheme() == "https"
        && response.url().host_str() == Some(crate::PORTAL_PROBE_HOST)
    {
        return Err(CampusError::NoPortal);
    }
    let final_url = response.url().clone();
    let body = response.text().await.unwrap_or_default();

    let portal_url = if final_url.host_str() == Some(crate::PORTAL_PROBE_HOST) {
        let href = extract_href(&body).ok_or(CampusError::PortalParseFailed)?;
        final_url
            .join(&href)
            .map_err(|_| CampusError::PortalParseFailed)?
    } else {
        final_url
    };

    let user_ip = portal_url
        .query_pairs()
        .find(|(key, _)| key == "userip" || key == "wlanuserip")
        .map(|(_, value)| value.into_owned())
        .ok_or(CampusError::PortalParseFailed)?
        .parse::<IpAddr>()
        .map_err(|_| CampusError::PortalParseFailed)?;

    let origin = Url::parse(&portal_url.origin().ascii_serialization())
        .map_err(|_| CampusError::PortalParseFailed)?;

    let script = match client
        .get(
            origin
                .join("a41.js")
                .map_err(|_| CampusError::PortalParseFailed)?,
        )
        .send()
        .await
    {
        Ok(response) if response.status().is_success() => {
            let bytes = response.bytes().await.unwrap_or_default();
            Some(decode_portal_text(&bytes))
        }
        _ => None,
    };
    let script = script.as_deref();

    let auth_url = auth_url(&origin, script)?;
    let portal_server_url = portal_server_url(&auth_url, script)?;
    Ok(PortalInfo {
        auth_url,
        portal_server_url,
        user_ip,
    })
}

/// UTF-8 优先，失败退 GBK。
fn decode_portal_text(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    encoding_rs::GBK.decode(bytes).0.into_owned()
}

fn extract_href(html: &str) -> Option<String> {
    use scraper::{Html, Selector};
    let selector = Selector::parse("a[href]").ok()?;
    Html::parse_document(html)
        .select(&selector)
        .next()
        .and_then(|element| element.value().attr("href"))
        .map(str::to_owned)
}

fn auth_url(pre_auth_url: &Url, script: Option<&str>) -> Result<Url, CampusError> {
    let mut url = pre_auth_url.clone();
    if let Some(domain) = script
        .and_then(|script| DOMAIN_NAME.captures(script))
        .and_then(|captures| captures.get(1).or_else(|| captures.get(2)))
    {
        url.set_host(Some(domain.as_str()))
            .map_err(|_| CampusError::PortalParseFailed)?;
    }
    Ok(url)
}

fn portal_server_url(auth_url: &Url, script: Option<&str>) -> Result<Url, CampusError> {
    use std::collections::BTreeMap;
    let parameters: BTreeMap<&str, u16> = script
        .map(|script| {
            ASSIGNMENT
                .captures_iter(script)
                .filter_map(|captures| {
                    Some((
                        captures.get(1)?.as_str(),
                        captures.get(2)?.as_str().parse().ok()?,
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    let use_https = script.is_some()
        && parameters
            .get("enableHttps")
            .is_none_or(|&value| value != 0);
    let (scheme, port) = if use_https {
        (
            "https",
            parameters
                .get("enHTTPSPort")
                .or_else(|| parameters.get("epHTTPSPort"))
                .copied()
                .filter(|&port| port != 0)
                .unwrap_or(802),
        )
    } else {
        ("http", parameters.get("epHTTPPort").copied().unwrap_or(801))
    };
    let mut url = auth_url.clone();
    url.set_scheme(scheme)
        .map_err(|()| CampusError::PortalParseFailed)?;
    url.set_port(Some(port))
        .map_err(|()| CampusError::PortalParseFailed)?;
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_http_port_and_domain() {
        let base = Url::parse("http://10.0.0.1/").unwrap();
        let script = r#"var enableHttps = 0; var epHTTPPort = 8801; var enHTTPSPort = 0; var domainName = "portal.example";"#;
        let auth = auth_url(&base, Some(script)).unwrap();
        assert_eq!(auth.host_str(), Some("portal.example"));
        assert_eq!(
            portal_server_url(&auth, Some(script)).unwrap().as_str(),
            "http://portal.example:8801/"
        );
    }

    #[test]
    fn derives_https_port_default_802() {
        let base = Url::parse("http://10.0.0.1/").unwrap();
        let script = r#"var enableHttps = 1; var enHTTPSPort = 0;"#;
        let server =
            portal_server_url(&auth_url(&base, Some(script)).unwrap(), Some(script)).unwrap();
        assert_eq!(server.scheme(), "https");
        assert_eq!(server.port(), Some(802));
    }

    #[test]
    fn no_script_defaults_to_801() {
        let base = Url::parse("http://10.0.0.1/").unwrap();
        let server = portal_server_url(&base, None).unwrap();
        assert_eq!(server.as_str(), "http://10.0.0.1:801/");
    }

    #[test]
    fn extracts_user_ip_from_query() {
        let url = "http://172.16.4.14/a79.htm?wlanuserip=10.1.2.3&wlanacip=10.0.0.2&mac=00-11-22-33-44-55";
        let parsed = Url::parse(url).unwrap();
        let ip = parsed
            .query_pairs()
            .find(|(k, _)| k == "userip" || k == "wlanuserip")
            .map(|(_, v)| v.into_owned())
            .unwrap()
            .parse::<IpAddr>()
            .unwrap();
        assert_eq!(ip.to_string(), "10.1.2.3");
    }

    #[test]
    fn gbk_fallback_decodes() {
        let gbk = encoding_rs::GBK.encode("郑大").0.into_owned();
        assert_eq!(decode_portal_text(&gbk), "郑大");
        assert_eq!(decode_portal_text("郑大".as_bytes()), "郑大");
    }
}
