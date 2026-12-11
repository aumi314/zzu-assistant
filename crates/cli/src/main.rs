use std::{
    io::{self, IsTerminal},
    process::ExitCode,
};

use clap::{Parser, Subcommand};
use serde_json::json;
use zzu_campus::{CampusClient, Credentials, NetworkState, PortalEncryption, discover_portal_info};

#[cfg(target_os = "linux")]
use std::{env, fs, path::PathBuf, time::Instant};
#[cfg(target_os = "linux")]
use zeroize::Zeroizing;
#[cfg(target_os = "linux")]
use zzu_campus::{CHECK_INTERVAL, CampusError, REJECTION_COOLDOWN};

#[derive(Parser)]
#[command(
    name = "zzu-campus",
    version,
    about = "郑州大学校园网认证工具（面向人与 AI Agent）"
)]
struct Arguments {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[arg(
        long,
        global = true,
        help = "绑定网络接口，例如 wlp2s0（Linux / macOS）"
    )]
    interface: Option<String>,
    #[arg(long, global = true, help = "以结构化 JSON 输出，便于 AI Agent 解析")]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "检查网络和郑大认证状态")]
    Status,
    #[command(about = "需要认证时，交互输入账号并登录")]
    Login,
    #[command(about = "注销当前终端在线会话（无需账号密码）")]
    Logout,
    #[command(about = "探测当前网络的郑大认证门户地址")]
    Discover,
    #[command(about = "查询门户提供的运营商选项")]
    Isps,
    #[command(about = "统一身份认证（CAS）：登录、MFA、个人信息")]
    Ac {
        #[command(subcommand)]
        command: AcCommand,
    },
    #[command(about = "校园卡与电控：余额、电量、房间、账单、校园码、电费充值")]
    Card {
        #[command(subcommand)]
        command: CardCommand,
    },
    #[command(about = "教务（EAS）：学期、课表、成绩、考试")]
    Eas {
        #[command(subcommand)]
        command: EasCommand,
    },
    #[cfg(target_os = "linux")]
    #[command(about = "定期检查，使用 systemd 服务凭据自动重登")]
    Watch,
    #[cfg(target_os = "linux")]
    #[command(about = "交互输入账号并生成加密的 systemd 用户凭据")]
    EncryptCredential { file: PathBuf },
}

#[derive(Subcommand)]
enum AcCommand {
    #[command(about = "登录统一身份认证；如触发短信 MFA 会提示输入验证码")]
    Login {
        #[arg(long, help = "账号，例如 2021000101 或 2021000101@cmcc")]
        account: String,
        #[arg(long, help = "设备 ID，缺省为本机标识")]
        device: Option<String>,
    },
    #[command(about = "输出脱敏安全手机号并发送短信验证码（登录前置步骤）")]
    SendSms {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
    #[command(about = "查询个人信息（需要先登录）")]
    Info {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
}

#[derive(Subcommand)]
enum CardCommand {
    #[command(about = "查询校园卡余额")]
    Balance {
        #[arg(long, help = "统一身份认证账号")]
        account: String,
        #[arg(long, help = "设备 ID，缺省为本机标识")]
        device: Option<String>,
    },
    #[command(about = "查询宿舍电量与电费（缺省使用校园卡绑定的房间）")]
    Energy {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "房间号，例如 12-301")]
        room: Option<String>,
    },
    #[command(about = "列出楼栋 / 楼层 / 房间，用于确定房间号")]
    Rooms {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "上级编号，缺省为顶层")]
        parent: Option<String>,
    },
    #[command(about = "查询账单流水")]
    Bill {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "起始日期 YYYY-MM-DD")]
        from: String,
        #[arg(long, help = "截止日期 YYYY-MM-DD")]
        to: String,
        #[arg(long, help = "类别：consumption / recharge / subsidy")]
        kind: Option<String>,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long = "size", default_value_t = 30)]
        size: u32,
    },
    #[command(about = "生成在线校园码（动态付款码，含支付凭据，勿写入日志）")]
    Code {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
    #[command(about = "电费充值（真实扣款；必须带 --yes 确认）")]
    Recharge {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "房间号，例如 12-301")]
        room: String,
        #[arg(long, help = "充值金额（元，最多两位小数）")]
        amount: f64,
        #[arg(long, help = "确认扣款，跳过交互确认")]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum EasCommand {
    #[command(about = "列出可见学期（最新在前）")]
    Semesters {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
    #[command(about = "查询课表（缺省为当前学期）")]
    Timetable {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "学期 ID，缺省为当前学期")]
        semester: Option<i64>,
        #[arg(long, help = "只看某一教学周")]
        week: Option<u32>,
        #[arg(long, help = "包含实验课排课")]
        experiments: bool,
    },
    #[command(about = "查询成绩（可按学期名过滤）")]
    Grades {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "学期名称包含的关键词，例如 2025-2026-2")]
        semester: Option<String>,
    },
    #[command(about = "查询待考安排")]
    Exams {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = Arguments::parse();
    let json = args.json;
    match run(args).await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(2),
        Err(error) => {
            if json {
                println!("{}", json!({ "ok": false, "error": error.to_string() }));
            } else {
                eprintln!("{error}");
            }
            ExitCode::FAILURE
        }
    }
}

