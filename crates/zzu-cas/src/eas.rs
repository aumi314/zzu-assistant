//! 本科教务（EAMS）客户端：学期、课表、成绩单、考试。
//!
//! 教务系统不单独登录，直接复用统一身份认证的 `user_token`：请求带上
//! `Authorization: <userToken>` 与 `Cookie: userToken=<userToken>` 即可。
//!
//! 与上游 libzzu 的完整实现相比，这里只做**扁平化**的读模型：
//! 课表按「教学班 × 排课场次」铺平成一条条上课记录，成绩与考试同理。
//! 周视图、冲突检测、`.ics` 导出都留给上层按需计算，避免在此重复实现一套日历引擎。

use std::sync::Arc;

use reqwest::Client;
use serde::Serialize;
use serde_json::Value;

use crate::{AuthErrorKind, CasClient, CasError};

/// 本科教务系统根地址。
pub(crate) const EAS_URL: &str = "https://jwxt.zzu.edu.cn";
/// App 端 UA（与统一身份认证保持一致）。
const APP_AGENT: &str = "SWSuperApp/1.1.1()";
/// 单次请求超时。
const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

/// 学期元数据。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Semester {
    /// 学期数字 ID。
    pub id: i64,
    /// 学期代码，如 `2026-2027-1`。
    pub code: String,
    /// 中文名称，如 `2026-2027学年第一学期`。
    pub name_zh: String,
    /// 所属学年。
    pub school_year: String,
    /// 起始日期（`YYYY-MM-DD`）。
    pub start_date: Option<String>,
    /// 结束日期（`YYYY-MM-DD`）。
    pub end_date: Option<String>,
    /// 教学周序号列表。
    pub week_indices: Vec<u32>,
}

/// 一条上课记录（教学班的一次排课场次）。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseSession {
    /// 教学班 ID。
    pub class_id: i64,
    /// 课程名称。
    pub course_name: String,
    /// 课程代码。
    pub course_code: String,
    /// 学分。
    pub credits: Option<f64>,
    /// 课程性质（必修、选修等）。
    pub course_type: Option<String>,
    /// 授课教师（多人以「、」分隔）。
    pub teacher: Option<String>,
    /// 上课地点。
    pub place: Option<String>,
    /// 校区。
    pub campus: Option<String>,
    /// 教学周序号（从 1 开始）。
    pub week_index: Option<u32>,
    /// 星期序号（1 = 周一）。
    pub weekday: Option<u8>,
    /// 起始节次。
    pub start_unit: Option<u8>,
    /// 结束节次。
    pub end_unit: Option<u8>,
    /// 上课日期（`YYYY-MM-DD`）。
    pub date: Option<String>,
    /// 开始时间（`HH:MM`）。
    pub start_time: Option<String>,
    /// 结束时间（`HH:MM`）。
    pub end_time: Option<String>,
    /// 执行状态（正常、停课、调课等）。
    pub state: Option<String>,
    /// 授课类型（理论、实验、实践等）。
    pub lesson_type: Option<String>,
    /// 占用学时数。
    pub periods: Option<u32>,
}

/// 一条课程成绩。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GradeEntry {
    /// 学期名称。
    pub semester: Option<String>,
    /// 课程代码。
    pub course_code: String,
    /// 课程名称。
    pub course_name: String,
    /// 学分。
    pub credits: Option<f64>,
    /// 总评成绩（文本，可能是等级制）。
    pub score: Option<String>,
    /// 绩点。
    pub gp: Option<f64>,
    /// 是否通过。
    pub passed: Option<bool>,
    /// 修读性质（初修、重修等）。
    pub study_type: Option<String>,
    /// 是否重修。
    pub retake: bool,
    /// 成绩状态。
    pub state: Option<String>,
}

/// 一条考试安排。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamEntry {
    /// 课程代码。
    pub course_code: Option<String>,
    /// 课程名称。
    pub course_name: String,
    /// 考试类别（期末、期中、补考等）。
    pub exam_type: Option<String>,
    /// 考试日期（`YYYY-MM-DD`）。
    pub date: Option<String>,
    /// 星期序号（1 = 周一）。
    pub weekday: Option<u8>,
    /// 开始时间（`HH:MM`）。
    pub start_time: Option<String>,
    /// 结束时间（`HH:MM`）。
    pub end_time: Option<String>,
    /// 考场。
    pub place: Option<String>,
    /// 座位号。
    pub seat_number: Option<String>,
}

