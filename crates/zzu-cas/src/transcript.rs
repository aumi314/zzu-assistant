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
