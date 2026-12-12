//! 校园邮箱（Coremail）：网页版入口、收件箱未读数与邮件摘要列表。
//!
//! 邮箱不单独登录：先用统一身份认证的 `user_token` 请求单点登录入口
//! （`service.s.zzu.edu.cn/portalApi/api/open/email/login`），
//! 从 302 的 `Location` 里取 `sid` 与网页版地址，再用 `sid` 调 Coremail 的
//! JSON 接口。网关后端有偶发无响应节点（约 31 秒才故障转移），
//! 所以换取会话按「多次短超时重试」实现：单次 8 秒、最多 4 次。
//!
//! 支持读未读数、读收件箱摘要，以及按 Coremail XT 的 `mbox:compose` 接口发送纯文本或 HTML
//! 邮件；读正文、下载附件仍交给网页版。发信是真实投递，调用方必须先展示摘要并取得确认。

use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::{AuthErrorKind, CasClient, CasError};

/// 单点登录入口。
const EMAIL_LOGIN_URL: &str = "https://service.s.zzu.edu.cn/portalApi/api/open/email/login";
/// 文件夹列表 / 未读数接口。
const MAIL_FOLDER_URL: &str = "https://mail.v.zzu.edu.cn/coremail/XT/jsp/mail.jsp";
/// 邮件列表接口。
const MAIL_JSON_URL: &str = "https://mail.v.zzu.edu.cn/coremail/s/json";
/// 收件箱文件夹编号。
const INBOX_FOLDER_ID: i64 = 1;

/// 邮件服务器只发送叶子证书，链上缺少 DigiCert 中间证书。
///
/// 该中间证书由 AIA（`http://cacerts.digicert.cn/DigiCertBasicOVG2TLSCNRSA4096SHA2562022CA1.crt`）
/// 提供，有效期至 2032-12-14，作为额外根证书装入邮件客户端。
const MAIL_CA_ISSUER_PEM: &str = include_str!("certs/digicert-basic-ov-g2-cn.pem");
/// 邮箱会话经验有效期（秒）。
const SESSION_MAX_AGE_SECS: i64 = 20 * 60;
/// 换取会话的最大尝试次数。
const LOGIN_ATTEMPTS: usize = 4;
/// 单次换取会话的超时。
const LOGIN_TIMEOUT: Duration = Duration::from_secs(8);
/// 默认每页邮件数。
pub const DEFAULT_MAIL_PAGE_SIZE: u32 = 20;
/// 单页上限。
pub const MAX_MAIL_PAGE_SIZE: u32 = 100;

/// 收件箱单封邮件摘要。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailMessage {
    /// 邮件编号。
    pub id: String,
    /// 发件人显示文本。
    pub from: String,
    /// 收件人显示文本。
    pub to: String,
    /// 主题。
    pub subject: String,
    /// 正文摘要片段。
    pub summary: Option<String>,
    /// 发信时间（服务端原文，`YYYY-MM-DD HH:MM:SS`）。
    pub sent_time: Option<String>,
    /// 到达时间（服务端原文）。
    pub received_time: String,
    /// 大小（字节）。
    pub size: u64,
    /// 是否已读。
    pub is_read: bool,
    /// 是否带附件。
    pub has_attachment: bool,
    /// 是否加星标。
    pub is_flagged: bool,
}

/// 收件箱一页摘要。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailMessagePage {
    /// 本页邮件。
    pub items: Vec<MailMessage>,
    /// 页码。
    pub page: u32,
    /// 每页条数。
    pub page_size: u32,
    /// 收件箱总封数。
    pub total_items: u32,
    /// 总页数。
    pub total_pages: u32,
}

struct Session {
    webmail_url: String,
    sid: String,
    token: String,
    obtained_at: i64,
}

impl Session {
    fn is_current(&self, token: &str) -> bool {
        self.token == token && now_secs() - self.obtained_at < SESSION_MAX_AGE_SECS
    }
}

/// 校园邮箱客户端，复用统一身份认证会话。
pub struct MailClient {
    cas: CasClient,
    /// 调 Coremail 接口用（跟随重定向）。
    api: Client,
    /// 换取会话用（不跟随重定向，要读 `Location`）。
    entry: Client,
    session: Mutex<Option<Arc<Session>>>,
}

