//! 图书馆座位预约（`order.lib.zzu.edu.cn`）。
//!
//! 站点只对校园网出口开放，登录走 CAS 换票：CAS 票据先换成站点 `cas` 码，再用
//! `cas` 码换 `member.token`。下单接口 `/v4/space/confirm` 的请求体需要
//! AES-CBC 加密（密钥由当天日期推导），响应体同样是加密字符串。

use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
use reqwest::header::{
    ACCEPT, CONTENT_TYPE, COOKIE, HeaderMap, HeaderValue, ORIGIN, REFERER, SET_COOKIE,
};
use reqwest::{Client, StatusCode};
use serde::Serialize;
use serde_json::{Value, json};

use crate::{AuthErrorKind, CasClient, CasError, today};

type Aes128CbcEnc = cbc::Encryptor<aes::Aes128>;
type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;

const SEAT_BASE: &str = "http://order.lib.zzu.edu.cn";
const SEAT_SERVICE: &str = "http://order.lib.zzu.edu.cn/v4/login/cas";
const SEAT_UA: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 16_0 like Mac OS X) Mobile/15E148";
const SEAT_IV: &[u8; 16] = b"ZZWBKJ_ZHIHUAWEI";
const LOGIN_HOPS: usize = 10;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(25);

/// 一个可预约的场馆（如图书馆主馆）。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeatPremises {
    /// 场馆 id。
    pub id: String,
    /// 场馆名称。
    pub name: String,
    /// 座位总数。
    pub total: u64,
    /// 空闲座位数。
    pub free: u64,
}

/// 场馆内的一间阅览室或大厅。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeatArea {
    /// 房间 id。
    pub id: String,
    /// 房间名称。
    pub name: String,
    /// 所在楼层。
    pub storey: String,
    /// 座位总数。
    pub total: u64,
    /// 空闲座位数。
    pub free: u64,
}

/// 房间可选的预约时段。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeatSlot {
    /// 时段 id，下单时必须原样回传。
    pub id: String,
    /// 日期，`YYYY-MM-DD`。
    pub day: String,
    /// 开始时间，`HH:mm`。
    pub start: String,
    /// 结束时间，`HH:mm`。
    pub end: String,
    /// 该时段是否开放。
    pub open: bool,
}

/// 房间里的一个座位。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeatItem {
    /// 座位 id。
    pub id: String,
    /// 座位编号。
    pub no: String,
    /// 所属房间名称。
    pub area_name: String,
    /// 是否空闲。
    pub free: bool,
}

/// 已预约的座位。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeatBooking {
    /// 预约 id；为空表示这只是收藏的座位，尚未预约。
    pub id: String,
    /// 座位 id。
    pub seat_id: String,
    /// 座位编号。
    pub seat_no: String,
    /// 房间名称。
    pub area_name: String,
    /// 时段 segment。
    pub segment: String,
    /// 预约日期偏移（1=当日，2=次日）。
    pub day_code: String,
}

/// 一次下单请求。
#[derive(Clone, Debug, Serialize)]
pub struct SeatReservation {
    /// 座位 id。
    pub seat_id: String,
    /// 时段 id（来自 [`SeatSlot::id`]）。
    pub segment: String,
    /// 日期。
    pub day: String,
    /// 开始时间。
    pub start: String,
    /// 结束时间。
    pub end: String,
}

/// 图书馆空间预约客户端。
#[derive(Clone)]
pub struct SeatClient {
    cas: CasClient,
    http: Client,
    token: Arc<Mutex<Option<String>>>,
}