/// 本科教务客户端，复用统一身份认证会话。
#[derive(Clone)]
pub struct EasClient {
    pub(crate) cas: CasClient,
    pub(crate) http: Client,
    pub(crate) elect_session: Arc<tokio::sync::Mutex<Option<Arc<crate::elect::ElectSession>>>>,
}

impl EasClient {
    /// 基于已登录（或待登录）的统一身份认证客户端创建教务客户端。
    ///
    /// # Errors
    ///
    /// HTTP 客户端初始化失败时返回 [`CasError::Transport`]。
    pub fn new(cas: CasClient) -> Result<Self, CasError> {
        let http = Client::builder()
            .user_agent(APP_AGENT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|error| CasError::Transport(error.to_string()))?;
        Ok(Self {
            cas,
            http,
            elect_session: Arc::new(tokio::sync::Mutex::new(None)),
        })
    }

    /// 校验教务门户会话：请求一次用户信息接口。
    ///
    /// 教务侧不需要单独登录，凭 `user_token` 直接通过；此方法只用来确认令牌有效，
    /// 顺便把上游的错误信息（如令牌过期）提前暴露出来。
    ///
    /// # Errors
    ///
    /// - 统一身份认证尚未登录或令牌不可用时返回 [`CasError::Authentication`]。
    /// - 教务门户拒绝请求或响应无法解析时返回对应错误。
    pub async fn login(&self) -> Result<(), CasError> {
        self.get("/eams-door/api/v1/portal/home/user-info", &[])
            .await?;
        Ok(())
    }

    /// 当前会话是否可用（只检查本地令牌状态，不发网络请求）。
    pub async fn is_logged_in(&self) -> bool {
        self.cas.user_token().await.is_ok()
    }

    /// 查询学生可见的全部学期，最新在前。
    ///
    /// # Errors
    ///
    /// 令牌不可用、网络失败或响应无法解析时返回错误。
    pub async fn semesters(&self) -> Result<Vec<Semester>, CasError> {
        let result = self
            .get("/eams-micro-server/api/v1/semester/std-semesters", &[])
            .await?;
        let mut semesters: Vec<Semester> = Vec::new();
        for raw in result.as_array().cloned().unwrap_or_default() {
            if let Some(semester) = parse_semester(&raw) {
                semesters.push(semester);
            }
        }
        semesters.sort_by_key(|semester| std::cmp::Reverse(semester.id));
        Ok(semesters)
    }

    /// 查询当前学期。
    ///
    /// # Errors
    ///
    /// 令牌不可用、网络失败或响应缺少学期字段时返回错误。
    pub async fn current_semester(&self) -> Result<Semester, CasError> {
        let result = self
            .get("/eams-micro-server/api/v1/semester/current-semester", &[])
            .await?;
        parse_semester(&result).ok_or_else(|| CasError::Decode("当前学期响应缺少 id 或名称".into()))
    }

    /// 查询指定学期的课表（`semester_id` 为 `None` 时取当前学期）。
    ///
    /// 返回铺平后的上课记录，按「教学周 → 星期 → 起始节次 → 课程名」排序。
    ///
    /// # Errors
    ///
    /// 令牌不可用、网络失败或响应结构异常时返回错误。
    pub async fn timetable(
        &self,
        semester_id: Option<i64>,
        include_experiments: bool,
    ) -> Result<Vec<CourseSession>, CasError> {
        let semester = match semester_id {
            Some(id) => id,
            None => self.current_semester().await?.id,
        };
        let path = format!("/eams-micro-server/api/v1/lesson/student/course-table/{semester}");
        let result = self
            .get(
                &path,
                &[(
                    "hasExperiment",
                    if include_experiments { "true" } else { "false" },
                )],
            )
            .await?;
        let mut sessions = Vec::new();
        for entry in result.as_array().cloned().unwrap_or_default() {
            collect_sessions(&entry, &mut sessions);
        }
        sessions.sort_by(|left, right| {
            (
                left.week_index.unwrap_or(u32::MAX),
                left.weekday.unwrap_or(8),
                left.start_unit.unwrap_or(255),
                left.course_name.clone(),
            )
                .cmp(&(
                    right.week_index.unwrap_or(u32::MAX),
                    right.weekday.unwrap_or(8),
                    right.start_unit.unwrap_or(255),
                    right.course_name.clone(),
                ))
        });
        Ok(sessions)
    }

