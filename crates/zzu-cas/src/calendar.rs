//! 课表导出为 iCalendar（RFC 5545）。
//!
//! 同一门课在同一个「星期 + 节次 + 地点」上连续多周上课时，合并成一个带
//! `RRULE:FREQ=WEEKLY` 的事件；中间断掉的周次写进 `EXDATE`，这样日历里既不会
//! 重复堆几十条事件，也不会在停课周误报。
//!
//! 时区固定为 `Asia/Shanghai`：中国自 1991 年起不再使用夏令时，因此只需一个
//! 固定偏移的 `VTIMEZONE` 定义。

use crate::eas::{CourseSession, Semester};

/// 日历里展示的时区。
const TIMEZONE: &str = "Asia/Shanghai";

/// 导出偏好：日历名与课前提醒。
///
/// 默认值等价于旧行为（用学期名当日历名、不写提醒），所以 [`timetable_to_ics`]
/// 与 [`timetable_to_ics_with`] 对同一份课表输出的差异只在偏好上。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct IcsOptions {
    /// 写进 `X-WR-CALNAME` 的日历名；`None` 时用学期名。
    pub calendar_name: Option<String>,
    /// 课前提醒分钟数；`None` 或 `0` 不写 `VALARM`。
    pub reminder_minutes: Option<u32>,
}

/// 把课表导出成 `.ics` 文本。
///
/// `sessions` 通常是 [`crate::EasClient::timetable`] 的返回值；没有日期或时间的
/// 记录会被跳过（这类记录无法定位到具体时刻）。
pub fn timetable_to_ics(semester: &Semester, sessions: &[CourseSession]) -> String {
    timetable_to_ics_with(semester, sessions, &IcsOptions::default())
}

/// 与 [`timetable_to_ics`] 相同，但可以指定日历名与课前提醒。
pub fn timetable_to_ics_with(
    semester: &Semester,
    sessions: &[CourseSession],
    options: &IcsOptions,
) -> String {
    let mut lines: Vec<String> = vec![
        "BEGIN:VCALENDAR".into(),
        "VERSION:2.0".into(),
        "PRODID:-//ZZU Assistant//Timetable//CN".into(),
        "CALSCALE:GREGORIAN".into(),
        "METHOD:PUBLISH".into(),
        format!(
            "X-WR-CALNAME:{}",
            escape(
                options
                    .calendar_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .unwrap_or(&semester.name_zh)
            )
        ),
        format!("X-WR-TIMEZONE:{TIMEZONE}"),
        "BEGIN:VTIMEZONE".into(),
        format!("TZID:{TIMEZONE}"),
        "BEGIN:STANDARD".into(),
        "DTSTART:19910101T000000".into(),
        "TZOFFSETFROM:+0800".into(),
        "TZOFFSETTO:+0800".into(),
        "TZNAME:CST".into(),
        "END:STANDARD".into(),
        "END:VTIMEZONE".into(),
    ];

    let mut slots: Vec<Slot> = Vec::new();
    for session in sessions {
        let Some(slot) = Slot::from_session(session) else {
            continue;
        };
        match slots
            .iter_mut()
            .find(|existing| existing.same_series(&slot))
        {
            Some(existing) => existing.push(session),
            None => slots.push(slot),
        }
    }

    // 按「星期 + 开始时间 + 课程名」排序，保证输出稳定。
    slots.sort_by(|left, right| {
        (left.weekday, left.start_time.clone(), left.summary.clone()).cmp(&(
            right.weekday,
            right.start_time.clone(),
            right.summary.clone(),
        ))
    });

    for slot in &slots {
        lines.extend(slot.to_ics(options.reminder_minutes));
    }

    lines.push("END:VCALENDAR".into());
    let mut text = String::new();
    for line in lines {
        text.push_str(&fold(&line));
        text.push_str("\r\n");
    }
    text
}

/// 一条「同一星期、同一节次」的连续课程。
struct Slot {
    uid: String,
    summary: String,
    location: String,
    description: String,
    weekday: u8,
    start_time: String,
    end_time: String,
    /// 有课的日期（按天序号升序），与对应的教学周。
    days: Vec<i64>,
}

impl Slot {
    fn from_session(session: &CourseSession) -> Option<Self> {
        let date = session.date.as_deref()?;
        let weekday = session.weekday?;
        let start_time = session.start_time.clone()?;
        let end_time = session.end_time.clone()?;
        let days = days_from_date(date)?;
        let mut slot = Self {
            uid: format!(
                "{}-{}-{}-{}@zzu-campus",
                session.class_id,
                weekday,
                session.start_unit.unwrap_or(0),
                session.start_time.as_deref().unwrap_or("")
            ),
            summary: session.course_name.clone(),
            location: session.place.clone().unwrap_or_default(),
            description: describe(session),
            weekday,
            start_time,
            end_time,
            days: Vec::new(),
        };
        slot.days.push(days);
        Some(slot)
    }

