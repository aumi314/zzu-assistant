//! 郑州大学统一身份认证（CAS）客户端。
//!
//! 负责账号密码登录（RSA 加密）、短信多因素认证（MFA）、设备信任与令牌管理。
//! 令牌策略对齐上游实现：**不后台保活、不用缓存密码隐式重登**（避免挤掉手机端 App 的登录态），
//! 重登须由调用方显式触发。
//!
//! 身份层之外，本 crate 还提供四个业务客户端，都复用同一份 [`CasClient`] 会话：
//! [`EasClient`]（学期、课表、成绩、考试、空教室、培养方案）、[`EcardClient`]（校园卡、电控、
//! 收银台）、[`MailClient`]（收件箱未读数与摘要），以及 [`Service`]（各业务系统的免登录跳转）。

mod calendar;
mod cashier;
mod classroom;
mod crypto;
mod eas;
mod ecard;
mod elect;
mod library;
mod mail;
mod models;
mod plan;
mod portrait;
mod seat;
mod sports;
mod sso;
mod transcript;

pub use calendar::{IcsOptions, timetable_to_ics, timetable_to_ics_with};
pub use cashier::{
    PaymentAction, PaymentChannel, PaymentDevice, PaymentField, RechargeConfig, RechargeOrder,
};
pub use classroom::{
    CatalogNode, Classroom, ClassroomCatalog, ClassroomPage, ClassroomQuery, CourseUnit,
    DEFAULT_CLASSROOM_PAGE_SIZE, MAX_CLASSROOM_PAGE_SIZE, MAX_CLASSROOM_PAGES, RoomOccupation,
};
pub use eas::{CourseSession, EasClient, ExamEntry, GradeEntry, Semester};
pub use ecard::{
    EcardClient, EnergyAccount, EnergyRecharge, PaymentCode, Transaction, TransactionKind,
};
pub use elect::{ElectCourse, ElectOutcome, ElectRound};
pub use library::{
    DEFAULT_LOAN_PAGE_SIZE, LibraryClient, LoanHistoryPage, LoanRecord, MAX_LOAN_PAGE_SIZE,
};
pub use mail::{
    DEFAULT_MAIL_PAGE_SIZE, MAX_MAIL_BODY_CHARS, MAX_MAIL_PAGE_SIZE, MAX_MAIL_SUBJECT_CHARS,
    MailAttachment, MailClient, MailDetail, MailDraft, MailDraftSummary, MailMessage,
    MailMessagePage, MailSendReceipt,
};
pub use models::{MfaStatus, PersonalInfo, SmsChallenge, Tokens};
pub use plan::{PlanCourse, PlanModule, ProgramCompletion, completion_summary};
pub use portrait::Portrait;
pub use seat::{
    SeatArea, SeatBooking, SeatClient, SeatItem, SeatPremises, SeatReservation, SeatSlot,
};
pub use sports::today as sports_today;
pub use sports::{Appointment, BookingResult, SportsClient, Venue, WindowCheck};
pub use sso::{EasApp, Service};
pub use transcript::{CourseGrade, GpaRank, SemesterTranscript, Transcript};

use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use thiserror::Error;
use tokio::sync::Mutex;

use crypto::{rsa_encrypt, rsa_key};

/// CAS 服务根地址。
const CAS_URL: &str = "https://cas.s.zzu.edu.cn";
/// authx 服务根地址（个人信息、设备信任）。
const AUTHX_URL: &str = "https://authx-service.s.zzu.edu.cn";
/// 个人信息接口。
const INFO_URL: &str = "https://authx-service.s.zzu.edu.cn/personal/api/v1/personal/me/user";
/// App 端 UA。
const APP_AGENT: &str = "SWSuperApp/1.1.1()";
/// `user_token` 复用所需的最小剩余秒数（15 分钟）。
const REUSE_MARGIN_SECS: i64 = 900;

/// 认证错误类别，序列化给上层做分支。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthErrorKind {
    /// 账号或密码错误。
    InvalidCredentials,
    /// 需要多因素认证但尚未校验。
    MfaRequired,
    /// 多因素认证状态无效（未发送验证码就校验等）。
    InvalidMfaState,
    /// 短信验证码校验失败。
    MfaVerificationFailed,
    /// 尚未登录或令牌不可用。
    NotAuthenticated,
    /// 令牌已过期。
    TokenExpired,
    /// 其他。
    Unknown,
}

