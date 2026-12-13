//! 郑大校园网（Dr.COM eportal）认证客户端。
//!
//! 分层：
//! - [`portal`]：探测强制门户与解析 `a41.js` 得到认证服务器地址；
//! - [`crypto`]：XOR 查询编码；
//! - [`session`]：从门户重定向解析终端会话；
//! - [`client`]：探测网络状态、登录、下线、查询运营商。
//!
//! 探测/登录均只连接 IPv4 地址，避免经其他网口的 IPv6 路由发出而探测到错误的终端地址。
//! 登录成功后以真实连通性复验为准，而非仅凭门户返回的 `result` 字段。

use std::time::Duration;

use thiserror::Error;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

mod client;
mod crypto;
mod portal;
mod self_service;
mod session;

#[cfg(test)]
mod tests;

pub use client::{CampusClient, IspInfo, NetworkState, OnlineSession};
pub use crypto::PortalEncryption;
pub use portal::{PortalInfo, discover_portal_info};
pub use self_service::{OnlineDevice, SelfServiceClient};
pub use session::CampusSession;

/// 连通性探测地址（Windows NCSI）。
pub(crate) const CONNECT_TEST: &str = "http://www.msftconnecttest.com/connecttest.txt";
/// 连通性探测成功时的期望文本。
pub(crate) const CONNECT_TEXT: &str = "Microsoft Connect Test";
/// 强制门户探测地址；未被拦截时会 302 到 https://www.bilibili.com。
pub(crate) const PORTAL_PROBE: &str = "http://www.bilibili.com";
/// 门户重定向探测的最终“已联网”目标主机。
pub(crate) const PORTAL_PROBE_HOST: &str = "www.bilibili.com";
/// 单次响应体上限。
pub(crate) const RESPONSE_LIMIT: usize = 64 * 1024;

/// 后台自动重连默认检查间隔。
pub const CHECK_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// 认证被拒后的冷却时间。
pub const REJECTION_COOLDOWN: Duration = Duration::from_secs(60 * 60);

/// 校园网认证相关的错误。
#[derive(Debug, Error)]
pub enum CampusError {
    /// 账号或密码格式不合法。
    #[error("请输入校园网账号和有效密码。")]
    InvalidCredentials,
    /// 当前平台不支持按接口绑定网络。
    #[error("当前平台不支持按接口名称绑定网络。")]
    UnsupportedInterface,
    /// 探测网络时连接失败。
    #[error("探测校园网时连接失败，请检查当前网络。")]
    ProbeUnavailable,
    /// 认证跳转缺少有效的终端会话信息。
    #[error("郑大认证跳转缺少有效的设备会话信息。")]
    InvalidSession,
    /// 无法连接认证门户。
    #[error("无法连接郑大认证门户。")]
    PortalUnavailable,
    /// 门户返回了无法识别的响应。
    #[error("郑大认证门户返回了无法识别的响应。")]
    InvalidReply,
    /// 门户拒绝登录。
    #[error("郑大认证门户拒绝登录，请检查校园网账号和密码。")]
    LoginRejected,
    /// 门户已接受登录，但连通性尚未恢复。
    #[error("门户已接受登录，连通性仍待恢复。")]
    AccessNotRestored,
    /// 未发现强制门户（可能已联网）。
    #[error("未发现校园网认证重定向，当前可能已联网。")]
    NoPortal,
    /// 探测到门户但无法解析认证服务器地址。
    #[error("无法从校园网门户解析认证服务器地址。")]
    PortalParseFailed,
}

/// 校园网账号与密码。
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct Credentials {
    account: String,
    password: String,
}

impl Credentials {
    /// 创建凭据并校验格式。账号允许字母数字与 `@`（运营商后缀），长度 1..=64；密码非空且不超过 512。
    pub fn new(account: String, password: String) -> Result<Self, CampusError> {
        let credentials = Self { account, password };
        let account = credentials.account.as_str();
        if account.is_empty()
            || account.len() > 64
            || !account
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'@')
            || credentials.password.is_empty()
            || credentials.password.len() > 512
        {
            return Err(CampusError::InvalidCredentials);
        }
        Ok(credentials)
    }

    /// 从 `[account, password]` 的 JSON 数组还原凭据。
    pub fn from_json(secret: &str) -> Result<Self, CampusError> {
        let (account, password) =
            serde_json::from_str(secret).map_err(|_| CampusError::InvalidCredentials)?;
        Self::new(account, password)
    }

    /// 序列化为 `[account, password]` 的 JSON 数组。
    pub fn to_json(&self) -> Zeroizing<String> {
        Zeroizing::new(
            serde_json::to_string(&(&self.account, &self.password))
                .expect("serializing two strings cannot fail"),
        )
    }

    /// 账号明文（用于拼装登录参数）。仅在内存中短暂使用。
    pub fn account(&self) -> &str {
        &self.account
    }

    /// 返回附加了运营商后缀的登录账号；账号本身已含 `@` 后缀时原样返回。
    ///
    /// `suffix` 形如 `@cmcc` / `@unicom` / `@telecom`；为空表示普通校园网，返回原账号。
    pub fn account_with_suffix(&self, suffix: &str) -> String {
        let suffix = suffix.trim();
        if suffix.is_empty() || self.account.contains('@') {
            self.account.clone()
        } else if suffix.starts_with('@') {
            format!("{}{suffix}", self.account)
        } else {
            format!("{}@{suffix}", self.account)
        }
    }

    /// 密码明文。仅在内存中短暂使用。
    pub fn password(&self) -> &str {
        &self.password
    }
}