    fn same_series(&self, other: &Self) -> bool {
        self.uid == other.uid
            && self.weekday == other.weekday
            && self.start_time == other.start_time
            && self.end_time == other.end_time
            && self.summary == other.summary
            && self.location == other.location
    }

    fn push(&mut self, session: &CourseSession) {
        if let Some(date) = session.date.as_deref().and_then(days_from_date)
            && !self.days.contains(&date)
        {
            self.days.push(date);
        }
    }

    fn to_ics(&self, reminder_minutes: Option<u32>) -> Vec<String> {
        let mut days = self.days.clone();
        days.sort_unstable();
        days.dedup();
        let (Some(&first), Some(&last)) = (days.first(), days.last()) else {
            return Vec::new();
        };
        let start = format_date_time(first, &self.start_time);
        let end = format_date_time(first, &self.end_time);
        let until = format_utc(last, &self.end_time);

        let mut lines = vec![
            "BEGIN:VEVENT".into(),
            format!("UID:{}", escape(&self.uid)),
            format!("DTSTAMP:{}", format_utc(last, "00:00")),
            format!("DTSTART;TZID={TIMEZONE}:{start}"),
            format!("DTEND;TZID={TIMEZONE}:{end}"),
            format!("RRULE:FREQ=WEEKLY;UNTIL={until}"),
        ];

        // 断掉的周次：同一星期上、介于首末之间却没有课的日期。
        let mut day = first;
        while day <= last {
            if !days.contains(&day) {
                lines.push(format!(
                    "EXDATE;TZID={TIMEZONE}:{}",
                    format_date_time(day, &self.start_time)
                ));
            }
            day += 7;
        }

        lines.push(format!("SUMMARY:{}", escape(&self.summary)));
        if !self.location.is_empty() {
            lines.push(format!("LOCATION:{}", escape(&self.location)));
        }
        if !self.description.is_empty() {
            lines.push(format!("DESCRIPTION:{}", escape(&self.description)));
        }
        if let Some(minutes) = reminder_minutes.filter(|minutes| *minutes > 0) {
            lines.push("BEGIN:VALARM".into());
            lines.push("ACTION:DISPLAY".into());
            lines.push(format!("DESCRIPTION:{}", escape(&self.summary)));
            lines.push(format!("TRIGGER:-PT{minutes}M"));
            lines.push("END:VALARM".into());
        }
        lines.push("END:VEVENT".into());
        lines
    }
}

fn describe(session: &CourseSession) -> String {
    let mut parts = Vec::new();
    if let Some(teacher) = session.teacher.as_deref().filter(|value| !value.is_empty()) {
        parts.push(format!("教师：{teacher}"));
    }
    if !session.course_code.is_empty() {
        parts.push(format!("课程代码：{}", session.course_code));
    }
    if let Some(kind) = session
        .lesson_type
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        parts.push(format!("类型：{kind}"));
    }
    parts.join("；")
}

/// `2026-09-07` → 距 1970-01-01 的天数。
fn days_from_date(date: &str) -> Option<i64> {
    let mut parts = date.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

/// Howard Hinnant 的 `days_from_civil`。
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let month = i64::from(month);
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn format_date_time(days: i64, time: &str) -> String {
    let (year, month, day) = crate::civil_from_days(days);
    let (hour, minute) = parse_time(time);
    format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}00")
}

/// 本地时间 → UTC（东八区固定减 8 小时）。
fn format_utc(days: i64, time: &str) -> String {
    let (hour, minute) = parse_time(time);
    let total = days * 1440 + i64::from(hour) * 60 + i64::from(minute) - 8 * 60;
    let day = total.div_euclid(1440);
    let minute_of_day = total.rem_euclid(1440);
    let (year, month, date) = crate::civil_from_days(day);
    format!(
        "{year:04}{month:02}{date:02}T{:02}{:02}00Z",
        minute_of_day / 60,
        minute_of_day % 60
    )
}

fn parse_time(time: &str) -> (u32, u32) {
    let mut parts = time.split(':');
    let hour = parts
        .next()
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(0)
        .min(23);
    let minute = parts
        .next()
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(0)
        .min(59);
    (hour, minute)
}

/// 转义 RFC 5545 的 TEXT 特殊字符。
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' | '\r' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out
}