impl AuthErrorKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::InvalidCredentials => "invalid_credentials",
            Self::MfaRequired => "mfa_required",
            Self::InvalidMfaState => "invalid_mfa_state",
            Self::MfaVerificationFailed => "mfa_verification_failed",
            Self::NotAuthenticated => "not_authenticated",
            Self::TokenExpired => "token_expired",
            Self::Unknown => "unknown",
        }
    }
}

/// CAS 相关错误。
#[derive(Debug, Error)]
pub enum CasError {
    /// 输入参数不合法。
    #[error("参数不合法：{0}")]
    InvalidInput(String),
    /// 认证类错误。
    #[error("{message}")]
    Authentication {
        /// 错误类别。
        kind: AuthErrorKind,
        /// 说明。
        message: String,
    },
    /// 网络传输失败。
    #[error("网络请求失败：{0}")]
    Transport(String),
    /// HTTP 状态异常。
    #[error("服务端返回 HTTP 错误：{0}")]
    Http(String),
    /// 响应解析失败。
    #[error("响应解析失败：{0}")]
    Decode(String),
    /// 加解密失败。
    #[error("加解密失败：{0}")]
    Crypto(String),
    /// 业务失败。
    #[error("服务端拒绝：{0}")]
    Remote(String),
    /// 扣款结果未知（响应超时、缺确认字段或解密失败），须先核对余额再决定是否重试。
    #[error("支付结果未知：{0}")]
    PaymentUncertain(String),
}

impl CasError {
    /// 错误类别标识（供结构化输出）。
    pub fn kind(&self) -> &'static str {
        match self {
            Self::InvalidInput(_) => "invalid_input",
            Self::Authentication { kind, .. } => kind.as_str(),
            Self::Transport(_) => "transport_error",
            Self::Http(_) => "http_error",
            Self::Decode(_) => "decode_error",
            Self::Crypto(_) => "crypto_error",
            Self::Remote(_) => "remote_error",
            Self::PaymentUncertain(_) => "payment_uncertain",
        }
    }

    fn auth(kind: AuthErrorKind, message: impl Into<String>) -> Self {
        Self::Authentication {
            kind,
            message: message.into(),
        }
    }
}

#[derive(Default)]
struct MfaState {
    state: String,
    gid: String,
    secure_phone: Option<String>,
    attest_url: String,
    is_sms_sent: bool,
    status: MfaStatus,
}

impl MfaState {
    fn sms_challenge(&self) -> SmsChallenge {
        SmsChallenge {
            secure_phone: self.secure_phone.clone(),
        }
    }
}

struct Session {
    key: Option<rsa::RsaPublicKey>,
    tokens: Option<Tokens>,
    is_logged_in: bool,
    mfa: MfaState,
}

struct Inner {
    http: Client,
    account: String,
    password: String,
    device_id: String,
    session: Mutex<Session>,
}

/// 统一身份认证客户端。克隆共享同一套令牌缓存与登录状态。
#[derive(Clone)]
pub struct CasClient {
    inner: Arc<Inner>,
}

impl CasClient {
    /// 登录账号（学号）。
    #[must_use]
    pub fn account(&self) -> &str {
        &self.inner.account
    }

    /// 使用账号、密码、设备 ID 创建客户端。仅初始化本地状态，不发请求。
    pub fn new(
        account: impl Into<String>,
        password: impl Into<String>,
        device_id: impl Into<String>,
    ) -> Result<Self, CasError> {
        Self::with_http_client(account, password, device_id, default_client()?)
    }

    /// 使用自定义 HTTP 客户端创建。
    pub fn with_http_client(
        account: impl Into<String>,
        password: impl Into<String>,
        device_id: impl Into<String>,
        client: Client,
    ) -> Result<Self, CasError> {
        let device_id = device_id.into();
        if device_id.trim().is_empty() {
            return Err(CasError::InvalidInput("设备 ID 必须包含非空白字符".into()));
        }
        Ok(Self {
            inner: Arc::new(Inner {
                http: client,
                account: account.into(),
                password: password.into(),
                device_id,
                session: Mutex::new(Session {
                    key: None,
                    tokens: None,
                    is_logged_in: false,
                    mfa: MfaState::default(),
                }),
            }),
        })
    }

    /// 返回设备 ID。
    pub fn device_id(&self) -> &str {
        &self.inner.device_id
    }

    /// 预置外部持久化的令牌对；仍须调用 [`Self::login`] 激活。
    pub async fn set_tokens(&self, tokens: Tokens) -> Result<(), CasError> {
        tokens.validate()?;
        let mut session = self.inner.session.lock().await;
        session.tokens = Some(tokens);
        session.is_logged_in = false;
        session.mfa = MfaState::default();
        Ok(())
    }

