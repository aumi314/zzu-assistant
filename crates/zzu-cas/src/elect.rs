//! 选课（学生端 course-selection 子系统）。
//!
//! 郑州大学本科生选课不在 `eams-micro-server` 里，而是独立的 SPA：
//!
//! ```text
//! CAS(idToken) → /student/sso/login → /student/for-std/course-select
//!              → 302 到 /course-selection/?token=JWT
//!              → API: /course-selection-api/api/v1/student/course-select/*
//! ```
//!
//! 鉴权用 `Authorization: <JWT>`；学生内部 id 通过 `/multiple-students` 用学号换出来。

use std::sync::Arc;

use reqwest::Client;
use serde::Serialize;
use serde_json::{Value, json};

use crate::CasError;
use crate::eas::EasClient;

/// 学生端 SSO 入口。
const STUDENT_LOGIN_URL: &str = "https://jwxt.zzu.edu.cn/student/sso/login";
/// 选课入口页（返回一个带 JWT 的跳转脚本）。
const SELECT_PAGE_URL: &str = "https://jwxt.zzu.edu.cn/student/for-std/course-select";
/// 选课 API 根。
const API_BASE: &str = "https://jwxt.zzu.edu.cn/course-selection-api";
/// 学生端接口前缀。
const API: &str = "/api/v1/student/course-select";

/// 一个选课轮次。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElectRound {
    /// 轮次 id。
    pub id: String,
    /// 轮次名称。
    pub name: String,
    /// 开始时间（原样文本）。
    pub start_at: Option<String>,
    /// 结束时间（原样文本）。
    pub end_at: Option<String>,
    /// 状态文本。
    pub status: Option<String>,
}

/// 一门可选课程（教学班）。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElectCourse {
    /// 教学班 id。
    pub id: String,
    /// 课程代码。
    pub code: String,
    /// 课程名称。
    pub name: String,
    /// 教师。
    pub teacher: Option<String>,
    /// 学分。
    pub credits: Option<f64>,
    /// 容量上限。
    pub capacity: Option<i64>,
    /// 已选人数。
    pub selected: Option<i64>,
    /// 上课时间。
    pub time_text: Option<String>,
    /// 上课地点。
    pub place: Option<String>,
    /// 课程类别。
    pub category: Option<String>,
    /// 备注。
    pub remark: Option<String>,
    /// 是否与已选课程冲突。
    pub conflict: bool,
    /// 是否已经选中。
    pub chosen: bool,
}

impl ElectCourse {
    /// 剩余名额。
    pub fn remaining(&self) -> Option<i64> {
        match (self.capacity, self.selected) {
            (Some(cap), Some(sel)) => Some((cap - sel).max(0)),
            _ => None,
        }
    }

    /// 是否还有名额。
    pub fn has_seat(&self) -> bool {
        self.remaining().map(|n| n > 0).unwrap_or(true)
    }
}

/// 一次选课/退课的结果。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElectOutcome {
    /// 是否成功。
    pub ok: bool,
    /// 业务码（原样）。
    pub code: Option<String>,
    /// 服务端消息。
    pub message: String,
}

/// 选课会话：JWT + 学生内部 id。
pub(crate) struct ElectSession {
    client: Client,
    jwt: String,
    student_id: i64,
    student_code: String,
}

impl EasClient {
    /// 拿到（并缓存）选课会话。
    async fn elect_session(&self) -> Result<Arc<ElectSession>, CasError> {
        if let Some(session) = self.elect_session.lock().await.clone() {
            return Ok(session);
        }
        let session = Arc::new(self.elect_login().await?);
        *self.elect_session.lock().await = Some(session.clone());
        Ok(session)
    }

    /// 走一遍 CAS → 学生端 → 选课 JWT 的登录链。
    async fn elect_login(&self) -> Result<ElectSession, CasError> {
        let token = self.cas.user_token().await?;
        let client = Client::builder()
            .cookie_store(true)
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/120 Safari/537.36")
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|err| CasError::Transport(err.to_string()))?;

