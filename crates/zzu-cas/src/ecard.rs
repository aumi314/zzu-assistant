//! 校园卡与宿舍电控客户端（对齐 libzzu / sm-crypto 前端协议）。
//!
//! 共享 [`CasClient`] 的统一身份认证会话：用 CAS 的 `user_token` 换取校园卡
//! `access_token`（有效期 45 分钟，超时自动换新），再调用余额、位置目录、电费账户、
//! 账单流水、在线校园码与电费充值接口。SM2 加密 SM4 会话密钥、SM4 解密业务响应。
//!
//! 写操作（电费充值扣款）一律要求显式支付密码与一次性交易号，扣款结果未知时返回
//! [`CasError::PaymentUncertain`]，调用方必须先核对余额或账单再决定是否重试。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::crypto::{random_sm4_key, sm2_encrypt, sm4_decrypt};
use crate::{CasClient, CasError};

/// 校园卡服务根地址。
pub(crate) const ECARD_URL: &str = "https://ecard.v.zzu.edu.cn/server";
/// 校园卡会话最长复用秒数（45 分钟）。
const SESSION_MAX_AGE_SECONDS: i64 = 45 * 60;
/// 电费页面默认的 `appId`。
const ELECTRIC_APP_ID: &str = "electric";
/// 在线校园码默认刷新秒数（服务端未给出配置时）。
const DEFAULT_QR_REFRESH_SECONDS: u32 = 60;
/// 账单默认分页大小。
const DEFAULT_PAGE_SIZE: u32 = 30;

/// 校园卡账单交易类别。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransactionKind {
    /// 消费扣款（食堂、商超、电控购电等）。
    Consumption,
    /// 充值入账。
    Recharge,
    /// 补助发放。
    Subsidy,
}

impl TransactionKind {
    const fn upstream_code(self) -> &'static str {
        match self {
            Self::Consumption => "1",
            Self::Recharge => "2",
            Self::Subsidy => "3",
        }
    }
}

/// 单笔账单流水。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transaction {
    /// 交易流水号。
    pub id: String,
    /// 交易时间（`YYYY-MM-DD HH:MM:SS`，`Asia/Shanghai`）。
    pub time: String,
    /// 交易金额（元，消费为负、充值为正）。
    pub amount: f64,
    /// 商户或入账渠道名称。
    pub merchant_name: String,
    /// 交易摘要。
    pub summary: String,
    /// 是否为退款记录。
    pub is_refund: bool,
}

/// 在线校园码（动态付款码）。
///
/// `code` 是实时支付凭据，`Debug` 实现已隐藏，切勿写入日志。
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentCode {
    /// 生成二维码用的原始字符串（含支付凭据）。
    pub code: String,
    /// 生成时刻的卡余额（元）。
    pub balance: f64,
    /// 服务端建议的刷新间隔（秒）。
    pub refresh_seconds: u32,
}

impl std::fmt::Debug for PaymentCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PaymentCode")
            .field("balance", &self.balance)
            .field("refresh_seconds", &self.refresh_seconds)
            .finish_non_exhaustive()
    }
}

/// 电费充值结果。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnergyRecharge {
    /// 充值的房间号。
    pub room: String,
    /// 充值金额（元）。
    pub amount: f64,
}

/// HTTP 方法封装结果：统一携带「值 + 原始 JSON 响应」。
#[derive(Clone, Debug)]
pub(crate) struct JsonOutcome {
    pub(crate) body: Value,
}

/// 校园卡会话缓存。
#[derive(Clone, Debug)]
struct Session {
    access_token: String,
    cas_token: String,
    obtained_at: i64,
}

impl Session {
    fn is_current(&self, cas_token: &str) -> bool {
        self.cas_token == cas_token && now_seconds() - self.obtained_at < SESSION_MAX_AGE_SECONDS
    }
}

/// 电控账户详情快照。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnergyAccount {
    /// 房间号（`area-building--level-room`）。
    pub room: String,
    /// 房间完整名称（可能为 `None`）。
    #[serde(default)]
    pub room_name: Option<String>,
    /// 剩余电量（度 / kWh）。
    pub remaining_energy: f64,
    /// 电价单价（元/度）。
    #[serde(default)]
    pub unit_price: Option<f64>,
    /// 按金额计费时的电费余额（元）。
    #[serde(default)]
    pub electricity_balance: Option<f64>,
    /// 校园卡余额快照（元）。
    #[serde(default)]
    pub card_balance: Option<f64>,
    /// 表计运行状态描述。
    #[serde(default)]
    pub status: Option<String>,
}