async fn run(args: Arguments) -> Result<bool, Box<dyn std::error::Error>> {
    let json = args.json;
    #[cfg(target_os = "linux")]
    if let Command::EncryptCredential { file } = args.command {
        return encrypt_credential(file);
    }
    if let Command::Ac { command } = args.command {
        return run_ac(command, json).await;
    }
    if let Command::Card { command } = args.command {
        return run_card(command, json).await;
    }
    if let Command::Eas { command } = args.command {
        return run_eas(command, json).await;
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let interface = args.interface.as_deref();
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let interface = None;

    // 需要认证服务器的命令先探测门户；探测失败降级到固定地址。
    let portal = match args.command {
        Command::Discover => {
            let info = discover_portal_info().await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&info)?);
            } else {
                println!("认证页面：{}", info.auth_url);
                println!("认证服务器：{}", info.portal_server_url);
                println!("终端 IP：{}", info.user_ip);
            }
            return Ok(true);
        }
        Command::Status | Command::Login | Command::Logout | Command::Isps => {
            discover_portal_info().await.ok()
        }
        Command::Ac { .. } => unreachable!("Ac 已在前面返回"),
        Command::Card { .. } => unreachable!("Card 已在前面返回"),
        Command::Eas { .. } => unreachable!("Eas 已在前面返回"),
        #[cfg(target_os = "linux")]
        Command::Watch | Command::EncryptCredential { .. } => None,
    };

    let client = CampusClient::with_portal(portal.as_ref(), interface)?;

    #[cfg(target_os = "linux")]
    if matches!(args.command, Command::Watch) {
        let directory = env::var_os("CREDENTIALS_DIRECTORY")
            .ok_or("请通过带有 campus-login 凭据的 systemd 用户服务运行 watch。")?;
        let path = PathBuf::from(directory).join("campus-login");
        let secret = Zeroizing::new(
            fs::read_to_string(path).map_err(|_| "无法读取 campus-login 服务凭据。")?,
        );
        let credentials = Credentials::from_json(&secret)?;
        watch(client, credentials).await;
        return Ok(true);
    }

    if let Command::Isps = args.command {
        let isps = client.isps().await?;
        if json {
            println!("{}", serde_json::to_string_pretty(&isps)?);
        } else if isps.is_empty() {
            println!("门户未提供运营商选项（普通校园网账号可直接登录）。");
        } else {
            for isp in isps {
                println!("{}  {}", isp.name, isp.suffix);
            }
        }
        return Ok(true);
    }

    let state = client.probe().await?;

    if let Command::Logout = args.command {
        let NetworkState::LoginRequired(session) = &state else {
            if json {
                println!(
                    "{}",
                    json!({ "ok": true, "action": "logout", "skipped": true })
                );
            } else {
                println!("当前无需认证，无需注销。");
            }
            return Ok(true);
        };
        let reply = client.logout(session, PortalEncryption::Plain).await?;
        if json {
            println!("{}", serde_json::to_string_pretty(&reply)?);
        } else {
            println!("注销结果：{}", reply.message);
        }
        return Ok(reply.is_success);
    }

    if matches!(
        (&args.command, &state),
        (Command::Login, NetworkState::LoginRequired(_))
    ) {
        let credentials = prompt_credentials()?;
        match client.probe().await? {
            NetworkState::LoginRequired(session) => {
                client
                    .authenticate(session, &credentials, PortalEncryption::Plain)
                    .await?;
                if json {
                    println!(
                        "{}",
                        json!({ "ok": true, "action": "login", "online": true })
                    );
                } else {
                    println!("校园网认证成功，已验证连通性。");
                }
                return Ok(true);
            }
            state => return Ok(print_state(&state, json)),
        }
    }
    Ok(print_state(&state, json))
}