    /// 查询全部学期成绩。
    ///
    /// # Errors
    ///
    /// 令牌不可用、网络失败或响应无法解析时返回错误。
    pub async fn grades(&self) -> Result<Vec<GradeEntry>, CasError> {
        let result = self
            .get("/eams-micro-server/api/v1/grade/student/grades", &[])
            .await?;
        Ok(result
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(parse_grade)
            .collect())
    }

    /// 查询完整成绩单：按学期归并的成绩、累计绩点与专业年级排名。
    ///
    /// 成绩与排名两个接口并发请求；排名接口不可用时只返回成绩部分。
    ///
    /// # Errors
    ///
    /// 令牌不可用、网络失败或成绩响应无法解析时返回错误。
    pub async fn transcript(&self) -> Result<crate::transcript::Transcript, CasError> {
        let (grades, rank) = tokio::join!(
            self.get("/eams-micro-server/api/v1/grade/student/grades", &[]),
            self.get("/eams-micro-server/api/v1/grade/student/gpa-rank", &[]),
        );
        let grades = grades?;
        let rank = rank.ok();
        let empty: Vec<Value> = Vec::new();
        let entries = grades.as_array().unwrap_or(&empty);
        Ok(crate::transcript::build_transcript(entries, rank.as_ref()))
    }

    /// 把某个学期的课表导出为 iCalendar 文本。
    ///
    /// `semester_id` 为空时使用当前学期；停课、调课等异常周次会被跳过。
    ///
    /// # Errors
    ///
    /// 未登录、教务接口不可用或学期不存在时返回 [`CasError`]。
    pub async fn timetable_ics(&self, semester_id: Option<i64>) -> Result<String, CasError> {
        let semester = match semester_id {
            Some(id) => self
                .semesters()
                .await?
                .into_iter()
                .find(|semester| semester.id == id)
                .ok_or_else(|| CasError::InvalidInput(format!("找不到学期 {id}")))?,
            None => self.current_semester().await?,
        };
        let sessions = self.timetable(Some(semester.id), true).await?;
        Ok(crate::calendar::timetable_to_ics(&semester, &sessions))
    }

    /// 与 [`Self::timetable_ics`] 相同，但可指定日历名与课前提醒。
    pub async fn timetable_ics_with(
        &self,
        semester_id: Option<i64>,
        options: &crate::calendar::IcsOptions,
    ) -> Result<String, CasError> {
        let semester = match semester_id {
            Some(id) => self
                .semesters()
                .await?
                .into_iter()
                .find(|semester| semester.id == id)
                .ok_or_else(|| CasError::InvalidInput(format!("找不到学期 {id}")))?,
            None => self.current_semester().await?,
        };
        let sessions = self.timetable(Some(semester.id), true).await?;
        Ok(crate::calendar::timetable_to_ics_with(
            &semester, &sessions, options,
        ))
    }

    /// 查询待考安排（教务只返回尚未结束的考试）。
    ///
    /// # Errors
    ///
    /// 令牌不可用、网络失败或响应无法解析时返回错误。
    pub async fn exams(&self) -> Result<Vec<ExamEntry>, CasError> {
        let result = self
            .get("/eams-micro-server/api/v1/exam/student/exam", &[])
            .await?;
        let mut exams: Vec<ExamEntry> = result
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(parse_exam)
            .collect();
        // 已排定时间的考试在前，未排定的排末尾；同一天按开始时间升序。
        exams.sort_by(|left, right| {
            (
                left.date.is_none(),
                left.date.clone().unwrap_or_default(),
                left.start_time.clone().unwrap_or_default(),
            )
                .cmp(&(
                    right.date.is_none(),
                    right.date.clone().unwrap_or_default(),
                    right.start_time.clone().unwrap_or_default(),
                ))
        });
        Ok(exams)
    }