    /// 返回当前缓存的令牌副本。
    pub async fn tokens(&self) -> Option<Tokens> {
        self.inner.session.lock().await.tokens.clone()
    }

    /// 是否已登录。
    pub async fn is_logged_in(&self) -> bool {
        self.inner.session.lock().await.is_logged_in
    }

    /// 登录。若缓存的令牌仍可复用（user_token 剩 >15min 且 refresh 未过期）则直接复用。
    pub async fn login(&self) -> Result<(), CasError> {
        let mut session = self.inner.session.lock().await;
        self.login_session(&mut session).await
    }

    /// 丢弃缓存令牌与 MFA 状态，强制密码重登。
    pub async fn reauthenticate(&self) -> Result<(), CasError> {
        let mut session = self.inner.session.lock().await;
        session.tokens = None;
        session.mfa = MfaState::default();
        self.login_session(&mut session).await
    }

    /// 获取可用的 `user_token`。不发网络请求，也不用密码重登。
    pub async fn user_token(&self) -> Result<String, CasError> {
        let session = self.inner.session.lock().await;
        if !session.is_logged_in {
            return Err(CasError::auth(AuthErrorKind::NotAuthenticated, "尚未登录"));
        }
        let tokens = session
            .tokens
            .as_ref()
            .ok_or_else(|| CasError::auth(AuthErrorKind::NotAuthenticated, "尚未登录"))?;
        if !tokens.is_reusable() {
            return Err(CasError::auth(
                AuthErrorKind::TokenExpired,
                "Token 已过期或即将过期",
            ));
        }
        Ok(tokens.user_token.clone())
    }

    async fn login_session(&self, session: &mut Session) -> Result<(), CasError> {
        if session.tokens.as_ref().is_some_and(Tokens::is_reusable) {
            session.is_logged_in = true;
            return Ok(());
        }
        session.is_logged_in = false;
        if session.mfa.state.is_empty() {
            self.detect_mfa_session(session).await?;
        }
        if session.mfa.status.is_required && !session.mfa.status.is_verified {
            return Err(CasError::auth(
                AuthErrorKind::MfaRequired,
                "需要短信多因素认证",
            ));
        }
        let key = self.public_key(session).await?;
        let username = rsa_encrypt(&key, &self.inner.account)?;
        let password = rsa_encrypt(&key, &self.inner.password)?;
        let mfa_state = session.mfa.state.clone();
        let query = [
            ("username", username.as_str()),
            ("password", password.as_str()),
            ("appId", "com.supwisdom.zzu"),
            ("osType", "android"),
            ("geo", ""),
            ("deviceId", self.inner.device_id.as_str()),
            ("clientId", ""),
            ("mfaState", mfa_state.as_str()),
        ];
        let request = self
            .inner
            .http
            .post(format!("{CAS_URL}/token/password/passwordLogin"))
            .header("User-Agent", APP_AGENT)
            .query(&query);
        let (value, status) = self
            .send_json(request, false)
            .await
            .inspect_err(|_| session.mfa = MfaState::default())?;
        let tokens = match parse_data::<RawTokens>(&value, status) {
            Ok(raw) => Tokens::from(raw),
            Err(error) => {
                session.mfa = MfaState::default();
                return Err(password_login_error(error, &value, status));
            }
        };
        if let Err(error) = tokens.validate() {
            session.mfa = MfaState::default();
            return Err(error);
        }
        session.tokens = Some(tokens);
        session.is_logged_in = true;
        session.mfa = MfaState::default();
        Ok(())
    }

    async fn public_key(&self, session: &mut Session) -> Result<rsa::RsaPublicKey, CasError> {
        if session.key.is_none() {
            let request = self
                .inner
                .http
                .get(format!("{CAS_URL}/token/jwt/publicKey"))
                .header("User-Agent", "okhttp/3.12.1");
            let (_, body) = self.send_text(request).await?;
            session.key = Some(rsa_key(&body)?);
        }
        session
            .key
            .clone()
            .ok_or_else(|| CasError::Crypto("认证公钥不存在".into()))
    }

    /// 探测当前账号与设备是否需要 MFA，更新内部状态。
    pub async fn detect_mfa(&self) -> Result<MfaStatus, CasError> {
        let mut session = self.inner.session.lock().await;
        self.detect_mfa_session(&mut session).await?;
        Ok(session.mfa.status)
    }