fn print_state(state: &NetworkState, json: bool) -> bool {
    let (status, message) = match state {
        NetworkState::Online => ("online", "网络已连通。"),
        NetworkState::LoginRequired(_) => ("login_required", "郑大校园网需要认证。"),
        NetworkState::OtherPortal => ("other_portal", "当前网络使用其他认证门户。"),
        NetworkState::Unavailable => ("unavailable", "当前网络未通过连通性检查。"),
    };
    if json {
        println!(
            "{}",
            json!({ "ok": true, "status": status, "detail": message })
        );
    } else {
        println!("{message}");
    }
    matches!(state, NetworkState::Online)
}

fn prompt_credentials() -> Result<Credentials, Box<dyn std::error::Error>> {
    if !io::stdin().is_terminal() {
        return Err("请输入账号密码时，请使用交互终端。".into());
    }
    eprint!("校园网账号：");
    let mut account = String::new();
    io::stdin().read_line(&mut account)?;
    let password = rpassword::prompt_password("校园网密码：")?;
    Ok(Credentials::new(account.trim().to_owned(), password)?)
}

/// 本机稳定标识，用作 CAS 设备 ID 的后缀。
fn hostname_id() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "device".to_owned())
}

async fn run_ac(command: AcCommand, json: bool) -> Result<bool, Box<dyn std::error::Error>> {
    use zzu_cas::CasError;

    let prompt_password = || -> Result<String, Box<dyn std::error::Error>> {
        if !io::stdin().is_terminal() {
            return Err("输入密码时请使用交互终端。".into());
        }
        Ok(rpassword::prompt_password("统一身份认证密码：")?)
    };

    match command {
        AcCommand::Login { account, device } => {
            let device_id = device.unwrap_or_else(|| format!("zzu-assistant({})", hostname_id()));
            let password = prompt_password()?;
            let client = zzu_cas::CasClient::new(account.clone(), password, device_id)?;
            let mut mfa_hint = None;
            let result = client.login().await;
            match result {
                Ok(()) => {}
                Err(CasError::Authentication {
                    kind: zzu_cas::AuthErrorKind::MfaRequired,
                    ..
                }) => {
                    let challenge = client.send_sms().await?;
                    let phone = challenge
                        .secure_phone
                        .unwrap_or_else(|| "已绑定手机".into());
                    if !io::stdin().is_terminal() {
                        return Err("短信 MFA 需要交互终端输入验证码。".into());
                    }
                    eprint!("短信已发送至 {phone}，请输入验证码：");
                    let mut code = String::new();
                    io::stdin().read_line(&mut code)?;
                    client.verify_sms(code.trim()).await?;
                    client.login().await?;
                    mfa_hint = Some(phone);
                }
                Err(error) => return Err(error.into()),
            }
            let info = client.user_info().await.ok();
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "ok": true,
                        "action": "login",
                        "account": account,
                        "mfa": mfa_hint,
                        "profile": info,
                    })
                );
            } else {
                match &info {
                    Some(p) => println!("已登录：{}（{}）", p.name, p.organization_name),
                    None => println!("已登录统一身份认证。"),
                }
            }
            Ok(true)
        }
        AcCommand::SendSms { account, device } => {
            let device_id = device.unwrap_or_else(|| format!("zzu-assistant({})", hostname_id()));
            let password = prompt_password()?;
            let client = zzu_cas::CasClient::new(account, password, device_id)?;
            client.detect_mfa().await?;
            let challenge = client.send_sms().await?;
            if json {
                println!("{}", serde_json::to_string(&challenge)?);
            } else {
                println!(
                    "短信已发送至 {}",
                    challenge
                        .secure_phone
                        .unwrap_or_else(|| "已绑定手机".into())
                );
            }
            Ok(true)
        }
        AcCommand::Info { account, device } => {
            let device_id = device.unwrap_or_else(|| format!("zzu-assistant({})", hostname_id()));
            let password = prompt_password()?;
            let client = zzu_cas::CasClient::new(account, password, device_id)?;
            match client.login().await {
                Ok(()) => {}
                Err(CasError::Authentication {
                    kind: zzu_cas::AuthErrorKind::MfaRequired,
                    ..
                }) => {
                    let challenge = client.send_sms().await?;
                    let phone = challenge
                        .secure_phone
                        .unwrap_or_else(|| "已绑定手机".into());
                    if !io::stdin().is_terminal() {
                        return Err("短信 MFA 需要交互终端输入验证码。".into());
                    }
                    eprint!("短信已发送至 {phone}，请输入验证码：");
                    let mut code = String::new();
                    io::stdin().read_line(&mut code)?;
                    client.verify_sms(code.trim()).await?;
                    client.login().await?;
                }
                Err(error) => return Err(error.into()),
            }
            let info = client.user_info().await?;
            if json {
                println!("{}", serde_json::to_string(&info)?);
            } else {
                println!("姓名：{}", info.name);
                println!("身份：{}", info.identity_type_name);
                println!("单位：{}", info.organization_name);
            }
            Ok(true)
        }
    }
}