impl MailClient {
    /// 基于统一身份认证客户端创建邮箱客户端。
    ///
    /// # Errors
    ///
    /// HTTP 客户端初始化失败时返回 [`CasError::Transport`]。
    pub fn new(cas: CasClient) -> Result<Self, CasError> {
        let issuer = reqwest::Certificate::from_pem(MAIL_CA_ISSUER_PEM.as_bytes())
            .map_err(|error| CasError::Crypto(format!("邮件中间证书解析失败：{error}")))?;
        let api = Client::builder()
            .add_root_certificate(issuer.clone())
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|error| CasError::Transport(error.to_string()))?;
        let entry = Client::builder()
            .add_root_certificate(issuer)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(4))
            .timeout(LOGIN_TIMEOUT)
            .build()
            .map_err(|error| CasError::Transport(error.to_string()))?;
        Ok(Self {
            cas,
            api,
            entry,
            session: Mutex::new(None),
        })
    }

    /// 网页版邮箱入口地址（含会话凭据，勿写入日志）。
    ///
    /// # Errors
    ///
    /// 尚未登录、令牌不可用或换取邮箱会话失败时返回错误。
    pub async fn webmail_url(&self) -> Result<String, CasError> {
        Ok(self.session().await?.webmail_url.clone())
    }

    /// 收件箱未读数。
    ///
    /// # Errors
    ///
    /// 尚未登录、令牌不可用、网络失败或响应缺少统计字段时返回错误。
    pub async fn unread_count(&self) -> Result<u32, CasError> {
        let session = self.session().await?;
        match self.fetch_unread(&session.sid).await {
            Ok(Outcome::Value(count)) => Ok(count),
            Ok(Outcome::Expired(_)) => {
                let refreshed = self.refresh(&session.sid).await?;
                match self.fetch_unread(&refreshed.sid).await? {
                    Outcome::Value(count) => Ok(count),
                    Outcome::Expired(error) => Err(error),
                }
            }
            Err(error) => Err(error),
        }
    }

    /// 收件箱邮件摘要，按到达时间倒序。
    ///
    /// # Errors
    ///
    /// `page == 0` 或 `page_size` 为 0 / 超上限时返回 [`CasError::InvalidInput`]；
    /// 其余失败情形同上。
    pub async fn messages(
        &self,
        page: u32,
        page_size: Option<u32>,
    ) -> Result<MailMessagePage, CasError> {
        let page_size = page_size.unwrap_or(DEFAULT_MAIL_PAGE_SIZE);
        if page == 0 {
            return Err(CasError::InvalidInput("页码必须从 1 开始".into()));
        }
        if page_size == 0 || page_size > MAX_MAIL_PAGE_SIZE {
            return Err(CasError::InvalidInput(format!(
                "每页条数必须在 1 到 {MAX_MAIL_PAGE_SIZE} 之间"
            )));
        }
        let session = self.session().await?;
        match self.fetch_messages(&session.sid, page, page_size).await {
            Ok(Outcome::Value(page_result)) => Ok(page_result),
            Ok(Outcome::Expired(_)) => {
                let refreshed = self.refresh(&session.sid).await?;
                match self.fetch_messages(&refreshed.sid, page, page_size).await? {
                    Outcome::Value(page_result) => Ok(page_result),
                    Outcome::Expired(error) => Err(error),
                }
            }
            Err(error) => Err(error),
        }
    }

    /// 清空本地邮箱会话（下次调用重新换取）。
    pub async fn logout(&self) {
        *self.session.lock().await = None;
    }

    async fn session(&self) -> Result<Arc<Session>, CasError> {
        let token = self.cas.user_token().await?;
        if let Some(session) = self.session.lock().await.as_ref()
            && session.is_current(&token)
        {
            return Ok(Arc::clone(session));
        }
        let mut guard = self.session.lock().await;
        if let Some(session) = guard.as_ref()
            && session.is_current(&token)
        {
            return Ok(Arc::clone(session));
        }
        let session = Arc::new(self.exchange(&token).await?);
        *guard = Some(Arc::clone(&session));
        Ok(session)
    }

    /// 会话失效后重新换取；若期间已有别的调用换过，则直接复用。
    async fn refresh(&self, stale_sid: &str) -> Result<Arc<Session>, CasError> {
        let token = self.cas.user_token().await?;
        let mut guard = self.session.lock().await;
        if let Some(session) = guard.as_ref()
            && session.sid != stale_sid
            && session.is_current(&token)
        {
            return Ok(Arc::clone(session));
        }
        let session = Arc::new(self.exchange(&token).await?);
        *guard = Some(Arc::clone(&session));
        Ok(session)
    }

    /// 用 CAS 令牌换取邮箱会话：多次短超时重试，绕开网关的僵死节点。
    async fn exchange(&self, token: &str) -> Result<Session, CasError> {
        let mut last_error = None;
        for _ in 0..LOGIN_ATTEMPTS {
            let request = self
                .entry
                .get(EMAIL_LOGIN_URL)
                .header("Cookie", format!("X-Id-Token={token}"))
                .header("X-Id-Token", token);
            match request.send().await {
                Ok(response) => match parse_session(&response, token) {
                    Ok(session) => return Ok(session),
                    Err(error) => last_error = Some(error),
                },
                Err(error) => {
                    last_error = Some(CasError::Transport(error.to_string()));
                }
            }
        }
        Err(last_error.unwrap_or_else(|| CasError::Transport("邮箱单点登录失败".into())))
    }

    async fn fetch_unread(&self, sid: &str) -> Result<Outcome<u32>, CasError> {
        let response = self
            .api
            .post(MAIL_FOLDER_URL)
            .query(&[("func", "getAllFolders"), ("sid", sid)])
            .header("Accept", "text/x-json")
            .form(&[("stats", "true")])
            .send()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        let body = response
            .text()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        parse_unread(&body)
    }

    async fn fetch_messages(
        &self,
        sid: &str,
        page: u32,
        page_size: u32,
    ) -> Result<Outcome<MailMessagePage>, CasError> {
        let start = u64::from(page - 1) * u64::from(page_size);
        let body = json!({
            "fid": INBOX_FOLDER_ID,
            "start": start,
            "limit": page_size,
            "order": "receivedDate",
            "desc": true,
            "returnTotal": true,
            "summaryWindowSize": page_size,
        });
        let response = self
            .api
            .post(MAIL_JSON_URL)
            .query(&[("func", "mbox:listMessages"), ("sid", sid)])
            .header("Accept", "text/x-json")
            .json(&body)
            .send()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        let text = response
            .text()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        parse_messages(&text, page, page_size)
    }

    /// 发送一封邮件，成功后返回服务端回执。
    ///
    /// 会话过期时用当前统一身份认证令牌重新换票并重试一次；网络异常不重试，
    /// 避免同一封邮件被重复投递。
    ///
    /// # Errors
    ///
    /// 草稿不合法时返回 [`CasError::InvalidInput`]；未登录、令牌失效、网络失败
    /// 或服务端拒绝投递时返回对应错误。调用方应先调用 [`MailDraft::summary`]
    /// 展示摘要并取得用户确认。
    pub async fn send(&self, draft: &MailDraft) -> Result<MailSendReceipt, CasError> {
        draft.validate()?;
        let session = self.session().await?;
        match self.compose(&session.sid, draft).await {
            Ok(Outcome::Value(receipt)) => Ok(receipt),
            Ok(Outcome::Expired(_)) => {
                let refreshed = self.refresh(&session.sid).await?;
                match self.compose(&refreshed.sid, draft).await? {
                    Outcome::Value(receipt) => Ok(receipt),
                    Outcome::Expired(error) => Err(error),
                }
            }
            Err(error) => Err(error),
        }
    }

    async fn compose(
        &self,
        sid: &str,
        draft: &MailDraft,
    ) -> Result<Outcome<MailSendReceipt>, CasError> {
        let response = self
            .api
            .post(MAIL_JSON_URL)
            .query(&[("func", "mbox:compose"), ("sid", sid)])
            .header("Accept", "text/x-json")
            .json(&draft.body())
            .send()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        let text = response
            .text()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        parse_send(&text)
    }

    /// 读取单封邮件的正文与附件列表。
    ///
    /// # Errors
    ///
    /// 未登录、令牌失效、网络失败或邮件不存在时返回错误。
    pub async fn message(&self, folder_id: i64, message_id: &str) -> Result<MailDetail, CasError> {
        let message_id = normalize_message_id(message_id);
        let session = self.session().await?;
        match self
            .fetch_detail(&session.sid, folder_id, &message_id)
            .await
        {
            Ok(Outcome::Value(detail)) => Ok(detail),
            Ok(Outcome::Expired(_)) => {
                let refreshed = self.refresh(&session.sid).await?;
                match self
                    .fetch_detail(&refreshed.sid, folder_id, &message_id)
                    .await?
                {
                    Outcome::Value(detail) => Ok(detail),
                    Outcome::Expired(error) => Err(error),
                }
            }
            Err(error) => Err(error),
        }
    }

    /// 下载一封邮件的原始报文（RFC 822 字节流）。
    ///
    /// 附件按 [`MailAttachment::content_offset`] 在该字节流中切片后再解码。
    ///
    /// # Errors
    ///
    /// 未登录、令牌失效或网络失败时返回错误。
    pub async fn raw_message(&self, folder_id: i64, message_id: &str) -> Result<Vec<u8>, CasError> {
        let message_id = normalize_message_id(message_id);
        let session = self.session().await?;
        match self.fetch_raw(&session.sid, folder_id, &message_id).await {
            Ok(Outcome::Value(bytes)) => Ok(bytes),
            Ok(Outcome::Expired(_)) => {
                let refreshed = self.refresh(&session.sid).await?;
                match self
                    .fetch_raw(&refreshed.sid, folder_id, &message_id)
                    .await?
                {
                    Outcome::Value(bytes) => Ok(bytes),
                    Outcome::Expired(error) => Err(error),
                }
            }
            Err(error) => Err(error),
        }
    }

    /// 下载指定附件，返回元信息与解码后的字节。
    ///
    /// # Errors
    ///
    /// 附件不存在、偏移越界或解码失败时返回 [`CasError::Decode`]；其余同
    /// [`Self::raw_message`]。
    pub async fn attachment(
        &self,
        folder_id: i64,
        message_id: &str,
        attachment_id: i64,
    ) -> Result<(MailAttachment, Vec<u8>), CasError> {
        let detail = self.message(folder_id, message_id).await?;
        let target = detail
            .attachments
            .into_iter()
            .find(|item| item.id == attachment_id)
            .ok_or_else(|| {
                CasError::InvalidInput(format!("邮件不含编号为 {attachment_id} 的附件"))
            })?;
        let raw = self.raw_message(folder_id, message_id).await?;
        let start = usize::try_from(target.content_offset)
            .map_err(|_| CasError::Decode("附件偏移超出范围".into()))?;
        let length = usize::try_from(target.content_length)
            .map_err(|_| CasError::Decode("附件长度超出范围".into()))?;
        let end = start
            .checked_add(length)
            .filter(|end| *end <= raw.len())
            .ok_or_else(|| CasError::Decode("附件偏移越界，原始报文不完整".into()))?;
        let slice = raw
            .get(start..end)
            .ok_or_else(|| CasError::Decode("附件切片失败".into()))?;
        let bytes = decode_attachment(slice, &target.encoding)?;
        Ok((target, bytes))
    }

    async fn fetch_detail(
        &self,
        sid: &str,
        folder_id: i64,
        message_id: &str,
    ) -> Result<Outcome<MailDetail>, CasError> {
        let body = json!({ "fid": folder_id, "id": message_id, "mode": "html", "part": "0" });
        let response = self
            .api
            .post(MAIL_JSON_URL)
            .query(&[("func", "mbox:readMessage"), ("sid", sid)])
            .header("Accept", "text/x-json")
            .json(&body)
            .send()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        let text = response
            .text()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        parse_detail(&text, message_id)
    }

    async fn fetch_raw(
        &self,
        sid: &str,
        folder_id: i64,
        message_id: &str,
    ) -> Result<Outcome<Vec<u8>>, CasError> {
        let body = json!({ "fid": folder_id, "id": message_id, "mode": "download" });
        let response = self
            .api
            .post(MAIL_JSON_URL)
            .query(&[("func", "mbox:getMessageData"), ("sid", sid)])
            .header("Accept", "text/x-json")
            .json(&body)
            .send()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        let bytes = response
            .bytes()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        if looks_like_json(&bytes) {
            let text = String::from_utf8_lossy(&bytes).to_string();
            if let Err(error) = envelope(&text) {
                if is_expired(&error) {
                    return Ok(Outcome::Expired(error));
                }
                return Err(error);
            }
        }
        Ok(Outcome::Value(bytes.to_vec()))
    }
}