    async fn detect_mfa_session(&self, session: &mut Session) -> Result<(), CasError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Detection {
            state: String,
            need: bool,
            #[serde(default)]
            mfa_type_secure_phone: bool,
        }
        session.mfa = MfaState::default();
        let key = self.public_key(session).await?;
        let username = rsa_encrypt(&key, &self.inner.account)?;
        let password = rsa_encrypt(&key, &self.inner.password)?;
        let request = self
            .inner
            .http
            .post(format!("{CAS_URL}/token/mfa/detect"))
            .header("User-Agent", APP_AGENT)
            .query(&[
                ("username", username.as_str()),
                ("password", password.as_str()),
                ("deviceId", self.inner.device_id.as_str()),
            ]);
        let (value, status) = self.send_json(request, false).await?;
        let detection: Detection = parse_data(&value, status)?;
        if detection.state.is_empty() {
            return Err(CasError::Decode("MFA state 为空".into()));
        }
        session.mfa.state = detection.state;
        session.mfa.status.is_required = detection.need;
        session.mfa.status.can_use_sms = detection.mfa_type_secure_phone;
        Ok(())
    }

    /// 初始化短信 MFA 会话，返回脱敏安全手机号（不发送短信）。
    pub async fn prepare_sms(&self) -> Result<SmsChallenge, CasError> {
        let mut session = self.inner.session.lock().await;
        self.prepare_sms_session(&mut session).await
    }

    async fn prepare_sms_session(&self, session: &mut Session) -> Result<SmsChallenge, CasError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Initialization {
            gid: String,
            #[serde(default)]
            secure_phone: Option<String>,
            #[serde(default)]
            attest_server_url: Option<String>,
        }
        if session.mfa.state.is_empty() {
            self.detect_mfa_session(session).await?;
        }
        if !session.mfa.status.is_required || !session.mfa.status.can_use_sms {
            return Err(CasError::auth(
                AuthErrorKind::InvalidMfaState,
                "当前会话不支持或不需要短信 MFA",
            ));
        }
        if !session.mfa.gid.is_empty() {
            return Ok(session.mfa.sms_challenge());
        }
        let request = self
            .inner
            .http
            .get(format!("{CAS_URL}/token/mfa/initByType/securephone"))
            .header("User-Agent", APP_AGENT)
            .query(&[("state", session.mfa.state.as_str())]);
        let (value, status) = self.send_json(request, false).await?;
        let initialized: Initialization = parse_data(&value, status)?;
        if initialized.gid.trim().is_empty() {
            session.mfa = MfaState::default();
            return Err(CasError::Decode("MFA gid 为空".into()));
        }
        session.mfa.gid = initialized.gid;
        session.mfa.secure_phone = initialized
            .secure_phone
            .map(|phone| phone.trim().to_owned())
            .filter(|phone| !phone.is_empty());
        session.mfa.attest_url = initialized
            .attest_server_url
            .map(|url| url.trim().to_owned())
            .filter(|url| !url.is_empty())
            .unwrap_or_else(|| format!("{CAS_URL}/attest"));
        Ok(session.mfa.sms_challenge())
    }

    /// 请求服务端发送短信验证码。
    pub async fn send_sms(&self) -> Result<SmsChallenge, CasError> {
        let mut session = self.inner.session.lock().await;
        let challenge = self.prepare_sms_session(&mut session).await?;
        let url = format!(
            "{}/api/guard/securephone/send",
            session.mfa.attest_url.trim_end_matches('/')
        );
        let gid = session.mfa.gid.clone();
        let request = self
            .inner
            .http
            .post(url)
            .header("User-Agent", APP_AGENT)
            .json(&json!({ "gid": gid }));
        let (value, status) = self.send_json(request, false).await?;
        check_status(&value, status)?;
        session.mfa.is_sms_sent = true;
        session.mfa.status.is_verified = false;
        Ok(challenge)
    }

    /// 校验短信验证码；通过后需再调用 [`Self::login`]。
    pub async fn verify_sms(&self, code: &str) -> Result<(), CasError> {
        #[derive(Deserialize)]
        struct Verification {
            status: i64,
        }
        if code.is_empty() {
            return Err(CasError::InvalidInput("短信验证码不能为空".into()));
        }
        let mut session = self.inner.session.lock().await;
        if session.mfa.gid.is_empty() || !session.mfa.is_sms_sent {
            return Err(CasError::auth(
                AuthErrorKind::InvalidMfaState,
                "请先发送短信验证码",
            ));
        }
        session.mfa.status.is_verified = false;
        let url = format!(
            "{}/api/guard/securephone/valid",
            session.mfa.attest_url.trim_end_matches('/')
        );
        let gid = session.mfa.gid.clone();
        let request = self
            .inner
            .http
            .post(url)
            .header("User-Agent", APP_AGENT)
            .json(&json!({ "gid": gid, "code": code }));
        let result = self.send_json(request, false).await;
        let (value, status) = match result {
            Ok(pair) => pair,
            Err(error) => {
                if matches!(error, CasError::Http(_)) {
                    session.mfa = MfaState::default();
                }
                return Err(error);
            }
        };
        let verification: Verification = match parse_data(&value, status) {
            Ok(verification) => verification,
            Err(error) => {
                if matches!(error, CasError::Remote(_)) {
                    session.mfa = MfaState::default();
                }
                return Err(error);
            }
        };
        if verification.status != 2 {
            return Err(CasError::auth(
                AuthErrorKind::MfaVerificationFailed,
                "短信验证码校验失败",
            ));
        }
        session.mfa.status.is_verified = true;
        Ok(())
    }

    /// 设置指定设备的信任状态（受信任设备登录免 MFA）。
    pub async fn set_device_trust(
        &self,
        device_id: &str,
        is_trusted: bool,
    ) -> Result<(), CasError> {
        let device_id = device_id.trim();
        if device_id.is_empty() {
            return Err(CasError::InvalidInput("设备标识不能为空".into()));
        }
        let token = self.user_token().await?;
        let request = self
            .inner
            .http
            .put(format!(
                "{AUTHX_URL}/personal/api/v1/personal/user/accountUsedAgent/trustUsedAgent"
            ))
            .header("X-Id-Token", token)
            .json(&json!({ "agentId": device_id, "agentTrust": is_trusted }));
        let (value, status) = self.send_json(request, false).await?;
        check_status(&value, status)?;
        match value.get("acknowleged").and_then(Value::as_bool) {
            Some(true) => Ok(()),
            Some(false) => Err(CasError::Remote(message_of(&value))),
            None => Err(CasError::Decode(
                "设备信任响应缺少有效的 acknowleged 字段".into(),
            )),
        }
    }

    /// 查询个人信息。
    pub async fn user_info(&self) -> Result<PersonalInfo, CasError> {
        let token = self.user_token().await?;
        let request = self.inner.http.get(INFO_URL).header("X-Id-Token", token);
        let (value, status) = self.send_json(request, false).await?;
        parse_user_info(&value, status)
    }

    /// 注销本地会话（清理令牌与 MFA 状态）。
    pub async fn logout(&self) {
        let mut session = self.inner.session.lock().await;
        session.tokens = None;
        session.mfa = MfaState::default();
        session.is_logged_in = false;
    }

    /// 发送请求并解析 JSON；`allow_redirect` 时不跟随重定向。
    async fn send_json(
        &self,
        request: reqwest::RequestBuilder,
        _allow_redirect: bool,
    ) -> Result<(Value, u16), CasError> {
        let response = request
            .send()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        let status = response.status().as_u16();
        let bytes = response
            .bytes()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        let value: Value = serde_json::from_slice(&bytes).map_err(|error| {
            CasError::Decode(format!(
                "HTTP {status}：{error}；body={}",
                String::from_utf8_lossy(&bytes[..bytes.len().min(256)])
            ))
        })?;
        Ok((value, status))
    }

    async fn send_text(&self, request: reqwest::RequestBuilder) -> Result<(u16, String), CasError> {
        let response = request
            .send()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        let status = response.status().as_u16();
        if !response.status().is_success() {
            return Err(CasError::Http(format!("HTTP {status}")));
        }
        let body = response
            .text()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        Ok((status, body))
    }
}

