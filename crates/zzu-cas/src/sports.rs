//! Campus sports venue reservation client (`yxxxh.zzu.edu.cn`).
//!
//! The sports centre runs the Infoplus appointment platform. Sign-in is an
//! OIDC implicit flow on top of the CAS session: after a CAS login the browser
//! is sent to `sso/oauth2/authorize`, which answers with a redirect whose
//! fragment carries `access_token`. That token authorises the single GraphQL
//! endpoint `bus/graphql/apps_yy_sys`.
//!
//! Only student-visible fields are exposed here. Booking is a two-step
//! protocol: `checkResourceBookDateAndBookTime` validates a window, then
//! `saveAppointmentInformationAll` creates the appointment.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue, USER_AGENT};
use reqwest::{Client, StatusCode, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::{CasClient, CasError};

const GRAPHQL_URL: &str = "https://yxxxh.zzu.edu.cn/bus/graphql/apps_yy_sys";
const AUTHORIZE_URL: &str = "https://yxxxh.zzu.edu.cn/sso/oauth2/authorize";
const CLIENT_ID: &str = "RWrcThSSk9FKVR3ESxa6";
const REDIRECT_URI: &str = "https://yxxxh.zzu.edu.cn/yy-sys/oidc-callback?retUrl=https%3A%2F%2Fyxxxh.zzu.edu.cn%2Fyy-sys%2F";
const SCOPE: &str = "data openid process task app submit process_edit start profile";
const APP_AGENT: &str = "SWSuperApp/1.1.1()";
const CAS_SERVICE: &str = "https://yxxxh.zzu.edu.cn/yy-sys/?service=init";
const TOKEN_TTL_SECS: u64 = 1500;
const MAX_REDIRECTS: usize = 12;

/// One reservable venue.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Venue {
    /// Resource id.
    pub id: String,
    /// Display name such as `羽毛球馆2场地（南体育馆）`.
    pub name: String,
    /// Venue type name.
    pub kind: String,
    /// Campus name.
    pub campus: String,
    /// Building name.
    pub building: String,
    /// Capacity string as published.
    pub capacity: String,
    /// Remaining slots reported by the platform.
    pub available: i64,
}

/// Result of a window validation.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowCheck {
    /// Window start `HH:MM`.
    pub start: String,
    /// Window end `HH:MM`.
    pub end: String,
    /// Platform error code, `0` when bookable.
    pub code: String,
    /// Human readable message.
    pub message: String,
}

/// Outcome of a booking attempt.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookingResult {
    /// Platform error code, `0` when accepted.
    pub code: String,
    /// Messages returned by the platform.
    pub messages: Vec<String>,
    /// Appointment ids created.
    pub ids: Vec<String>,
    /// Primary appointment id.
    pub appointment_id: Option<String>,
    /// Follow-up process URL when approval is required.
    pub process_url: Option<String>,
    /// Audit status when reported.
    pub audit_status: Option<String>,
}

impl BookingResult {
    /// Whether the platform accepted the booking.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.code == "0"
    }
}

/// One appointment of the signed-in user.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Appointment {
    /// Appointment id.
    pub id: String,
    /// Theme.
    pub theme: String,
    /// Date `YYYY-MM-DD`.
    pub appointment_date: String,
    /// Start time.
    pub start_time: String,
    /// End time.
    pub end_time: String,
    /// State code.
    pub appointment_state: String,
    /// Venue name.
    pub venue: String,
    /// Venue id.
    pub venue_id: String,
}

/// Sports reservation client.
#[derive(Clone)]
pub struct SportsClient {
    cas: CasClient,
    http: Client,
    token: Arc<Mutex<Option<(String, SystemTime)>>>,
}

impl std::fmt::Debug for SportsClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SportsClient").finish_non_exhaustive()
    }
}

