use std::{
    io::{self, IsTerminal},
    process::ExitCode,
};

use clap::{Parser, Subcommand};
use zzu_campus::{CampusClient, Credentials, NetworkState};

#[cfg(target_os = "linux")]
use std::{env, fs, path::PathBuf, time::Instant};
#[cfg(target_os = "linux")]
use zeroize::Zeroizing;
#[cfg(target_os = "linux")]
use zzu_campus::{CHECK_INTERVAL, CampusError, REJECTION_COOLDOWN};

#[derive(Parser)]
#[command(name = "zzu-campus", version, about = "郑州大学校园网认证工具")]
struct Arguments {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[arg(
        long,
        global = true,
        help = "绑定网络接口，例如 wlp2s0（Linux / macOS）"
    )]
    interface: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "检查网络和郑大认证状态")]
    Status,
    #[command(about = "需要认证时，交互输入账号并登录")]
    Login,
    #[cfg(target_os = "linux")]
    #[command(about = "定期检查，使用 systemd 服务凭据自动重登")]
    Watch,
    #[cfg(target_os = "linux")]
    #[command(about = "交互输入账号并生成加密的 systemd 用户凭据")]
    EncryptCredential { file: PathBuf },
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(Arguments::parse()).await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(2),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(args: Arguments) -> Result<bool, Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    if let Command::EncryptCredential { file } = args.command {
        return encrypt_credential(file);
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let interface = args.interface.as_deref();
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let interface = None;
    let client = CampusClient::new(interface)?;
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
    let state = client.probe().await?;
    if matches!(
        (&args.command, &state),
        (Command::Login, NetworkState::LoginRequired(_))
    ) {
        let credentials = prompt_credentials()?;
        match client.probe().await? {
            NetworkState::LoginRequired(session) => {
                client.authenticate(session, &credentials).await?;
                println!("校园网认证成功，已验证连通性。");
                return Ok(true);
            }
            state => return Ok(print_state(&state)),
        }
    }
    Ok(print_state(&state))
}

fn print_state(state: &NetworkState) -> bool {
    let message = match state {
        NetworkState::Online => "网络已连通。",
        NetworkState::LoginRequired(_) => "郑大校园网需要认证。",
        NetworkState::OtherPortal => "当前网络使用其他认证门户。",
        NetworkState::Unavailable => "当前网络未通过连通性检查。",
    };
    println!("{message}");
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

#[cfg(target_os = "linux")]
async fn watch(client: CampusClient, credentials: Credentials) {
    let mut rejected_at: Option<Instant> = None;
    loop {
        match client.probe().await {
            Ok(NetworkState::LoginRequired(session)) => {
                if rejected_at.is_none_or(|rejected| rejected.elapsed() >= REJECTION_COOLDOWN) {
                    match client.authenticate(session, &credentials).await {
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
                print_state(&state);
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
