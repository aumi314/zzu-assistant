//! 培养方案完成情况：按培养类别（主修 / 辅修等）汇总学分、模块与课程达成度。
//!
//! 教务把培养方案拆成「类别 → 模块 → 子模块 → 课程」四层树，
//! 每层都带要求学分与实际已通过 / 在修 / 免修学分。
//! 这里保留树的形状（`modules[].children`），同时把常用汇总提到顶层，
//! 方便 CLI 与界面直接展示，不必自己递归。

use serde::Serialize;
use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::eas::{integer_of, number_of, text_of};
use crate::{CasError, EasClient};

/// 并发拉取培养类别的上限。
const TYPE_CONCURRENCY: usize = 4;

/// 一条培养方案的完成情况。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgramCompletion {
    /// 培养类别代码（如 `01`）。
    pub cultivate_code: String,
    /// 培养类别名称（如「主修」）。
    pub cultivate_name: String,
    /// 要求总学分。
    pub required_credits: Option<f64>,
    /// 已通过学分。
    pub passed_credits: f64,
    /// 在修学分。
    pub taking_credits: f64,
    /// 要求模块数。
    pub required_module_count: u32,
    /// 顶层模块。
    pub modules: Vec<PlanModule>,
    /// 方案外课程（多修、转专业带入等）。
    pub out_of_plan_courses: Vec<PlanCourse>,
}

impl ProgramCompletion {
    /// 完成度百分比（0–100，四舍五入到一位小数）；要求学分为 0 时返回 `None`。
    pub fn progress_percent(&self) -> Option<f64> {
        let required = self.required_credits?;
        if required <= 0.0 {
            return None;
        }
        Some(((self.passed_credits / required) * 1000.0).round() / 10.0)
    }
}

/// 培养方案中的一个模块。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanModule {
    /// 模块类别名称。
    pub kind: Option<String>,
    /// 要求学分。
    pub required_credits: Option<f64>,
    /// 要求课程门数。
    pub required_course_count: u32,
    /// 已通过学分。
    pub passed_credits: f64,
    /// 在修学分。
    pub taking_credits: f64,
    /// 免修学分。
    pub exempt_credits: f64,
    /// 完成状态：`passed` / `failed` / `in_progress` / `not_taken` / `exempt` / 其他原文。
    pub status: String,
    /// 子模块。
    pub children: Vec<PlanModule>,
    /// 模块下的课程。
    pub courses: Vec<PlanCourse>,
}

/// 培养方案中的一门课程。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanCourse {
    /// 课程编号。
    pub course_id: Option<i64>,
    /// 课程代码。
    pub course_code: String,
    /// 课程名称。
    pub course_name: String,
    /// 学分。
    pub credits: Option<f64>,
    /// 是否必修。
    pub compulsory: bool,
    /// 建议修读学期（从 1 开始，已去重升序）。
    pub terms: Vec<u8>,
    /// 完成状态，取值同 [`PlanModule::status`]。
    pub status: String,
    /// 成绩文本。
    pub score: Option<String>,
    /// 绩点。
    pub grade_point: Option<f64>,
}

impl EasClient {
    /// 查询全部培养类别的完成情况。
    ///
    /// # Errors
    ///
    /// 令牌不可用、网络失败或响应结构异常时返回错误。
    pub async fn program_completion(&self) -> Result<Vec<ProgramCompletion>, CasError> {
        let types = self
            .get(
                "/eams-micro-server/api/v1/plan/search/completion/cultivateTypes",
                &[],
            )
            .await?;
        let codes: Vec<(String, String)> = types
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|raw| {
                let code = text_of(raw.get("code"))?;
                let name = text_of(raw.get("nameZh"))
                    .or_else(|| text_of(raw.get("name")))
                    .unwrap_or_else(|| code.clone());
                Some((code, name))
            })
            .collect();
        if codes.is_empty() {
            return Ok(Vec::new());
        }