fn default_client() -> Result<Client, CasError> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|error| CasError::Transport(error.to_string()))
}

/// 解析 `{code, data}` 结构：status 非 2xx 或 code!=0 视为业务错误，否则取 `data`。
fn parse_data<T: for<'de> Deserialize<'de>>(value: &Value, status: u16) -> Result<T, CasError> {
    if !(200..300).contains(&status) {
        return Err(CasError::Remote(format!(
            "HTTP {status}：{}",
            message_of(value)
        )));
    }
    if let Some(code) = value.get("code").and_then(Value::as_i64)
        && code != 0
    {
        return Err(CasError::Remote(message_of(value)));
    }
    let data = value
        .get("data")
        .ok_or_else(|| CasError::Decode("响应缺少 data 字段".into()))?;
    serde_json::from_value(data.clone()).map_err(|error| CasError::Decode(error.to_string()))
}

fn check_status(value: &Value, status: u16) -> Result<(), CasError> {
    if !(200..300).contains(&status) {
        return Err(CasError::Remote(format!(
            "HTTP {status}：{}",
            message_of(value)
        )));
    }
    if let Some(code) = value.get("code").and_then(Value::as_i64)
        && code != 0
    {
        return Err(CasError::Remote(message_of(value)));
    }
    Ok(())
}