    /// 发一次带 `user_token` 的 GET 请求并剥掉响应信封。
    pub(crate) async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, CasError> {
        let token = self.cas.user_token().await?;
        let response = self
            .http
            .get(format!("{EAS_URL}{path}"))
            .query(query)
            .header("Authorization", token.as_str())
            .header("Cookie", format!("userToken={token}"))
            .send()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        if !status.is_success() {
            return Err(CasError::Http(format!(
                "HTTP {status}：{}",
                truncate(&body, 200)
            )));
        }
        let value: Value = serde_json::from_str(&body)
            .map_err(|error| CasError::Decode(format!("{}（{}）", error, truncate(&body, 200))))?;
        envelope(value)
    }

    /// 发一次带 `user_token` 的 POST 请求并剥掉响应信封。
    pub(crate) async fn post(&self, path: &str, body: &Value) -> Result<Value, CasError> {
        let token = self.cas.user_token().await?;
        let response = self
            .http
            .post(format!("{EAS_URL}{path}"))
            .header("Authorization", token.as_str())
            .header("Cookie", format!("userToken={token}"))
            .json(body)
            .send()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        if !status.is_success() {
            return Err(CasError::Http(format!(
                "HTTP {status}：{}",
                truncate(&text, 200)
            )));
        }
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| CasError::Decode(format!("{}（{}）", error, truncate(&text, 200))))?;
        envelope(value)
    }
}

/// 剥掉教务统一信封 `{code, msg, result}`。
fn envelope(value: Value) -> Result<Value, CasError> {
    if let Some(code) = value.get("code").and_then(Value::as_i64)
        && code != 0
    {
        let message = value
            .get("msg")
            .or_else(|| value.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("教务接口返回非零状态");
        return Err(remote_error(message));
    }
    if value.get("success").and_then(Value::as_bool) == Some(false) {
        let message = value
            .get("msg")
            .or_else(|| value.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("教务接口返回失败");
        return Err(remote_error(message));
    }
    if let Some(status) = value.get("result").and_then(Value::as_i64)
        && let Some(data) = value.get("data")
    {
        if status != 0 {
            let message = value
                .get("message")
                .or_else(|| value.get("msg"))
                .and_then(Value::as_str)
                .unwrap_or("教务接口返回非零状态");
            return Err(remote_error(message));
        }
        return Ok(data.clone());
    }
    match value.get("result") {
        Some(result) => Ok(result.clone()),
        None => Err(CasError::Decode("教务响应缺少 result 字段".into())),
    }
}

/// 把教务侧的「令牌失效」类提示映射成认证错误，其余归为业务失败。
fn remote_error(message: &str) -> CasError {
    let lowered = message.to_lowercase();
    if lowered.contains("token") || message.contains("登录") || message.contains("未授权") {
        CasError::Authentication {
            kind: AuthErrorKind::TokenExpired,
            message: message.to_string(),
        }
    } else {
        CasError::Remote(message.to_string())
    }
}

#[allow(dead_code)]
pub(crate) fn truncate_text(text: &str, limit: usize) -> String {
    truncate(text, limit)
}

fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let head: String = text.chars().take(limit).collect();
    format!("{head}…")
}

/// 从任意 JSON 值里尽力取一段文本：字符串原样返回；数字转字符串；
/// 对象则依次尝试 `nameZh` / `textZh` / `code` / `name`。
pub(crate) fn text_of(value: Option<&Value>) -> Option<String> {
    let value = value?;
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        Value::Number(number) => Some(number.to_string()),
        Value::Object(_) => ["nameZh", "textZh", "code", "name", "value"]
            .iter()
            .find_map(|key| text_of(value.get(*key))),
        _ => None,
    }
}

pub(crate) fn number_of(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }
}