impl SeatClient {
    /// 基于已登录的 CAS 客户端构造。
    pub fn new(cas: CasClient) -> Self {
        let http = Client::builder()
            .user_agent(SEAT_UA)
            .timeout(REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .cookie_store(true)
            .build()
            .unwrap_or_else(|error| {
                if std::env::var_os("ZZU_DEBUG").is_some() {
                    eprintln!("座位客户端构建失败，退化为默认客户端：{error}");
                }
                Client::new()
            });
        Self {
            cas,
            http,
            token: Arc::new(Mutex::new(None)),
        }
    }

    /// 直接注入站点 token（跳过 CAS 换票）。
    pub fn set_token(&self, token: String) {
        if let Ok(mut guard) = self.token.lock() {
            *guard = Some(token);
        }
    }

    /// 当前站点 token（可能为空）。
    pub fn token(&self) -> Option<String> {
        self.token.lock().ok().and_then(|guard| guard.clone())
    }

    /// 走 CAS 换票并登录站点，返回 `member.token`。
    pub async fn login(&self) -> Result<String, CasError> {
        let cas_token = self.cas.user_token().await?;
        let mut url = reqwest::Url::parse("https://cas.s.zzu.edu.cn/cas/a/login")
            .map_err(|e| CasError::InvalidInput(e.to_string()))?;
        url.query_pairs_mut().append_pair("service", SEAT_SERVICE);
        let mut code = String::new();
        let mut php_session = String::new();
        for _ in 0..LOGIN_HOPS {
            let cookie = if php_session.is_empty() {
                format!("X-Id-Token={cas_token}")
            } else {
                format!("X-Id-Token={cas_token}; PHPSESSID={php_session}")
            };
            let response = self
                .http
                .get(url.clone())
                .header(COOKIE, cookie)
                .header("X-Id-Token", &cas_token)
                .header(
                    ACCEPT,
                    "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
                )
                .header("Connection", "close")
                .send()
                .await
                .map_err(|e| CasError::Transport(e.to_string()))?;
            for value in response.headers().get_all(SET_COOKIE) {
                if let Ok(raw) = value.to_str()
                    && let Some(rest) = raw.strip_prefix("PHPSESSID=")
                    && let Some((id, _)) = rest.split_once(';')
                {
                    php_session = id.trim().to_owned();
                }
            }
            let Some(location) = response
                .headers()
                .get("location")
                .and_then(|value| value.to_str().ok())
            else {
                if std::env::var_os("ZZU_DEBUG").is_some() {
                    eprintln!("hop end status={} url={url}", response.status());
                }
                break;
            };
            if std::env::var_os("ZZU_DEBUG").is_some() {
                eprintln!("hop status={} -> {location}", response.status());
            }
            if let Some(found) = extract_cas_code(location) {
                code = found;
                break;
            }
            url = url
                .join(location)
                .map_err(|e| CasError::InvalidInput(e.to_string()))?;
        }
        if code.is_empty() {
            return Err(CasError::Remote("未能取得座位预约系统的登录码".into()));
        }
        let value = self
            .send("/v4/login/user", &json!({ "cas": code }), false, None)
            .await?;
        if std::env::var_os("ZZU_DEBUG").is_some() {
            eprintln!("login/user 响应：{value}");
        }
        let token = value
            .get("member")
            .or_else(|| value.get("data").and_then(|data| data.get("member")))
            .and_then(|member| member.get("token"))
            .or_else(|| value.get("token"))
            .and_then(Value::as_str)
            .ok_or_else(|| CasError::Decode("登录响应缺少 token".into()))?
            .to_owned();
        if let Ok(mut guard) = self.token.lock() {
            *guard = Some(token.clone());
        }
        Ok(token)
    }

    async fn ensure_token(&self) -> Result<String, CasError> {
        match self.token() {
            Some(token) if !token.is_empty() => Ok(token),
            _ => self.login().await,
        }
    }

    /// 场馆列表（含空闲座位数）。
    pub async fn premises(&self, day: &str) -> Result<Vec<SeatPremises>, CasError> {
        let value = self
            .post("/v4/space/pcTopFor", &json!({ "day": day }), false)
            .await?;
        let list = value
            .get("list")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(list
            .iter()
            .map(|item| SeatPremises {
                id: text(item, "id"),
                name: text(item, "name"),
                total: number(item, "total_num"),
                free: number(item, "free_num"),
            })
            .collect())
    }

    /// 场馆内的房间列表。
    pub async fn areas(&self, premises_id: &str, day: &str) -> Result<Vec<SeatArea>, CasError> {
        let body = json!({
            "premisesIds": [premises_id],
            "categoryIds": [],
            "storeyIds": [],
            "boutiqueIds": [],
            "date": day,
        });
        let value = self.post("/v4/space/pick", &body, false).await?;
        let list = value
            .get("area")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(list
            .iter()
            .map(|item| SeatArea {
                id: text(item, "id"),
                name: text(item, "name"),
                storey: text(item, "storey_name"),
                total: number(item, "total_num"),
                free: number(item, "free_num"),
            })
            .collect())
    }

    /// 房间可选的预约时段。
    pub async fn slots(&self, area_id: &str) -> Result<Vec<SeatSlot>, CasError> {
        let value = self
            .post("/v4/Space/map", &json!({ "id": area_id }), false)
            .await?;
        let days = value
            .get("date")
            .and_then(|date| date.get("list"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut out = Vec::new();
        for entry in days {
            let day = text(&entry, "day");
            let times = entry
                .get("times")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for slot in times {
                out.push(SeatSlot {
                    id: text(&slot, "id"),
                    day: day.clone(),
                    start: text(&slot, "start"),
                    end: text(&slot, "end"),
                    open: number(&slot, "status") == 1,
                });
            }
        }
        Ok(out)
    }

    /// 房间在指定时段的座位列表。
    pub async fn seats(
        &self,
        area_id: &str,
        day: &str,
        start: &str,
        end: &str,
    ) -> Result<Vec<SeatItem>, CasError> {
        let body = json!({
            "id": area_id,
            "day": day,
            "label_id": [],
            "start_time": start,
            "end_time": end,
            "begdate": "",
            "enddate": "",
        });
        let value = self.post("/v4/Space/seat", &body, false).await?;
        let list = value
            .get("list")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(list
            .iter()
            .map(|item| SeatItem {
                id: text(item, "id"),
                no: text(item, "no"),
                area_name: text(item, "area_name"),
                free: text(item, "status") == "1",
            })
            .collect())
    }

    /// 预约座位。
    pub async fn reserve(&self, reservation: &SeatReservation) -> Result<(), CasError> {
        if reservation.seat_id.is_empty() || reservation.segment.is_empty() {
            return Err(CasError::InvalidInput(
                "seat_id 与 segment 都不能为空".into(),
            ));
        }
        let body = json!({
            "seat_id": reservation.seat_id,
            "segment": reservation.segment,
            "day": reservation.day,
            "start_time": reservation.start,
            "end_time": reservation.end,
        });
        self.post("/v4/space/confirm", &body, true).await?;
        Ok(())
    }

    /// 当前已约的座位。
    pub async fn bookings(
        &self,
        day: &str,
        start: &str,
        end: &str,
    ) -> Result<Vec<SeatBooking>, CasError> {
        let body = json!({
            "type": "1",
            "day": day,
            "begin_time": start,
            "end_time": end,
        });
        let value = self.post("/v4/member/collect", &body, false).await?;
        let list = value.as_array().cloned().unwrap_or_default();
        Ok(list
            .iter()
            .map(|item| SeatBooking {
                id: text(item, "id"),
                seat_id: text(item, "space_id"),
                seat_no: text(item, "space_name"),
                area_name: text(item, "name_merge"),
                segment: text(item, "segment"),
                day_code: text(item, "book_day"),
            })
            .collect())
    }

    /// 取消一条预约。
    pub async fn cancel(&self, booking_id: &str) -> Result<(), CasError> {
        if booking_id.is_empty() {
            return Err(CasError::InvalidInput("预约 id 不能为空".into()));
        }
        self.post("/v4/space/cancel", &json!({ "id": booking_id }), false)
            .await?;
        Ok(())
    }

    async fn post(&self, path: &str, payload: &Value, encrypted: bool) -> Result<Value, CasError> {
        let token = self.ensure_token().await?;
        self.send(path, payload, encrypted, Some(&token)).await
    }

    async fn send(
        &self,
        path: &str,
        payload: &Value,
        encrypted: bool,
        token: Option<&str>,
    ) -> Result<Value, CasError> {
        let token = token.unwrap_or_default().to_owned();
        let body = if encrypted {
            json!({ "aesjson": encrypt_payload(payload, &today())? })
        } else {
            payload.clone()
        };
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert(
            "X-Requested-With",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        headers.insert(ORIGIN, HeaderValue::from_static(SEAT_BASE));
        headers.insert(
            REFERER,
            HeaderValue::from_static("http://order.lib.zzu.edu.cn/h5/"),
        );
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/json, text/plain, */*"),
        );
        if !token.is_empty() {
            let authorization = HeaderValue::from_str(&format!("bearer{token}"))
                .map_err(|e| CasError::InvalidInput(e.to_string()))?;
            headers.insert("Authorization", authorization);
        }

        let response = self
            .http
            .post(format!("{SEAT_BASE}{path}"))
            .headers(headers)
            .json(&body)
            .send()
            .await
            .map_err(|e| CasError::Transport(e.to_string()))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|e| CasError::Transport(e.to_string()))?;
        if text.trim().is_empty() {
            return Err(CasError::Remote(format!(
                "{path} 返回空响应（HTTP {status}）"
            )));
        }
        let doc: Value = serde_json::from_str(&text)
            .map_err(|e| CasError::Decode(format!("{path} 响应不是 JSON（HTTP {status}）：{e}")))?;
        if status == StatusCode::UNAUTHORIZED {
            return Err(CasError::Authentication {
                kind: AuthErrorKind::NotAuthenticated,
                message: "座位预约系统拒绝了当前 token".into(),
            });
        }
        let code = doc.get("code").and_then(Value::as_i64).unwrap_or(-1);
        if code != 0 {
            let message = doc
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("未知错误");
            return Err(CasError::Remote(format!("{path}：{message}")));
        }
        let data = doc.get("data").cloned().unwrap_or(Value::Null);
        if let Some(cipher) = data.as_str() {
            let plain = decrypt_payload(cipher, &today())?;
            return serde_json::from_str(&plain)
                .map_err(|e| CasError::Decode(format!("{path} 解密结果不是 JSON：{e}")));
        }
        Ok(data)
    }
}

/// 从重定向地址里取出 `cas=` 登录码。
fn extract_cas_code(location: &str) -> Option<String> {
    let (_, tail) = location.split_once("cas=")?;
    let code: String = tail
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    (!code.is_empty()).then_some(code)
}

/// 由日期推导 AES 密钥：`YYYYMMDD` 拼接其倒序。
fn seat_key(day: &str) -> Result<[u8; 16], CasError> {
    let bytes = day.as_bytes();
    let shaped = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit());
    let digits: String = day.chars().filter(char::is_ascii_digit).collect();
    if !shaped || digits.len() != 8 {
        return Err(CasError::InvalidInput(format!(
            "日期必须是 YYYY-MM-DD：{day}"
        )));
    }
    let reversed: String = digits.chars().rev().collect();
    let key = format!("{digits}{reversed}");
    let mut out = [0u8; 16];
    out.copy_from_slice(key.as_bytes());
    Ok(out)
}

/// 加密请求体，返回 base64 密文。
fn encrypt_payload(payload: &Value, day: &str) -> Result<String, CasError> {
    let key = seat_key(day)?;
    let plain = serde_json::to_vec(payload)
        .map_err(|e| CasError::Decode(format!("请求体序列化失败：{e}")))?;
    let cipher =
        Aes128CbcEnc::new(&key.into(), SEAT_IV.into()).encrypt_padded_vec_mut::<Pkcs7>(&plain);
    Ok(BASE64.encode(cipher))
}

/// 解密响应体。
fn decrypt_payload(cipher_text: &str, day: &str) -> Result<String, CasError> {
    let key = seat_key(day)?;
    let raw = BASE64
        .decode(cipher_text.trim())
        .map_err(|e| CasError::Decode(format!("密文不是合法 base64：{e}")))?;
    let plain = Aes128CbcDec::new(&key.into(), SEAT_IV.into())
        .decrypt_padded_vec_mut::<Pkcs7>(&raw)
        .map_err(|_| CasError::Decode("密文解密失败".into()))?;
    String::from_utf8(plain).map_err(|e| CasError::Decode(format!("明文不是 UTF-8：{e}")))
}

fn text(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn number(value: &Value, key: &str) -> u64 {
    match value.get(key) {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_matches_upstream_scheme() {
        assert_eq!(seat_key("2026-12-15").unwrap(), *b"2026121551216202");
        assert!(seat_key("2026/12/15").is_err());
    }

    #[test]
    fn payload_roundtrip() {
        let payload = json!({ "seat_id": "5070", "segment": "1924261" });
        let cipher = encrypt_payload(&payload, "2026-12-15").expect("encrypt");
        let plain = decrypt_payload(&cipher, "2026-12-15").expect("decrypt");
        let back: Value = serde_json::from_str(&plain).expect("json");
        assert_eq!(back, payload);
    }

    #[test]
    fn cas_code_is_extracted() {
        let location = "http://order.lib.zzu.edu.cn/h5/index.html#/cas/?cas=3db50b8a78b90c7e&x=1";
        assert_eq!(
            extract_cas_code(location).as_deref(),
            Some("3db50b8a78b90c7e")
        );
        assert!(extract_cas_code("https://cas.s.zzu.edu.cn/cas/login").is_none());
    }

    #[test]
    fn slot_and_seat_parsing() {
        let map = json!({
            "date": { "list": [ { "day": "2026-12-15", "times": [ { "id": "1924261", "status": 1, "start": "07:30", "end": "22:30" } ] } ] }
        });
        let days = map["date"]["list"].as_array().cloned().unwrap_or_default();
        let slot = &days[0]["times"][0];
        assert_eq!(text(slot, "id"), "1924261");
        assert_eq!(number(slot, "status"), 1);
        let seat = json!({ "id": 5070, "no": "001", "status": "1" });
        assert_eq!(text(&seat, "id"), "5070");
        assert_eq!(text(&seat, "status"), "1");
    }
}
