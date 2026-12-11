//! 成绩单聚合：把逐条成绩铺平成「学期 → 课程」结构。
//!
//! 教务的 `/grade/student/grades` 每条记录都重复携带学期与教学班信息，这里只保留
//! 展示需要的字段，并按学期归并、按起始日期倒序排列。未完成网上评教的课程，
//! 上游会用占位的 0 分占位，这里统一置空，避免把「未评教」误读成挂科。

use serde::Serialize;
use serde_json::Value;

use crate::eas::{integer_of, number_of, text_of};

/// 未评教时上游返回的状态标识，此时成绩与绩点都不可信。
const LOCKED_STATES: [&str; 2] = ["surveyLesson", "evaluation_required"];

/// 专业年级累计绩点排名。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpaRank {
    /// 名次（从 1 开始）。
    pub rank: u32,
    /// 参与排名的总人数。
    pub total: u32,
}

/// 单门课程成绩。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseGrade {
    /// 课程代码。
    pub course_code: String,
    /// 课程名称。
    pub course_name: String,
    /// 课程类别（必修课、校任选课等）。
    pub course_type: Option<String>,
    /// 学分。
    pub credits: Option<f64>,
    /// 总评成绩（可能是「优」「合格」等等级制文本）。
    pub score: Option<String>,
    /// 绩点。
    pub grade_point: Option<f64>,
    /// 是否通过。
    pub passed: Option<bool>,
    /// 是否重修。
    pub retake: bool,
    /// 成绩状态：`normal`、`surveyLesson`（未评教）、`WAIT_FOR_DELAY`（缓考待考）。
    pub state: String,
    /// 成绩构成说明。
    pub detail: Option<String>,
    /// 补考成绩。
    pub makeup_score: Option<String>,
    /// 缓考成绩。
    pub deferred_score: Option<String>,
}

/// 一个学期的成绩。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SemesterTranscript {
    /// 学期 ID。
    pub id: i64,
    /// 学期代码。
    pub code: String,
    /// 学期名称。
    pub name: String,
    /// 起始日期（`YYYY-MM-DD`）。
    pub start_date: String,
    /// 本学期计入绩点的学分合计。
    pub credits: f64,
    /// 本学期按学分加权的平均绩点。
    pub gpa: Option<f64>,
    /// 本学期课程（按课程代码升序）。
    pub courses: Vec<CourseGrade>,
}

/// 完整成绩单。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    /// 累计平均学分绩点。
    pub gpa: Option<f64>,
    /// 专业年级排名。
    pub rank: Option<GpaRank>,
    /// 已通过课程的去重学分合计。
    pub earned_credits: f64,
    /// 各学期成绩，最新学期在前。
    pub semesters: Vec<SemesterTranscript>,
}

/// 把教务返回的原始成绩数组聚合成成绩单。
pub(crate) fn build_transcript(grades: &[Value], rank: Option<&Value>) -> Transcript {
    let parsed: Vec<Parsed> = grades.iter().filter_map(parse_course).collect();
    let (gpa, rank) = parse_rank(rank);
    let earned_credits = earned_credits(&parsed);

    let mut semesters: Vec<SemesterTranscript> = Vec::new();
    for item in parsed {
        match semesters
            .iter_mut()
            .find(|entry| entry.id == item.semester_id)
        {
            Some(entry) => entry.courses.push(item.course),
            None => semesters.push(SemesterTranscript {
                id: item.semester_id,
                code: item.semester_code,
                name: item.semester_name,
                start_date: item.start_date,
                credits: 0.0,
                gpa: None,
                courses: vec![item.course],
            }),
        }
    }

    for semester in &mut semesters {
        semester.courses.sort_by(|left, right| {
            left.course_code
                .cmp(&right.course_code)
                .then_with(|| left.course_name.cmp(&right.course_name))
        });
        let mut weighted = 0.0;
        let mut credits = 0.0;
        for course in &semester.courses {
            let (Some(point), Some(credit)) = (course.grade_point, course.credits) else {
                continue;
            };
            if credit <= 0.0 {
                continue;
            }
            weighted += point * credit;
            credits += credit;
        }
        semester.credits = round(credits);
        semester.gpa = (credits > 0.0).then(|| round(weighted / credits));
    }

    semesters.sort_by(|left, right| {
        right
            .start_date
            .cmp(&left.start_date)
            .then_with(|| right.code.cmp(&left.code))
    });

    Transcript {
        gpa,
        rank,
        earned_credits,
        semesters,
    }
}

