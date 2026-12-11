//! 加解密与 JWT 工具。
//!
//! - [`rsa_key`]：解析 PEM 公钥（PKCS#8 `PUBLIC KEY` 或 PKCS#1 `RSA PUBLIC KEY`）。
//! - [`rsa_encrypt`]：PKCS#1 v1.5 加密，输出 `__RSA__` + 标准 base64。
//! - [`jwt_expiration`]：读取未签名校验的 JWT `exp` 声明。

use base64::{
    Engine as _, engine::general_purpose::STANDARD, engine::general_purpose::URL_SAFE,
    engine::general_purpose::URL_SAFE_NO_PAD,
};
use rsa::pkcs1::DecodeRsaPublicKey;
#[cfg(test)]
use rsa::pkcs1::EncodeRsaPublicKey;
use rsa::pkcs8::DecodePublicKey;
use rsa::{RsaPublicKey, pkcs1v15::Pkcs1v15Encrypt};

use crate::CasError;

/// RSA 密文前缀。
const RSA_PREFIX: &str = "__RSA__";

/// 解析 PEM 公钥。
pub fn rsa_key(pem: &str) -> Result<RsaPublicKey, CasError> {
    let pem = pem.trim();
    match pem::parse(pem) {
        Ok(block) => match block.tag() {
            "PUBLIC KEY" => RsaPublicKey::from_public_key_der(block.contents())
                .map_err(|error| CasError::Crypto(format!("解析 PKCS#8 公钥失败：{error}"))),
            "RSA PUBLIC KEY" => RsaPublicKey::from_pkcs1_der(block.contents())
                .map_err(|error| CasError::Crypto(format!("解析 PKCS#1 公钥失败：{error}"))),
            other => Err(CasError::Crypto(format!("不支持的 PEM 标签：{other}"))),
        },
        Err(error) => Err(CasError::Crypto(format!("解析 PEM 失败：{error}"))),
    }
}

/// RSA 加密：PKCS#1 v1.5 + `__RSA__` 前缀 + 标准 base64。
pub fn rsa_encrypt(key: &RsaPublicKey, plaintext: &str) -> Result<String, CasError> {
    let mut rng = rand::thread_rng();
    let encrypted = key
        .encrypt(&mut rng, Pkcs1v15Encrypt, plaintext.as_bytes())
        .map_err(|error| CasError::Crypto(format!("RSA 加密失败：{error}")))?;
    Ok(format!("{RSA_PREFIX}{}", STANDARD.encode(encrypted)))
}

/// 读取 JWT 的 `exp`（秒）。不校验签名。
pub fn jwt_expiration(token: &str) -> Result<i64, CasError> {
    let payload = token
        .split('.')
        .nth(1)
        .ok_or_else(|| CasError::Decode("JWT 缺少 payload 段".into()))?;
    let bytes = URL_SAFE_NO_PAD
        .decode(payload)
        .or_else(|_| URL_SAFE.decode(payload))
        .map_err(|error| CasError::Decode(format!("JWT payload 解码失败：{error}")))?;
    let claims: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|error| CasError::Decode(format!("JWT claims 解析失败：{error}")))?;
    claims
        .get("exp")
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(|| CasError::Decode("JWT 缺少 exp 声明".into()))
}

/// 生成测试用 PEM（仅供单测/预置密钥）。
#[cfg(test)]
pub fn encode_pkcs1_pem(key: &RsaPublicKey) -> Result<String, CasError> {
    let der = key
        .to_pkcs1_der()
        .map_err(|error| CasError::Crypto(error.to_string()))?;
    Ok(pem::encode_config(
        &pem::Pem::new("RSA PUBLIC KEY", der.as_bytes().to_vec()),
        pem::EncodeConfig::new(),
    ))
}

// ---------------------------------------------------------------------------
// 校园卡 SM2/SM4 工具（对齐 sm-crypto 前端约定）
// ---------------------------------------------------------------------------

/// 生成 16 字节 SM4 密钥（字符取自 sm-crypto 的字母表，作为 ASCII 字节使用）。
const SM4_KEY_ALPHABET: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_+-=";

/// 基于操作系统熵源的 `rand_core` 0.10 随机数发生器（Error = Infallible）。
struct OsEntropy;

