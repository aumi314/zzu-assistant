//! 数据模型：令牌、MFA 状态、个人信息。

use serde::{Deserialize, Serialize};

use crate::AuthErrorKind;
use crate::CasError;

/// CAS 令牌对。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    /// 访问令牌（对应服务端的 idToken / userToken）。
    pub user_token: String,
    /// 刷新令牌。
    pub refresh_token: String,
}

impl Tokens {
    /// 校验令牌可解析且未过期（任一过期即报错）。
    pub fn validate(&self) -> Result<(), CasError> {
        if self.user_token.is_empty() || self.refresh_token.is_empty() {
            return Err(CasError::InvalidInput("令牌字段不能为空".into()));
        }
        let now = now_secs();
        if crate::crypto::jwt_expiration(&self.user_token)? <= now
            || crate::crypto::jwt_expiration(&self.refresh_token)? <= now
        {
            return Err(CasError::Authentication {
                kind: AuthErrorKind::TokenExpired,
                message: "令牌已过期".into(),
            });
        }
        Ok(())
    }

    /// 是否可在不重登的情况下继续使用（user_token 剩余 >15 分钟且 refresh 未过期）。
    pub fn is_reusable(&self) -> bool {
        let now = now_secs();
        let Ok(user_exp) = crate::crypto::jwt_expiration(&self.user_token) else {
            return false;
        };
        let Ok(refresh_exp) = crate::crypto::jwt_expiration(&self.refresh_token) else {
            return false;
        };
        user_exp - now > crate::REUSE_MARGIN_SECS && refresh_exp > now
    }
}

/// 多因素认证状态。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MfaStatus {
    /// 当前账号与设备是否需要 MFA。
    pub is_required: bool,
    /// 是否支持短信验证码。
    pub can_use_sms: bool,
    /// 本次会话是否已通过 MFA 校验。
    pub is_verified: bool,
}

/// 短信 MFA 挑战：脱敏安全手机号。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmsChallenge {
    /// 脱敏后的安全手机号（服务端返回什么就展示什么）。
    pub secure_phone: Option<String>,
}

/// 个人信息。
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalInfo {
    /// 用户 ID。
    pub uid: String,
    /// 姓名。
    pub name: String,
    /// 身份类型名称（如“本科生”）。
    pub identity_type_name: String,
    /// 身份类型 ID。
    pub identity_type_id: String,
    /// 所属组织名称。
    pub organization_name: String,
    /// 所属组织 ID。
    pub organization_id: String,
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}