/// 缓存的默认房间：房间号与可选的房间名。
type DefaultRoomCell = Arc<Mutex<Option<(String, Option<String>)>>>;

/// 校园卡 / 电控客户端。
#[derive(Clone)]
pub struct EcardClient {
    cas: CasClient,
    http: reqwest::Client,
    session: Arc<Mutex<Option<Session>>>,
    default_room: DefaultRoomCell,
}

fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn default_http() -> Result<reqwest::Client, CasError> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(4))
        .timeout(std::time::Duration::from_secs(10))
        .pool_max_idle_per_host(0)
        .build()
        .map_err(|e| CasError::Transport(format!("构建 HTTP 客户端失败：{e}")))
}

impl EcardClient {
    /// 用共享的 [`CasClient`] 创建客户端（仅初始化，不登录）。
    pub fn new(cas: CasClient) -> Result<Self, CasError> {
        Ok(Self {
            cas,
            http: default_http()?,
            session: Arc::new(Mutex::new(None)),
            default_room: Arc::new(Mutex::new(None)),
        })
    }

    /// 是否已建立校园卡会话。
    pub async fn is_logged_in(&self) -> bool {
        self.session.lock().await.is_some()
    }

    /// 清除本地缓存的校园卡会话（不影响底层 CAS）。
    pub async fn logout(&self) {
        *self.session.lock().await = None;
        *self.default_room.lock().await = None;
    }

    /// 换取校园卡 `access_token` 并建立会话。
    pub async fn login(&self) -> Result<(), CasError> {
        *self.session.lock().await = None;
        let cas_token = self.cas.user_token().await?;
        let session = self.fetch_session(cas_token).await?;
        *self.session.lock().await = Some(session);
        Ok(())
    }

    pub(crate) async fn access_token(&self) -> Result<String, CasError> {
        let cas_token = self.cas.user_token().await?;
        if let Some(existing) = self.session.lock().await.as_ref()
            && existing.is_current(&cas_token)
        {
            return Ok(existing.access_token.clone());
        }
        let session = self.fetch_session(cas_token).await?;
        let token = session.access_token.clone();
        *self.session.lock().await = Some(session);
        Ok(token)
    }

    async fn fetch_session(&self, cas_token: String) -> Result<Session, CasError> {
        // 1) 单点登录：带 token 请求 /auth/host/open，捕获 302 的 tid。
        let url = format!("{ECARD_URL}/auth/host/open");
        let response = self
            .http
            .get(&url)
            .query(&[("host", "11"), ("org", "2"), ("token", cas_token.as_str())])
            .send()
            .await
            .map_err(|e| CasError::Transport(format!("校园卡 SSO 请求失败：{e}")))?;
        let base = response.url().clone();
        let location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| CasError::Decode("校园卡响应缺少 Location".into()))?;
        let redirect = base
            .join(location)
            .map_err(|e| CasError::Decode(format!("校园卡重定向 URL 无效：{e}")))?;
        let tid = redirect
            .query_pairs()
            .find(|(k, _)| k == "tid")
            .map(|(_, v)| v.into_owned())
            .filter(|t| !t.is_empty())
            .ok_or_else(|| CasError::Decode("校园卡重定向缺少 tid".into()))?;