impl rand_core::TryRng for OsEntropy {
    type Error = core::convert::Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut buf = [0u8; 4];
        self.try_fill_bytes(&mut buf).expect("OS entropy");
        Ok(u32::from_le_bytes(buf))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut buf = [0u8; 8];
        self.try_fill_bytes(&mut buf).expect("OS entropy");
        Ok(u64::from_le_bytes(buf))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        let _ = getrandom::fill(dst);
        Ok(())
    }
}

impl rand_core::TryCryptoRng for OsEntropy {}

/// SM2 公钥加密，输出去掉未压缩点前缀 `0x04` 的 C1C3C2 十六进制。
///
/// 公钥为十六进制（64 字节可省略 `04` 前缀），与 sm-crypto 兼容。
pub fn sm2_encrypt(public_key_hex: &str, plaintext: &[u8]) -> Result<String, CasError> {
    use sm2::pke::EncryptingKey;
    let mut key_bytes = hex::decode(public_key_hex)
        .map_err(|e| CasError::Crypto(format!("SM2 公钥非十六进制：{e}")))?;
    if key_bytes.len() == 64 {
        key_bytes.insert(0, 0x04);
    }
    let key = EncryptingKey::from_sec1_bytes(&key_bytes)
        .map_err(|e| CasError::Crypto(format!("SM2 公钥无效：{e}")))?;
    let encrypted = key
        .encrypt(&mut OsEntropy, plaintext)
        .map_err(|e| CasError::Crypto(format!("SM2 加密失败：{e}")))?;
    let wire = encrypted
        .strip_prefix(&[0x04])
        .ok_or_else(|| CasError::Crypto("SM2 密文缺少未压缩点前缀".into()))?;
    Ok(hex::encode(wire))
}

/// 生成随机 16 字符 SM4 密钥（按 sm-crypto 字母表）。
pub fn random_sm4_key() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    bytes
        .iter()
        .map(|b| char::from(SM4_KEY_ALPHABET[(*b as usize) % SM4_KEY_ALPHABET.len()]))
        .collect()
}

/// 用 ASCII 密钥解密 SM4（ECB / PKCS#7），输入为 base64 密文。
pub fn sm4_decrypt(base64_data: &str, key: &str) -> Result<Vec<u8>, CasError> {
    use ecb::cipher::{BlockModeDecrypt, KeyInit, block_padding::Pkcs7};
    let ciphertext = STANDARD
        .decode(base64_data)
        .map_err(|e| CasError::Crypto(format!("SM4 密文 base64 无效：{e}")))?;
    let key_bytes: [u8; 16] = key
        .as_bytes()
        .try_into()
        .map_err(|_| CasError::Crypto("SM4 密钥必须为 16 字节".into()))?;
    ecb::Decryptor::<sm4::Sm4>::new((&key_bytes).into())
        .decrypt_padded_vec::<Pkcs7>(&ciphertext)
        .map_err(|_| CasError::Crypto("SM4 密文或 PKCS#7 填充无效".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypts_with_prefix_and_decodes() {
        use rsa::{RsaPrivateKey, rand_core::OsRng};
        let mut rng = OsRng;
        let private = RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let public = RsaPublicKey::from(&private);
        let cipher = rsa_encrypt(&public, "hello").unwrap();
        assert!(cipher.starts_with(RSA_PREFIX));
        let raw = STANDARD.decode(&cipher[RSA_PREFIX.len()..]).unwrap();
        let plain = private.decrypt(Pkcs1v15Encrypt, &raw).unwrap();
        assert_eq!(plain, b"hello");
    }

    #[test]
    fn roundtrips_pkcs1_pem() {
        use rsa::{RsaPrivateKey, rand_core::OsRng};
        let private = RsaPrivateKey::new(&mut OsRng, 1024).unwrap();
        let public = RsaPublicKey::from(&private);
        let pem = encode_pkcs1_pem(&public).unwrap();
        let parsed = rsa_key(&pem).unwrap();
        assert_eq!(parsed, public);
    }

    #[test]
    fn reads_jwt_exp() {
        let payload = URL_SAFE_NO_PAD.encode(br#"{"exp":1234567890}"#);
        let token = format!("h.{payload}.s");
        assert_eq!(jwt_expiration(&token).unwrap(), 1234567890);
    }
}