struct Parsed {
    semester_id: i64,
    semester_code: String,
    semester_name: String,
    start_date: String,
    course: CourseGrade,
}

fn parse_course(value: &Value) -> Option<Parsed> {
    let semester = value.get("semester")?;
    let semester_id = integer_of(semester.get("id"))?;
    let course_code = text_of(value.get("courseCode")).unwrap_or_default();
    let course_name = text_of(value.get("courseNameZh"))
        .or_else(|| text_of(value.get("courseNameEn")))
        .unwrap_or_default();
    if course_code.is_empty() && course_name.is_empty() {
        return None;
    }
    let state = text_of(value.get("state")).unwrap_or_else(|| "normal".into());
    let locked = LOCKED_STATES.contains(&state.as_str());
    Some(Parsed {
        semester_id,
        semester_code: text_of(semester.get("code")).unwrap_or_default(),
        semester_name: text_of(semester.get("nameZh"))
            .or_else(|| text_of(semester.get("name")))
            .unwrap_or_default(),
        start_date: text_of(semester.get("startDate")).unwrap_or_default(),
        course: CourseGrade {
            course_code,
            course_name,
            course_type: text_of(value.pointer("/lesson/courseType")),
            credits: number_of(value.get("credits")),
            score: (!locked)
                .then(|| text_of(value.get("finalGrade")))
                .flatten(),
            grade_point: (!locked).then(|| number_of(value.get("gp"))).flatten(),
            passed: (!locked)
                .then(|| value.get("passed").and_then(Value::as_bool))
                .flatten(),
            retake: value
                .get("retake")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            state,
            detail: text_of(value.get("gradeDetail")),
            makeup_score: text_of(value.pointer("/makeupGrade/result")),
            deferred_score: text_of(value.pointer("/delayGrade/result")),
        },
    })
}

fn parse_rank(value: Option<&Value>) -> (Option<f64>, Option<GpaRank>) {
    let Some(value) = value else {
        return (None, None);
    };
    let gpa = number_of(value.get("gpa")).filter(|value| *value > 0.0);
    let rank = integer_of(value.get("rank"));
    let total = integer_of(value.get("total"));
    let rank = match (rank, total) {
        (Some(rank), Some(total)) if rank >= 1 && total >= 1 && rank <= total => Some(GpaRank {
            rank: u32::try_from(rank).unwrap_or(1),
            total: u32::try_from(total).unwrap_or(1),
        }),
        _ => None,
    };
    (gpa, rank)
}

/// 已通过课程的去重学分：同一课程多次修读只取最高学分。
fn earned_credits(parsed: &[Parsed]) -> f64 {
    let mut passed: Vec<(&str, f64)> = Vec::new();
    for item in parsed {
        let course = &item.course;
        if course.passed != Some(true) {
            continue;
        }
        let Some(credits) = course.credits.filter(|value| *value > 0.0) else {
            continue;
        };
        match passed
            .iter_mut()
            .find(|(code, _)| *code == course.course_code)
        {
            Some((_, existing)) => *existing = existing.max(credits),
            None => passed.push((course.course_code.as_str(), credits)),
        }
    }
    round(passed.into_iter().map(|(_, credits)| credits).sum())
}

fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// HTML 成绩单内联样式。
const TRANSCRIPT_CSS: &str = "body{font-family:-apple-system,'Segoe UI','Microsoft YaHei',sans-serif;margin:32px;color:#1f2328}h1{font-size:20px;margin:0 0 6px}.meta{color:#57606a;font-size:12px;margin-bottom:16px}.summary{display:flex;gap:32px;margin:16px 0 24px}.summary div{font-size:13px;color:#57606a}.summary b{display:block;font-size:18px;color:#1f2328}table{border-collapse:collapse;width:100%;font-size:13px;margin-bottom:24px}th,td{border:1px solid #d0d7de;padding:6px 8px;text-align:left}th{background:#f6f8fa;font-weight:600}td.num{text-align:right}h2{font-size:15px;margin:24px 0 8px}footer{margin-top:24px;color:#57606a;font-size:12px;border-top:1px solid #d0d7de;padding-top:12px}";

