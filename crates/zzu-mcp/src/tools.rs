//! MCP 工具清单与实现。全部只读。

use serde_json::{Value, json};

use zzu_cas::CasError;

use crate::session;

/// 返回 `tools/list` 需要的工具定义。
#[must_use]
pub fn definitions() -> Vec<Value> {
    let account =
        json!({ "type": "string", "description": "学号；缺省读环境变量 ZZU_CAS_ACCOUNT" });
    let device = json!({ "type": "string", "description": "设备 ID；缺省沿用会话存档里的值" });
    vec![
        tool(
            "zzu_status",
            "检查当前网络的郑大认证状态（online / login_required / other_portal / unavailable），并给出终端 IP 与门户地址。不需要账号。",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "zzu_devices",
            "列出该账号的在线终端（IP、MAC、上线时间、上下行流量）。门户按 AC 分表，其他网段的终端可能不在本表。",
            json!({
                "type": "object",
                "properties": {
                    "account": account,
                    "ip": { "type": "string", "description": "指定终端 IP；缺省自动探测" }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "zzu_eas_semesters",
            "列出全部学期（编号、名称、起止日期、周次）。",
            json!({ "type": "object", "properties": { "account": account, "device": device }, "additionalProperties": false }),
        ),
        tool(
            "zzu_eas_timetable",
            "查询课表；缺省当前学期。",
            json!({
                "type": "object",
                "properties": {
                    "account": account,
                    "device": device,
                    "semester": { "type": "integer", "description": "学期编号；缺省当前学期" },
                    "experiments": { "type": "boolean", "description": "是否包含实验课，默认 false" }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "zzu_eas_grades",
            "查询全部成绩。",
            json!({ "type": "object", "properties": { "account": account, "device": device }, "additionalProperties": false }),
        ),
        tool(
            "zzu_eas_exams",
            "查询考试安排。",
            json!({ "type": "object", "properties": { "account": account, "device": device }, "additionalProperties": false }),
        ),
        tool(
            "zzu_eas_classrooms",
            "查询空教室占用情况。date 为 YYYY-MM-DD，缺省今天（Asia/Shanghai）。all=true 时抓取全部页。",
            json!({
                "type": "object",
                "properties": {
                    "account": account,
                    "device": device,
                    "date": { "type": "string", "description": "YYYY-MM-DD" },
                    "campus": { "type": "integer", "description": "校区编号" },
                    "buildings": { "type": "array", "items": { "type": "integer" }, "description": "楼栋编号" },
                    "roomTypes": { "type": "array", "items": { "type": "integer" }, "description": "房型编号" },
                    "floors": { "type": "array", "items": { "type": "integer" }, "description": "楼层" },
                    "minSeats": { "type": "integer" },
                    "maxSeats": { "type": "integer" },
                    "all": { "type": "boolean", "description": "抓取全部页（最多 40 页）" },
                    "page": { "type": "integer", "description": "页码，从 1 开始" },
                    "size": { "type": "integer", "description": "每页条数，默认 44" }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "zzu_eas_plan",
            "查询培养方案完成情况（按培养类别分别返回模块树与学分统计）。",
            json!({ "type": "object", "properties": { "account": account, "device": device }, "additionalProperties": false }),
        ),
        tool(
            "zzu_card_balance",
            "查询校园卡余额（元）。",
            json!({ "type": "object", "properties": { "account": account, "device": device }, "additionalProperties": false }),
        ),
        tool(
            "zzu_card_energy",
            "查询宿舍电控：剩余电量、电价、电费余额。room 形如 `area-building--level-room`，缺省用默认房间。",
            json!({
                "type": "object",
                "properties": {
                    "account": account,
                    "device": device,
                    "room": { "type": "string", "description": "房间编号；缺省用默认绑定房间" }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "zzu_mail_unread",
            "查询校园邮箱未读邮件数。",
            json!({ "type": "object", "properties": { "account": account, "device": device }, "additionalProperties": false }),
        ),
        tool(
            "zzu_mail_list",
            "列出收件箱邮件摘要（发件人、主题、时间、是否已读/带附件）。",
            json!({
                "type": "object",
                "properties": {
                    "account": account,
                    "device": device,
                    "page": { "type": "integer", "description": "页码，从 1 开始" },
                    "size": { "type": "integer", "description": "每页条数，默认 20，最大 100" }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "zzu_library_borrow",
            "查询图书馆借阅历史。",
            json!({
                "type": "object",
                "properties": {
                    "account": account,
                    "device": device,
                    "page": { "type": "integer" },
                    "size": { "type": "integer" }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "zzu_sso_list",
            "列出可单点登录的业务系统；withUrls=true 时同时生成免登录地址（邮箱需要联网换票据）。",
            json!({
                "type": "object",
                "properties": {
                    "account": account,
                    "device": device,
                    "withUrls": { "type": "boolean", "description": "是否生成免登录地址，默认 false" }
                },
                "additionalProperties": false
            }),
        ),
    ]
}

fn tool(name: &str, description: &str, schema: Value) -> Value {
    json!({ "name": name, "description": description, "inputSchema": schema })
}

/// 执行一个工具。
///
/// # Errors
///
/// 参数缺失或底层请求失败时返回给模型看的错误文本。
pub async fn call(name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "zzu_status" => status().await,
        "zzu_devices" => devices(args).await,
        "zzu_eas_semesters" => {
            let eas = eas_client(args).await?;
            to_value(eas.semesters().await.map_err(text)?)
        }
        "zzu_eas_timetable" => {
            let eas = eas_client(args).await?;
            let semester = arg_i64(args, "semester");
            let experiments = arg_bool(args, "experiments").unwrap_or(false);
            to_value(eas.timetable(semester, experiments).await.map_err(text)?)
        }
        "zzu_eas_grades" => {
            let eas = eas_client(args).await?;
            to_value(eas.grades().await.map_err(text)?)
        }
        "zzu_eas_exams" => {
            let eas = eas_client(args).await?;
            to_value(eas.exams().await.map_err(text)?)
        }
        "zzu_eas_classrooms" => classrooms(args).await,
        "zzu_eas_plan" => plan(args).await,
        "zzu_card_balance" => {
            let client = zzu_cas::EcardClient::new(cas_client(args).await?).map_err(text)?;
            let balance = client.balance().await.map_err(text)?;
            Ok(json!({ "balance": balance, "unit": "CNY" }))
        }
        "zzu_card_energy" => {
            let client = zzu_cas::EcardClient::new(cas_client(args).await?).map_err(text)?;
            let room = arg_str(args, "room");
            to_value(client.energy_account(room.as_deref()).await.map_err(text)?)
        }
        "zzu_mail_unread" => {
            let client = zzu_cas::MailClient::new(cas_client(args).await?).map_err(text)?;
            let unread = client.unread_count().await.map_err(text)?;
            Ok(json!({ "unread": unread }))
        }
        "zzu_mail_list" => {
            let client = zzu_cas::MailClient::new(cas_client(args).await?).map_err(text)?;
            let page = arg_u32(args, "page").unwrap_or(1);
            let size = arg_u32(args, "size");
            to_value(client.messages(page, size).await.map_err(text)?)
        }
        "zzu_library_borrow" => {
            let account = account_of(args)?;
            let cas = cas_client(args).await?;
            let library = zzu_cas::LibraryClient::new(account, "").map_err(text)?;
            library.login_with_token(&cas).await.map_err(text)?;
            let page = arg_u32(args, "page").unwrap_or(1);
            let size = arg_u32(args, "size").unwrap_or(20);
            let history = library
                .borrow_history(page, Some(size))
                .await
                .map_err(text)?;
            to_value(history)
        }
        "zzu_sso_list" => sso(args).await,
        other => Err(format!("未知工具：{other}")),
    }
}

async fn status() -> Result<Value, String> {
    let portal = zzu_campus::discover_portal_info().await.ok();
    let client = zzu_campus::CampusClient::with_portal(portal.as_ref(), None).map_err(text)?;
    let state = client.probe().await.map_err(text)?;
    let name = match &state {
        zzu_campus::NetworkState::Online => "online",
        zzu_campus::NetworkState::LoginRequired(_) => "login_required",
        zzu_campus::NetworkState::OtherPortal => "other_portal",
        zzu_campus::NetworkState::Unavailable => "unavailable",
    };
    Ok(json!({
        "state": name,
        "online": matches!(state, zzu_campus::NetworkState::Online),
        "userIp": portal.as_ref().map(|info| info.user_ip.to_string()),
        "portalServer": portal.as_ref().map(|info| info.portal_server_url.to_string()),
        "authUrl": portal.as_ref().map(|info| info.auth_url.to_string()),
    }))
}

async fn devices(args: &Value) -> Result<Value, String> {
    let portal = zzu_campus::discover_portal_info().await.ok();
    let client = zzu_campus::CampusClient::with_portal(portal.as_ref(), None).map_err(text)?;
    let ip = arg_str(args, "ip").or_else(|| portal.as_ref().map(|info| info.user_ip.to_string()));
    let account = arg_str(args, "account");
    let sessions = client
        .online_sessions(account.as_deref(), ip.as_deref())
        .await
        .map_err(text)?;
    Ok(json!({
        "count": sessions.len(),
        "sessions": to_value(sessions)?,
        "note": "门户按 AC 分表，其他楼段/网段的终端不出现在本表。"
    }))
}

async fn classrooms(args: &Value) -> Result<Value, String> {
    let eas = eas_client(args).await?;
    let date = arg_str(args, "date").unwrap_or_else(zzu_cas::today);
    let mut query = zzu_cas::ClassroomQuery::new(date);
    query.campus_id = arg_i64(args, "campus");
    query.building_ids = arg_i64_list(args, "buildings");
    query.room_type_ids = arg_i64_list(args, "roomTypes");
    query.floors = arg_i32_list(args, "floors");
    query.min_seats = arg_u32(args, "minSeats");
    query.max_seats = arg_u32(args, "maxSeats");
    query.page = arg_u32(args, "page").unwrap_or(1);
    query.page_size = arg_u32(args, "size").unwrap_or(zzu_cas::DEFAULT_CLASSROOM_PAGE_SIZE);
    if arg_bool(args, "all").unwrap_or(false) {
        let items = eas.classroom_occupancies_all(&query).await.map_err(text)?;
        Ok(json!({ "count": items.len(), "items": to_value(items)? }))
    } else {
        to_value(eas.classroom_occupancies(&query).await.map_err(text)?)
    }
}

async fn plan(args: &Value) -> Result<Value, String> {
    let eas = eas_client(args).await?;
    let programs = eas.program_completion().await.map_err(text)?;
    let summary = programs
        .iter()
        .map(zzu_cas::completion_summary)
        .collect::<Vec<_>>();
    Ok(json!({ "programs": to_value(programs)?, "summary": summary }))
}

async fn sso(args: &Value) -> Result<Value, String> {
    let with_urls = arg_bool(args, "withUrls").unwrap_or(false);
    let mut items = Vec::new();
    if with_urls {
        let cas = cas_client(args).await?;
        for service in zzu_cas::Service::ALL {
            let url = cas.service_url(service).await.map_err(text)?;
            items.push(json!({ "key": service.key(), "label": service.label(), "url": url }));
        }
    } else {
        for service in zzu_cas::Service::ALL {
            items.push(json!({ "key": service.key(), "label": service.label() }));
        }
    }
    Ok(json!({ "services": items }))
}

async fn eas_client(args: &Value) -> Result<zzu_cas::EasClient, String> {
    zzu_cas::EasClient::new(cas_client(args).await?).map_err(text)
}

/// 建立 CAS 客户端：优先会话存档，其次 `ZZU_CAS_PASSWORD`，MFA 需要 `ZZU_CAS_SMS_CODE`。
async fn cas_client(args: &Value) -> Result<zzu_cas::CasClient, String> {
    let account = account_of(args)?;
    let stored = session::StoredSession::load(&account);
    let device_id = arg_str(args, "device")
        .or_else(|| stored.as_ref().map(|saved| saved.device_id.clone()))
        .unwrap_or_else(|| session::device_id_for(&account));

    if let Some(saved) = &stored {
        let client = zzu_cas::CasClient::new(account.clone(), String::new(), device_id.clone())
            .map_err(text)?;
        client
            .set_tokens(saved.tokens.clone())
            .await
            .map_err(text)?;
        if client.login().await.is_ok() {
            let _ = session::persist(&client, &account).await;
            return Ok(client);
        }
    }

    let password = std::env::var("ZZU_CAS_PASSWORD")
        .ok()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            "统一身份认证未登录：先运行 `zzu-campus ac login --account <学号>` 生成会话存档，或设置 ZZU_CAS_PASSWORD。".to_owned()
        })?;
    let client =
        zzu_cas::CasClient::new(account.clone(), password, device_id.clone()).map_err(text)?;
    match client.login().await {
        Ok(()) => {}
        Err(CasError::Authentication {
            kind: zzu_cas::AuthErrorKind::MfaRequired,
            ..
        }) => {
            let code = std::env::var("ZZU_CAS_SMS_CODE")
                .ok()
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    "本次登录需要短信验证码：先运行 `zzu-campus ac login --account <学号>` 完成一次 MFA，之后令牌会自动复用。".to_owned()
                })?;
            client.verify_sms(code.trim()).await.map_err(text)?;
            client.login().await.map_err(text)?;
            let _ = client.set_device_trust(&device_id, true).await;
        }
        Err(error) => return Err(text(error)),
    }
    let _ = session::persist(&client, &account).await;
    Ok(client)
}

fn account_of(args: &Value) -> Result<String, String> {
    arg_str(args, "account")
        .or_else(|| std::env::var("ZZU_CAS_ACCOUNT").ok())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            "缺少 account：请传 account 参数，或设置环境变量 ZZU_CAS_ACCOUNT。".to_owned()
        })
}

fn arg_str(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn arg_i64(args: &Value, key: &str) -> Option<i64> {
    args.get(key).and_then(Value::as_i64)
}

fn arg_u32(args: &Value, key: &str) -> Option<u32> {
    args.get(key)
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
}

fn arg_bool(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(Value::as_bool)
}

fn arg_i64_list(args: &Value, key: &str) -> Vec<i64> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default()
}

fn arg_i32_list(args: &Value, key: &str) -> Vec<i32> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_i64)
                .filter_map(|value| i32::try_from(value).ok())
                .collect()
        })
        .unwrap_or_default()
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn to_value<T: serde::Serialize>(value: T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_a_name_and_schema() {
        let tools = definitions();
        assert_eq!(tools.len(), 14);
        let mut names: Vec<&str> = Vec::new();
        for entry in &tools {
            let name = entry.get("name").and_then(Value::as_str).expect("name");
            assert!(!name.is_empty());
            assert!(
                entry
                    .get("description")
                    .and_then(Value::as_str)
                    .is_some_and(|d| !d.is_empty())
            );
            let schema = entry.get("inputSchema").expect("schema");
            assert_eq!(schema.get("type").and_then(Value::as_str), Some("object"));
            names.push(name);
        }
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 14, "工具名不能重复");
    }

    #[test]
    fn argument_helpers_tolerate_junk() {
        let args = json!({ "page": -1, "size": "x", "buildings": [1, 2, "3"] });
        assert_eq!(arg_u32(&args, "page"), None);
        assert_eq!(arg_u32(&args, "size"), None);
        assert_eq!(arg_i64_list(&args, "buildings"), vec![1, 2]);
    }
}
