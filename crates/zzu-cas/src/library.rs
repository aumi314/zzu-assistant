//! 图书馆借阅记录（汇文 ERSP / uaslib 单点）。
//!
//! 图书馆的 `findlib.zzu.edu.cn` 前端（ERSP）不认 CAS 票据，必须先在
//! `uaslib.zzu.edu.cn` 用学号 + 密码做一次「本地登录」（密码用主题里的
//! SM2 公钥加密），拿到 uaslib 的会话票据后，`transition` 才会放行到
//! `findlib` 并种下会话 cookie。之后调用 `/clcnsearch/primo/*` 系列接口
//! 取借阅数据。
//!
//! - [`LibraryClient::login`]：完成上述两步握手。
//! - [`LibraryClient::borrow_history`]：分页借阅历史（含未还）。
//! - [`LibraryClient::loan_stats`]：借阅统计（`loanHistoryTime`）。

use std::sync::atomic::{AtomicBool, Ordering};

use reqwest::{Client, cookie::Jar, header::ACCEPT};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

use crate::{CasClient, CasError, crypto::sm2_encrypt};

/// uaslib 本地登录页。
const UASLIB_LOGIN_URL: &str = "https://uaslib.zzu.edu.cn/cas/login";
/// uaslib 主题配置（提供 SM2 公钥）。
const UASLIB_THEME_URL: &str = "https://uaslib.zzu.edu.cn/cas/theme/getvalue";
/// 图书馆单点登录用的固定 secret。
const CAS_SECRET: &str = "fagf1345hs";
/// 落地服务：`transition` 会把会话同步到 `findlib`。
const LIBRARY_SERVICE: &str = "https://findlib.zzu.edu.cn/transition?targetUrl=https%3A%2F%2Ffindlib.zzu.edu.cn%2Fentrance%2FmyLibEntrance%2FmyLibIndex%2FMyLibBorrowNow";
/// 借阅历史接口。
const LOAN_HISTORY_URL: &str = "https://findlib.zzu.edu.cn/clcnsearch/primo/listUserLoanhistory";
/// 借阅统计接口。
const LOAN_TIME_URL: &str = "https://findlib.zzu.edu.cn/clcnsearch/primo/loanHistoryTime";
/// 用户计数接口（用于校验会话）。
const COUNTERS_URL: &str = "https://findlib.zzu.edu.cn/clcnsearch/primo/counters";

/// uaslib 接收 CAS 票据的端点。
const UASLIB_TICKET_URL: &str = "https://uaslib.zzu.edu.cn/cas/zzuCas/login";

/// 统一身份认证的票据入口（`idToken` 换 `ST` 票据）。
const CAS_TICKET_LOGIN_URL: &str = "https://cas.s.zzu.edu.cn/cas/t/login";
/// 主题接口里读不到公钥时的兜底值。
const FALLBACK_SM2_PUBKEY: &str = "04685ca130b2992b854007c4e4c280a912db8a11b5f3b72cc1b53b24b2fe9d972a3193febab7f3d82795e63ec3dcf2f32ad2b094da643811b64cee23b9103ef1bc";
/// 默认分页大小。
pub const DEFAULT_LOAN_PAGE_SIZE: u32 = 20;
/// 最大分页大小。
pub const MAX_LOAN_PAGE_SIZE: u32 = 100;

const UA: &str = "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Mobile Safari/537.36";

/// 一条借阅记录。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoanRecord {
    /// 书名。
    pub book_title: String,
    /// 作者。
    pub author: String,
    /// 出版地。
    pub publication_place: String,
    /// 出版社。
    pub publisher: String,
    /// 出版日期。
    pub publish_date: String,
    /// 索书号。
    pub class_number: String,
    /// 借出日期。
    pub loan_date: String,
    /// 归还日期（未还为 `-`）。
    pub return_time: String,
    /// 原始 JSON，便于调用方自行取用未建模字段。
    pub raw: Value,
}

/// 借阅历史分页。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoanHistoryPage {
    /// 当前页记录。
    pub items: Vec<LoanRecord>,
    /// 当前页号（从 1 起）。
    pub page: u32,
    /// 每页条数。
    pub page_size: u32,
    /// 总条数。
    pub total: u32,
}

/// 图书馆借阅客户端。
pub struct LibraryClient {
    http: Client,
    account: String,
    password: String,
    logged_in: AtomicBool,
    encrypt_password: AtomicBool,
    cipher_prefix: AtomicBool,
    lock: tokio::sync::Mutex<()>,
}