/// 交互输入统一身份认证密码并完成登录；如触发短信 MFA，会提示输入验证码。
///
/// 返回客户端与本次已发送短信的手机号（未触发 MFA 时为 `None`）。
async fn cas_login(
    account: String,
    device: Option<String>,
) -> Result<(zzu_cas::CasClient, Option<String>), Box<dyn std::error::Error>> {
    use zzu_cas::CasError;

    let device_id = device.unwrap_or_else(|| format!("zzu-assistant({})", hostname_id()));
    if !io::stdin().is_terminal() {
        return Err("输入统一身份认证密码时请使用交互终端。".into());
    }
    let password = rpassword::prompt_password("统一身份认证密码：")?;
    let client = zzu_cas::CasClient::new(account, password, device_id)?;
    let mut mfa_phone = None;
    match client.login().await {
        Ok(()) => {}
        Err(CasError::Authentication {
            kind: zzu_cas::AuthErrorKind::MfaRequired,
            ..
        }) => {
            let challenge = client.send_sms().await?;
            let phone = challenge
                .secure_phone
                .unwrap_or_else(|| "已绑定手机".into());
            eprint!("短信已发送至 {phone}，请输入验证码：");
            let mut code = String::new();
            io::stdin().read_line(&mut code)?;
            client.verify_sms(code.trim()).await?;
            client.login().await?;
            mfa_phone = Some(phone);
        }
        Err(error) => return Err(error.into()),
    }
    Ok((client, mfa_phone))
}

/// 完成统一身份认证并返回校园卡客户端。
async fn card_client(
    account: String,
    device: Option<String>,
) -> Result<zzu_cas::EcardClient, Box<dyn std::error::Error>> {
    let (cas, _) = cas_login(account, device).await?;
    Ok(zzu_cas::EcardClient::new(cas)?)
}