        let mut pending: JoinSet<Result<ProgramCompletion, CasError>> = JoinSet::new();
        let mut results = Vec::with_capacity(codes.len());
        let mut remaining = codes.into_iter();
        loop {
            while pending.len() < TYPE_CONCURRENCY {
                let Some((code, name)) = remaining.next() else {
                    break;
                };
                let client = self.clone();
                pending.spawn(async move { client.program_completion_of(&code, &name).await });
            }
            let Some(joined) = pending.join_next().await else {
                break;
            };
            match joined {
                Ok(result) => results.push(result?),
                Err(error) => {
                    return Err(CasError::Transport(format!(
                        "培养方案查询任务失败：{error}"
                    )));
                }
            }
        }
        results.sort_by(|left, right| left.cultivate_code.cmp(&right.cultivate_code));
        Ok(results)
    }

    /// 查询单个培养类别的完成情况。
    ///
    /// # Errors
    ///
    /// 类别代码为空、令牌不可用、网络失败或响应结构异常时返回错误。
    pub async fn program_completion_of(
        &self,
        code: &str,
        name: &str,
    ) -> Result<ProgramCompletion, CasError> {
        if code.trim().is_empty() {
            return Err(CasError::InvalidInput("培养类别代码不能为空".into()));
        }
        let result = self
            .get(
                "/eams-micro-server/api/v1/plan/search/completion/info",
                &[("code", code)],
            )
            .await?;
        Ok(parse_completion(&result, code, name))
    }
}