pub(crate) fn integer_of(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn parse_semester(raw: &Value) -> Option<Semester> {
    let id = integer_of(raw.get("id"))?;
    let name_zh = text_of(raw.get("nameZh"))
        .or_else(|| text_of(raw.get("name")))
        .unwrap_or_else(|| format!("学期 {id}"));
    let week_indices = raw
        .get("weekIndices")
        .and_then(Value::as_array)
        .map(|weeks| {
            weeks
                .iter()
                .filter_map(|week| integer_of(Some(week)).and_then(|w| u32::try_from(w).ok()))
                .collect()
        })
        .unwrap_or_default();
    Some(Semester {
        id,
        code: text_of(raw.get("code")).unwrap_or_default(),
        name_zh,
        school_year: text_of(raw.get("schoolYear")).unwrap_or_default(),
        start_date: text_of(raw.get("startDate")),
        end_date: text_of(raw.get("endDate")),
        week_indices,
    })
}

/// 把一条教学班记录铺平成上课记录。
fn collect_sessions(entry: &Value, out: &mut Vec<CourseSession>) {
    let class_id = integer_of(entry.get("id")).unwrap_or_default();
    let course = entry.get("course");
    let course_name = text_of(course.and_then(|value| value.get("nameZh")))
        .or_else(|| text_of(entry.get("courseNameZh")))
        .unwrap_or_else(|| format!("课程 {class_id}"));
    let course_code = text_of(course.and_then(|value| value.get("code"))).unwrap_or_default();
    let credits = number_of(course.and_then(|value| value.get("credits")));
    let course_type = text_of(entry.get("courseType"));
    let campus = text_of(entry.get("campus"));
    let teachers: Vec<String> = entry
        .get("teacherAssignmentList")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(|item| text_of(Some(item))).collect())
        .unwrap_or_default();
    let teacher = (!teachers.is_empty()).then(|| teachers.join("、"));

    let schedules = entry
        .get("schedules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for schedule in schedules {
        let room = schedule.get("room");
        let place = text_of(room).or_else(|| text_of(schedule.get("customPlace")));
        out.push(CourseSession {
            class_id,
            course_name: course_name.clone(),
            course_code: course_code.clone(),
            credits,
            course_type: course_type.clone(),
            teacher: text_of(schedule.get("teacherName")).or_else(|| teacher.clone()),
            place,
            campus: text_of(room.and_then(|value| value.get("campus"))).or_else(|| campus.clone()),
            week_index: integer_of(schedule.get("weekIndex"))
                .and_then(|week| u32::try_from(week).ok()),
            weekday: integer_of(schedule.get("weekday")).and_then(|day| u8::try_from(day).ok()),
            start_unit: integer_of(schedule.get("startUnit"))
                .and_then(|unit| u8::try_from(unit).ok()),
            end_unit: integer_of(schedule.get("endUnit")).and_then(|unit| u8::try_from(unit).ok()),
            date: text_of(schedule.get("date")),
            start_time: time_of(schedule.get("startTime")),
            end_time: time_of(schedule.get("endTime")),
            state: text_of(schedule.get("state")),
            lesson_type: text_of(schedule.get("lessonType")),
            periods: integer_of(schedule.get("periods"))
                .and_then(|value| u32::try_from(value).ok()),
        });
    }
}

/// 把上游时间值转成 `HH:MM` 文本：支持 `"08:00"`、`"08:00:00"`、对象形式，
/// 以及教务常见的 `HHMM` 整数（`1600` → `"16:00"`）。
pub(crate) fn time_of(value: Option<&Value>) -> Option<String> {
    let value = value?;
    if let Some(hhmm) = value.as_i64() {
        return hhmm_text(hhmm);
    }
    let text = text_of(Some(value))?;
    let head = text.split([' ', 'T']).next_back().unwrap_or(&text);
    if !head.contains(':') {
        return head.trim().parse::<i64>().ok().and_then(hhmm_text);
    }
    let mut parts = head.split(':');
    let hour: u32 = parts.next()?.trim().parse().ok()?;
    let minute: u32 = parts.next().unwrap_or("00").trim().parse().unwrap_or(0);
    if hour > 23 || minute > 59 {
        return None;
    }
    Some(format!("{hour:02}:{minute:02}"))
}

/// `HHMM` 整数（如 `1600`、`800`）→ `"HH:MM"`；`0` 与非法值视为未设置。
fn hhmm_text(value: i64) -> Option<String> {
    if !(1..=2359).contains(&value) {
        return None;
    }
    let (hour, minute) = (value / 100, value % 100);
    if hour > 23 || minute > 59 {
        return None;
    }
    Some(format!("{hour:02}:{minute:02}"))
}

fn parse_grade(raw: &Value) -> Option<GradeEntry> {
    let course_name = text_of(raw.get("courseNameZh"))
        .or_else(|| text_of(raw.get("courseName")))
        .or_else(|| text_of(raw.get("course")))?;
    let semester = raw
        .get("semester")
        .and_then(|value| text_of(value.get("nameZh")).or_else(|| text_of(Some(value))));
    Some(GradeEntry {
        semester,
        course_code: text_of(raw.get("courseCode")).unwrap_or_default(),
        course_name,
        credits: number_of(raw.get("credits")),
        score: text_of(raw.get("finalGrade")),
        gp: number_of(raw.get("gp")),
        passed: raw.get("passed").and_then(Value::as_bool),
        study_type: text_of(raw.get("studyType")),
        retake: raw.get("retake").and_then(Value::as_bool).unwrap_or(false),
        state: text_of(raw.get("state")),
    })
}