        let sso = format!(
            "https://cas.s.zzu.edu.cn/cas/login?service={}&idToken={}",
            urlencode(STUDENT_LOGIN_URL),
            token
        );
        let response = client
            .get(sso)
            .send()
            .await
            .map_err(|err| CasError::Transport(err.to_string()))?;
        let status = response.status().as_u16();
        if !(200..400).contains(&status) {
            return Err(CasError::Http(format!("学生端 SSO 返回 HTTP {status}")));
        }

        let page = client
            .get(SELECT_PAGE_URL)
            .send()
            .await
            .map_err(|err| CasError::Transport(err.to_string()))?
            .error_for_status()
            .map_err(|err| CasError::Http(err.to_string()))?
            .text()
            .await
            .map_err(|err| CasError::Decode(err.to_string()))?;
        let jwt = extract_jwt(&page).ok_or_else(|| {
            CasError::Decode("选课入口页里没有找到 token（可能未开放选课或页面改版）".into())
        })?;

        let students = api_json(
            &client,
            &jwt,
            "GET",
            &format!("{API}/multiple-students"),
            None,
        )
        .await?;
        let list = items_of(&students);
        let account = self.cas.account().to_string();
        let chosen = list
            .iter()
            .find(|item| {
                text_of(item, &["code", "studentCode"]).as_deref() == Some(account.as_str())
            })
            .or_else(|| list.first())
            .ok_or_else(|| CasError::Remote("当前账号没有对应的选课学生身份".into()))?;
        let student_id =
            int_of(chosen, &["id"]).ok_or_else(|| CasError::Decode("学生身份缺少 id".into()))?;
        let student_code = text_of(chosen, &["code", "studentCode"]).unwrap_or_default();