        // 2) 用 tid 换 access_token。
        let outcome = self
            .post_json(
                &format!("{ECARD_URL}/auth/getToken"),
                None,
                &json!({ "tid": tid }),
            )
            .await?;
        let value = self.ecard_data(&outcome)?;
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct TokenData {
            access_token: String,
            #[allow(dead_code)]
            refresh_token: String,
        }
        let tokens: TokenData = serde_json::from_value(value)
            .map_err(|e| CasError::Decode(format!("校园卡 Token 解析失败：{e}")))?;
        if tokens.access_token.is_empty() {
            return Err(CasError::Decode("校园卡 access_token 为空".into()));
        }
        Ok(Session {
            access_token: tokens.access_token,
            cas_token,
            obtained_at: now_seconds(),
        })
    }

    /// POST 一个 JSON 请求，返回 `{body}`。
    pub(crate) async fn post_json(
        &self,
        url: &str,
        auth: Option<&str>,
        body: &Value,
    ) -> Result<JsonOutcome, CasError> {
        let mut req = self.http.post(url).json(body);
        if let Some(token) = auth {
            req = req.header("Authorization", token);
        }
        let response = req
            .send()
            .await
            .map_err(|e| CasError::Transport(format!("校园卡请求失败：{e}")))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|e| CasError::Transport(format!("校园卡响应读取失败：{e}")))?;
        if !status.is_success() {
            return Err(CasError::Http(format!(
                "校园卡 HTTP {status}：{}",
                text.chars().take(200).collect::<String>()
            )));
        }
        let body: Value = serde_json::from_str(&text)
            .map_err(|e| CasError::Decode(format!("校园卡响应非 JSON：{e}")))?;
        Ok(JsonOutcome { body })
    }

    /// POST 一个带一次性交易号的 JSON 请求（扣款接口）。
    pub(crate) async fn post_with_transaction(
        &self,
        url: &str,
        token: &str,
        transaction_id: &str,
        body: &Value,
    ) -> Result<JsonOutcome, CasError> {
        let response = self
            .http
            .post(url)
            .header("Authorization", token)
            .header("transactionId", transaction_id)
            .json(body)
            .send()
            .await
            .map_err(|e| CasError::Transport(format!("校园卡请求失败：{e}")))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|e| CasError::Transport(format!("校园卡响应读取失败：{e}")))?;
        if !status.is_success() {
            return Err(CasError::Http(format!(
                "校园卡 HTTP {status}：{}",
                text.chars().take(200).collect::<String>()
            )));
        }
        let body: Value = serde_json::from_str(&text)
            .map_err(|e| CasError::Decode(format!("校园卡响应非 JSON：{e}")))?;
        Ok(JsonOutcome { body })
    }

    /// 校园卡信封：`success=true` 取 `resultData`；`success=false` 报远端错误；缺字段报解码错误。
    pub(crate) fn ecard_data(&self, outcome: &JsonOutcome) -> Result<Value, CasError> {
        match outcome.body.get("success").and_then(Value::as_bool) {
            Some(true) => outcome
                .body
                .get("resultData")
                .cloned()
                .ok_or_else(|| CasError::Decode("校园卡响应缺少 resultData".into())),
            Some(false) => {
                let code = outcome
                    .body
                    .get("code")
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                let message = outcome
                    .body
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("校园卡远端返回失败");
                Err(CasError::Remote(format!("{message}（code={code}）")))
            }
            None => Err(CasError::Decode("校园卡响应缺少 success 字段".into())),
        }
    }

    /// 请求一次性加密配置（SM2 临时公钥 + id）。
    async fn encryption(&self, token: &str) -> Result<(String, String), CasError> {
        let outcome = self
            .post_json(
                &format!("{ECARD_URL}/auth/getEncrypt"),
                Some(token),
                &json!({ "protocolVersion": 2 }),
            )
            .await?;
        let value = self.ecard_data(&outcome)?;
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Encryption {
            id: Value,
            public_key: String,
        }
        let encryption: Encryption = serde_json::from_value(value)
            .map_err(|e| CasError::Decode(format!("加密配置解析失败：{e}")))?;
        let id = match &encryption.id {
            Value::String(s) if !s.is_empty() => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => return Err(CasError::Decode("加密配置缺少有效 id".into())),
        };
        Ok((id, encryption.public_key))
    }

    /// 查询校园卡余额（元）。
    pub async fn balance(&self) -> Result<f64, CasError> {
        let token = self.access_token().await?;
        let (encrypt_id, public_key) = self.encryption(&token).await?;
        let sm4_key = random_sm4_key();
        let encrypted_sm4_key = sm2_encrypt(&public_key, sm4_key.as_bytes())?;
        let req = self
            .http
            .post(format!("{ECARD_URL}/user/info"))
            .header("Authorization", &token)
            .header("X-Encrypt-Id", &encrypt_id)
            .header("X-Sm4-Key", &encrypted_sm4_key)
            .header("Content-Type", "application/json")
            .body("{}");
        let response = req
            .send()
            .await
            .map_err(|e| CasError::Transport(format!("余额请求失败：{e}")))?;
        let text = response
            .text()
            .await
            .map_err(|e| CasError::Transport(format!("余额响应读取失败：{e}")))?;
        let body: Value = serde_json::from_str(&text)
            .map_err(|e| CasError::Decode(format!("余额响应非 JSON：{e}")))?;
        // 先解密（若 success!=true 且 data 非空）。
        let decrypted = decrypt_response(&body, &sm4_key)?;
        let outcome = JsonOutcome { body: decrypted };
        let value = self.ecard_data(&outcome)?;
        let user = value
            .get("user")
            .ok_or_else(|| CasError::Decode("校园卡用户信息缺少 user".into()))?;
        parse_number(user.get("balance").unwrap_or(&Value::Null), "balance")
    }

    /// 按上级位置编码逐级检索电控位置目录，返回 `id -> 名称`。
    ///
    /// `parent` 支持 `""`（区域）/`"area"`/`"area-building"`/`"area-building--level"`。
    pub async fn locations(&self, parent: &str) -> Result<BTreeMap<String, String>, CasError> {
        let body = location_query(parent)?;
        let token = self.access_token().await?;
        let outcome = self
            .post_json(
                &format!("{ECARD_URL}/utilities/location"),
                Some(&token),
                &body,
            )
            .await?;
        let value = self.ecard_data(&outcome)?;
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Locations {
            #[serde(default)]
            location_list: Vec<Location>,
        }
        #[derive(Deserialize)]
        struct Location {
            id: String,
            name: String,
        }
        let locations: Locations = serde_json::from_value(value)
            .map_err(|e| CasError::Decode(format!("位置目录解析失败：{e}")))?;
        Ok(locations
            .location_list
            .into_iter()
            .map(|l| (l.id, l.name))
            .collect())
    }

    async fn resolve_default_room(&self) -> Result<(String, Option<String>), CasError> {
        if let Some(cached) = self.default_room.lock().await.clone() {
            return Ok(cached);
        }
        let token = self.access_token().await?;
        let outcome = self
            .post_json(
                &format!("{ECARD_URL}/utilities/config"),
                Some(&token),
                &json!({ "utilityType": "electric", "appId": ELECTRIC_APP_ID }),
            )
            .await?;
        let value = self.ecard_data(&outcome)?;
        #[derive(Deserialize)]
        struct Config {
            location: Location,
        }
        #[derive(Deserialize)]
        struct Location {
            room: String,
            #[serde(default, rename = "bigAreaName")]
            big_area: String,
            #[serde(default, rename = "areaName")]
            area: String,
            #[serde(default, rename = "subAreaName")]
            sub_area: String,
            #[serde(default, rename = "buildingName")]
            building: String,
            #[serde(default, rename = "unitName")]
            unit: String,
            #[serde(default, rename = "levelName")]
            level: String,
            #[serde(default, rename = "roomName")]
            label: String,
        }
        let config: Config = serde_json::from_value(value)
            .map_err(|e| CasError::Decode(format!("默认房间解析失败：{e}")))?;
        let loc = config.location;
        let joined: String = [
            &loc.big_area,
            &loc.area,
            &loc.sub_area,
            &loc.building,
            &loc.unit,
            &loc.level,
            &loc.label,
        ]
        .into_iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
        let name = (!joined.is_empty()).then_some(joined);
        let resolved = (loc.room, name);
        *self.default_room.lock().await = Some(resolved.clone());
        Ok(resolved)
    }

    /// 查询电控账户详情（`room` 为 `None` 时取默认房间）。
    pub async fn energy_account(&self, room: Option<&str>) -> Result<EnergyAccount, CasError> {
        let (target_room, room_name, token) = if let Some(room) = room {
            let token = self.access_token().await?;
            let room_name = self
                .default_room
                .lock()
                .await
                .as_ref()
                .filter(|(r, _)| r == room)
                .and_then(|(_, n)| n.clone());
            (room.to_string(), room_name, token)
        } else {
            let (r, n) = self.resolve_default_room().await?;
            let token = self.access_token().await?;
            (r, n, token)
        };
        let body = room_location(&target_room)?;
        let outcome = self
            .post_json(
                &format!("{ECARD_URL}/utilities/account"),
                Some(&token),
                &body,
            )
            .await?;
        self.parse_energy_account(&outcome, target_room, room_name)
    }

    fn parse_energy_account(
        &self,
        outcome: &JsonOutcome,
        room: String,
        room_name: Option<String>,
    ) -> Result<EnergyAccount, CasError> {
        let value = self.ecard_data(outcome)?;
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct RawEnergyAccount {
            #[serde(default)]
            balance: Value,
            #[serde(default)]
            utility_status_name: Option<String>,
            template_list: Vec<RawTemplateItem>,
        }
        #[derive(Deserialize)]
        struct RawTemplateItem {
            code: String,
            #[serde(default)]
            value: Value,
        }
        let raw: RawEnergyAccount = serde_json::from_value(value)
            .map_err(|e| CasError::Decode(format!("电费账户解析失败：{e}")))?;
        let template = |code: &str| -> Option<&Value> {
            raw.template_list
                .iter()
                .find(|item| item.code == code)
                .map(|item| &item.value)
        };
        let quantity =
            template("quantity").ok_or_else(|| CasError::Decode("电费账户缺少 quantity".into()))?;
        let remaining_energy = parse_number(quantity, "quantity")?;
        let unit_price = match template("price") {
            Some(v) => Some(parse_number(v, "price")?),
            None => None,
        };
        let electricity_balance = match template("balance") {
            Some(v) => Some(parse_number(v, "balance")?),
            None => None,
        };
        let card_balance = match parse_optional_number(&raw.balance) {
            Some(v) => Some(v),
            None => match template("ykt_balance") {
                Some(v) => Some(parse_number(v, "ykt_balance")?),
                None => None,
            },
        };
        let status = raw
            .utility_status_name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Ok(EnergyAccount {
            room,
            room_name,
            remaining_energy,
            unit_price,
            electricity_balance,
            card_balance,
            status,
        })
    }

    /// 申请扣款接口请求头 `transactionId` 所需的一次性交易号。
    pub(crate) async fn transaction_id(&self, token: &str) -> Result<String, CasError> {
        let datetime = now_shanghai("%F %T");
        let outcome = self
            .post_json(
                &format!("{ECARD_URL}/consume/transaction"),
                Some(token),
                &json!({ "datetime": datetime }),
            )
            .await?;
        let value = self.ecard_data(&outcome)?;
        let id = value
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .ok_or_else(|| CasError::Decode("扣款交易号为空".into()))?;
        Ok(id)
    }

    /// 用校园卡支付密码从卡余额扣款，为宿舍房间充值电费。
    ///
    /// `amount` 必须大于 0 且小数位不超过 2 位；`payment_password` 为校园卡支付密码（6 位数字）。
    /// 提交前申请一次性交易号与临时 SM2 公钥，用公钥加密支付参数与本地随机 SM4 密钥。
    ///
    /// 返回 [`CasError::PaymentUncertain`] 表示扣款状态未知，调用方须先查余额或账单。
    pub async fn recharge_energy(
        &self,
        payment_password: &str,
        amount: f64,
        room: &str,
    ) -> Result<EnergyRecharge, CasError> {
        let amount_text = validate_amount(amount)?;
        let password = payment_password.trim();
        if password.is_empty() {
            return Err(CasError::InvalidInput("支付密码不能为空".into()));
        }
        let location = room_location(room)?;
        let token = self.access_token().await?;
        let (encrypt_id, public_key) = self.encryption(&token).await?;
        let payment = json!({
            "utilityType": "electric",
            "bigArea": location["bigArea"],
            "area": location["area"],
            "building": location["building"],
            "unit": location["unit"],
            "level": location["level"],
            "room": location["room"],
            "subArea": location["subArea"],
            "appId": ELECTRIC_APP_ID,
            "payCode": "06",
            "password": password,
            "amt": amount_text,
            "timestamp": now_millis(),
            "customfield": {},
        });
        let payment_bytes = serde_json::to_vec(&payment)
            .map_err(|e| CasError::Decode(format!("支付参数序列化失败：{e}")))?;
        let sm4_key = random_sm4_key();
        let body = json!({
            "id": encrypt_id,
            "params": sm2_encrypt(&public_key, &payment_bytes)?,
            "sm4Key": sm2_encrypt(&public_key, sm4_key.as_bytes())?,
        });
        let transaction_id = self.transaction_id(&token).await?;
        let request = self
            .http
            .post(format!("{ECARD_URL}/utilities/pay"))
            .header("Authorization", &token)
            .header("transactionId", &transaction_id)
            .json(&body);
        let response = request.send().await.map_err(|e| {
            CasError::PaymentUncertain(format!("电费充值请求未完成（{e}），请先核对余额"))
        })?;
        let status = response.status();
        let text = response.text().await.map_err(|e| {
            CasError::PaymentUncertain(format!("电费充值响应读取失败（{e}），请先核对余额"))
        })?;
        if !status.is_success() {
            return Err(CasError::Http(format!(
                "电费充值 HTTP {status}：{}",
                text.chars().take(200).collect::<String>()
            )));
        }
        let raw: Value = serde_json::from_str(&text).map_err(|e| {
            CasError::PaymentUncertain(format!("电费充值响应非 JSON（{e}），请先核对余额"))
        })?;
        let decrypted = decrypt_response(&raw, &sm4_key).map_err(|e| {
            CasError::PaymentUncertain(format!("电费充值响应解密失败（{e}），请先核对余额"))
        })?;
        match decrypted.get("success").and_then(Value::as_bool) {
            Some(true) => Ok(EnergyRecharge {
                room: room.to_string(),
                amount,
            }),
            Some(false) => {
                let code = decrypted
                    .get("code")
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                let message = decrypted
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("电费充值被拒绝");
                Err(CasError::Remote(format!("{message}（code={code}）")))
            }
            None => Err(CasError::PaymentUncertain(
                "电费充值响应缺少 success 字段，支付结果未知，请先核对余额".into(),
            )),
        }
    }

    /// 获取在线校园码（动态付款码）与刷新周期。
    pub async fn payment_code(&self) -> Result<PaymentCode, CasError> {
        let token = self.access_token().await?;
        let outcome = self
            .post_json(
                &format!("{ECARD_URL}/virtualCard/qrcodeOnline"),
                Some(&token),
                &json!({}),
            )
            .await?;
        let value = self.ecard_data(&outcome)?;
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct RawQr {
            qrcode: String,
            #[serde(default)]
            balance: Value,
        }
        let raw: RawQr = serde_json::from_value(value)
            .map_err(|e| CasError::Decode(format!("在线校园码解析失败：{e}")))?;
        let code = raw.qrcode.trim().to_string();
        if code.is_empty() {
            return Err(CasError::Decode("在线校园码为空".into()));
        }
        let balance = parse_optional_number(&raw.balance).unwrap_or(0.0);
        let refresh_seconds = self
            .qr_refresh_seconds()
            .await
            .unwrap_or(DEFAULT_QR_REFRESH_SECONDS);
        Ok(PaymentCode {
            code,
            balance,
            refresh_seconds,
        })
    }

    /// 查询服务端配置的校园码刷新秒数；失败时返回 `None` 由调用方取默认值。
    async fn qr_refresh_seconds(&self) -> Option<u32> {
        let token = self.access_token().await.ok()?;
        let outcome = self
            .post_json(
                &format!("{ECARD_URL}/virtualCard/config"),
                Some(&token),
                &json!({}),
            )
            .await
            .ok()?;
        let value = self.ecard_data(&outcome).ok()?;
        let seconds = value.get("refreshSecond").and_then(Value::as_u64)?;
        u32::try_from(seconds).ok().filter(|s| *s > 0)
    }

    /// 分页查询账单流水（`start_date`/`end_date` 为 `YYYY-MM-DD`，均含当日）。
    ///
    /// `page` 从 1 开始；`page_size` 为 `None` 时取 30。上游不返回总数，返回条数少于
    /// `page_size` 即表示已到末页。
    pub async fn transactions(
        &self,
        start_date: &str,
        end_date: &str,
        kind: Option<TransactionKind>,
        page: u32,
        page_size: Option<u32>,
    ) -> Result<Vec<Transaction>, CasError> {
        let start = validate_date(start_date)?;
        let end = validate_date(end_date)?;
        if start > end {
            return Err(CasError::InvalidInput("起始日期不能晚于截止日期".into()));
        }
        let size = page_size.unwrap_or(DEFAULT_PAGE_SIZE).clamp(1, 100);
        let page_no = page.saturating_sub(1);
        let body = json!({
            "fromDate": start,
            "toDate": end,
            "tradeType": kind.map_or("", TransactionKind::upstream_code),
            "pageNo": page_no,
            "pageSize": size,
        });
        let token = self.access_token().await?;
        let outcome = self
            .post_json(
                &format!("{ECARD_URL}/consume/tradeList"),
                Some(&token),
                &body,
            )
            .await?;
        let value = self.ecard_data(&outcome)?;
        #[derive(Deserialize)]
        struct RawPage {
            #[serde(default)]
            list: Vec<RawTransaction>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct RawTransaction {
            journo: String,
            #[serde(default)]
            date: String,
            #[serde(default)]
            amt: Value,
            #[serde(default)]
            merchant_name: Option<String>,
            #[serde(default)]
            summary: Option<String>,
            #[serde(default)]
            is_refund: Option<Value>,
        }
        let page: RawPage = serde_json::from_value(value)
            .map_err(|e| CasError::Decode(format!("账单解析失败：{e}")))?;
        Ok(page
            .list
            .into_iter()
            .map(|raw| Transaction {
                id: raw.journo,
                time: raw.date.trim().to_string(),
                amount: parse_optional_number(&raw.amt).unwrap_or(0.0),
                merchant_name: raw.merchant_name.unwrap_or_default().trim().to_string(),
                summary: raw.summary.unwrap_or_default().trim().to_string(),
                is_refund: parse_refund_flag(&raw.is_refund),
            })
            .collect())
    }
}