/// 按 75 字节折行（续行以单个空格开头），不切断 UTF-8 字符。
fn fold(line: &str) -> String {
    const LIMIT: usize = 75;
    if line.len() <= LIMIT {
        return line.to_string();
    }
    let mut out = String::new();
    let mut width = 0;
    for ch in line.chars() {
        let size = ch.len_utf8();
        if width + size > LIMIT {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(ch);
        width += size;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn semester() -> Semester {
        Semester {
            id: 1,
            code: "2026-2027-1".into(),
            name_zh: "2026-2027学年第一学期".into(),
            school_year: "2026-2027".into(),
            start_date: Some("2026-09-07".into()),
            end_date: Some("2027-01-10".into()),
            week_indices: vec![1, 2, 3, 4],
        }
    }

    fn session(date: &str, week: u32, place: &str) -> CourseSession {
        CourseSession {
            class_id: 11,
            course_name: "高等数学".into(),
            course_code: "MA101".into(),
            credits: Some(5.0),
            course_type: Some("必修".into()),
            teacher: Some("张三".into()),
            place: Some(place.into()),
            campus: Some("主校区".into()),
            week_index: Some(week),
            weekday: Some(1),
            start_unit: Some(1),
            end_unit: Some(2),
            date: Some(date.into()),
            start_time: Some("08:00".into()),
            end_time: Some("09:40".into()),
            state: Some("正常".into()),
            lesson_type: Some("理论".into()),
            periods: Some(2),
        }
    }

    #[test]
    fn merges_weeks_and_marks_gaps() {
        let sessions = vec![
            session("2026-09-07", 1, "南1-101"),
            session("2026-09-14", 2, "南1-101"),
            session("2026-09-28", 4, "南1-101"),
        ];
        let ics = timetable_to_ics(&semester(), &sessions);

        assert_eq!(ics.matches("BEGIN:VEVENT").count(), 1);
        assert!(ics.contains("DTSTART;TZID=Asia/Shanghai:20260907T080000"));
        assert!(ics.contains("DTEND;TZID=Asia/Shanghai:20260907T094000"));
        // 9-28 09:40 本地时间 → 01:40Z
        assert!(ics.contains("RRULE:FREQ=WEEKLY;UNTIL=20260928T014000Z"));
        // 第 3 周（9-21）停课
        assert!(ics.contains("EXDATE;TZID=Asia/Shanghai:20260921T080000"));
        assert_eq!(ics.matches("EXDATE").count(), 1);
        assert!(ics.contains("SUMMARY:高等数学"));
        assert!(ics.contains("LOCATION:南1-101"));
        assert!(ics.contains("DESCRIPTION:教师：张三；课程代码：MA101；类型：理论"));
        assert!(ics.ends_with("END:VCALENDAR\r\n"));
    }

    #[test]
    fn splits_series_when_place_changes() {
        let sessions = vec![
            session("2026-09-07", 1, "南1-101"),
            session("2026-09-14", 2, "南1-101"),
            session("2026-09-21", 3, "南2-305"),
        ];
        let ics = timetable_to_ics(&semester(), &sessions);
        assert_eq!(ics.matches("BEGIN:VEVENT").count(), 2);
        assert!(ics.contains("LOCATION:南2-305"));
    }

    #[test]
    fn escapes_text_and_folds_long_lines() {
        let mut long = session("2026-09-07", 1, "南1-101");
        long.course_name = "马克思主义基本原理概论（含社会实践;专题,研讨）".repeat(3);
        long.place = Some("南1-101, 阶梯教室".into());
        let ics = timetable_to_ics(&semester(), &[long]);

        assert!(ics.contains("\\,"));
        assert!(ics.contains("\\;"));
        for line in ics.split("\r\n") {
            assert!(line.len() <= 75, "line too long: {line}");
        }
    }

    #[test]
    fn writes_alarm_and_custom_calendar_name() {
        let sessions = vec![session("2026-09-07", 1, "南1-101")];
        let options = IcsOptions {
            calendar_name: Some("我的课表".into()),
            reminder_minutes: Some(15),
        };
        let ics = timetable_to_ics_with(&semester(), &sessions, &options);

        assert!(ics.contains("X-WR-CALNAME:我的课表"));
        assert_eq!(ics.matches("BEGIN:VALARM").count(), 1);
        assert!(ics.contains("TRIGGER:-PT15M"));
        assert!(ics.contains("ACTION:DISPLAY"));
        assert!(ics.contains("DESCRIPTION:高等数学"));
    }

    #[test]
    fn omits_alarm_when_disabled_or_zero() {
        let sessions = vec![session("2026-09-07", 1, "南1-101")];
        for minutes in [None, Some(0)] {
            let options = IcsOptions {
                calendar_name: Some("   ".into()),
                reminder_minutes: minutes,
            };
            let ics = timetable_to_ics_with(&semester(), &sessions, &options);
            assert!(!ics.contains("VALARM"));
            // 空白日历名回退到学期名
            assert!(ics.contains("X-WR-CALNAME:2026-2027学年第一学期"));
        }
    }

    #[test]
    fn skips_sessions_without_time() {
        let mut broken = session("2026-09-07", 1, "南1-101");
        broken.start_time = None;
        let ics = timetable_to_ics(&semester(), &[broken]);
        assert_eq!(ics.matches("BEGIN:VEVENT").count(), 0);
    }
}