/// 主题字符上限。
pub const MAX_MAIL_SUBJECT_CHARS: usize = 200;
/// 正文字符上限。
pub const MAX_MAIL_BODY_CHARS: usize = 200_000;

/// 待发送的邮件草稿。
#[derive(Clone, Debug, Default)]
pub struct MailDraft {
    /// 收件人地址。
    pub to: Vec<String>,
    /// 抄送地址。
    pub cc: Vec<String>,
    /// 邮件主题。
    pub subject: String,
    /// 邮件正文。
    pub body_text: String,
    /// 正文按 HTML 发送。
    pub html: bool,
}

/// 发送前给用户确认的摘要。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailDraftSummary {
    /// 收件人。
    pub to: Vec<String>,
    /// 抄送。
    pub cc: Vec<String>,
    /// 主题。
    pub subject: String,
    /// 正文字符数。
    pub body_chars: usize,
    /// 正文类型，`text/plain` 或 `text/html`。
    pub content_type: String,
}

/// 发送结果回执。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailSendReceipt {
    /// 服务端返回的邮件编号（可能缺省）。
    pub message_id: Option<String>,
}

impl MailDraft {
    /// 校验收件人、主题与长度。
    ///
    /// # Errors
    ///
    /// 收件人为空、地址格式不合法、主题或正文为空、或超出长度上限时返回
    /// [`CasError::InvalidInput`]。
    pub fn validate(&self) -> Result<(), CasError> {
        if self.to.is_empty() {
            return Err(CasError::InvalidInput("至少需要一个收件人。".to_string()));
        }
        for address in self.to.iter().chain(self.cc.iter()) {
            if !is_mail_address(address) {
                return Err(CasError::InvalidInput(format!(
                    "不是合法邮箱地址：{address}"
                )));
            }
        }
        let subject = self.subject.trim();
        if subject.is_empty() {
            return Err(CasError::InvalidInput("邮件主题不能为空。".to_string()));
        }
        if subject.chars().count() > MAX_MAIL_SUBJECT_CHARS {
            return Err(CasError::InvalidInput(format!(
                "主题超过 {MAX_MAIL_SUBJECT_CHARS} 字。"
            )));
        }
        if self.body_text.trim().is_empty() {
            return Err(CasError::InvalidInput("邮件正文不能为空。".to_string()));
        }
        if self.body_text.chars().count() > MAX_MAIL_BODY_CHARS {
            return Err(CasError::InvalidInput(format!(
                "正文超过 {MAX_MAIL_BODY_CHARS} 字。"
            )));
        }
        Ok(())
    }