        Ok(ElectSession {
            client,
            jwt,
            student_id,
            student_code,
        })
    }

    /// 选课子系统自我诊断：返回可直接打印的中文行。
    pub async fn elect_probe(&self) -> Result<Vec<String>, CasError> {
        let mut lines = Vec::new();
        match self.elect_session().await {
            Ok(session) => {
                lines.push(format!(
                    "选课登录: ok（学生 {} / 内部 id {}）",
                    session.student_code, session.student_id
                ));
                match api_json(
                    &session.client,
                    &session.jwt,
                    "GET",
                    &format!("{API}/getCurrentDateTime"),
                    None,
                )
                .await
                {
                    Ok(value) => lines.push(format!(
                        "服务器时间: {}",
                        value_text(&value).unwrap_or_default()
                    )),
                    Err(err) => lines.push(format!("服务器时间: 失败（{err}）")),
                }
                match self.elect_rounds().await {
                    Ok(rounds) if rounds.is_empty() => {
                        lines.push("选课轮次: 0（当前没有开放中的选课轮次）".into())
                    }
                    Ok(rounds) => lines.push(format!(
                        "选课轮次: {} 个（用 eas elect rounds 查看）",
                        rounds.len()
                    )),
                    Err(err) => lines.push(format!("选课轮次: 失败（{err}）")),
                }
            }
            Err(err) => lines.push(format!("选课登录: 失败（{err}）")),
        }
        lines.push(format!("接口: {API_BASE}{API}"));
        Ok(lines)
    }

    /// 当前开放的选课轮次。
    pub async fn elect_rounds(&self) -> Result<Vec<ElectRound>, CasError> {
        let session = self.elect_session().await?;
        let value = api_json(
            &session.client,
            &session.jwt,
            "GET",
            &format!("{API}/open-turns/{}", session.student_id),
            None,
        )
        .await?;
        Ok(items_of(&value).iter().map(parse_round).collect())
    }

    /// 本轮可选课程（按关键字过滤）。
    pub async fn elect_courses(
        &self,
        turn: &str,
        keyword: Option<&str>,
    ) -> Result<Vec<ElectCourse>, CasError> {
        let session = self.elect_session().await?;
        let turn_id = parse_id(turn)?;
        let mut body = json!({
            "turnId": turn_id,
            "studentId": session.student_id,
            "pageNo": 1,
            "pageSize": 200,
        });
        if let Some(keyword) = keyword.filter(|keyword| !keyword.is_empty()) {
            body["searchText"] = json!(keyword);
            body["keyword"] = json!(keyword);
        }
        let value = api_json(
            &session.client,
            &session.jwt,
            "POST",
            &format!("{API}/query-lesson/{}/{}", session.student_id, turn_id),
            Some(&body),
        )
        .await?;
        Ok(items_of(&value).iter().map(parse_course).collect())
    }

    /// 本轮已选课程。
    pub async fn elect_mine(&self, turn: &str) -> Result<Vec<ElectCourse>, CasError> {
        let session = self.elect_session().await?;
        let turn_id = parse_id(turn)?;
        let value = api_json(
            &session.client,
            &session.jwt,
            "GET",
            &format!("{API}/selected-lessons/{}/{}", turn_id, session.student_id),
            None,
        )
        .await?;
        Ok(items_of(&value).iter().map(parse_course).collect())
    }

    /// 选课（教学班 id）。
    pub async fn elect_take(&self, turn: &str, lesson: &str) -> Result<ElectOutcome, CasError> {
        self.elect_request("add", turn, lesson).await
    }

    /// 退课（教学班 id）。
    pub async fn elect_drop(&self, turn: &str, lesson: &str) -> Result<ElectOutcome, CasError> {
        self.elect_request("drop", turn, lesson).await
    }

    /// 选/退课统一流程：预检 →（必要时）轮询预检 → 提交 → 轮询结果。
    async fn elect_request(
        &self,
        kind: &str,
        turn: &str,
        lesson: &str,
    ) -> Result<ElectOutcome, CasError> {
        let session = self.elect_session().await?;
        let turn_id = parse_id(turn)?;
        let lesson_id = parse_id(lesson)?;
        let body = json!({
            "studentId": session.student_id,
            "turnId": turn_id,
            "lessonIds": [lesson_id],
            "courseSelectType": kind,
        });

        let predicate = api_json(
            &session.client,
            &session.jwt,
            "POST",
            &format!("{API}/{kind}-predicate"),
            Some(&body),
        )
        .await?;
        if let Some(message) = failure_of(&predicate) {
            return Ok(ElectOutcome {
                ok: false,
                code: code_of(&predicate),
                message,
            });
        }
        if let Some(request_id) = request_id_of(&predicate) {
            let verdict = self
                .elect_poll(&session, "predicate-response", &request_id)
                .await?;
            if let Some(message) = failure_of(&verdict) {
                return Ok(ElectOutcome {
                    ok: false,
                    code: code_of(&verdict),
                    message,
                });
            }
        }

        let submitted = api_json(
            &session.client,
            &session.jwt,
            "POST",
            &format!("{API}/{kind}-request"),
            Some(&body),
        )
        .await?;
        if let Some(message) = failure_of(&submitted) {
            return Ok(ElectOutcome {
                ok: false,
                code: code_of(&submitted),
                message,
            });
        }
        if let Some(request_id) = request_id_of(&submitted) {
            let verdict = self
                .elect_poll(&session, "add-drop-response", &request_id)
                .await?;
            let ok = verdict
                .get("success")
                .and_then(Value::as_bool)
                .unwrap_or_else(|| failure_of(&verdict).is_none());
            let message = text_of(&verdict, &["message", "msg"]).unwrap_or_else(|| {
                if ok {
                    "已提交".into()
                } else {
                    "未通过".into()
                }
            });
            return Ok(ElectOutcome {
                ok,
                code: code_of(&verdict),
                message,
            });
        }
        Ok(ElectOutcome {
            ok: true,
            code: code_of(&submitted),
            message: text_of(&submitted, &["message", "msg"]).unwrap_or_else(|| "已提交".into()),
        })
    }

    /// 轮询结果（最多 10 次，每次 500 毫秒）。
    async fn elect_poll(
        &self,
        session: &ElectSession,
        path: &str,
        request_id: &str,
    ) -> Result<Value, CasError> {
        let url = format!("{API}/{path}/{}/{}", session.student_id, request_id);
        let mut last = Value::Null;
        for _ in 0..10 {
            last = api_json(&session.client, &session.jwt, "GET", &url, None).await?;
            let pending = last
                .get("status")
                .and_then(Value::as_str)
                .is_some_and(|status| status.eq_ignore_ascii_case("PENDING"));
            if !pending {
                return Ok(last);
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        Ok(last)
    }
}

/// GET/POST 选课 API，返回 `data`（或整包）。
async fn api_json(
    client: &Client,
    jwt: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, CasError> {
    let url = format!("{API_BASE}{path}");
    let request = match method {
        "POST" => client.post(&url).json(body.unwrap_or(&Value::Null)),
        _ => client.get(&url),
    }
    .header("Authorization", jwt)
    .header("Accept", "application/json");

    let response = request
        .send()
        .await
        .map_err(|err| CasError::Transport(err.to_string()))?;
    let status = response.status().as_u16();
    let text = response
        .text()
        .await
        .map_err(|err| CasError::Decode(err.to_string()))?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| CasError::Decode(format!("HTTP {status}: {}", truncate(&text, 160))))?;
    if status >= 400 {
        let message =
            text_of(&value, &["message", "error"]).unwrap_or_else(|| truncate(&text, 120));
        return Err(CasError::Remote(message));
    }
    if let Some(result) = value.get("result").and_then(Value::as_i64)
        && result != 0
    {
        let message =
            text_of(&value, &["message", "msg"]).unwrap_or_else(|| format!("业务码 {result}"));
        return Err(CasError::Remote(message));
    }
    Ok(value
        .get("data")
        .cloned()
        .filter(|data| !data.is_null())
        .unwrap_or(value))
}

/// 从入口页脚本里抠出 JWT。
fn extract_jwt(page: &str) -> Option<String> {
    let start = page.find("token=")? + "token=".len();
    let rest = &page[start..];
    let end = rest.find(['\'', '"', '&', '<']).unwrap_or(rest.len());
    let jwt = rest[..end].trim();
    if jwt.split('.').count() == 3 {
        Some(jwt.to_string())
    } else {
        None
    }
}

/// 列表容器兼容取法。
fn items_of(value: &Value) -> Vec<Value> {
    match value {
        Value::Array(items) => items.clone(),
        Value::Object(map) => {
            for key in [
                "data", "list", "records", "rows", "items", "lessons", "content", "result",
            ] {
                if let Some(Value::Array(items)) = map.get(key) {
                    return items.clone();
                }
            }
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn parse_round(value: &Value) -> ElectRound {
    let id = text_of(value, &["id", "turnId"]).unwrap_or_default();
    ElectRound {
        name: text_of(value, &["name", "nameZh", "turnName"])
            .unwrap_or_else(|| format!("轮次 {id}")),
        start_at: text_of(
            value,
            &["beginTime", "startTime", "selectBeginTime", "beginAt"],
        ),
        end_at: text_of(value, &["endTime", "selectEndTime", "endAt"]),
        status: text_of(value, &["status", "statusName", "state"]),
        id,
    }
}

fn parse_course(value: &Value) -> ElectCourse {
    let id = text_of(value, &["id", "lessonId"]).unwrap_or_default();
    ElectCourse {
        code: text_of(value, &["code", "courseCode", "lessonCode"]).unwrap_or_default(),
        name: text_of(
            value,
            &["nameZh", "name", "courseName", "lessonName", "course"],
        )
        .unwrap_or_else(|| format!("教学班 {id}")),
        teacher: text_of(value, &["teachers", "teacherNames", "teacher"]),
        credits: float_of(value, &["credits", "credit"]),
        capacity: int_of(value, &["limitCount", "maxCount", "capacity", "limit"]),
        selected: int_of(
            value,
            &["stdCount", "selectedCount", "currentCount", "takeCount"],
        ),
        time_text: text_of(value, &["timeText", "timeStr", "arrangeText"]),
        place: text_of(value, &["place", "room", "placeText"]),
        category: text_of(value, &["courseTypeName", "lessonTypeName", "category"]),
        remark: text_of(value, &["remark", "note", "memo"]),
        conflict: bool_of(value, &["conflict", "isConflict", "timeConflict"]),
        chosen: bool_of(value, &["selected", "chosen", "isSelected", "added"]),
        id,
    }
}

fn code_of(value: &Value) -> Option<String> {
    text_of(value, &["code", "status"])
}

fn failure_of(value: &Value) -> Option<String> {
    if let Some(success) = value.get("success").and_then(Value::as_bool)
        && !success
    {
        return Some(text_of(value, &["message", "msg"]).unwrap_or_else(|| "预检未通过".into()));
    }
    None
}

fn request_id_of(value: &Value) -> Option<String> {
    text_of(value, &["requestId", "request_id", "id"])
}

fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        other => text_of(other, &["value", "text"]),
    }
}

fn truncate(text: &str, limit: usize) -> String {
    let mut out: String = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        out.push('…');
    }
    out
}

fn urlencode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn parse_id(text: &str) -> Result<i64, CasError> {
    text.trim()
        .parse::<i64>()
        .map_err(|_| CasError::InvalidInput(format!("需要数字 id，收到 {text}")))
}

fn text_of(value: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        match value.get(*key) {
            Some(Value::String(text)) if !text.trim().is_empty() => {
                return Some(text.trim().to_string());
            }
            Some(Value::Number(number)) => return Some(number.to_string()),
            Some(Value::Object(map)) => {
                for inner in ["nameZh", "name", "textZh", "text", "code", "value"] {
                    if let Some(Value::String(text)) = map.get(inner) {
                        return Some(text.clone());
                    }
                }
            }
            Some(Value::Array(items)) => {
                let names: Vec<String> = items
                    .iter()
                    .filter_map(|item| {
                        item.get("nameZh")
                            .or_else(|| item.get("name"))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .collect();
                if !names.is_empty() {
                    return Some(names.join("、"));
                }
            }
            _ => {}
        }
    }
    None
}

fn int_of(value: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter().find_map(|key| match value.get(*key) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|n| n as i64)),
        Some(Value::String(text)) => text.trim().parse::<i64>().ok(),
        _ => None,
    })
}

