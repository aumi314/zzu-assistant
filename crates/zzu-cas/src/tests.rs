//! zzu-cas 单元测试：令牌逻辑、加密链路、模型序列化与本地状态机。
//!
//! 端到端 HTTP 字段顺序由 `lib.rs` 中的请求构造与 `parse_data` 决定，已在协议层对齐上游；
//! 此处覆盖纯逻辑与加密链路，避免在测试中依赖真实 CAS 服务。

use base64::{
    Engine as _, engine::general_purpose::STANDARD, engine::general_purpose::URL_SAFE_NO_PAD,
};

use crate::{AuthErrorKind, CasClient, CasError, MfaStatus, Tokens, models::PersonalInfo};

const PUBLIC_KEY_PEM: &str = include_str!("fixtures/cas-public-key.pem");

/// 构造只含 exp 的 JWT。
fn jwt_with_exp(exp: i64) -> String {
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"none"}"#);
    let payload = URL_SAFE_NO_PAD.encode(format!(r#"{{"exp":{exp}}}"#).as_bytes());
    format!("{header}.{payload}.sig")
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

#[test]
fn tokens_validate_and_reuse() {
    let ok = Tokens {
        user_token: jwt_with_exp(now() + 3600),
        refresh_token: jwt_with_exp(now() + 7200),
    };
    ok.validate().unwrap();
    assert!(ok.is_reusable());

    // user_token 剩 5 分钟：有效期尚可，但不足 15 分钟复用阈值。
    let soon = Tokens {
        user_token: jwt_with_exp(now() + 300),
        refresh_token: jwt_with_exp(now() + 7200),
    };
    soon.validate().unwrap();
    assert!(!soon.is_reusable());

    let expired = Tokens {
        user_token: jwt_with_exp(now() - 10),
        refresh_token: jwt_with_exp(now() + 7200),
    };
    match expired.validate() {
        Err(CasError::Authentication { kind, .. }) => {
            assert_eq!(kind, AuthErrorKind::TokenExpired)
        }
        other => panic!("expected TokenExpired, got {other:?}"),
    }
}

#[test]
fn empty_token_rejected() {
    let tokens = Tokens {
        user_token: String::new(),
        refresh_token: "x".into(),
    };
    assert!(matches!(tokens.validate(), Err(CasError::InvalidInput(_))));
}

#[tokio::test]
async fn not_logged_in_returns_not_authenticated() {
    let client = CasClient::new("2021@cmcc", "secret", "device-1").unwrap();
    assert!(!client.is_logged_in().await);
    match client.user_token().await {
        Err(CasError::Authentication { kind, .. }) => {
            assert_eq!(kind, AuthErrorKind::NotAuthenticated)
        }
        other => panic!("expected NotAuthenticated, got {other:?}"),
    }
}

#[tokio::test]
async fn reusable_preloaded_token_short_circuits_login() {
    let client = CasClient::new("2021", "secret", "device-2").unwrap();
    let tokens = Tokens {
        user_token: jwt_with_exp(now() + 3600),
        refresh_token: jwt_with_exp(now() + 7200),
    };
    client.set_tokens(tokens.clone()).await.unwrap();
    // 预置令牌可复用 → login 不触发网络即成功。
    client.login().await.unwrap();
    assert!(client.is_logged_in().await);
    assert_eq!(client.user_token().await.unwrap(), tokens.user_token);
    client.logout().await;
    assert!(!client.is_logged_in().await);
}

#[test]
fn parses_fixture_public_key_and_encrypts() {
    let key = crate::crypto::rsa_key(PUBLIC_KEY_PEM).unwrap();
    let encrypted = crate::crypto::rsa_encrypt(&key, "secret").unwrap();
    assert!(encrypted.starts_with("__RSA__"));
    // 去掉前缀后应是合法 base64。
    STANDARD
        .decode(&encrypted["__RSA__".len()..])
        .expect("payload must be valid base64");
}

#[test]
fn device_id_validation() {
    assert!(CasClient::new("a", "b", "   ").is_err());
    assert!(CasClient::new("a", "b", "dev").is_ok());
}

#[test]
fn mfa_status_serializes_camel_case() {
    let status = MfaStatus::default();
    assert!(!status.is_required);
    let json = serde_json::to_string(&status).unwrap();
    assert!(json.contains("\"isRequired\":false"));
    assert!(json.contains("\"canUseSms\":false"));
}

#[test]
fn personal_info_serializes_camel_case() {
    let info = PersonalInfo {
        uid: "u".into(),
        name: "张三".into(),
        identity_type_name: "本科生".into(),
        identity_type_id: "1".into(),
        organization_name: "信息工程学院".into(),
        organization_id: "org".into(),
    };
    let json = serde_json::to_value(&info).unwrap();
    assert_eq!(json["identityTypeName"], "本科生");
    assert_eq!(json["organizationName"], "信息工程学院");
}