fn parse_exam(raw: &Value) -> Option<ExamEntry> {
    let course_name = text_of(raw.get("courseNameZh"))
        .or_else(|| text_of(raw.get("courseName")))
        .or_else(|| text_of(raw.get("course")))?;
    Some(ExamEntry {
        course_code: text_of(raw.get("courseCode")),
        course_name,
        exam_type: text_of(raw.get("examType")),
        date: text_of(raw.get("date")).or_else(|| text_of(raw.get("examDate"))),
        weekday: integer_of(raw.get("weekday").or_else(|| raw.get("weekDay")))
            .and_then(|day| u8::try_from(day).ok()),
        start_time: time_of(raw.get("startTime")),
        end_time: time_of(raw.get("endTime")),
        place: text_of(raw.get("place")),
        seat_number: text_of(raw.get("seatNumber").or_else(|| raw.get("seatNo"))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn envelope_rejects_nonzero_code() {
        let error = envelope(json!({ "code": 401, "msg": "token 已过期" })).unwrap_err();
        assert!(matches!(
            error,
            CasError::Authentication {
                kind: AuthErrorKind::TokenExpired,
                ..
            }
        ));

        let error = envelope(json!({ "code": 500, "msg": "服务器内部错误" })).unwrap_err();
        assert!(matches!(error, CasError::Remote(message) if message.contains("内部错误")));
    }

    #[test]
    fn envelope_extracts_result() {
        let value = envelope(json!({ "code": 0, "result": [1, 2, 3] })).unwrap();
        assert_eq!(value, json!([1, 2, 3]));
        let value = envelope(json!({ "success": true, "result": { "id": 7 } })).unwrap();
        assert_eq!(value["id"], 7);
    }

    #[test]
    fn envelope_extracts_numeric_result_with_data() {
        let value = envelope(json!({ "result": 0, "message": null, "data": [1, 2] })).unwrap();
        assert_eq!(value, json!([1, 2]));
        let error =
            envelope(json!({ "result": 1, "message": "参数不合法", "data": null })).unwrap_err();
        assert!(matches!(error, CasError::Remote(message) if message.contains("参数不合法")));
    }

    #[test]
    fn envelope_requires_result() {
        assert!(matches!(
            envelope(json!({ "code": 0 })),
            Err(CasError::Decode(_))
        ));
    }

    #[test]
    fn text_of_handles_shapes() {
        assert_eq!(text_of(Some(&json!("  教务处 "))).unwrap(), "教务处");
        assert_eq!(text_of(Some(&json!(""))), None);
        assert_eq!(text_of(Some(&json!(12))).unwrap(), "12");
        assert_eq!(
            text_of(Some(&json!({ "nameZh": "主校区", "code": "1" }))).unwrap(),
            "主校区"
        );
        assert_eq!(text_of(Some(&json!({ "code": "MATH" }))).unwrap(), "MATH");
        assert!(text_of(Some(&Value::Null)).is_none());
    }

    #[test]
    fn time_of_normalizes() {
        assert_eq!(time_of(Some(&json!("08:00"))).unwrap(), "08:00");
        assert_eq!(time_of(Some(&json!("8:5"))).unwrap(), "08:05");
        assert_eq!(
            time_of(Some(&json!("2026-09-07 14:30:00"))).unwrap(),
            "14:30"
        );
        assert!(time_of(Some(&json!("上午"))).is_none());
        assert!(time_of(None).is_none());
    }

    #[test]
    fn time_of_reads_hhmm_numbers() {
        assert_eq!(time_of(Some(&json!(1600))).unwrap(), "16:00");
        assert_eq!(time_of(Some(&json!(800))).unwrap(), "08:00");
        assert_eq!(time_of(Some(&json!(1430))).unwrap(), "14:30");
        assert_eq!(time_of(Some(&json!("940"))).unwrap(), "09:40");
        assert!(time_of(Some(&json!(0))).is_none());
        assert!(time_of(Some(&json!(2400))).is_none());
        assert!(time_of(Some(&json!(1260))).is_none());
    }

    #[test]
    fn parse_semester_reads_weeks() {
        let raw = json!({
            "id": 2026,
            "code": "2026-2027-1",
            "nameZh": "2026-2027学年第一学期",
            "schoolYear": "2026-2027",
            "startDate": "2026-09-07",
            "endDate": "2027-01-17",
            "weekIndices": [1, 2, 3, 4]
        });
        let semester = parse_semester(&raw).unwrap();
        assert_eq!(semester.id, 2026);
        assert_eq!(semester.name_zh, "2026-2027学年第一学期");
        assert_eq!(semester.start_date.as_deref(), Some("2026-09-07"));
        assert_eq!(semester.week_indices, vec![1, 2, 3, 4]);
    }

    #[test]
    fn collect_sessions_flattens_schedules() {
        let entry = json!({
            "id": 9001,
            "course": { "nameZh": "高等数学", "code": "MATH1001", "credits": 5.0 },
            "courseType": { "nameZh": "必修" },
            "campus": { "nameZh": "主校区" },
            "teacherAssignmentList": ["张老师", "李老师"],
            "schedules": [
                {
                    "weekday": 1,
                    "startUnit": 1,
                    "endUnit": 2,
                    "weekIndex": 3,
                    "date": "2026-09-21",
                    "startTime": "08:00",
                    "endTime": "09:40",
                    "room": { "nameZh": "南1-201", "building": { "nameZh": "南1" }, "campus": { "nameZh": "主校区" } },
                    "teacherName": "张老师",
                    "state": { "nameZh": "正常" },
                    "lessonType": { "nameZh": "理论" },
                    "periods": 2
                },
                {
                    "weekday": 3,
                    "startUnit": 3,
                    "endUnit": 4,
                    "weekIndex": 3,
                    "customPlace": "实验楼 302"
                }
            ]
        });
        let mut out = Vec::new();
        collect_sessions(&entry, &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].course_name, "高等数学");
        assert_eq!(out[0].credits, Some(5.0));
        assert_eq!(out[0].teacher.as_deref(), Some("张老师"));
        assert_eq!(out[0].place.as_deref(), Some("南1-201"));
        assert_eq!(out[0].campus.as_deref(), Some("主校区"));
        assert_eq!(out[0].start_time.as_deref(), Some("08:00"));
        assert_eq!(out[0].state.as_deref(), Some("正常"));
        assert_eq!(out[1].place.as_deref(), Some("实验楼 302"));
        // 未提供 teacherName 的场次回落到教学班教师列表。
        assert_eq!(out[1].teacher.as_deref(), Some("张老师、李老师"));
        assert_eq!(out[1].weekday, Some(3));
    }

    #[test]
    fn parse_grade_and_exam() {
        let grade = parse_grade(&json!({
            "semester": { "nameZh": "2025-2026学年第二学期" },
            "courseCode": "MATH1001",
            "courseNameZh": "高等数学",
            "credits": 5,
            "finalGrade": "92",
            "gp": 4.2,
            "passed": true,
            "studyType": { "nameZh": "初修" },
            "retake": false,
            "state": "PUBLISHED"
        }))
        .unwrap();
        assert_eq!(grade.semester.as_deref(), Some("2025-2026学年第二学期"));
        assert_eq!(grade.score.as_deref(), Some("92"));
        assert_eq!(grade.gp, Some(4.2));
        assert_eq!(grade.study_type.as_deref(), Some("初修"));

        let exam = parse_exam(&json!({
            "courseNameZh": "线性代数",
            "examDate": "2026-12-25",
            "weekDay": 5,
            "startTime": "09:00:00",
            "endTime": "11:00:00",
            "place": "南1-101",
            "seatNo": "32",
            "examType": { "nameZh": "期末考试" }
        }))
        .unwrap();
        assert_eq!(exam.date.as_deref(), Some("2026-12-25"));
        assert_eq!(exam.weekday, Some(5));
        assert_eq!(exam.start_time.as_deref(), Some("09:00"));
        assert_eq!(exam.seat_number.as_deref(), Some("32"));
        assert_eq!(exam.exam_type.as_deref(), Some("期末考试"));
    }
}