fn parse_transaction_kind(
    text: &str,
) -> Result<zzu_cas::TransactionKind, Box<dyn std::error::Error>> {
    match text {
        "consumption" | "1" => Ok(zzu_cas::TransactionKind::Consumption),
        "recharge" | "2" => Ok(zzu_cas::TransactionKind::Recharge),
        "subsidy" | "3" => Ok(zzu_cas::TransactionKind::Subsidy),
        other => {
            Err(format!("未知的账单类别：{other}（可选 consumption / recharge / subsidy）").into())
        }
    }
}

async fn run_card(command: CardCommand, json: bool) -> Result<bool, Box<dyn std::error::Error>> {
    match command {
        CardCommand::Balance { account, device } => {
            let client = card_client(account, device).await?;
            let balance = client.balance().await?;
            if json {
                println!(
                    "{}",
                    json!({ "ok": true, "action": "balance", "balance": balance })
                );
            } else {
                println!("校园卡余额：{balance:.2} 元");
            }
            Ok(true)
        }
        CardCommand::Energy {
            account,
            device,
            room,
        } => {
            let client = card_client(account, device).await?;
            let account = client.energy_account(room.as_deref()).await?;
            if json {
                println!("{}", serde_json::to_string(&account)?);
            } else {
                match &account.room_name {
                    Some(name) => println!("房间：{}（{}）", account.room, name),
                    None => println!("房间：{}", account.room),
                }
                println!("剩余电量：{:.2} 度", account.remaining_energy);
                if let Some(price) = account.unit_price {
                    println!("电价：{price:.2} 元/度");
                }
                if let Some(balance) = account.electricity_balance {
                    println!("电费余额：{balance:.2} 元");
                }
                if let Some(balance) = account.card_balance {
                    println!("卡余额：{balance:.2} 元");
                }
                if let Some(status) = &account.status {
                    println!("表计状态：{status}");
                }
            }
            Ok(true)
        }
        CardCommand::Rooms {
            account,
            device,
            parent,
        } => {
            let client = card_client(account, device).await?;
            let nodes = client.locations(parent.as_deref().unwrap_or("")).await?;
            if json {
                println!("{}", serde_json::to_string(&nodes)?);
            } else if nodes.is_empty() {
                println!("该层级下没有可选节点。");
            } else {
                for (id, name) in nodes {
                    println!("{id}\t{name}");
                }
            }
            Ok(true)
        }
        CardCommand::Bill {
            account,
            device,
            from,
            to,
            kind,
            page,
            size,
        } => {
            let kind = kind.as_deref().map(parse_transaction_kind).transpose()?;
            let client = card_client(account, device).await?;
            let rows = client
                .transactions(&from, &to, kind, page, Some(size))
                .await?;
            if json {
                println!("{}", serde_json::to_string(&rows)?);
            } else if rows.is_empty() {
                println!("该区间没有账单记录。");
            } else {
                for row in &rows {
                    let refund = if row.is_refund { "（退款）" } else { "" };
                    println!(
                        "{}  {:+8.2}  {}  {}{}",
                        row.time, row.amount, row.merchant_name, row.summary, refund
                    );
                }
            }
            Ok(true)
        }
        CardCommand::Code { account, device } => {
            let client = card_client(account, device).await?;
            let code = client.payment_code().await?;
            if json {
                println!("{}", serde_json::to_string(&code)?);
            } else {
                println!("{}", code.code);
                println!(
                    "余额 {:.2} 元，{} 秒后刷新。",
                    code.balance, code.refresh_seconds
                );
            }
            Ok(true)
        }
        CardCommand::Recharge {
            account,
            device,
            room,
            amount,
            yes,
        } => {
            if !amount.is_finite() || amount <= 0.0 {
                return Err("充值金额必须大于 0。".into());
            }
            let summary = format!("从校园卡余额扣 {amount:.2} 元，充入房间 {room} 的电费账户");
            if !yes {
                if !io::stdin().is_terminal() {
                    return Err("非交互环境需要加 --yes 明确确认扣款。".into());
                }
                eprint!("即将{summary}。输入 yes 确认：");
                let mut reply = String::new();
                io::stdin().read_line(&mut reply)?;
                if reply.trim() != "yes" {
                    if json {
                        println!(
                            "{}",
                            json!({ "ok": false, "action": "recharge", "cancelled": true })
                        );
                    } else {
                        println!("已取消，未发生扣款。");
                    }
                    return Ok(false);
                }
            }
            let client = card_client(account, device).await?;
            if !io::stdin().is_terminal() {
                return Err("输入校园卡支付密码时请使用交互终端。".into());
            }
            let password = rpassword::prompt_password("校园卡支付密码：")?;
            let result = client.recharge_energy(&password, amount, &room).await?;
            if json {
                println!("{}", serde_json::to_string(&result)?);
            } else {
                println!(
                    "充值成功：房间 {} 已充入 {:.2} 元。",
                    result.room, result.amount
                );
            }
            Ok(true)
        }
    }
}

