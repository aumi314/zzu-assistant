//! 门户查询参数的 XOR 编码。
//!
//! Dr.COM `eportal` 在部分部署下要求把查询参数以终端 IP 字符异或得到的密钥逐字符编码，
//! 并附带 `encrypt=1` 标记。密钥为 `user_ip` 各字符 `u32` 码点异或折叠；每个字符输出其
//! 码点与密钥异或后的两位小写十六进制。

use serde::{Deserialize, Serialize};

use crate::CampusError;

/// 门户查询参数的编码方式。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PortalEncryption {
    /// 明文传输，密码做标准 Base64。
    #[default]
    Plain,
    /// 以终端 IP 异或密钥逐字符编码，附带 `encrypt=1`。
    Xor,
}

/// 单字段 XOR 编码的最大字符数（与门户实现一致）。
pub const XOR_MAX_CHARS: usize = 512;

/// 计算 `user_ip` 字符异或折叠得到的密钥。
fn xor_key(user_ip: &str) -> u32 {
    user_ip
        .chars()
        .fold(0, |key, character| key ^ u32::from(character))
}

/// 按 `encryption` 编码单个字段。
///
/// `Plain` 原样返回；`Xor` 逐字符输出 `{:02x}` 的异或结果。字符数超过 [`XOR_MAX_CHARS`] 时返回
/// [`CampusError::PortalParseFailed`] 之外的用法错误——此处直接以该错误上报，避免新增变体。
pub(crate) fn encode_field(
    user_ip: &str,
    encryption: PortalEncryption,
    text: &str,
) -> Result<String, CampusError> {
    match encryption {
        PortalEncryption::Plain => Ok(text.to_owned()),
        PortalEncryption::Xor => {
            if text.chars().count() > XOR_MAX_CHARS {
                return Err(CampusError::InvalidCredentials);
            }
            let key = xor_key(user_ip);
            let mut encoded = String::with_capacity(text.chars().count() * 2);
            for character in text.chars() {
                use std::fmt::Write as _;
                let _ = write!(encoded, "{:02x}", u32::from(character) ^ key);
            }
            Ok(encoded)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_passthrough() {
        assert_eq!(
            encode_field("10.0.0.1", PortalEncryption::Plain, "abc").unwrap(),
            "abc"
        );
    }

    #[test]
    fn xor_matches_reference_algorithm() {
        // 用参考算法独立计算，避免测试与实现同源。
        let ip = "10.171.51.216";
        let key = ip.chars().fold(0u32, |acc, c| acc ^ u32::from(c));
        let expected: String = "dr1003"
            .chars()
            .map(|c| format!("{:02x}", u32::from(c) ^ key))
            .collect();
        assert_eq!(
            encode_field(ip, PortalEncryption::Xor, "dr1003").unwrap(),
            expected
        );
        // 结果全部由十六进制字符构成。
        assert!(
            encode_field(ip, PortalEncryption::Xor, "x")
                .unwrap()
                .chars()
                .all(|c| c.is_ascii_hexdigit())
        );
    }

    #[test]
    fn xor_rejects_overlong_field() {
        let text = "a".repeat(XOR_MAX_CHARS + 1);
        assert!(encode_field("10.0.0.1", PortalEncryption::Xor, &text).is_err());
        let ok = "a".repeat(XOR_MAX_CHARS);
        assert!(encode_field("10.0.0.1", PortalEncryption::Xor, &ok).is_ok());
    }
}
