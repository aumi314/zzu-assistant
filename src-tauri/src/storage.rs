use std::{
    fs, io,
    path::{Path, PathBuf},
};

use keyring::{Entry, Error};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;
use zzu_campus::Credentials;

#[derive(Deserialize, Serialize, Default)]
pub struct Preferences {
    pub auto_reconnect: bool,
    /// 是否对门户查询参数启用 XOR 编码（部分部署需要）。
    #[serde(default)]
    pub use_xor: bool,
    /// 登录时使用的运营商账号后缀（如 `@cmcc`；普通校园网为空）。
    #[serde(default)]
    pub operator_suffix: String,
}

impl Preferences {
    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read(path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let directory = path.parent().expect("configuration file has a directory");
        fs::create_dir_all(directory)?;
        let file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(file.as_file(), self)?;
        file.as_file().sync_all()?;
        file.persist(path).map_err(|error| error.error)?;
        Ok(())
    }
}

pub fn preferences_file(config: PathBuf) -> PathBuf {
    config.join("preferences.json")
}

const KEYRING_ERROR: &str = "无法访问系统凭据库，请检查凭据库是否已解锁。";

fn entry() -> Result<Entry, String> {
    Entry::new("app.zzucampus.assistant", "campus-login").map_err(|_| KEYRING_ERROR.to_owned())
}

pub fn credentials() -> Result<Option<Credentials>, String> {
    match entry()?.get_password() {
        Ok(secret) => {
            let secret = Zeroizing::new(secret);
            Credentials::from_json(&secret)
                .map(Some)
                .map_err(|_| "已保存的凭据格式不正确，请重新保存账号密码。".into())
        }
        Err(Error::NoEntry) => Ok(None),
        Err(_) => Err(KEYRING_ERROR.into()),
    }
}

pub fn save_credentials(credentials: Credentials) -> Result<(), String> {
    entry()?
        .set_password(&credentials.to_json())
        .map_err(|_| KEYRING_ERROR.to_owned())
}

pub fn clear_credentials() -> Result<(), String> {
    match entry()?.delete_credential() {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(_) => Err(KEYRING_ERROR.into()),
    }
}

fn cas_entry() -> Result<Entry, String> {
    Entry::new("app.zzucampus.assistant", "cas-tokens").map_err(|_| KEYRING_ERROR.to_owned())
}

/// 读取已持久化的 CAS 令牌（`[user_token, refresh_token]` JSON 数组）。
pub fn cas_tokens() -> Result<Option<zzu_cas::Tokens>, String> {
    match cas_entry()?.get_password() {
        Ok(secret) => {
            let secret = Zeroizing::new(secret);
            let (user_token, refresh_token): (String, String) = serde_json::from_str(&secret)
                .map_err(|_| "已保存的 CAS 令牌格式不正确。".to_owned())?;
            Ok(Some(zzu_cas::Tokens {
                user_token,
                refresh_token,
            }))
        }
        Err(Error::NoEntry) => Ok(None),
        Err(_) => Err(KEYRING_ERROR.into()),
    }
}

pub fn save_cas_tokens(tokens: &zzu_cas::Tokens) -> Result<(), String> {
    let secret = Zeroizing::new(
        serde_json::to_string(&(&tokens.user_token, &tokens.refresh_token))
            .map_err(|_| "序列化令牌失败。".to_owned())?,
    );
    cas_entry()?
        .set_password(&secret)
        .map_err(|_| KEYRING_ERROR.to_owned())
}

pub fn clear_cas_tokens() -> Result<(), String> {
    match cas_entry()?.delete_credential() {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(_) => Err(KEYRING_ERROR.into()),
    }
}

fn cas_device_file(config: &Path) -> PathBuf {
    config.join("cas_device.json")
}

/// 读取或生成稳定的 CAS 设备 ID（首次生成后持久化）。
pub fn cas_device_id(config: &Path) -> Result<String, String> {
    let path = cas_device_file(config);
    if let Ok(bytes) = fs::read(&path)
        && let Ok(value) = serde_json::from_slice::<String>(&bytes)
        && !value.trim().is_empty()
    {
        return Ok(value);
    }
    let device_id = generate_device_id();
    let directory = path.parent().expect("device file has a directory");
    fs::create_dir_all(directory).map_err(|_| "无法创建设备 ID 目录。".to_owned())?;
    let file =
        tempfile::NamedTempFile::new_in(directory).map_err(|_| "无法写入设备 ID。".to_owned())?;
    serde_json::to_writer(file.as_file(), &device_id)
        .map_err(|_| "无法写入设备 ID。".to_owned())?;
    file.as_file()
        .sync_all()
        .map_err(|_| "无法写入设备 ID。".to_owned())?;
    file.persist(&path)
        .map_err(|error| error.error)
        .map_err(|_| "无法写入设备 ID。".to_owned())?;
    Ok(device_id)
}

/// 生成一个形如 Android 设备标识的稳定串（32 位十六进制）。
fn generate_device_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u128;
    // 混合时间、进程与栈地址，得到足够随机的 128 位作为设备指纹。
    let stack = &nanos as *const u128 as usize as u128;
    let mixed = nanos
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(pid.rotate_left(32))
        .wrapping_add(stack.rotate_left(64));
    format!("{mixed:032x}")
}