/// 还原校园卡加密响应：`success` 不为 `true` 且带非空 `data` 时，用 SM4 密钥解密 `data`。
fn decrypt_response(body: &Value, sm4_key: &str) -> Result<Value, CasError> {
    let is_success = body.get("success").and_then(Value::as_bool) == Some(true);
    match body.get("data").and_then(Value::as_str) {
        Some(data) if !is_success && !data.is_empty() => {
            let plain = sm4_decrypt(data, sm4_key)?;
            serde_json::from_slice(&plain)
                .map_err(|e| CasError::Decode(format!("解密响应非 JSON：{e}")))
        }
        _ => Ok(body.clone()),
    }
}

/// 位置查询请求体。
fn location_query(parent: &str) -> Result<Value, CasError> {
    let invalid = || {
        CasError::InvalidInput(
            "位置格式应为 \"\" / \"area\" / \"area-building\" / \"area-building--level\"".into(),
        )
    };
    let mut body = json!({
        "utilityType": "electric",
        "bigArea": "",
        "area": "",
        "building": "",
        "unit": "",
        "level": "",
        "room": "",
        "subArea": "",
        "appId": ELECTRIC_APP_ID,
    });
    let obj = body.as_object_mut().expect("object");
    if parent.is_empty() {
        obj.insert("locationType".into(), json!("bigArea"));
        return Ok(body);
    }
    if let Some((building_path, level)) = parent.split_once("--") {
        let (area, building) = building_path.split_once('-').ok_or_else(invalid)?;
        if area.is_empty() || building.is_empty() || level.is_empty() {
            return Err(invalid());
        }
        obj.insert("locationType".into(), json!("room"));
        obj.insert("bigArea".into(), json!(area));
        obj.insert("area".into(), json!(area));
        obj.insert("building".into(), json!(building));
        obj.insert("unit".into(), json!(level));
        obj.insert("level".into(), json!(level));
        return Ok(body);
    }
    if let Some((area, building)) = parent.split_once('-') {
        if area.is_empty() || building.is_empty() {
            return Err(invalid());
        }
        obj.insert("locationType".into(), json!("unit"));
        obj.insert("bigArea".into(), json!(area));
        obj.insert("area".into(), json!(area));
        obj.insert("building".into(), json!(building));
        return Ok(body);
    }
    // 单段：区域
    obj.insert("locationType".into(), json!("building"));
    obj.insert("bigArea".into(), json!(parent));
    obj.insert("area".into(), json!(parent));
    Ok(body)
}

