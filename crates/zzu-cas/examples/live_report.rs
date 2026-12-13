//! 一次性实况查询：登录 → 学期 → 课表 → 空教室目录 → 某日占用。
//!
//! 用法（在仓库根目录）：
//! `ZZU_CAS_PASSWORD=... ZZU_CAS_SMS_CODE=... cargo run -q -p zzu-cas --example live_report -- <账号> <日期>`

use std::env;
use std::io::BufRead;

use zzu_cas::{AuthErrorKind, CasClient, CasError, ClassroomQuery, EasClient};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let account = args.next().unwrap_or_else(|| "202510010119".into());
    let date = args.next().unwrap_or_else(zzu_cas::today);
    let password = env::var("ZZU_CAS_PASSWORD")?;
    let device = format!("zzu-assistant(report-{})", account);
    let client = CasClient::new(account, password, device)?;

    match client.login().await {
        Ok(()) => println!("login: ok"),
        Err(CasError::Authentication {
            kind: AuthErrorKind::MfaRequired,
            ..
        }) => {
            let code = match env::var("ZZU_CAS_SMS_CODE") {
                Ok(value) if !value.trim().is_empty() => value,
                _ => {
                    let challenge = client.send_sms().await?;
                    eprintln!(
                        "短信已发送至 {}，请输入验证码：",
                        challenge
                            .secure_phone
                            .unwrap_or_else(|| "已绑定手机".into())
                    );
                    let mut line = String::new();
                    std::io::stdin().lock().read_line(&mut line)?;
                    line
                }
            };
            client.verify_sms(code.trim()).await?;
            client.login().await?;
            println!("login: ok (mfa)");
        }
        Err(error) => return Err(error.into()),
    }

    let eas = EasClient::new(client)?;
    let semesters = eas.semesters().await?;
    let current = eas.current_semester().await?;
    println!(
        "semesters: {} current={} {}",
        semesters.len(),
        current.id,
        current.name_zh
    );

    let sessions = eas.timetable(Some(current.id), true).await?;
    println!("sessions: {}", sessions.len());
    let mut courses: Vec<String> = sessions
        .iter()
        .map(|row| {
            format!(
                "{}@{:?}周{:?}",
                row.course_name, row.week_index, row.weekday
            )
        })
        .collect();
    courses.sort();
    courses.dedup();
    for row in sessions.iter().take(12) {
        println!(
            "  {} 周{:?} 星期{:?} 第{:?}-{:?}节 {} {} {}",
            row.course_name,
            row.week_index,
            row.weekday,
            row.start_unit,
            row.end_unit,
            row.place.clone().unwrap_or_default(),
            row.start_time.clone().unwrap_or_default(),
            row.end_time.clone().unwrap_or_default()
        );
    }

    let catalog = eas.classroom_catalog().await?;
    println!(
        "catalog: campuses={} buildings={} roomTypes={} floors={} units={}",
        catalog.campuses.len(),
        catalog.buildings.len(),
        catalog.room_types.len(),
        catalog.floors.len(),
        catalog.units.len()
    );

    let mut query = ClassroomQuery::new(date.clone());
    query.page_size = 44;
    let page = eas.classroom_occupancies(&query).await?;
    println!(
        "rooms {}: total={} pages={}",
        date, page.total_items, page.total_pages
    );
    for room in page.items.iter().take(5) {
        println!(
            "  {} {} busy={}",
            room.name,
            room.campus.clone().unwrap_or_default(),
            room.occupations.len()
        );
    }
    Ok(())
}