impl Transcript {
    /// 渲染自包含的 HTML 成绩单，可直接打印或另存为 PDF。
    pub fn render_html(&self, title: &str, generated_at: &str) -> String {
        let mut out = String::with_capacity(8192);
        out.push_str("<!DOCTYPE html>\n<html lang=\"zh-CN\">\n<head>\n<meta charset=\"utf-8\">\n");
        out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
        out.push_str("<title>");
        out.push_str(&escape_html(title));
        out.push_str("</title>\n<style>");
        out.push_str(TRANSCRIPT_CSS);
        out.push_str("</style>\n</head>\n<body>\n<h1>");
        out.push_str(&escape_html(title));
        out.push_str("</h1>\n<div class=\"meta\">生成时间 ");
        out.push_str(&escape_html(generated_at));
        out.push_str("</div>\n<div class=\"summary\">\n<div>累计绩点<b>");
        out.push_str(
            &self
                .gpa
                .map_or_else(|| "—".to_string(), |value| format!("{value:.2}")),
        );
        out.push_str("</b></div>\n<div>已通过学分<b>");
        out.push_str(&format!("{:.1}", self.earned_credits));
        out.push_str("</b></div>\n");
        if let Some(rank) = self.rank {
            out.push_str("<div>专业年级排名<b>");
            out.push_str(&format!("{}/{}", rank.rank, rank.total));
            out.push_str("</b></div>\n");
        }
        out.push_str("</div>\n");
        for semester in &self.semesters {
            out.push_str("<h2>");
            out.push_str(&escape_html(&semester.name));
            out.push_str(" · ");
            out.push_str(&escape_html(&semester.code));
            if let Some(gpa) = semester.gpa {
                out.push_str(&format!(
                    "　学期绩点 {gpa:.2}（计绩点学分 {:.1}）",
                    semester.credits
                ));
            }
            out.push_str("</h2>\n<table>\n<tr><th>课程代码</th><th>课程名称</th><th>类别</th><th>学分</th><th>成绩</th><th>绩点</th><th>备注</th></tr>\n");
            for course in &semester.courses {
                out.push_str("<tr><td>");
                out.push_str(&escape_html(&course.course_code));
                out.push_str("</td><td>");
                out.push_str(&escape_html(&course.course_name));
                out.push_str("</td><td>");
                out.push_str(&escape_html(course.course_type.as_deref().unwrap_or("—")));
                out.push_str("</td><td class=\"num\">");
                out.push_str(&fmt_number(course.credits, 1));
                out.push_str("</td><td>");
                out.push_str(&escape_html(course.score.as_deref().unwrap_or("—")));
                out.push_str("</td><td class=\"num\">");
                out.push_str(&fmt_number(course.grade_point, 2));
                out.push_str("</td><td>");
                out.push_str(&escape_html(&status_label(course)));
                out.push_str("</td></tr>\n");
            }
            out.push_str("</table>\n");
        }
        out.push_str("<footer>本页由 zzu-campus 依据教务接口数据在本地生成，仅供本人核对；正式成绩以教务系统打印件为准。</footer>\n</body>\n</html>\n");
        out
    }