/// 构造电费账户查询的房间位置参数（`area-building--level-room`）。
fn room_location(room: &str) -> Result<Value, CasError> {
    let invalid = || CasError::InvalidInput("房间格式应为 area-building--level-room".into());
    let (building_path, room_part) = room.split_once("--").ok_or_else(invalid)?;
    let (area, building) = building_path.split_once('-').ok_or_else(invalid)?;
    let (level, _number) = room_part.split_once('-').ok_or_else(invalid)?;
    if [area, building, level].iter().any(|p| p.is_empty()) {
        return Err(invalid());
    }
    Ok(json!({
        "utilityType": "electric",
        "bigArea": area,
        "area": area,
        "building": building,
        "unit": "",
        "level": level,
        "room": room,
        "subArea": "",
        "appId": ELECTRIC_APP_ID,
    }))
}

/// 解析数字（支持 JSON 数字或数字字符串）。
fn parse_number(value: &Value, field: &str) -> Result<f64, CasError> {
    parse_optional_number(value)
        .ok_or_else(|| CasError::Decode(format!("字段 {field} 不是有效数字：{value}")))
}

fn parse_optional_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

/// 解析退款标志（`true`/`"1"`/`1` 视为退款）。
fn parse_refund_flag(value: &Option<Value>) -> bool {
    match value {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(n)) => n.as_i64().is_some_and(|n| n != 0),
        Some(Value::String(s)) => matches!(s.trim(), "1" | "true" | "Y" | "y"),
        _ => false,
    }
}