/// 完成统一身份认证并返回教务客户端。
async fn eas_client(
    account: String,
    device: Option<String>,
) -> Result<zzu_cas::EasClient, Box<dyn std::error::Error>> {
    let (cas, _) = cas_login(account, device).await?;
    Ok(zzu_cas::EasClient::new(cas)?)
}

const WEEKDAYS: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

fn weekday_name(weekday: Option<u8>) -> String {
    weekday
        .and_then(|day| WEEKDAYS.get(usize::from(day).wrapping_sub(1)))
        .copied()
        .unwrap_or("周?")
        .to_string()
}

async fn run_eas(command: EasCommand, json: bool) -> Result<bool, Box<dyn std::error::Error>> {
    match command {
        EasCommand::Semesters { account, device } => {
            let client = eas_client(account, device).await?;
            let semesters = client.semesters().await?;
            if json {
                println!("{}", serde_json::to_string(&semesters)?);
            } else if semesters.is_empty() {
                println!("没有查询到可见学期。");
            } else {
                for semester in &semesters {
                    let range = match (&semester.start_date, &semester.end_date) {
                        (Some(start), Some(end)) => format!("{start} ~ {end}"),
                        _ => "日期未知".to_string(),
                    };
                    println!(
                        "{}  {}（{}，{} 周）",
                        semester.id,
                        semester.name_zh,
                        range,
                        semester.week_indices.len()
                    );
                }
            }
            Ok(true)
        }
        EasCommand::Timetable {
            account,
            device,
            semester,
            week,
            experiments,
        } => {
            let client = eas_client(account, device).await?;
            let mut sessions = client.timetable(semester, experiments).await?;
            if let Some(target) = week {
                sessions.retain(|session| session.week_index == Some(target));
            }
            if json {
                println!("{}", serde_json::to_string(&sessions)?);
            } else if sessions.is_empty() {
                println!("没有符合条件的课程。");
            } else {
                let mut last_week: Option<u32> = None;
                for session in &sessions {
                    if session.week_index != last_week {
                        last_week = session.week_index;
                        match last_week {
                            Some(week) => println!("\n第 {week} 周"),
                            None => println!(),
                        }
                    }
                    let units = match (session.start_unit, session.end_unit) {
                        (Some(start), Some(end)) => format!("{start}-{end}节"),
                        _ => "节次未知".to_string(),
                    };
                    let clock = match (&session.start_time, &session.end_time) {
                        (Some(start), Some(end)) => format!("{start}-{end}"),
                        _ => String::new(),
                    };
                    let mut line = format!(
                        "  {} {units} {clock} {}",
                        weekday_name(session.weekday),
                        session.course_name
                    );
                    if let Some(place) = &session.place {
                        line.push_str(&format!(" @{place}"));
                    }
                    if let Some(teacher) = &session.teacher {
                        line.push_str(&format!(" {teacher}"));
                    }
                    if let Some(state) = &session.state
                        && state != "正常"
                    {
                        line.push_str(&format!(" [{state}]"));
                    }
                    println!("{}", line.trim_end());
                }
            }
            Ok(true)
        }
        EasCommand::Grades {
            account,
            device,
            semester,
        } => {
            let client = eas_client(account, device).await?;
            let mut grades = client.grades().await?;
            if let Some(keyword) = &semester {
                grades.retain(|grade| {
                    grade
                        .semester
                        .as_deref()
                        .is_some_and(|name| name.contains(keyword))
                });
            }
            if json {
                println!("{}", serde_json::to_string(&grades)?);
            } else if grades.is_empty() {
                println!("没有符合条件的成绩。");
            } else {
                for grade in &grades {
                    println!(
                        "{}  {}  {} 学分  {}  绩点 {}",
                        grade.semester.as_deref().unwrap_or("学期未知"),
                        grade.course_name,
                        grade
                            .credits
                            .map(|value| format!("{value}"))
                            .unwrap_or_else(|| "-".into()),
                        grade.score.as_deref().unwrap_or("-"),
                        grade
                            .gp
                            .map(|value| format!("{value:.2}"))
                            .unwrap_or_else(|| "-".into()),
                    );
                }
            }
            Ok(true)
        }
        EasCommand::Exams { account, device } => {
            let client = eas_client(account, device).await?;
            let exams = client.exams().await?;
            if json {
                println!("{}", serde_json::to_string(&exams)?);
            } else if exams.is_empty() {
                println!("没有待考安排。");
            } else {
                for exam in &exams {
                    let when = match (&exam.date, &exam.start_time, &exam.end_time) {
                        (Some(date), Some(start), Some(end)) => {
                            format!("{date} {start}-{end}")
                        }
                        (Some(date), _, _) => date.clone(),
                        _ => "时间待定".to_string(),
                    };
                    let mut line = format!("{when}  {}", exam.course_name);
                    if let Some(place) = &exam.place {
                        line.push_str(&format!(" @{place}"));
                    }
                    if let Some(seat) = &exam.seat_number {
                        line.push_str(&format!(" 座位 {seat}"));
                    }
                    println!("{line}");
                }
            }
            Ok(true)
        }
    }
}

