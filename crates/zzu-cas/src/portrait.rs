//! 统一身份认证个人中心的头像。
//!
//! 协议依据 libzzu `crates/zzu/src/auth/portrait.rs`：`GET
//! /personal/api/v1/personal/me/portrait`，带 `X-Id-Token`，成功时直接返回图像字节，
//! `404` / `204` / 空内容表示该账号没有设置头像。

use serde::{Deserialize, Serialize};

use crate::{CasClient, CasError};

const PORTRAIT_URL: &str =
    "https://authx-service.s.zzu.edu.cn/personal/api/v1/personal/me/portrait";

/// 账号在统一身份认证个人中心里的头像。
///
/// JSON 序列化时图像字节按标准 Base64（RFC 4648）写进 `data` 字段，与 libzzu 的 ABI 一致；
/// 命令行只想看摘要时用 [`Self::byte_len`] 与 [`Self::extension`]，不必把整张图打进 JSON。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Portrait {
    /// 图像 MIME 类型，如 `image/png`；已剥离参数并转小写。
    pub media_type: String,
    /// 原始图像字节。
    #[serde(rename = "data", with = "base64_bytes")]
    pub bytes: Vec<u8>,
}

impl Portrait {
    /// 图像字节数。
    #[must_use]
    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }

    /// 按 MIME 类型猜一个文件扩展名，用于落盘时命名。
    #[must_use]
    pub fn extension(&self) -> &'static str {
        match self.media_type.as_str() {
            "image/png" => "png",
            "image/jpeg" | "image/jpg" => "jpg",
            "image/webp" => "webp",
            "image/gif" => "gif",
            "image/bmp" => "bmp",
            _ => "img",
        }
    }
}

mod base64_bytes {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let encoded = String::deserialize(deserializer)?;
        STANDARD
            .decode(encoded.trim())
            .map_err(serde::de::Error::custom)
    }
}

impl CasClient {
    /// 查询当前账号的头像。
    ///
    /// 账号未设置头像时返回 `Ok(None)`（服务端给 `404`、`204` 或空内容）。
    pub async fn portrait(&self) -> Result<Option<Portrait>, CasError> {
        let token = self.user_token().await?;
        let response = self
            .inner
            .http
            .get(PORTRAIT_URL)
            .header("X-Id-Token", token)
            .send()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?;
        let status = response.status().as_u16();
        if matches!(status, 204 | 404) {
            return Ok(None);
        }
        if !(200..300).contains(&status) {
            return Err(CasError::Http(format!("HTTP {status}")));
        }
        let media_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let bytes = response
            .bytes()
            .await
            .map_err(|error| CasError::Transport(error.to_string()))?
            .to_vec();
        parse_portrait(media_type.as_deref(), bytes)
    }
}

/// 校验响应确实是一张图：空内容视为未设置头像，非 `image/*` 视为协议不符。
fn parse_portrait(
    content_type: Option<&str>,
    bytes: Vec<u8>,
) -> Result<Option<Portrait>, CasError> {
    if bytes.is_empty() {
        return Ok(None);
    }
    let media_type = content_type
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| CasError::Decode("头像响应缺少 Content-Type".into()))?;
    if !media_type.starts_with("image/") {
        return Err(CasError::Decode(format!("头像响应不是图像：{media_type}")));
    }
    Ok(Some(Portrait { media_type, bytes }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_png_with_parameters() {
        let portrait = parse_portrait(
            Some("image/png; charset=binary"),
            vec![0x89, b'P', b'N', b'G'],
        )
        .expect("parse")
        .expect("some");
        assert_eq!(portrait.media_type, "image/png");
        assert_eq!(portrait.extension(), "png");
        assert_eq!(portrait.byte_len(), 4);
    }

    #[test]
    fn empty_body_means_no_portrait() {
        assert!(
            parse_portrait(Some("image/png"), Vec::new())
                .expect("parse")
                .is_none()
        );
    }

    #[test]
    fn rejects_non_image_payload() {
        let error = parse_portrait(Some("text/html"), b"<html>".to_vec()).expect_err("reject");
        assert_eq!(error.kind(), "decode_error");
    }

    #[test]
    fn rejects_missing_content_type() {
        assert!(parse_portrait(None, b"data".to_vec()).is_err());
    }

    #[test]
    fn json_round_trips_base64() {
        let portrait = Portrait {
            media_type: "image/jpeg".into(),
            bytes: vec![1, 2, 3, 4],
        };
        let text = serde_json::to_string(&portrait).expect("serialize");
        assert!(text.contains("\"data\":\"AQIDBA==\""), "{text}");
        let back: Portrait = serde_json::from_str(&text).expect("deserialize");
        assert_eq!(back, portrait);
        assert_eq!(back.extension(), "jpg");
    }
}