/// 校验充值金额：必须为正、且小数位不超过 2 位，返回两位小数的十进制字符串。
fn validate_amount(amount: f64) -> Result<String, CasError> {
    if !amount.is_finite() || amount <= 0.0 {
        return Err(CasError::InvalidInput("充值金额必须大于 0".into()));
    }
    let cents = (amount * 100.0).round();
    if (amount * 100.0 - cents).abs() > 1e-6 {
        return Err(CasError::InvalidInput("充值金额最多两位小数".into()));
    }
    if cents > 100_000.0 {
        return Err(CasError::InvalidInput("单笔充值金额上限为 1000 元".into()));
    }
    Ok(format!("{:.2}", cents / 100.0))
}

/// 校验 `YYYY-MM-DD` 日期字符串。
fn validate_date(text: &str) -> Result<String, CasError> {
    let trimmed = text.trim();
    let mut parts = trimmed.split('-');
    let (Some(year), Some(month), Some(day), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(CasError::InvalidInput("日期格式应为 YYYY-MM-DD".into()));
    };
    let year: i32 = year
        .parse()
        .map_err(|_| CasError::InvalidInput("日期年份无效".into()))?;
    let month: u32 = month
        .parse()
        .map_err(|_| CasError::InvalidInput("日期月份无效".into()))?;
    let day: u32 = day
        .parse()
        .map_err(|_| CasError::InvalidInput("日期日无效".into()))?;
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return Err(CasError::InvalidInput("日期月份超出范围".into())),
    };
    if day == 0 || day > max_day {
        return Err(CasError::InvalidInput("日期日超出范围".into()));
    }
    Ok(format!("{year:04}-{month:02}-{day:02}"))
}