fn parse_completion(result: &Value, code: &str, name: &str) -> ProgramCompletion {
    let require = result.get("requireInfo");
    let modules = result
        .get("modules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(parse_module)
        .collect::<Vec<_>>();
    let out_of_plan_courses = result
        .get("outplanCourses")
        .or_else(|| result.get("outOfPlanCourses"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(parse_course)
        .collect();
    ProgramCompletion {
        cultivate_code: code.to_owned(),
        cultivate_name: name.to_owned(),
        required_credits: number_of(require.and_then(|value| value.get("credits"))),
        passed_credits: round2(modules.iter().map(|module| module.passed_credits).sum()),
        taking_credits: round2(modules.iter().map(|module| module.taking_credits).sum()),
        required_module_count: integer_of(require.and_then(|value| value.get("subModuleNum")))
            .and_then(|count| u32::try_from(count).ok())
            .unwrap_or_default(),
        modules,
        out_of_plan_courses,
    }
}

fn parse_module(raw: &Value) -> PlanModule {
    let require = raw.get("requireInfo");
    let children = raw
        .get("children")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(parse_module)
        .collect();
    let courses = raw
        .get("planCourses")
        .or_else(|| raw.get("courses"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(parse_course)
        .collect();
    PlanModule {
        kind: text_of(raw.get("type")).or_else(|| text_of(raw.get("kind"))),
        required_credits: number_of(require.and_then(|value| value.get("requiredCredits")))
            .or_else(|| number_of(raw.get("requiredCredits"))),
        required_course_count: integer_of(require.and_then(|value| value.get("requiredCourseNum")))
            .and_then(|count| u32::try_from(count).ok())
            .unwrap_or_default(),
        passed_credits: number_of(raw.get("passedCredits")).unwrap_or_default(),
        taking_credits: number_of(raw.get("taking")).unwrap_or_default(),
        exempt_credits: number_of(raw.get("skip")).unwrap_or_default(),
        status: normalize_status(
            text_of(raw.get("resultEn")).as_deref(),
            text_of(raw.get("result")).as_deref(),
        ),
        children,
        courses,
    }
}

fn parse_course(raw: &Value) -> Option<PlanCourse> {
    let course = raw.get("course").unwrap_or(raw);
    let course_name = text_of(course.get("nameZh"))
        .or_else(|| text_of(course.get("name")))
        .or_else(|| text_of(raw.get("courseNameZh")))?;
    let terms = raw
        .get("terms")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|term| {
            let text = text_of(Some(term))?;
            let digits = text
                .strip_prefix("TERM_")
                .or_else(|| text.strip_prefix("term_"))
                .unwrap_or(&text);
            digits.trim().parse::<u8>().ok().filter(|term| *term > 0)
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    Some(PlanCourse {
        course_id: integer_of(course.get("id")).or_else(|| integer_of(raw.get("courseId"))),
        course_code: text_of(course.get("code"))
            .or_else(|| text_of(raw.get("courseCode")))
            .unwrap_or_default(),
        course_name,
        credits: number_of(course.get("credits")).or_else(|| number_of(raw.get("credits"))),
        compulsory: raw
            .get("compulsory")
            .and_then(Value::as_bool)
            .or_else(|| raw.get("isCompulsory").and_then(Value::as_bool))
            .unwrap_or(false),
        terms,
        status: normalize_status(
            text_of(raw.get("resultEn")).as_deref(),
            text_of(raw.get("result")).as_deref(),
        ),
        score: text_of(raw.get("resultScore")).or_else(|| text_of(raw.get("score"))),
        grade_point: number_of(raw.get("gp")).or_else(|| number_of(raw.get("gradePoint"))),
    })
}

/// 把中英文状态文本归一化成稳定标识。
fn normalize_status(english: Option<&str>, chinese: Option<&str>) -> String {
    for text in [english, chinese].into_iter().flatten() {
        let lowered = text.trim().to_lowercase();
        let mapped = match lowered.as_str() {
            "passed" | "pass" | "通过" | "已通过" => Some("passed"),
            "failed" | "fail" | "不通过" | "未通过" => Some("failed"),
            "taking" | "learning" | "in_progress" | "在修" | "修读中" => Some("in_progress"),
            "unrepaired" | "unread" | "not_taken" | "未修" | "未修读" => Some("not_taken"),
            "exempt" | "skip" | "免修" => Some("exempt"),
            _ => None,
        };
        if let Some(status) = mapped {
            return status.to_owned();
        }
    }
    "not_taken".to_owned()
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// 供 CLI / 界面展示的完整方案 JSON（不含内部字段）。
pub fn completion_summary(completion: &ProgramCompletion) -> Value {
    json!({
        "cultivateCode": completion.cultivate_code,
        "cultivateName": completion.cultivate_name,
        "requiredCredits": completion.required_credits,
        "passedCredits": completion.passed_credits,
        "takingCredits": completion.taking_credits,
        "progressPercent": completion.progress_percent(),
        "moduleCount": completion.modules.len(),
        "outOfPlanCourseCount": completion.out_of_plan_courses.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_module_tree_and_credits() {
        let result = json!({
            "requireInfo": { "credits": 160.0, "subModuleNum": 3 },
            "modules": [{
                "type": { "nameZh": "通识课程" },
                "requireInfo": { "requiredCredits": 40.0, "requiredCourseNum": 12, "requiredSubModuleNum": 2 },
                "passedCredits": 30.0,
                "taking": 6.0,
                "skip": 2.0,
                "result": "在修",
                "children": [{
                    "type": { "nameZh": "思政" },
                    "requireInfo": { "requiredCredits": 16.0 },
                    "passedCredits": 16.0,
                    "result": "通过"
                }],
                "planCourses": [{
                    "course": { "id": 101, "code": "MATH1001", "nameZh": "高等数学", "credits": 5.0 },
                    "compulsory": true,
                    "terms": ["TERM_1", "TERM_2", "TERM_2"],
                    "resultEn": "PASSED",
                    "resultScore": "92",
                    "gp": 4.2
                }]
            }],
            "outplanCourses": [{ "course": { "nameZh": "书法鉴赏" }, "result": "通过" }]
        });
        let completion = parse_completion(&result, "01", "主修");
        assert_eq!(completion.cultivate_name, "主修");
        assert_eq!(completion.required_credits, Some(160.0));
        assert_eq!(completion.passed_credits, 30.0);
        assert_eq!(completion.taking_credits, 6.0);
        assert_eq!(completion.required_module_count, 3);
        assert_eq!(completion.modules.len(), 1);
        assert_eq!(completion.modules[0].kind.as_deref(), Some("通识课程"));
        assert_eq!(completion.modules[0].status, "in_progress");
        assert_eq!(completion.modules[0].children.len(), 1);
        assert_eq!(completion.modules[0].children[0].status, "passed");
        let course = &completion.modules[0].courses[0];
        assert_eq!(course.course_name, "高等数学");
        assert_eq!(course.terms, vec![1, 2]);
        assert!(course.compulsory);
        assert_eq!(course.status, "passed");
        assert_eq!(course.score.as_deref(), Some("92"));
        assert_eq!(course.grade_point, Some(4.2));
        assert_eq!(completion.out_of_plan_courses.len(), 1);
        assert_eq!(completion.progress_percent(), Some(18.8));
    }

    #[test]
    fn normalize_status_falls_back_to_not_taken() {
        assert_eq!(normalize_status(Some("PASSED"), None), "passed");
        assert_eq!(normalize_status(None, Some("免修")), "exempt");
        assert_eq!(
            normalize_status(Some("unknown"), Some("奇怪状态")),
            "not_taken"
        );
        assert_eq!(normalize_status(None, None), "not_taken");
    }

    #[test]
    fn progress_is_none_without_required_credits() {
        let completion = parse_completion(&json!({ "modules": [] }), "01", "主修");
        assert_eq!(completion.progress_percent(), None);
        assert_eq!(completion.passed_credits, 0.0);
    }

    #[test]
    fn summary_exposes_display_fields() {
        let completion = parse_completion(
            &json!({ "requireInfo": { "credits": 100.0 }, "modules": [{ "passedCredits": 50.0 }] }),
            "01",
            "主修",
        );
        let summary = completion_summary(&completion);
        assert_eq!(summary["progressPercent"], 50.0);
        assert_eq!(summary["moduleCount"], 1);
    }
}