    /// 生成确认摘要，用来在真正投递前展示给用户。
    #[must_use]
    pub fn summary(&self) -> MailDraftSummary {
        MailDraftSummary {
            to: self.to.clone(),
            cc: self.cc.clone(),
            subject: self.subject.trim().to_string(),
            body_chars: self.body_text.chars().count(),
            content_type: self.content_type().to_string(),
        }
    }

    fn content_type(&self) -> &'static str {
        if self.html { "text/html" } else { "text/plain" }
    }

    fn body(&self) -> Value {
        json!({
            "to": self.to.join(","),
            "cc": self.cc.join(","),
            "subject": self.subject.trim(),
            "content": self.body_text,
            "contentType": self.content_type(),
            "saveSent": true,
        })
    }
}

fn is_mail_address(address: &str) -> bool {
    let address = address.trim();
    if address.len() < 3
        || address
            .chars()
            .any(|ch| ch.is_whitespace() || ch == ',' || ch == ';')
    {
        return false;
    }
    match address.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !domain.contains('@')
        }
        None => false,
    }
}

fn parse_send(text: &str) -> Result<Outcome<MailSendReceipt>, CasError> {
    let value = match envelope(text) {
        Ok(value) => value,
        Err(error) => {
            if is_expired(&error) {
                return Ok(Outcome::Expired(error));
            }
            return Err(error);
        }
    };
    let message_id = value
        .get("var")
        .and_then(|var| var.get("mid").or_else(|| var.get("id")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    Ok(Outcome::Value(MailSendReceipt { message_id }))
}

/// 邮件附件元信息。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailAttachment {
    /// 附件在邮件内的编号（下载时使用）。
    pub id: i64,
    /// 文件名。
    pub filename: String,
    /// MIME 类型。
    pub content_type: String,
    /// 传输长度（含编码开销）。
    pub content_length: u64,
    /// 解码后的近似大小。
    pub estimate_size: u64,
    /// 附件在原始报文中的字节偏移。
    pub content_offset: u64,
    /// 传输编码，`base64` 或空。
    pub encoding: String,
}

/// 邮件正文与附件。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailDetail {
    /// 邮件编号。
    pub id: String,
    /// 主题。
    pub subject: String,
    /// 发件人。
    pub from: Vec<String>,
    /// 收件人。
    pub to: Vec<String>,
    /// 抄送。
    pub cc: Vec<String>,
    /// 发送时间。
    pub sent_time: Option<String>,
    /// 纯文本正文。
    pub text: Option<String>,
    /// HTML 正文。
    pub html: Option<String>,
    /// 附件列表。
    pub attachments: Vec<MailAttachment>,
}