impl LibraryClient {
    /// 创建客户端（尚未登录）。
    ///
    /// # Errors
    ///
    /// 构建 HTTP 客户端失败时返回 [`CasError::Transport`]。
    pub fn new(account: impl Into<String>, password: impl Into<String>) -> Result<Self, CasError> {
        let jar = Arc::new(Jar::default());
        let http = Client::builder()
            .cookie_provider(Arc::clone(&jar))
            .user_agent(UA)
            .connect_timeout(std::time::Duration::from_secs(6))
            .timeout(std::time::Duration::from_secs(25))
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()
            .map_err(|error| CasError::Transport(format!("构建图书馆 HTTP 客户端失败：{error}")))?;
        Ok(Self {
            http,
            account: account.into(),
            password: password.into(),
            logged_in: AtomicBool::new(false),
            encrypt_password: AtomicBool::new(true),
            cipher_prefix: AtomicBool::new(false),
            lock: tokio::sync::Mutex::new(()),
        })
    }

    /// 关闭 / 开启 SM2 密码加密（登录页在取不到公钥时会退回明文）。
    pub fn set_password_encryption(&self, enabled: bool) {
        self.encrypt_password.store(enabled, Ordering::Relaxed);
    }

    /// 是否在 SM2 密文前加 `04`（sm-crypto 与部分服务端对 C1 前缀的约定不同）。
    pub fn set_cipher_prefix(&self, enabled: bool) {
        self.cipher_prefix.store(enabled, Ordering::Relaxed);
    }

    /// 是否已完成登录。
    #[must_use]
    pub fn is_logged_in(&self) -> bool {
        self.logged_in.load(Ordering::Relaxed)
    }