/// 当前 UTC 毫秒时间戳。
fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}

/// 当前时间格式化为北京时间（`Asia/Shanghai`，无夏令时，固定 UTC+8）。
fn now_shanghai(format: &str) -> String {
    let seconds = now_seconds() + 8 * 3600;
    let days = seconds.div_euclid(86_400);
    let secs_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    format
        .replace("%F", &format!("{year:04}-{month:02}-{day:02}"))
        .replace("%T", &format!("{hour:02}:{minute:02}:{second:02}"))
}

/// 由 1970-01-01 起的天数换算公历年月日（Howard Hinnant 算法）。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (
        year,
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn location_query_rejects_bad_parents() {
        assert!(location_query("a--b").is_err());
        assert!(location_query("-b").is_err());
        assert!(location_query("a-").is_err());
        assert!(location_query("a-b--").is_err());
    }

    #[test]
    fn location_query_levels() {
        let v = location_query("").unwrap();
        assert_eq!(v["locationType"], "bigArea");
        let v = location_query("1").unwrap();
        assert_eq!(v["locationType"], "building");
        assert_eq!(v["bigArea"], "1");
        let v = location_query("1-2").unwrap();
        assert_eq!(v["locationType"], "unit");
        assert_eq!(v["area"], "1");
        assert_eq!(v["building"], "2");
        let v = location_query("1-2--3").unwrap();
        assert_eq!(v["locationType"], "room");
        assert_eq!(v["level"], "3");
    }

    #[test]
    fn room_location_parses() {
        let v = room_location("1-2--3-301").unwrap();
        assert_eq!(v["bigArea"], "1");
        assert_eq!(v["building"], "2");
        assert_eq!(v["level"], "3");
        assert_eq!(v["room"], "1-2--3-301");
        assert!(room_location("bad").is_err());
    }

    #[test]
    fn decrypt_response_passthrough_when_success() {
        let body = json!({"success": true, "resultData": {"user": {"balance": "12.34"}}});
        let out = decrypt_response(&body, "0123456789abcdef").unwrap();
        assert_eq!(out["resultData"]["user"]["balance"], "12.34");
    }

    #[test]
    fn parse_optional_number_variants() {
        assert_eq!(parse_optional_number(&json!(86.5)), Some(86.5));
        assert_eq!(parse_optional_number(&json!("0.57")), Some(0.57));
        assert_eq!(parse_optional_number(&json!("")), None);
        assert_eq!(parse_optional_number(&Value::Null), None);
    }

    #[test]
    fn validate_amount_bounds() {
        assert_eq!(validate_amount(10.0).unwrap(), "10.00");
        assert_eq!(validate_amount(0.5).unwrap(), "0.50");
        assert_eq!(validate_amount(12.34).unwrap(), "12.34");
        assert!(validate_amount(0.0).is_err());
        assert!(validate_amount(-1.0).is_err());
        assert!(validate_amount(1.234).is_err());
        assert!(validate_amount(2000.0).is_err());
    }

    #[test]
    fn validate_date_shapes() {
        assert_eq!(validate_date("2026-01-05").unwrap(), "2026-01-05");
        // 未零填充的月份/日期按同一日期规范化。
        assert_eq!(validate_date("2026-1-5").unwrap(), "2026-01-05");
        assert!(validate_date("2026-13-01").is_err());
        assert!(validate_date("2026-02-30").is_err());
        assert!(validate_date("2024-02-29").is_ok());
        assert!(validate_date("2026/01/05").is_err());
    }

    #[test]
    fn refund_flag_variants() {
        assert!(parse_refund_flag(&Some(json!(true))));
        assert!(parse_refund_flag(&Some(json!(1))));
        assert!(parse_refund_flag(&Some(json!("1"))));
        assert!(!parse_refund_flag(&Some(json!(false))));
        assert!(!parse_refund_flag(&None));
    }

    #[test]
    fn civil_from_days_matches_epoch() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_454), (2026, 1, 1));
    }
}