impl SportsClient {
    /// Build a client bound to an authenticated CAS session.
    #[must_use]
    pub fn new(cas: CasClient) -> Self {
        let http = Client::builder()
            .user_agent(format!("{APP_AGENT} Mozilla/5.0"))
            .cookie_store(true)
            .redirect(Policy::none())
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            cas,
            http,
            token: Arc::new(Mutex::new(None)),
        }
    }

    /// Browser URL that opens the booking site with the current session.
    pub async fn web_url(&self) -> Result<String, CasError> {
        let token = self.cas.user_token().await?;
        Ok(format!("{CAS_SERVICE}&idToken={token}"))
    }

    /// Obtain (and cache) the OIDC access token.
    ///
    /// The campus SSO throttles repeated logins, so a token obtained once is
    /// reused from memory and from a small state file until it nears expiry.
    async fn access_token(&self) -> Result<String, CasError> {
        let mut guard = self.token.lock().await;
        if let Ok(token) = std::env::var("ZZU_SPORTS_TOKEN")
            && !token.is_empty()
        {
            return Ok(token);
        }
        if let Some((token, at)) = guard.as_ref() {
            let fresh = at.elapsed().unwrap_or_default() < Duration::from_secs(TOKEN_TTL_SECS);
            if fresh {
                return Ok(token.clone());
            }
        }
        if let Some(token) = read_cached_token() {
            *guard = Some((token.clone(), SystemTime::now()));
            return Ok(token);
        }
        let user_token = self.cas.user_token().await?;
        let login = format!(
            "https://cas.s.zzu.edu.cn/cas/login?service={}&idToken={user_token}",
            urlencode(CAS_SERVICE)
        );
        let authorize = format!(
            "{AUTHORIZE_URL}?response_type=id_token%20token&client_id={CLIENT_ID}\
             &redirect_uri={REDIRECT_URI}&scope={}&state=x&nonce=n",
            urlencode(SCOPE)
        );
        let mut last_error = None;
        for attempt in 0..3 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
            let Ok(http) = Client::builder()
                .user_agent(format!("{APP_AGENT} Mozilla/5.0"))
                .cookie_store(true)
                .redirect(Policy::none())
                .timeout(Duration::from_secs(20))
                .build()
            else {
                continue;
            };
            let _ = Self::follow(&http, &login, MAX_REDIRECTS).await;
            let Ok((_, _, location)) = Self::follow(&http, &authorize, MAX_REDIRECTS).await else {
                continue;
            };
            let Some(location) = location else {
                last_error = Some("sports sso: no redirect".to_owned());
                continue;
            };
            let fragment = location.split_once('#').map_or("", |(_, f)| f);
            match fragment
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(k, _)| *k == "access_token")
            {
                Some((_, value)) => {
                    let token = value.to_owned();
                    write_cached_token(&token);
                    *guard = Some((token.clone(), SystemTime::now()));
                    return Ok(token);
                }
                None => last_error = Some("sports sso: access token missing".to_owned()),
            }
        }
        Err(CasError::Remote(
            last_error.unwrap_or_else(|| "sports sso: login failed".to_owned()),
        ))
    }

    /// GET a URL, following redirects manually, returning the last status,
    /// body and the last `Location` header.
    async fn follow(
        http: &Client,
        url: &str,
        max_hops: usize,
    ) -> Result<(StatusCode, String, Option<String>), CasError> {
        let mut current = url.to_owned();
        let mut last = None;
        for _ in 0..=max_hops {
            let response = http
                .get(&current)
                .send()
                .await
                .map_err(|e| CasError::Transport(e.to_string()))?;
            let status = response.status();
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            let body = response
                .text()
                .await
                .map_err(|e| CasError::Transport(e.to_string()))?;
            match &location {
                Some(next) if next.contains("access_token") => {
                    return Ok((status, body, Some(next.clone())));
                }
                Some(next) if status.is_redirection() => {
                    last = location.clone();
                    current = absolutise(&current, next);
                }
                _ => return Ok((status, body, location.or(last))),
            }
        }
        Ok((StatusCode::LOOP_DETECTED, String::new(), last))
    }

    /// Run one GraphQL document.
    async fn graphql(&self, query: &str, variables: Value) -> Result<Value, CasError> {
        let token = self.access_token().await?;
        let mut headers = HeaderMap::new();
        headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {token}"))
                .map_err(|e| CasError::InvalidInput(e.to_string()))?,
        );
        headers.insert(USER_AGENT, HeaderValue::from_static("Mozilla/5.0"));
        let body = json!({ "query": query, "variables": variables });
        let response = self
            .http
            .post(GRAPHQL_URL)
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
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(CasError::Authentication {
                kind: crate::AuthErrorKind::TokenExpired,
                message: "sports: token rejected".to_owned(),
            });
        }
        let value: Value = serde_json::from_str(&text).map_err(|e| {
            CasError::Decode(format!("sports graphql: {e}: {}", truncate(&text, 200)))
        })?;
        if let Some(errors) = value.get("errors").and_then(Value::as_array) {
            let message = errors
                .first()
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("unknown graphql error");
            return Err(CasError::Remote(message.to_owned()));
        }
        Ok(value.get("data").cloned().unwrap_or(Value::Null))
    }

    /// List venues the account may book, optionally filtered by keyword.
    pub async fn venues(&self, keyword: Option<&str>) -> Result<Vec<Venue>, CasError> {
        let query = "query($first:Int,$offset:Int){ findResourcesAllByAccount(first:$first,offset:$offset){ \
                     id resources_name resources_type_name campus_name building_name capacity available_number } }";
        let mut page = 0;
        let mut out = Vec::new();
        loop {
            let data = self
                .graphql(query, json!({ "first": 200, "offset": page * 200 }))
                .await?;
            let Some(items) = data
                .get("findResourcesAllByAccount")
                .and_then(Value::as_array)
            else {
                break;
            };
            if items.is_empty() {
                break;
            }
            for item in items {
                let name = text(item, "resources_name");
                if let Some(keyword) = keyword
                    && !name.contains(keyword)
                {
                    continue;
                }
                out.push(Venue {
                    id: text(item, "id"),
                    name,
                    kind: text(item, "resources_type_name"),
                    campus: text(item, "campus_name"),
                    building: text(item, "building_name"),
                    capacity: text(item, "capacity"),
                    available: item
                        .get("available_number")
                        .and_then(Value::as_i64)
                        .unwrap_or(0),
                });
            }
            if items.len() < 200 {
                break;
            }
            page += 1;
            if page > 10 {
                break;
            }
        }
        Ok(out)
    }

    /// Validate a booking window; `date` is `YYYY-MM-DD`.
    pub async fn check_window(
        &self,
        venue_id: &str,
        date: &str,
        start: &str,
        end: &str,
    ) -> Result<WindowCheck, CasError> {
        let query = "query($r:String,$d:String,$s:String,$e:String){ \
                     checkResourceBookDateAndBookTime(resourceId:$r,bookDate:$d,bookStartTime:$s,\
                     bookEndTime:$e,checkSource:\"1\"){ errcode msg } }";
        let data = self
            .graphql(
                query,
                json!({ "r": venue_id, "d": date, "s": start, "e": end }),
            )
            .await?;
        let item = data
            .get("checkResourceBookDateAndBookTime")
            .cloned()
            .unwrap_or(Value::Null);
        Ok(WindowCheck {
            start: start.to_owned(),
            end: end.to_owned(),
            code: text(&item, "errcode"),
            message: text(&item, "msg"),
        })
    }

    /// Scan whole hours of one day and return the bookable ones.
    pub async fn free_windows(
        &self,
        venue_id: &str,
        date: &str,
        from_hour: u32,
        to_hour: u32,
    ) -> Result<Vec<WindowCheck>, CasError> {
        if from_hour >= to_hour || to_hour > 24 {
            return Err(CasError::InvalidInput(
                "from_hour must be smaller than to_hour (<= 24)".to_owned(),
            ));
        }
        let mut out = Vec::new();
        for hour in from_hour..to_hour {
            let start = format!("{hour:02}:00");
            let end = format!("{:02}:00", hour + 1);
            let check = self.check_window(venue_id, date, &start, &end).await?;
            if check.code == "0" {
                out.push(check);
            }
        }
        Ok(out)
    }

    /// Create an appointment. `dry_run` only validates the window.
    pub async fn book(
        &self,
        venue_id: &str,
        date: &str,
        start: &str,
        end: &str,
        dry_run: bool,
    ) -> Result<BookingResult, CasError> {
        let check = self.check_window(venue_id, date, start, end).await?;
        if check.code != "0" || dry_run {
            return Ok(BookingResult {
                code: check.code,
                messages: vec![check.message],
                ids: Vec::new(),
                appointment_id: None,
                process_url: None,
                audit_status: None,
            });
        }
        let ms = epoch_millis(date)?;
        let account = self.cas.account().to_owned();
        let mutation = "mutation($m:InputAppointmentInformation!){ \
                        saveAppointmentInformationAll(model:$m){ code messages ids appointmentId \
                        processURL auditStatus } }";
        let model = json!({
            "resources_id": venue_id,
            "appointment_date": ms,
            "start_time": start,
            "end_time": end,
            "appointment_user": account,
            "appointment_user_name": "",
        });
        let data = self.graphql(mutation, json!({ "m": model })).await?;
        let item = data
            .get("saveAppointmentInformationAll")
            .cloned()
            .unwrap_or(Value::Null);
        Ok(BookingResult {
            code: text(&item, "code"),
            messages: strings(&item, "messages"),
            ids: strings(&item, "ids"),
            appointment_id: optional(&item, "appointmentId"),
            process_url: optional(&item, "processURL"),
            audit_status: optional(&item, "auditStatus"),
        })
    }

    /// List the appointments of the signed-in user.
    pub async fn appointments(&self) -> Result<Vec<Appointment>, CasError> {
        let query = "query($first:Int){ findAppointmentInformationAllForSelf(first:$first){ edges { node { \
                     id theme appointment_date start_time end_time appointment_state resources_name \
                     resources_id } } } }";
        let data = self.graphql(query, json!({ "first": 50 })).await?;
        let mut out = Vec::new();
        let edges = data
            .get("findAppointmentInformationAllForSelf")
            .and_then(|v| v.get("edges"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for edge in edges {
            let node = edge.get("node").cloned().unwrap_or(Value::Null);
            out.push(Appointment {
                id: text(&node, "id"),
                theme: text(&node, "theme"),
                appointment_date: text(&node, "appointment_date"),
                start_time: text(&node, "start_time"),
                end_time: text(&node, "end_time"),
                appointment_state: text(&node, "appointment_state"),
                venue: text(&node, "resources_name"),
                venue_id: text(&node, "resources_id"),
            });
        }
        Ok(out)
    }

    /// Cancel (delete) one appointment by id.
    pub async fn cancel(&self, appointment_id: &str) -> Result<BookingResult, CasError> {
        let mutation = "mutation($id:ID!){ deleteAppointmentInformation(id:$id){ errcode msg } }";
        let data = self
            .graphql(mutation, json!({ "id": appointment_id }))
            .await?;
        let item = data
            .get("deleteAppointmentInformation")
            .cloned()
            .unwrap_or(Value::Null);
        Ok(BookingResult {
            code: text(&item, "errcode"),
            messages: vec![text(&item, "msg")],
            ids: Vec::new(),
            appointment_id: Some(appointment_id.to_owned()),
            process_url: None,
            audit_status: None,
        })
    }
}

fn truncate(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

fn text(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn optional(value: &Value, key: &str) -> Option<String> {
    let text = text(value, key);
    (!text.is_empty()).then_some(text)
}

fn strings(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn urlencode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn absolutise(base: &str, next: &str) -> String {
    if next.starts_with("http://") || next.starts_with("https://") {
        return next.to_owned();
    }
    let origin = base
        .split_once("://")
        .map(|(scheme, rest)| {
            let host = rest.split('/').next().unwrap_or_default();
            format!("{scheme}://{host}")
        })
        .unwrap_or_default();
    if next.starts_with('/') {
        format!("{origin}{next}")
    } else {
        format!("{origin}/{next}")
    }
}

/// Current date in UTC+8 as `YYYY-MM-DD`.
#[must_use]
pub fn today() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
        + 8 * 3600;
    let days = seconds.div_euclid(86_400);
    let (year, month, day) = crate::civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

fn epoch_millis(date: &str) -> Result<i64, CasError> {
    let mut parts = date.split('-');
    let year: i64 = parts
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| CasError::InvalidInput(format!("invalid date: {date}")))?;
    let month: i64 = parts
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| CasError::InvalidInput(format!("invalid date: {date}")))?;
    let day: i64 = parts
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| CasError::InvalidInput(format!("invalid date: {date}")))?;
    let days = days_from_civil(year, month, day);
    Ok(days * 86_400_000 - 8 * 3_600_000)
}

/// Days since the Unix epoch for a civil date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_index = (month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Path of the cached OIDC token, under the user's state directory.
fn token_cache_path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".local/state"))
        })?;
    Some(base.join("zzu-campus/sports_token.json"))
}

/// Read a still-fresh token from disk, if any.
fn read_cached_token() -> Option<String> {
    let path = token_cache_path()?;
    let text = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let token = value.get("token")?.as_str()?.to_owned();
    let obtained = value.get("obtainedAt")?.as_u64()?;
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()?
        .as_secs();
    (now.saturating_sub(obtained) < TOKEN_TTL_SECS).then_some(token)
}

/// Persist a freshly obtained token for later processes.
fn write_cached_token(token: &str) {
    let Some(path) = token_cache_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    let body = format!(
        "{{\"token\":{},\"obtainedAt\":{now}}}",
        serde_json::Value::from(token)
    );
    let _ = std::fs::write(path, body);
}

#[cfg(test)]
mod tests {
    use super::{days_from_civil, epoch_millis};

    #[test]
    fn civil_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2026, 12, 14), 20_801);
    }

    #[test]
    fn epoch_is_local_midnight() {
        // 2026-12-14 00:00 +08:00 == 2026-12-13 16:00 UTC
        assert_eq!(epoch_millis("2026-12-14").expect("date"), 1_797_177_600_000);
    }
}