    /// 渲染 CSV（每行一门课程），按 RFC 4180 转义。
    pub fn render_csv(&self) -> String {
        let mut out = String::from(
            "学期代码,学期名称,课程代码,课程名称,类别,学分,成绩,绩点,是否通过,重修,状态,成绩构成,补考,缓考\n",
        );
        for semester in &self.semesters {
            for course in &semester.courses {
                let credits = fmt_number(course.credits, 1);
                let grade_point = fmt_number(course.grade_point, 2);
                let status = status_label(course);
                let passed = match course.passed {
                    Some(true) => "是",
                    Some(false) => "否",
                    None => "",
                };
                let fields = [
                    semester.code.as_str(),
                    semester.name.as_str(),
                    course.course_code.as_str(),
                    course.course_name.as_str(),
                    course.course_type.as_deref().unwrap_or(""),
                    credits.as_str(),
                    course.score.as_deref().unwrap_or(""),
                    grade_point.as_str(),
                    passed,
                    if course.retake { "是" } else { "" },
                    status.as_str(),
                    course.detail.as_deref().unwrap_or(""),
                    course.makeup_score.as_deref().unwrap_or(""),
                    course.deferred_score.as_deref().unwrap_or(""),
                ];
                let line: Vec<String> = fields.iter().map(|field| csv_field(field)).collect();
                out.push_str(&line.join(","));
                out.push('\n');
            }
        }
        out
    }
}

/// 把课程状态与补缓考信息拼成一句备注。
fn status_label(course: &CourseGrade) -> String {
    let mut labels: Vec<String> = Vec::new();
    if course.retake {
        labels.push("重修".to_string());
    }
    match course.state.as_str() {
        "" | "normal" => {}
        "surveyLesson" | "evaluation_required" => labels.push("未评教".to_string()),
        "WAIT_FOR_DELAY" => labels.push("缓考待考".to_string()),
        other => labels.push(other.to_string()),
    }
    if let Some(makeup) = &course.makeup_score {
        labels.push(format!("补考 {makeup}"));
    }
    if let Some(deferred) = &course.deferred_score {
        labels.push(format!("缓考 {deferred}"));
    }
    labels.join("；")
}

/// 可选浮点数格式化为固定小数位，缺省输出空串。
fn fmt_number(value: Option<f64>, precision: usize) -> String {
    value.map_or_else(String::new, |value| format!("{value:.precision$}"))
}

