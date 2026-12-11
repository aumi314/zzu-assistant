//! 单点登录跳转：把 CAS 的 `user_token` 换成各业务系统的免登录地址。
//!
//! 三类形态：
//! 1. 标准 CAS：`{CAS_URL}/cas/login?service=<业务地址>&idToken=<token>`；
//! 2. 私有令牌参数：`<业务地址>?token=<token>`；
//! 3. 需要现场换票的（邮箱）：先用令牌换出 `sid` 与网页版地址。
//!
//! 这里只产出 URL，不打开浏览器——桌面端交给系统浏览器，CLI 直接打印。

use crate::mail::MailClient;
use crate::{CasClient, CasError};

/// CAS 服务根地址。
const CAS_URL: &str = "https://cas.s.zzu.edu.cn";
/// 图书馆。
const LIBRARY_URL: &str = "https://library.zzu.edu.cn/sso/login/3rd/22757";
/// 图书馆座位/研讨间预约。
const LIBRARY_RESERVATION_URL: &str = "http://order.lib.zzu.edu.cn/v4/login/cas";
/// 请假系统。
const LEAVE_URL: &str = "https://jf.v.zzu.edu.cn/jksb/servlet/qjxtcas?returnUrl=/jksb/servlet/qjxt";
/// 体育场馆预约。
const SPORTS_VENUE_URL: &str = "https://yxxxh.zzu.edu.cn/yy-sys/?service=init";
/// 数字后勤。
const DIGITAL_LOGISTICS_URL: &str = "https://szhq.v.zzu.edu.cn/cass/waplogin";
/// 网上办事大厅。
const ONLINE_SERVICE_HALL_URL: &str = "https://ehall.v.zzu.edu.cn/?service=init";
/// 校长信箱。
const PRESIDENT_MAILBOX_URL: &str = "https://mailbox.v.zzu.edu.cn/mobile/auth2/cas";
/// 校园卡。
const ECARD_URL: &str = "https://ecard.v.zzu.edu.cn/server/auth/host/open?host=11&org=2";

/// 支持免登录跳转的业务系统。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Service {
    /// 图书馆。
    Library,
    /// 图书馆座位预约。
    LibraryReservation,
    /// 请假系统。
    Leave,
    /// 体育场馆预约。
    SportsVenueReservation,
    /// 数字后勤。
    DigitalLogistics,
    /// 网上办事大厅。
    OnlineServiceHall,
    /// 校长信箱。
    PresidentMailbox,
    /// 校园卡。
    Ecard,
    /// 校园邮箱（需现场换票）。
    Email,
}

impl Service {
    /// 全部业务系统。
    pub const ALL: [Self; 9] = [
        Self::Library,
        Self::LibraryReservation,
        Self::Leave,
        Self::SportsVenueReservation,
        Self::DigitalLogistics,
        Self::OnlineServiceHall,
        Self::PresidentMailbox,
        Self::Ecard,
        Self::Email,
    ];

    /// 稳定标识（命令行与前端用）。
    pub fn key(self) -> &'static str {
        match self {
            Self::Library => "library",
            Self::LibraryReservation => "library_reservation",
            Self::Leave => "leave",
            Self::SportsVenueReservation => "sports_venue_reservation",
            Self::DigitalLogistics => "digital_logistics",
            Self::OnlineServiceHall => "online_service_hall",
            Self::PresidentMailbox => "president_mailbox",
            Self::Ecard => "ecard",
            Self::Email => "email",
        }
    }

    /// 中文名称。
    pub fn label(self) -> &'static str {
        match self {
            Self::Library => "图书馆",
            Self::LibraryReservation => "图书馆座位预约",
            Self::Leave => "请假系统",
            Self::SportsVenueReservation => "体育场馆预约",
            Self::DigitalLogistics => "数字后勤",
            Self::OnlineServiceHall => "网上办事大厅",
            Self::PresidentMailbox => "校长信箱",
            Self::Ecard => "校园卡",
            Self::Email => "校园邮箱",
        }
    }

    /// 按标识解析。
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|service| service.key() == key.trim().to_ascii_lowercase())
    }

    fn base_url(self) -> Option<&'static str> {
        match self {
            Self::Library => Some(LIBRARY_URL),
            Self::LibraryReservation => Some(LIBRARY_RESERVATION_URL),
            Self::Leave => Some(LEAVE_URL),
            Self::SportsVenueReservation => Some(SPORTS_VENUE_URL),
            Self::DigitalLogistics => Some(DIGITAL_LOGISTICS_URL),
            Self::OnlineServiceHall => Some(ONLINE_SERVICE_HALL_URL),
            Self::PresidentMailbox => Some(PRESIDENT_MAILBOX_URL),
            Self::Ecard => Some(ECARD_URL),
            Self::Email => None,
        }
    }
}

impl CasClient {
    /// 生成业务系统的免登录地址。
    ///
    /// # Errors
    ///
    /// 尚未登录、令牌不可用或换取邮箱会话失败时返回错误。
    pub async fn service_url(&self, service: Service) -> Result<String, CasError> {
        if service == Service::Email {
            return MailClient::new(self.clone())?.webmail_url().await;
        }
        let token = self.user_token().await?;
        let base = service
            .base_url()
            .ok_or_else(|| CasError::InvalidInput("该业务系统不支持跳转".into()))?;
        match service {
            Service::PresidentMailbox | Service::Ecard => token_url(base, &token),
            _ => cas_login_url(base, &token),
        }
    }
}

/// `{CAS_URL}/cas/login?service=<业务地址>&idToken=<token>`。
fn cas_login_url(service_url: &str, token: &str) -> Result<String, CasError> {
    let mut url = reqwest::Url::parse(&format!("{CAS_URL}/cas/login"))
        .map_err(|error| CasError::Decode(error.to_string()))?;
    url.query_pairs_mut()
        .append_pair("service", service_url)
        .append_pair("idToken", token);
    Ok(url.into())
}

/// `<业务地址>?token=<token>`（保留业务地址自带的查询串）。
fn token_url(base: &str, token: &str) -> Result<String, CasError> {
    let mut url = reqwest::Url::parse(base).map_err(|error| CasError::Decode(error.to_string()))?;
    url.query_pairs_mut().append_pair("token", token);
    Ok(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_keys_round_trip() {
        for service in Service::ALL {
            assert_eq!(Service::from_key(service.key()), Some(service));
            assert!(!service.label().is_empty());
        }
        assert_eq!(Service::from_key(" Library "), Some(Service::Library));
        assert_eq!(Service::from_key("nope"), None);
    }

    #[test]
    fn cas_login_url_encodes_service() {
        let url = cas_login_url(LIBRARY_URL, "abc.def").unwrap();
        assert!(url.starts_with("https://cas.s.zzu.edu.cn/cas/login?"));
        assert!(url.contains("idToken=abc.def"));
        // 业务地址里的冒号与斜杠必须被编码进 service 参数。
        assert!(
            url.contains("service=https%3A%2F%2Flibrary.zzu.edu.cn%2Fsso%2Flogin%2F3rd%2F22757")
        );
    }

    #[test]
    fn token_url_keeps_existing_query() {
        let url = token_url(ECARD_URL, "tok").unwrap();
        assert!(url.starts_with("https://ecard.v.zzu.edu.cn/server/auth/host/open?"));
        assert!(url.contains("host=11"));
        assert!(url.contains("token=tok"));
    }
}