enum Outcome<T> {
    Value(T),
    Expired(CasError),
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

fn parse_session(response: &reqwest::Response, token: &str) -> Result<Session, CasError> {
    let status = response.status();
    let location = response
        .headers()
        .get("location")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let Some(location) = location else {
        return Err(CasError::Decode(format!(
            "邮箱单点登录未返回 Location（HTTP {status}）"
        )));
    };
    let base = reqwest::Url::parse(EMAIL_LOGIN_URL)
        .map_err(|error| CasError::Decode(error.to_string()))?;
    let redirect = base
        .join(location)
        .map_err(|error| CasError::Decode(error.to_string()))?;
    let sid = redirect
        .query_pairs()
        .find(|(key, _)| key == "sid")
        .map(|(_, value)| value.into_owned())
        .filter(|sid| !sid.is_empty())
        .ok_or_else(|| CasError::Decode("邮箱重定向地址缺少 sid".into()))?;
    Ok(Session {
        webmail_url: redirect.into(),
        sid,
        token: token.to_owned(),
        obtained_at: now_secs(),
    })
}

/// 解析 Coremail 信封：`{"code":"S_OK"}` 成功，`{"result":"error"}` 失败。
fn envelope(body: &str) -> Result<Value, CasError> {
    let value: Value = serde_json::from_str(body)
        .map_err(|error| CasError::Decode(format!("{}（{}）", error, truncate(body, 200))))?;
    if let Some(code) = value.get("code").and_then(Value::as_str) {
        if code == "S_OK" {
            return Ok(value);
        }
        let message = value
            .get("message")
            .or_else(|| value.get("errorMessage"))
            .and_then(Value::as_str)
            .unwrap_or(code)
            .to_owned();
        return Err(coremail_error(code, message));
    }
    if value.get("result").and_then(Value::as_str) == Some("error") {
        let code = value
            .get("errorCode")
            .and_then(Value::as_str)
            .unwrap_or("UNKNOWN");
        let message = value
            .get("errorMessage")
            .or_else(|| value.get("message"))
            .and_then(Value::as_str)
            .unwrap_or(code)
            .to_owned();
        return Err(coremail_error(code, message));
    }
    Err(CasError::Decode("邮箱响应缺少 code 字段".into()))
}

fn coremail_error(code: &str, message: String) -> CasError {
    match code {
        "FA_INVALID_SESSION" | "FA_INVALID_TEMP_SESSION" | "FA_SECURITY" => {
            CasError::Authentication {
                kind: AuthErrorKind::TokenExpired,
                message: format!("邮箱会话已失效（{code}）：{message}"),
            }
        }
        _ => CasError::Remote(format!("{code}：{message}")),
    }
}

fn is_expired(error: &CasError) -> bool {
    matches!(
        error,
        CasError::Authentication {
            kind: AuthErrorKind::TokenExpired,
            ..
        }
    )
}

fn parse_unread(body: &str) -> Result<Outcome<u32>, CasError> {
    let value = match envelope(body) {
        Ok(value) => value,
        Err(error) if is_expired(&error) => return Ok(Outcome::Expired(error)),
        Err(error) => return Err(error),
    };
    let folders = value
        .get("var")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let count = folders
        .iter()
        .find(|folder| folder.get("id").and_then(Value::as_i64) == Some(INBOX_FOLDER_ID))
        .and_then(|folder| folder.get("stats"))
        .and_then(|stats| stats.get("unreadMessageCount"))
        .and_then(Value::as_u64)
        .and_then(|count| u32::try_from(count).ok())
        .ok_or_else(|| CasError::Decode("邮箱文件夹响应缺少收件箱未读数".into()))?;
    Ok(Outcome::Value(count))
}

fn parse_messages(
    body: &str,
    page: u32,
    page_size: u32,
) -> Result<Outcome<MailMessagePage>, CasError> {
    let value = match envelope(body) {
        Ok(value) => value,
        Err(error) if is_expired(&error) => return Ok(Outcome::Expired(error)),
        Err(error) => return Err(error),
    };
    let total_items = value
        .get("total")
        .and_then(Value::as_u64)
        .and_then(|total| u32::try_from(total).ok())
        .ok_or_else(|| CasError::Decode("邮件列表响应缺少 total 字段".into()))?;
    let items = value
        .get("var")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(parse_message)
        .collect();
    Ok(Outcome::Value(MailMessagePage {
        items,
        page,
        page_size,
        total_items,
        total_pages: total_items.div_ceil(page_size),
    }))
}

fn parse_message(raw: &Value) -> Option<MailMessage> {
    let id = raw.get("id").and_then(Value::as_str)?.trim().to_owned();
    if id.is_empty() {
        return None;
    }
    let received_time = raw
        .get("receivedDate")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    let flags = raw.get("flags");
    let flag = |name: &str| {
        flags
            .and_then(|flags| flags.get(name))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    Some(MailMessage {
        id,
        from: text_field(raw, "from"),
        to: text_field(raw, "to"),
        subject: text_field(raw, "subject"),
        summary: Some(text_field(raw, "summary")).filter(|text| !text.is_empty()),
        sent_time: Some(text_field(raw, "sentDate")).filter(|text| !text.is_empty()),
        received_time,
        size: raw.get("size").and_then(Value::as_u64).unwrap_or_default(),
        is_read: flag("read"),
        has_attachment: flag("attached"),
        is_flagged: flag("flagged"),
    })
}

/// 补全邮件编号里的文件夹前缀（Coremail 形如 `1:xxxx`）。
fn normalize_message_id(message_id: &str) -> String {
    message_id.trim().to_string()
}

fn looks_like_json(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .find(|byte| !byte.is_ascii_whitespace())
        .is_some_and(|byte| *byte == b'{')
}

fn decode_attachment(slice: &[u8], encoding: &str) -> Result<Vec<u8>, CasError> {
    if encoding.eq_ignore_ascii_case("base64") {
        let compact: Vec<u8> = slice
            .iter()
            .copied()
            .filter(|byte| !byte.is_ascii_whitespace())
            .collect();
        use base64::Engine as _;
        return base64::engine::general_purpose::STANDARD
            .decode(compact)
            .map_err(|error| CasError::Decode(format!("附件 base64 解码失败：{error}")));
    }
    Ok(slice.to_vec())
}

fn parse_detail(text: &str, message_id: &str) -> Result<Outcome<MailDetail>, CasError> {
    let value = match envelope(text) {
        Ok(value) => value,
        Err(error) => {
            if is_expired(&error) {
                return Ok(Outcome::Expired(error));
            }
            return Err(error);
        }
    };
    let var = value.get("var").cloned().unwrap_or(Value::Null);
    let attachments = var
        .get("attachments")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(parse_attachment).collect())
        .unwrap_or_default();
    Ok(Outcome::Value(MailDetail {
        id: message_id.to_string(),
        subject: text_field(&var, "subject"),
        from: string_list(var.get("from")),
        to: string_list(var.get("to")),
        cc: string_list(var.get("cc")),
        sent_time: text_field_opt(&var, "sentDate"),
        text: text_field_opt(&var, "text"),
        html: text_field_opt(&var, "html"),
        attachments,
    }))
}

fn parse_attachment(raw: &Value) -> Option<MailAttachment> {
    let id = raw.get("id").and_then(Value::as_i64)?;
    Some(MailAttachment {
        id,
        filename: text_field(raw, "filename"),
        content_type: text_field(raw, "contentType"),
        content_length: raw
            .get("contentLength")
            .and_then(Value::as_u64)
            .unwrap_or_default(),
        estimate_size: raw
            .get("estimateSize")
            .and_then(Value::as_u64)
            .unwrap_or_default(),
        content_offset: raw
            .get("contentOffset")
            .and_then(Value::as_u64)
            .unwrap_or_default(),
        encoding: text_field(raw, "encoding"),
    })
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .map(|value| match value {
            Value::Array(list) => list
                .iter()
                .filter_map(Value::as_str)
                .map(|item| item.trim().to_string())
                .filter(|item| !item.is_empty())
                .collect(),
            Value::String(text) => text
                .split(',')
                .map(|item| item.trim().to_string())
                .filter(|item| !item.is_empty())
                .collect(),
            _ => Vec::new(),
        })
        .unwrap_or_default()
}

fn text_field_opt(raw: &Value, key: &str) -> Option<String> {
    let text = text_field(raw, key);
    if text.is_empty() { None } else { Some(text) }
}

fn text_field(raw: &Value, key: &str) -> String {
    raw.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_owned()
}

fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    format!("{}…", text.chars().take(limit).collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_unread_count() {
        let body = r#"{"code":"S_OK","var":[
            {"id":1,"name":"收件箱","stats":{"unreadMessageCount":7}},
            {"id":2,"stats":{"unreadMessageCount":3}}
        ]}"#;
        match parse_unread(body).unwrap() {
            Outcome::Value(count) => assert_eq!(count, 7),
            Outcome::Expired(_) => panic!("不应判定为会话过期"),
        }
    }

    #[test]
    fn parses_messages_and_flags() {
        let body = r#"{"code":"S_OK","total":45,"var":[{
            "id":"abc",
            "from":"\"通知中心\" <notice@example.com>",
            "to":"me@zzu.edu.cn",
            "subject":"选课通知",
            "summary":"  请于本周内完成选课  ",
            "sentDate":"2026-12-10 09:00:00",
            "receivedDate":"2026-12-10 09:00:05",
            "size":2048,
            "flags":{"read":false,"attached":true,"flagged":true}
        }]}"#;
        let page = match parse_messages(body, 1, 20).unwrap() {
            Outcome::Value(page) => page,
            Outcome::Expired(_) => panic!("不应判定为会话过期"),
        };
        assert_eq!(page.total_items, 45);
        assert_eq!(page.total_pages, 3);
        assert_eq!(page.items.len(), 1);
        let message = &page.items[0];
        assert_eq!(message.id, "abc");
        assert_eq!(message.subject, "选课通知");
        assert_eq!(message.summary.as_deref(), Some("请于本周内完成选课"));
        assert!(!message.is_read);
        assert!(message.has_attachment);
        assert!(message.is_flagged);
        assert_eq!(message.size, 2048);
    }

    #[test]
    fn session_expiry_is_reported_not_raised() {
        let body = r#"{"code":"FA_INVALID_SESSION","message":"invalid session"}"#;
        assert!(matches!(parse_unread(body).unwrap(), Outcome::Expired(_)));
        let body = r#"{"result":"error","errorCode":"FA_SECURITY","errorMessage":"blocked"}"#;
        assert!(matches!(
            parse_messages(body, 1, 20).unwrap(),
            Outcome::Expired(_)
        ));
    }

    #[test]
    fn business_error_is_raised() {
        let body = r#"{"code":"FA_INVALID_PARAMETER","message":"bad param"}"#;
        assert!(matches!(parse_unread(body), Err(CasError::Remote(_))));
        assert!(matches!(parse_unread("not json"), Err(CasError::Decode(_))));
    }

    #[test]
    fn parse_detail_reads_body_and_attachments() {
        let raw = r#"{"code":"S_OK","var":{"subject":"实习材料","from":["a@b.c"],"to":["x@y.z"],"sentDate":"2026-09-01 10:00:00","text":"正文","html":"<p>正文</p>","attachments":[{"id":2,"filename":"a.jpg","contentType":"image/jpeg","contentLength":100,"estimateSize":60,"contentOffset":2059,"encoding":"base64"}],"inlineAttachments":[]}}"#;
        let detail = match parse_detail(raw, "1:abc").unwrap() {
            Outcome::Value(detail) => detail,
            Outcome::Expired(error) => panic!("不应过期：{error}"),
        };
        assert_eq!(detail.subject, "实习材料");
        assert_eq!(detail.text.as_deref(), Some("正文"));
        assert_eq!(detail.attachments.len(), 1);
        assert_eq!(detail.attachments[0].filename, "a.jpg");
        assert_eq!(detail.attachments[0].content_offset, 2059);
        assert_eq!(detail.attachments[0].estimate_size, 60);
    }

    #[test]
    fn decode_attachment_handles_base64_with_newlines() {
        use base64::Engine as _;
        let payload = b"hello attachment";
        let encoded = base64::engine::general_purpose::STANDARD.encode(payload);
        let with_newline = format!("{}\r\n{}", &encoded[..8], &encoded[8..]);
        assert_eq!(
            decode_attachment(with_newline.as_bytes(), "base64").unwrap(),
            payload
        );
        assert_eq!(decode_attachment(b"plain", "").unwrap(), b"plain");
    }

    #[test]
    fn parse_detail_marks_expired_session() {
        let raw = r#"{"code":"FA_INVALID_SESSION"}"#;
        let error = match parse_detail(raw, "1:abc") {
            Ok(Outcome::Expired(error)) => error,
            _ => panic!("应识别为会话过期"),
        };
        assert_eq!(error.kind(), "token_expired");
    }

    #[test]
    fn pagination_bounds() {
        assert!(matches!(
            parse_messages(r#"{"code":"S_OK","total":0,"var":[]}"#, 1, 20),
            Ok(Outcome::Value(page)) if page.total_pages == 0
        ));
    }
}

