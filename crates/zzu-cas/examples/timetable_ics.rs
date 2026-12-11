//! 生成一份示例课表日历，便于人工检查输出。
//!
//! ```sh
//! cargo run -p zzu-cas --example timetable_ics > timetable.ics
//! ```

use zzu_cas::{CourseSession, Semester, timetable_to_ics};

fn session(date: &str, week: u32, place: &str, name: &str) -> CourseSession {
    CourseSession {
        class_id: 11,
        course_name: name.to_owned(),
        course_code: "MA101".to_owned(),
        credits: Some(5.0),
        course_type: Some("必修".to_owned()),
        teacher: Some("张三".to_owned()),
        place: Some(place.to_owned()),
        campus: Some("主校区".to_owned()),
        week_index: Some(week),
        weekday: Some(1),
        start_unit: Some(1),
        end_unit: Some(2),
        date: Some(date.to_owned()),
        start_time: Some("08:00".to_owned()),
        end_time: Some("09:40".to_owned()),
        state: Some("正常".to_owned()),
        lesson_type: Some("理论".to_owned()),
        periods: Some(2),
    }
}

fn main() {
    let semester = Semester {
        id: 1,
        code: "2026-2027-1".to_owned(),
        name_zh: "2026-2027学年第一学期".to_owned(),
        school_year: "2026-2027".to_owned(),
        start_date: Some("2026-09-07".to_owned()),
        end_date: Some("2027-01-10".to_owned()),
        week_indices: vec![1, 2, 3, 4],
    };
    let sessions = vec![
        session("2026-09-07", 1, "南1-101", "高等数学"),
        session("2026-09-14", 2, "南1-101", "高等数学"),
        session("2026-09-28", 4, "南1-101", "高等数学"),
        session("2026-09-08", 1, "北3-201", "大学物理"),
    ];
    print!("{}", timetable_to_ics(&semester, &sessions));
}