    /// 完成 uaslib 本地登录并把会话带入 `findlib`。
    ///
    /// # Errors
    ///
    /// 网络失败、页面结构变化、密码错误（uaslib 返回 `errorCode`）等都会
    /// 映射为 [`CasError`]。
    pub async fn login(&self) -> Result<(), CasError> {
        let _guard = self.lock.lock().await;
        let execution = self.fetch_execution().await?;
        let password = if self.encrypt_password.load(Ordering::Relaxed) {
            match self.fetch_public_key().await {
                Some(key) => {
                    let cipher = sm2_encrypt(&key, self.password.as_bytes())?;
                    if self.cipher_prefix.load(Ordering::Relaxed) {
                        format!("04{cipher}")
                    } else {
                        cipher
                    }
                }
                None => self.password.clone(),
            }
        } else {
            self.password.clone()
        };
        let form = [
            ("execution", execution.as_str()),
            ("_eventId", "submit"),
            ("username", self.account.as_str()),
            ("password", password.as_str()),
            ("service", LIBRARY_SERVICE),
            ("casSecret", CAS_SECRET),
            ("returnflag", "false"),
            ("ssoType", "local"),
            ("vcode", ""),
            ("geolocation", ""),
        ];
        let response = self
            .http
            .post(UASLIB_LOGIN_URL)
            .header(ACCEPT, "text/html,application/xhtml+xml")
            .form(&form)
            .send()
            .await
            .map_err(|error| CasError::Transport(format!("uaslib 登录请求失败：{error}")))?;
        let status = response.status().as_u16();
        let final_url = response.url().clone();
        let body = response.text().await.unwrap_or_default();
        if let Some(code) = error_code_of(final_url.as_str()) {
            return Err(CasError::Authentication {
                kind: crate::AuthErrorKind::InvalidCredentials,
                message: login_error_message(&code).to_string(),
            });
        }
        if status >= 400 {
            return Err(CasError::Http(format!("uaslib 登录返回 {status}")));
        }
        if final_url.as_str().contains("/cas/login") && body.contains("casLoginForm") {
            return Err(CasError::Authentication {
                kind: crate::AuthErrorKind::InvalidCredentials,
                message: "uaslib 登录未通过（页面仍停留在登录表单）".into(),
            });
        }
        self.logged_in.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// 用统一身份认证令牌换取 uaslib 会话，再带入 `findlib`。
    ///
    /// uaslib 的本地登录只对图书馆自建账号开放，统一认证账号（学号 / 工号）
    /// 必须走「`idToken` → `ST` 票据 → `zzuCas/login`」这条链路。
    ///
    /// # Errors
    ///
    /// 令牌无效、票据被拒或 `findlib` 会话未建立都会返回错误。
    pub async fn login_with_token(&self, cas: &CasClient) -> Result<(), CasError> {
        let _guard = self.lock.lock().await;
        let token: String = cas.user_token().await?;
        let url = ticket_url(UASLIB_TICKET_URL, LIBRARY_SERVICE, CAS_SECRET, &token)?;
        let response = self
            .http
            .get(url)
            .header(ACCEPT, "text/html,application/xhtml+xml")
            .send()
            .await
            .map_err(|error| CasError::Transport(format!("uaslib 票据登录失败：{error}")))?;
        let status = response.status().as_u16();
        let final_url = response.url().clone();
        let body = response.text().await.unwrap_or_default();
        if let Some(code) = error_code_of(final_url.as_str()) {
            return Err(CasError::Authentication {
                kind: crate::AuthErrorKind::InvalidCredentials,
                message: login_error_message(&code).to_string(),
            });
        }
        if status >= 400 {
            return Err(CasError::Http(format!("uaslib 票据登录返回 {status}")));
        }
        if body.contains("casLoginForm") && final_url.as_str().contains("/cas/login") {
            return Err(CasError::Authentication {
                kind: crate::AuthErrorKind::TokenExpired,
                message: "统一身份认证令牌已失效，请重新登录".into(),
            });
        }
        self.ensure_session().await
    }

    /// 用 `findlib` 的计数接口确认会话真的可用。
    async fn ensure_session(&self) -> Result<(), CasError> {
        let response = self
            .http
            .get(COUNTERS_URL)
            .query(&[("lang", "zh_CN")])
            .header(ACCEPT, "application/json, text/plain, */*")
            .send()
            .await
            .map_err(|error| CasError::Transport(format!("校验图书馆会话失败：{error}")))?;
        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();
        let value: Value = serde_json::from_str(&body).map_err(|error| {
            CasError::Decode(format!(
                "图书馆计数接口不是 JSON：{error}；{}",
                truncate(&body, 120)
            ))
        })?;
        let code = value.get("code").and_then(Value::as_i64);
        if status >= 400 || code == Some(-1) {
            return Err(CasError::Authentication {
                kind: crate::AuthErrorKind::TokenExpired,
                message: "图书馆会话未建立，请重新登录".into(),
            });
        }
        self.logged_in.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// 借阅历史（按借出日期排序由服务端决定）。
    ///
    /// # Errors
    ///
    /// 未登录、分页越界、网络或解析失败都会返回错误。
    pub async fn borrow_history(
        &self,
        page: u32,
        page_size: Option<u32>,
    ) -> Result<LoanHistoryPage, CasError> {
        validate_pagination(page, page_size)?;
        let size = page_size.unwrap_or(DEFAULT_LOAN_PAGE_SIZE);
        let form = [
            ("accountid", self.account.as_str()),
            ("pageNo", &page.to_string()),
            ("pageSize", &size.to_string()),
            ("starttime", ""),
            ("endtime", ""),
        ];
        let value = self.post_json(LOAN_HISTORY_URL, &form).await?;
        parse_history(&value, page, size)
    }

    /// 借阅统计（`loanHistoryTime` 原样返回）。
    ///
    /// # Errors
    ///
    /// 未登录、网络或解析失败都会返回错误。
    pub async fn loan_stats(&self) -> Result<Value, CasError> {
        let value = self.post_json(LOAN_TIME_URL, &[]).await?;
        Ok(value)
    }

    async fn fetch_execution(&self) -> Result<String, CasError> {
        let response = self
            .http
            .get(UASLIB_LOGIN_URL)
            .query(&[("service", LIBRARY_SERVICE), ("casSecret", CAS_SECRET)])
            .header(ACCEPT, "text/html,application/xhtml+xml")
            .send()
            .await
            .map_err(|error| CasError::Transport(format!("拉取 uaslib 登录页失败：{error}")))?;
        if !response.status().is_success() {
            return Err(CasError::Http(format!(
                "拉取 uaslib 登录页返回 {}",
                response.status()
            )));
        }
        let body = response
            .text()
            .await
            .map_err(|error| CasError::Decode(format!("读取登录页失败：{error}")))?;
        extract_execution(&body)
            .ok_or_else(|| CasError::Decode("uaslib 登录页缺少 execution 字段".into()))
    }

    async fn fetch_public_key(&self) -> Option<String> {
        let response = self
            .http
            .post(UASLIB_THEME_URL)
            .json(&serde_json::json!({ "service": null, "casSecret": CAS_SECRET }))
            .send()
            .await
            .ok()?;
        let body = response.text().await.ok()?;
        extract_public_key(&body).or_else(|| Some(FALLBACK_SM2_PUBKEY.to_string()))
    }

    async fn post_json(&self, url: &str, form: &[(&str, &str)]) -> Result<Value, CasError> {
        if !self.is_logged_in() {
            return Err(CasError::Authentication {
                kind: crate::AuthErrorKind::NotAuthenticated,
                message: "请先登录图书馆".into(),
            });
        }
        let response = self
            .http
            .post(url)
            .header(ACCEPT, "application/json, text/plain, */*")
            .header("X-Requested-With", "XMLHttpRequest")
            .form(form)
            .send()
            .await
            .map_err(|error| CasError::Transport(format!("请求 {url} 失败：{error}")))?;
        let status = response.status().as_u16();
        let body = response
            .text()
            .await
            .map_err(|error| CasError::Decode(format!("读取响应失败：{error}")))?;
        let value: Value = serde_json::from_str(&body).map_err(|error| {
            CasError::Decode(format!("响应不是 JSON：{error}；{}", truncate(&body, 120)))
        })?;
        let code = value.get("code").and_then(Value::as_i64);
        if matches!(code, Some(-1 | 401 | 403)) && value.get("data").is_none_or(Value::is_null) {
            let message = value
                .get("msg")
                .and_then(Value::as_str)
                .unwrap_or("图书馆接口返回错误")
                .to_string();
            if message.contains("异常") || code == Some(401) || code == Some(403) {
                return Err(CasError::Authentication {
                    kind: crate::AuthErrorKind::TokenExpired,
                    message: "图书馆会话失效，请重新登录".into(),
                });
            }
            return Err(CasError::Remote(message));
        }
        if status >= 400 {
            return Err(CasError::Http(format!("{url} 返回 {status}")));
        }
        Ok(value)
    }
}

fn validate_pagination(page: u32, page_size: Option<u32>) -> Result<(), CasError> {
    if page == 0 {
        return Err(CasError::InvalidInput("页码必须从 1 开始".into()));
    }
    if let Some(size) = page_size
        && (size == 0 || size > MAX_LOAN_PAGE_SIZE)
    {
        return Err(CasError::InvalidInput(format!(
            "每页条数需在 1..={MAX_LOAN_PAGE_SIZE}"
        )));
    }
    Ok(())
}

fn extract_execution(html: &str) -> Option<String> {
    let marker = "name=\"execution\" value=\"";
    let start = html.find(marker)? + marker.len();
    let rest = &html[start..];
    let end = rest.find('"')?;
    let value = &rest[..end];
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn extract_public_key(body: &str) -> Option<String> {
    let marker = "casPublickey";
    let start = body.find(marker)?;
    let after = &body[start..];
    let quote = after.find(':')? + 1;
    let after = after[quote..].trim_start();
    // 主题接口可能把公钥再转义一层，前导的引号与反斜杠都跳过。
    let after = after.trim_start_matches(['"', '\\']);
    let end = after.find(['"', '\\'])?;
    let key = &after[..end];
    if key.len() >= 128 {
        Some(key.to_string())
    } else {
        None
    }
}

fn ticket_url(
    service: &str,
    orig_service: &str,
    cas_secret: &str,
    token: &str,
) -> Result<reqwest::Url, CasError> {
    let mut url = reqwest::Url::parse(CAS_TICKET_LOGIN_URL)
        .map_err(|error| CasError::InvalidInput(format!("票据地址非法：{error}")))?;
    url.query_pairs_mut()
        .append_pair("service", service)
        .append_pair("origService", orig_service)
        .append_pair("origCasSecret", cas_secret)
        .append_pair("idToken", token);
    Ok(url)
}

fn error_code_of(url: &str) -> Option<u32> {
    let marker = "errorCode=";
    let start = url.find(marker)? + marker.len();
    let digits: String = url[start..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

fn login_error_message(code: &u32) -> &'static str {
    match code {
        201 => "用户名或密码错误",
        202 => "账号已被禁用",
        203 => "密码连续错误次数过多，账号已被临时锁定",
        204 => "密码已过期，请先修改密码",
        205 => "图书馆系统内部异常",
        206 => "登录类型不匹配：该账号须用统一身份认证登录",
        208 => "三分钟内密码错误多次，请稍后再试",
        209 => "调用学校统一身份认证接口异常",
        _ => "uaslib 登录失败",
    }
}

fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    text.chars().take(limit).collect::<String>() + "…"
}

fn text_of(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(other) if !other.is_null() => other.to_string(),
        _ => String::new(),
    }
}

fn parse_record(value: &Value) -> LoanRecord {
    LoanRecord {
        book_title: text_of(value, "booktitle"),
        author: text_of(value, "author"),
        publication_place: text_of(value, "publicationplace"),
        publisher: text_of(value, "publisher"),
        publish_date: text_of(value, "publicationrdate"),
        class_number: text_of(value, "classnumber"),
        loan_date: text_of(value, "loandate"),
        return_time: text_of(value, "returntime"),
        raw: value.clone(),
    }
}

fn parse_history(value: &Value, page: u32, page_size: u32) -> Result<LoanHistoryPage, CasError> {
    let container = value.get("data").filter(|data| !data.is_null());
    let (rows, total) = match container {
        Some(Value::Object(map)) => {
            let rows = map.get("data").cloned().unwrap_or(Value::Null);
            let total = map.get("total").and_then(Value::as_u64).unwrap_or(0);
            (rows, total)
        }
        Some(Value::Array(items)) => (Value::Array(items.clone()), 0),
        _ => {
            let rows = value.get("data").cloned().unwrap_or(Value::Null);
            let total = value.get("total").and_then(Value::as_u64).unwrap_or(0);
            (rows, total)
        }
    };
    let items = match rows {
        Value::Array(entries) => entries.iter().map(parse_record).collect(),
        _ => Vec::new(),
    };
    let known_total = if total == 0 {
        items.len() as u64
    } else {
        total
    };
    Ok(LoanHistoryPage {
        items,
        page,
        page_size,
        total: u32::try_from(known_total).unwrap_or(u32::MAX),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_execution_from_page() {
        let html = r#"<input type="hidden" name="execution" value="abc_123"/>"#;
        assert_eq!(extract_execution(html).as_deref(), Some("abc_123"));
        assert!(extract_execution("<html></html>").is_none());
    }

    #[test]
    fn extract_public_key_from_theme() {
        let body = format!(
            r#"{{"data":"{{\"casPublickey\":\"{}\"}}"}}"#,
            FALLBACK_SM2_PUBKEY
        );
        assert_eq!(
            extract_public_key(&body).as_deref(),
            Some(FALLBACK_SM2_PUBKEY)
        );
        assert!(extract_public_key("{}").is_none());
    }

    #[test]
    fn error_code_parsing() {
        let url = "https://uaslib.zzu.edu.cn/cas/login?service=x&errorCode=206&returnflag=false";
        assert_eq!(error_code_of(url), Some(206));
        assert_eq!(
            login_error_message(&206),
            "登录类型不匹配：该账号须用统一身份认证登录"
        );
        assert_eq!(error_code_of("https://uaslib.zzu.edu.cn/cas/login"), None);
    }

    #[test]
    fn parse_history_payload() {
        let payload = serde_json::json!({
            "code": 200,
            "total": 2,
            "data": [
                {"booktitle": "Rust 程序设计", "author": "Steve", "loandate": "2026-03-01", "returntime": "-"},
                {"booktitle": "算法导论", "author": "CLRS", "loandate": "2026-02-01", "returntime": "2026-03-05"}
            ]
        });
        let page = parse_history(&payload, 1, 20).expect("parse");
        assert_eq!(page.total, 2);
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].book_title, "Rust 程序设计");
        assert_eq!(page.items[1].return_time, "2026-03-05");
    }

    #[test]
    fn ticket_url_encodes_original_service() {
        let url =
            ticket_url(UASLIB_TICKET_URL, LIBRARY_SERVICE, CAS_SECRET, "abc123").expect("url");
        let text = url.as_str();
        assert!(text.starts_with("https://cas.s.zzu.edu.cn/cas/t/login?"));
        assert!(text.contains("service=https%3A%2F%2Fuaslib.zzu.edu.cn%2Fcas%2FzzuCas%2Flogin"));
        assert!(
            text.contains(
                "origService=https%3A%2F%2Ffindlib.zzu.edu.cn%2Ftransition%3FtargetUrl%3D"
            )
        );
        assert!(text.contains("origCasSecret=fagf1345hs"));
        assert!(text.contains("idToken=abc123"));
    }

    #[test]
    fn login_error_messages_follow_the_page() {
        assert_eq!(login_error_message(&201), "用户名或密码错误");
        assert_eq!(
            login_error_message(&206),
            "登录类型不匹配：该账号须用统一身份认证登录"
        );
    }

    #[test]
    fn pagination_validation() {
        assert!(validate_pagination(0, None).is_err());
        assert!(validate_pagination(1, Some(0)).is_err());
        assert!(validate_pagination(1, Some(MAX_LOAN_PAGE_SIZE + 1)).is_err());
        assert!(validate_pagination(1, Some(20)).is_ok());
    }
}