#[cfg(test)]
mod send_tests {
    use super::*;

    fn draft(subject: &str, to: &[&str], body: &str) -> MailDraft {
        MailDraft {
            to: to.iter().map(|item| (*item).to_string()).collect(),
            cc: Vec::new(),
            subject: subject.to_string(),
            body_text: body.to_string(),
            html: false,
        }
    }

    #[test]
    fn rejects_bad_drafts() {
        assert!(draft("主题", &[], "正文").validate().is_err());
        assert!(draft("主题", &["not-a-mail"], "正文").validate().is_err());
        assert!(draft("  ", &["a@b.com"], "正文").validate().is_err());
        assert!(draft("主题", &["a@b.com"], "   ").validate().is_err());
        let long = "x".repeat(MAX_MAIL_SUBJECT_CHARS + 1);
        assert!(draft(&long, &["a@b.com"], "正文").validate().is_err());
    }

    #[test]
    fn accepts_normal_draft_and_builds_body() {
        let item = draft("  成绩单  ", &["a@b.com"], "见附件");
        item.validate().unwrap();
        let summary = item.summary();
        assert_eq!(summary.subject, "成绩单");
        assert_eq!(summary.body_chars, 3);
        assert_eq!(summary.content_type, "text/plain");
        let body = item.body();
        assert_eq!(body["to"], "a@b.com");
        assert_eq!(body["subject"], "成绩单");
        assert_eq!(body["contentType"], "text/plain");
        assert_eq!(body["saveSent"], true);
    }