fn message_of(value: &Value) -> String {
    value
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| value.get("msg").and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_else(|| "未知错误".into())
}

/// 401 + `{"message":"Bad credentials"}` 判定为账号密码错误。
fn password_login_error(error: CasError, value: &Value, status: u16) -> CasError {
    if status == 401 && value.get("message").and_then(Value::as_str) == Some("Bad credentials") {
        CasError::auth(AuthErrorKind::InvalidCredentials, "账号或密码错误")
    } else {
        match error {
            CasError::Remote(message) => {
                CasError::auth(AuthErrorKind::Unknown, format!("登录失败：{message}"))
            }
            other => CasError::auth(AuthErrorKind::Unknown, other.to_string()),
        }
    }
}

fn parse_user_info(value: &Value, status: u16) -> Result<PersonalInfo, CasError> {
    #[derive(Deserialize)]
    struct User {
        attributes: Attributes,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Attributes {
        user_uid: String,
        user_name: String,
        identity_type_name: String,
        identity_type_id: String,
        organization_name: String,
        organization_id: String,
    }
    let user: User = parse_data(value, status)?;
    Ok(PersonalInfo {
        uid: user.attributes.user_uid,
        name: user.attributes.user_name,
        identity_type_name: user.attributes.identity_type_name,
        identity_type_id: user.attributes.identity_type_id,
        organization_name: user.attributes.organization_name,
        organization_id: user.attributes.organization_id,
    })
}

/// 登录接口原始令牌字段。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTokens {
    #[serde(alias = "userToken")]
    id_token: String,
    refresh_token: String,
}

impl From<RawTokens> for Tokens {
    fn from(raw: RawTokens) -> Self {
        Self {
            user_token: raw.id_token,
            refresh_token: raw.refresh_token,
        }
    }
}

/// 供测试注入自定义基址。
#[doc(hidden)]
/// 学校所在时区（UTC+8）的今天，`YYYY-MM-DD`。
#[must_use]
pub fn today() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default() as i64
        + 8 * 3600;
    let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
    format!("{year:04}-{month:02}-{day:02}")
}

/// 明天的日期（UTC+8，`YYYY-MM-DD`）。
pub fn tomorrow() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default() as i64
        + 8 * 3600;
    let (year, month, day) = civil_from_days(seconds.div_euclid(86_400) + 1);
    format!("{year:04}-{month:02}-{day:02}")
}

/// 用户状态目录：`$XDG_STATE_HOME`，否则 `$HOME/.local/state`；Windows 上 `HOME` 缺省时用 `%USERPROFILE%\.local\state`。
///
/// 会话存档、体育场馆令牌缓存等文件都放在其下的 `zzu-campus/` 子目录里。
#[must_use]
pub fn state_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .filter(|value| !value.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| std::path::PathBuf::from(home).join(".local/state"))
        })
        .or_else(default_state_dir)
}

/// Windows 的 `cmd`/PowerShell 默认不设 `HOME`，用 `%USERPROFILE%` 兜底；其它平台没有额外兜底。
#[cfg(windows)]
fn default_state_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("USERPROFILE")
        .filter(|value| !value.is_empty())
        .map(|home| std::path::PathBuf::from(home).join(".local/state"))
}

#[cfg(not(windows))]
fn default_state_dir() -> Option<std::path::PathBuf> {
    None
}

/// 公历日期换算（Howard Hinnant 的 `civil_from_days`）。
pub(crate) fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod date_tests {
    use super::civil_from_days;

    #[test]
    fn civil_from_days_matches_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(20_798), (2026, 12, 11));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
    }

    #[test]
    fn today_looks_like_an_iso_date() {
        let today = super::today();
        assert_eq!(today.len(), 10);
        assert_eq!(&today[4..5], "-");
        assert_eq!(&today[7..8], "-");
    }
}

pub fn __test_urls() -> (&'static str, &'static str) {
    (CAS_URL, AUTHX_URL)
}

#[cfg(test)]
mod tests;
