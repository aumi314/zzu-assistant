//! 会话存档：与 `zzu-campus` CLI 共用同一份文件，因此 CLI 登录一次，MCP 直接复用令牌。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use zzu_cas::Tokens;

/// 存档内容。只存令牌与设备标识，不存密码。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredSession {
    /// 账号（学号）。
    pub account: String,
    /// 设备标识；CAS 的受信任设备与 MFA 都认它。
    pub device_id: String,
    /// 上次保存的令牌。
    pub tokens: Tokens,
    /// 保存时间，仅用于排查。
    pub saved_at: String,
}

impl StoredSession {
    /// 读取存档；不存在、损坏或账号不匹配时返回 `None`。
    #[must_use]
    pub fn load(account: &str) -> Option<Self> {
        let path = session_path()?;
        let raw = std::fs::read_to_string(path).ok()?;
        let stored: Self = serde_json::from_str(&raw).ok()?;
        (stored.account == account).then_some(stored)
    }

    /// 保存存档（Unix 下权限 0600）。
    ///
    /// # Errors
    ///
    /// 目录创建、序列化或写盘失败时返回错误文本。
    pub fn save(&self) -> Result<(), String> {
        let path = session_path().ok_or("无法确定会话存档路径")?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let raw = serde_json::to_string_pretty(self).map_err(|error| error.to_string())?;
        std::fs::write(&path, raw).map_err(|error| error.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }
}

/// 会话存档路径：`ZZU_CAS_SESSION`，否则 `$XDG_STATE_HOME/zzu-campus/session.json`。
#[must_use]
pub fn session_path() -> Option<PathBuf> {
    if let Some(value) = std::env::var_os("ZZU_CAS_SESSION") {
        let path = PathBuf::from(value);
        if !path.as_os_str().is_empty() {
            return Some(path);
        }
    }
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state"))
        })?;
    Some(base.join("zzu-campus/session.json"))
}

/// 设备标识：优先存档里的，否则按账号生成一个稳定值。
#[must_use]
pub fn device_id_for(account: &str) -> String {
    if let Some(stored) = StoredSession::load(account) {
        return stored.device_id;
    }
    format!("zzu-assistant({account})")
}

/// 把当前令牌写进存档。
///
/// # Errors
///
/// 客户端没有可用令牌或写盘失败时返回错误文本。
pub async fn persist(client: &zzu_cas::CasClient, account: &str) -> Result<(), String> {
    let tokens = client.tokens().await.ok_or("没有可保存的令牌")?;
    let stored = StoredSession {
        account: account.to_owned(),
        device_id: device_id_for(account),
        tokens,
        saved_at: now_unix(),
    };
    stored.save()
}

fn now_unix() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |value| value.as_secs());
    format!("{seconds}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_through_the_configured_path() {
        let path = std::env::temp_dir().join("zzu-campus-mcp-session-test.json");
        unsafe { std::env::set_var("ZZU_CAS_SESSION", &path) };
        let saved = StoredSession {
            account: "202510010119".into(),
            device_id: "zzu-assistant(test)".into(),
            tokens: Tokens {
                user_token: "user-token".into(),
                refresh_token: "refresh-token".into(),
            },
            saved_at: "0".into(),
        };
        saved.save().expect("save");
        let loaded = StoredSession::load("202510010119").expect("load");
        assert_eq!(loaded.device_id, saved.device_id);
        assert!(StoredSession::load("202500000000").is_none());
        let _ = std::fs::remove_file(path);
        unsafe { std::env::remove_var("ZZU_CAS_SESSION") };
    }
}