    #[test]
    fn html_draft_reports_html_content_type() {
        let mut item = draft("主题", &["a@b.com"], "<b>hi</b>");
        item.html = true;
        assert_eq!(item.summary().content_type, "text/html");
        assert_eq!(item.body()["contentType"], "text/html");
    }

    #[test]
    fn parse_send_reads_message_id_and_expiry() {
        let ok = r#"{"code":"S_OK","var":{"mid":"A1B2"}}"#;
        match parse_send(ok).unwrap() {
            Outcome::Value(receipt) => assert_eq!(receipt.message_id.as_deref(), Some("A1B2")),
            Outcome::Expired(_) => panic!("不应判定为会话过期"),
        }
        let empty = r#"{"code":"S_OK"}"#;
        match parse_send(empty).unwrap() {
            Outcome::Value(receipt) => assert!(receipt.message_id.is_none()),
            Outcome::Expired(_) => panic!("不应判定为会话过期"),
        }
        let expired = r#"{"code":"FA_INVALID_SESSION","message":"expired"}"#;
        assert!(matches!(parse_send(expired).unwrap(), Outcome::Expired(_)));
        let failed =
            r#"{"result":"error","errorCode":"FA_ILLEGAL_ARGUMENT","errorMessage":"bad rcpt"}"#;
        assert!(parse_send(failed).is_err());
    }
}
