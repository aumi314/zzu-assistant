use std::{
    fs, io,
    path::{Path, PathBuf},
};

use keyring::{Entry, Error};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;
use zzu_campus::Credentials;

#[derive(Default, Deserialize, Serialize)]
pub struct Preferences {
    pub auto_reconnect: bool,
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