/// 最小 HTML 转义。
fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// CSV 字段转义：含逗号、引号、换行时整体加引号并把引号翻倍。
fn csv_field(text: &str) -> String {
    if text.contains(',') || text.contains('"') || text.contains('\n') || text.contains('\r') {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod render_tests {
    use super::*;

    fn sample() -> Transcript {
        Transcript {
            gpa: Some(3.62),
            rank: Some(GpaRank {
                rank: 12,
                total: 208,
            }),
            earned_credits: 15.5,
            semesters: vec![SemesterTranscript {
                id: 1,
                code: "2025-2026-1".to_string(),
                name: "2025-2026学年第一学期".to_string(),
                start_date: "2025-09-01".to_string(),
                credits: 20.0,
                gpa: Some(3.5),
                courses: vec![
                    CourseGrade {
                        course_code: "MA101".to_string(),
                        course_name: "高等数学<一>".to_string(),
                        course_type: Some("必修课".to_string()),
                        credits: Some(4.0),
                        score: Some("88".to_string()),
                        grade_point: Some(3.5),
                        passed: Some(true),
                        retake: false,
                        state: "normal".to_string(),
                        detail: Some("期末 100%".to_string()),
                        makeup_score: None,
                        deferred_score: None,
                    },
                    CourseGrade {
                        course_code: "CS102".to_string(),
                        course_name: "程序设计与\"算法\"".to_string(),
                        course_type: None,
                        credits: None,
                        score: None,
                        grade_point: None,
                        passed: None,
                        retake: true,
                        state: "surveyLesson".to_string(),
                        detail: None,
                        makeup_score: Some("60".to_string()),
                        deferred_score: None,
                    },
                ],
            }],
        }
    }

    #[test]
    fn renders_html_with_escaping_and_notes() {
        let html = sample().render_html("测试成绩单", "2026-12-12");
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("高等数学&lt;一&gt;"));
        assert!(html.contains("程序设计与&quot;算法&quot;"));
        assert!(html.contains("未评教"));
        assert!(html.contains("重修"));
        assert!(html.contains("补考 60"));
        assert!(html.contains("12/208"));
        assert!(html.contains("3.62"));
    }

    #[test]
    fn renders_csv_with_quoted_fields() {
        let csv = sample().render_csv();
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("学期代码,学期名称"));
        assert!(csv.contains("\"程序设计与\"\"算法\"\"\""));
        assert!(csv.contains("MA101"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn grade(
        semester_id: i64,
        code: &str,
        name: &str,
        credits: f64,
        score: &str,
        point: f64,
        passed: bool,
    ) -> Value {
        json!({
            "semester": {
                "id": semester_id,
                "code": format!("2026-2027-{semester_id}"),
                "nameZh": format!("2026-2027学年学期{semester_id}"),
                "startDate": if semester_id == 1 { "2026-09-01" } else { "2027-02-20" },
                "endDate": "2027-01-10"
            },
            "courseCode": code,
            "courseNameZh": name,
            "credits": credits,
            "finalGrade": score,
            "gp": point,
            "passed": passed,
            "lesson": { "courseType": { "code": "bxk", "name": "必修课" } }
        })
    }

    #[test]
    fn transcript_groups_semesters_newest_first() {
        let grades = vec![
            grade(1, "CS101", "程序设计", 4.0, "92", 4.2, true),
            grade(2, "MA201", "高等数学", 5.0, "85", 3.5, true),
            grade(1, "CS102", "数据结构", 3.0, "88", 3.8, true),
        ];
        let rank = json!({ "gpa": 3.86, "rank": 12, "total": 240, "flag": true });
        let transcript = build_transcript(&grades, Some(&rank));

        assert_eq!(transcript.semesters.len(), 2);
        assert_eq!(transcript.semesters[0].id, 2);
        assert_eq!(transcript.semesters[1].id, 1);
        assert_eq!(transcript.semesters[1].courses[0].course_code, "CS101");
        assert_eq!(transcript.semesters[1].courses[1].course_code, "CS102");
        assert_eq!(transcript.earned_credits, 12.0);
        assert_eq!(transcript.gpa, Some(3.86));
        assert_eq!(
            transcript.rank,
            Some(GpaRank {
                rank: 12,
                total: 240
            })
        );
        // 学期绩点按学分加权：(4.2*4 + 3.8*3) / 7 = 4.03
        assert_eq!(transcript.semesters[1].gpa, Some(4.03));
    }

    #[test]
    fn transcript_masks_unevaluated_courses() {
        let mut locked = grade(1, "PE101", "体育", 1.0, "0", 0.0, false);
        locked["state"] = json!("surveyLesson");
        let transcript = build_transcript(&[locked], None);

        let course = &transcript.semesters[0].courses[0];
        assert_eq!(course.state, "surveyLesson");
        assert_eq!(course.score, None);
        assert_eq!(course.grade_point, None);
        assert_eq!(course.passed, None);
        assert_eq!(transcript.earned_credits, 0.0);
        assert_eq!(transcript.gpa, None);
    }

    #[test]
    fn transcript_keeps_best_credits_for_retakes() {
        let first = grade(1, "CS101", "程序设计", 4.0, "55", 1.0, false);
        let mut retake = grade(2, "CS101", "程序设计", 4.0, "78", 2.8, true);
        retake["retake"] = json!(true);
        let transcript = build_transcript(&[first, retake], None);

        assert_eq!(transcript.earned_credits, 4.0);
        // 学期按起始日期倒序，重修记录所在的第二学期排在前面。
        assert_eq!(transcript.semesters[0].id, 2);
        assert!(transcript.semesters[0].courses[0].retake);
    }

    #[test]
    fn transcript_drops_invalid_rank_and_reads_makeup() {
        let mut failed = grade(1, "CS101", "程序设计", 4.0, "52", 0.0, false);
        failed["makeupGrade"] = json!({ "result": "61" });
        let rank = json!({ "gpa": 0, "rank": 5, "total": 3 });
        let transcript = build_transcript(&[failed], Some(&rank));

        assert_eq!(transcript.rank, None);
        assert_eq!(transcript.gpa, None);
        assert_eq!(
            transcript.semesters[0].courses[0].makeup_score.as_deref(),
            Some("61")
        );
    }
}