fn float_of(value: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|key| match value.get(*key) {
        Some(Value::Number(number)) => number.as_f64(),
        Some(Value::String(text)) => text.trim().parse::<f64>().ok(),
        _ => None,
    })
}

fn bool_of(value: &Value, keys: &[&str]) -> bool {
    keys.iter().any(|key| match value.get(*key) {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) => matches!(text.as_str(), "true" | "1" | "Y" | "yes"),
        Some(Value::Number(number)) => number.as_i64() == Some(1),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_course() -> ElectCourse {
        ElectCourse {
            id: "1".into(),
            code: "X".into(),
            name: "课".into(),
            teacher: None,
            credits: Some(2.0),
            capacity: Some(50),
            selected: Some(50),
            time_text: None,
            place: None,
            category: None,
            remark: None,
            conflict: false,
            chosen: false,
        }
    }

    #[test]
    fn remaining_seats() {
        let course = sample_course();
        assert_eq!(course.remaining(), Some(0));
        assert!(!course.has_seat());
    }

    #[test]
    fn parse_nested_course() {
        let raw = json!({
            "id": 9,
            "course": {"nameZh": "高数"},
            "code": "MATH1",
            "teachers": [{"nameZh": "张三"}, {"nameZh": "李四"}],
            "limitCount": 30,
            "stdCount": 12
        });
        let course = parse_course(&raw);
        assert_eq!(course.name, "高数");
        assert_eq!(course.code, "MATH1");
        assert_eq!(course.teacher.as_deref(), Some("张三、李四"));
        assert_eq!(course.remaining(), Some(18));
    }

    #[test]
    fn items_container() {
        assert_eq!(items_of(&json!({"data": [1, 2]})).len(), 2);
        assert_eq!(items_of(&json!([1, 2, 3])).len(), 3);
        assert!(items_of(&json!({"foo": 1})).is_empty());
    }

    #[test]
    fn pull_jwt_from_page() {
        let page = "var url = 'https://jwxt.zzu.edu.cn/course-selection/?token=aaa.bbb.ccc';";
        assert_eq!(extract_jwt(page).as_deref(), Some("aaa.bbb.ccc"));
        assert!(extract_jwt("<html>没有</html>").is_none());
    }

    #[test]
    fn parse_round_id_and_name() {
        let round = parse_round(&json!({"turnId": 7, "turnName": "第一轮", "status": "OPEN"}));
        assert_eq!(round.id, "7");
        assert_eq!(round.name, "第一轮");
    }
}