#[cfg(target_os = "linux")]
async fn watch(client: CampusClient, credentials: Credentials) {
    let mut rejected_at: Option<Instant> = None;
    loop {
        match client.probe().await {
            Ok(NetworkState::LoginRequired(session)) => {
                if rejected_at.is_none_or(|rejected| rejected.elapsed() >= REJECTION_COOLDOWN) {
                    match client
                        .authenticate(session, &credentials, PortalEncryption::Plain)
                        .await
                    {
                        Ok(()) => {
                            rejected_at = None;
                            println!("校园网认证成功，已验证连通性。");
                        }
                        Err(error) => {
                            if matches!(error, CampusError::LoginRejected) {
                                rejected_at = Some(Instant::now());
                            }
                            eprintln!("{error}");
                        }
                    }
                }
            }
            Ok(state) => {
                print_state(&state, false);
            }
            Err(error) => eprintln!("{error}"),
        }
        tokio::time::sleep(CHECK_INTERVAL).await;
    }
}

#[cfg(target_os = "linux")]
fn encrypt_credential(file: PathBuf) -> Result<bool, Box<dyn std::error::Error>> {
    use std::{
        fs::OpenOptions,
        io::Write,
        os::unix::fs::OpenOptionsExt,
        process::{Command as ProcessCommand, Stdio},
    };

    if file.symlink_metadata().is_ok() {
        return Err("目标凭据文件已存在，请指定新的文件名。".into());
    }
    let credentials = prompt_credentials()?.to_json();
    let mut encrypt = ProcessCommand::new("systemd-creds")
        .args(["encrypt", "--user", "--name=campus-login", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "无法启动 systemd-creds。")?;
    encrypt
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(credentials.as_bytes())?;
    let encrypted = encrypt.wait_with_output()?;
    if !encrypted.status.success() || encrypted.stdout.is_empty() {
        return Err("无法生成 systemd 用户凭据。".into());
    }
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&file)?
        .write_all(&encrypted.stdout)?;
    println!("已写入加密凭据：{}", file.display());
    Ok(true)
}
