//! 校园卡网页充值（学校收银台）客户端。
//!
//! 流程对齐 libzzu：`/recharge/config` 取面额与支付代码 → `/recharge/pay` 用一次性
//! 交易号创建订单 → 收银台 `payWays` 列支付渠道 → `prepayOrder` 拿拉起支付的跳转链接
//! 或 POST 表单。收银台两步无需登录态，只需订单里的商户号。
//!
//! 本模块只负责把「拉起支付」的物料交回调用方，真正的资金划转发生在第三方支付页面上。

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::CasError;
use crate::ecard::{ECARD_URL, EcardClient};

/// 学校收银台根地址。
const CASHIER_URL: &str = "https://payment.v.zzu.edu.cn/WapCashDesk";
/// 收银台网页地址（作为预支付的 Referer）。
const CASHIER_REFERER: &str = "https://payment.v.zzu.edu.cn/";
/// 充值成功后的回跳地址前缀。
const RETURN_URL_PREFIX: &str = "https://ecard.v.zzu.edu.cn/#/pages_plugins/recharge/webSuccess";

/// 充值配置：可选面额与网页收银台是否开放。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RechargeConfig {
    /// 可选充值面额（元）。
    pub amounts: Vec<f64>,
    /// 网页收银台是否开放。
    pub is_browser_payment_enabled: bool,
}

/// 预下单时上报的付款端平台。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentDevice {
    /// Android 平台（默认）。
    #[default]
    Android,
    /// iOS 平台。
    Ios,
}

/// 收银台可用支付渠道。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentChannel {
    /// 渠道 ID（`paywayid`）。
    pub id: String,
    /// 渠道名称（如「微信支付」）。
    pub name: String,
    /// 渠道账户 ID（`payAccountid`，可能为空）。
    #[serde(default)]
    pub account_id: Option<String>,
}

/// 已创建的充值订单。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RechargeOrder {
    /// 充值金额（元）。
    pub amount: f64,
    /// 收银台跳转地址（携带订单号，可直接在浏览器打开）。
    pub checkout_url: String,
    /// 订单号（`journo`）。
    pub order_id: String,
    /// 商户号。
    pub merchant_no: String,
    /// 渠道号。
    pub channel_no: String,
    /// 合作方流水号。
    pub partner_journo: String,
}

/// 预支付结果：跳转链接或需提交的表单。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PaymentAction {
    /// 直接跳转到该 HTTPS 地址完成支付（微信 H5 等）。
    Redirect {
        /// 支付目标地址。
        url: String,
        /// 跳转时应携带的 `Referer`。
        referrer: Option<String>,
    },
    /// 需要提交一份 HTML `POST` 表单（支付宝等）。
    SubmitForm {
        /// 表单提交地址。
        url: String,
        /// 表单字段，按原始顺序排列，可能含同名重复项。
        fields: Vec<PaymentField>,
    },
}

/// 表单字段键值对。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PaymentField {
    /// 字段名。
    pub name: String,
    /// 字段值。
    pub value: String,
}

impl EcardClient {
    /// 查询充值面额与网页收银台开放状态。
    pub async fn recharge_config(&self) -> Result<RechargeConfig, CasError> {
        let (config, _) = self.fetch_recharge_config().await?;
        Ok(config)
    }

    async fn fetch_recharge_config(&self) -> Result<(RechargeConfig, String), CasError> {
        let token = self.access_token().await?;
        let body = self
            .post_json(
                &format!("{ECARD_URL}/recharge/config"),
                Some(&token),
                &json!({}),
            )
            .await?;
        let value = self.ecard_data(&body)?;
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Config {
            #[serde(default)]
            amt_group_list: Vec<Amount>,
            #[serde(default)]
            wap_pay_enable: bool,
            #[serde(default)]
            wap_pay_code: String,
        }
        #[derive(Deserialize)]
        struct Amount {
            amt: Value,
        }
        let config: Config = serde_json::from_value(value)
            .map_err(|e| CasError::Decode(format!("充值配置解析失败：{e}")))?;
        let pay_code = config.wap_pay_code.trim().to_string();
        if config.wap_pay_enable && pay_code.is_empty() {
            return Err(CasError::Decode("充值配置缺少支付代码".into()));
        }
        let amounts = config
            .amt_group_list
            .into_iter()
            .filter_map(|a| parse_money(&a.amt))
            .collect();
        Ok((
            RechargeConfig {
                amounts,
                is_browser_payment_enabled: config.wap_pay_enable,
            },
            pay_code,
        ))
    }

    /// 创建指定金额（元）的校园卡网页充值订单。
    pub async fn create_recharge_order(&self, amount: f64) -> Result<RechargeOrder, CasError> {
        let amount_text = validate_amount(amount)?;
        let (config, pay_code) = self.fetch_recharge_config().await?;
        if !config.is_browser_payment_enabled {
            return Err(CasError::Remote("校园卡服务未开放网页充值".into()));
        }
        let token = self.access_token().await?;
        let transaction_id = self.transaction_id(&token).await?;
        let body = json!({
            "payCode": pay_code,
            "amt": amount_text,
            "returnUrl": format!("{RETURN_URL_PREFIX}?money={amount_text}"),
            "timestamp": now_millis(),
        });
        let request = self
            .post_with_transaction(
                &format!("{ECARD_URL}/recharge/pay"),
                &token,
                &transaction_id,
                &body,
            )
            .await?;
        let value = self.ecard_data(&request)?;
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Created {
            #[serde(default)]
            partner_journo: String,
            wap_pay_info: WapPayInfo,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct WapPayInfo {
            order_info: OrderInfo,
        }
        #[derive(Deserialize)]
        struct OrderInfo {
            #[serde(rename = "journo")]
            order_id: String,
            #[serde(rename = "merchantno")]
            merchant_no: String,
            #[serde(rename = "channelno")]
            channel_no: String,
        }
        let created: Created = serde_json::from_value(value)
            .map_err(|e| CasError::Decode(format!("充值订单解析失败：{e}")))?;
        let order_id = created.wap_pay_info.order_info.order_id.trim().to_string();
        let merchant_no = created
            .wap_pay_info
            .order_info
            .merchant_no
            .trim()
            .to_string();
        let channel_no = created
            .wap_pay_info
            .order_info
            .channel_no
            .trim()
            .to_string();
        if order_id.is_empty() || merchant_no.is_empty() || channel_no.is_empty() {
            return Err(CasError::Decode("充值订单缺少必要字段".into()));
        }
        Ok(RechargeOrder {
            amount,
            checkout_url: format!(
                "{CASHIER_URL}/e-pay/index.html?journo={order_id}&merchantno={merchant_no}"
            ),
            order_id,
            merchant_no,
            channel_no,
            partner_journo: created.partner_journo,
        })
    }

    /// 查询订单在收银台可用的支付渠道（无需校园卡登录态）。
    pub async fn payment_channels(
        &self,
        order: &RechargeOrder,
    ) -> Result<Vec<PaymentChannel>, CasError> {
        let body = json!({
            "partnerid": order.partner_journo,
            "merchantno": order.merchant_no,
            "channelno": order.channel_no,
        });
        let response = self
            .post_json(&format!("{CASHIER_URL}/payWays"), None, &body)
            .await?;
        let value = cashier_data(&response.body)?;
        #[derive(Deserialize)]
        struct Channels {
            #[serde(default)]
            payways: Vec<RawChannel>,
        }
        #[derive(Deserialize)]
        struct RawChannel {
            #[serde(rename = "paywayid")]
            id: String,
            #[serde(rename = "paywayname")]
            name: String,
            #[serde(rename = "payAccountid", default)]
            account_id: Option<String>,
        }
        let channels: Channels = serde_json::from_value(value)
            .map_err(|e| CasError::Decode(format!("支付渠道解析失败：{e}")))?;
        Ok(channels
            .payways
            .into_iter()
            .map(|raw| PaymentChannel {
                id: raw.id,
                name: raw.name,
                account_id: raw.account_id,
            })
            .collect())
    }

    /// 提交预支付，返回拉起第三方支付所需动作。
    pub async fn prepare_payment(
        &self,
        order: &RechargeOrder,
        channel: &PaymentChannel,
        device: PaymentDevice,
    ) -> Result<PaymentAction, CasError> {
        if channel.id.trim().is_empty() {
            return Err(CasError::InvalidInput("支付渠道 ID 不能为空".into()));
        }
        let scene = json!({
            "h5_info": {
                "type": "Wap",
                "wap_url": format!("{CASHIER_URL}/e-pay/result.html?hostInfo=null"),
                "wap_name": "wap收银台",
            }
        })
        .to_string();
        let mut body = json!({
            "merchantno": order.merchant_no,
            "journo": order.order_id,
            "channelno": order.channel_no,
            "paywayid": channel.id,
            "senceno": scene,
            "device": match device {
                PaymentDevice::Android => "android",
                PaymentDevice::Ios => "ios",
            },
            "ip": "",
        });
        if let Some(account_id) = channel.account_id.as_deref().filter(|s| !s.is_empty()) {
            body["accountid"] = json!(account_id);
        }
        let response = self
            .post_json(&format!("{CASHIER_URL}/prepayOrder"), None, &body)
            .await?;
        let value = cashier_data(&response.body)?;
        let paymsg = value
            .get("paymsg")
            .cloned()
            .ok_or_else(|| CasError::Decode("预支付响应缺少 paymsg".into()))?;
        parse_payment_action(paymsg)
    }
}

/// 收银台信封：`returncode == "SUCCESS"` 才算成功。
fn cashier_data(value: &Value) -> Result<Value, CasError> {
    let code = value
        .get("returncode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .ok_or_else(|| CasError::Decode("收银台响应缺少 returncode".into()))?;
    if code != "SUCCESS" {
        let message = value
            .get("returnmsg")
            .and_then(Value::as_str)
            .unwrap_or("收银台未提供错误消息");
        return Err(CasError::Remote(format!("{message}（{code}）")));
    }
    Ok(value.clone())
}

/// 解析 `paymsg`：`request_type=1` 走跳转，`2` 走表单提交。
fn parse_payment_action(paymsg: Value) -> Result<PaymentAction, CasError> {
    #[derive(Deserialize)]
    struct Message {
        request_type: String,
        #[serde(default)]
        htmlpost: Option<String>,
        #[serde(default)]
        mweb_url: Option<String>,
    }
    let message: Message = match paymsg {
        Value::String(text) => serde_json::from_str(&text)
            .map_err(|e| CasError::Decode(format!("预支付消息解析失败：{e}")))?,
        other => serde_json::from_value(other)
            .map_err(|e| CasError::Decode(format!("预支付消息解析失败：{e}")))?,
    };
    match message.request_type.trim() {
        "2" => {
            let html = message
                .htmlpost
                .ok_or_else(|| CasError::Decode("预支付响应缺少 htmlpost".into()))?;
            parse_payment_form(&html)
        }
        "1" => {
            let target = message.mweb_url.ok_or_else(|| {
                CasError::Decode("无法识别预支付跳转结果，请使用学校收银台".into())
            })?;
            Ok(PaymentAction::Redirect {
                url: validate_https(&target)?,
                referrer: Some(CASHIER_REFERER.to_string()),
            })
        }
        _ => Err(CasError::Decode("无法识别收银台返回的支付动作".into())),
    }
}

/// 从支付宝等返回的 HTML 里抽出唯一的 POST 表单。
fn parse_payment_form(html: &str) -> Result<PaymentAction, CasError> {
    let lowered = html.to_ascii_lowercase();
    let form_start = lowered
        .find("<form")
        .ok_or_else(|| CasError::Decode("支付响应缺少表单".into()))?;
    if lowered[form_start + 5..].contains("<form") {
        return Err(CasError::Decode("支付响应必须包含唯一的表单".into()));
    }
    let form_end = lowered[form_start..]
        .find("</form>")
        .map(|i| form_start + i)
        .ok_or_else(|| CasError::Decode("支付表单未闭合".into()))?;
    let form = &html[form_start..form_end];
    let form_lower = &lowered[form_start..form_end];

    let action = extract_attr(form, "action")
        .ok_or_else(|| CasError::Decode("支付表单缺少 action".into()))?;
    let method = extract_attr(form, "method").unwrap_or_default();
    if !method.eq_ignore_ascii_case("post") {
        return Err(CasError::Decode("支付表单必须是 POST 方法".into()));
    }
    let url = validate_https(&action)?;

    let mut fields = Vec::new();
    let mut cursor = 0;
    while let Some(pos) = form_lower[cursor..].find("<input") {
        let start = cursor + pos;
        let end = form_lower[start..]
            .find('>')
            .map(|i| start + i + 1)
            .unwrap_or(form.len());
        let tag = &form[start..end];
        if !tag.to_ascii_lowercase().contains("disabled")
            && let Some(name) = extract_attr(tag, "name")
        {
            let value = extract_attr(tag, "value").unwrap_or_default();
            fields.push(PaymentField { name, value });
        }
        cursor = end;
    }
    Ok(PaymentAction::SubmitForm { url, fields })
}

/// 抽取标签属性值（支持单双引号，忽略大小写）。
fn extract_attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let needle = format!("{name}=");
    let mut search = 0;
    while let Some(pos) = lower[search..].find(&needle) {
        let at = search + pos;
        // 确保属性名前是空白或标签起始，避免匹配到 data-action= 之类。
        let prev = lower[..at].chars().next_back();
        let boundary = prev.is_none_or(|c| c.is_whitespace() || c == '<');
        let rest = &tag[at + needle.len()..];
        if boundary {
            let quote = rest.chars().next()?;
            if quote == '"' || quote == '\'' {
                let inner = &rest[1..];
                let close = inner.find(quote)?;
                return Some(decode_entities(&inner[..close]));
            }
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '>')
                .unwrap_or(rest.len());
            return Some(decode_entities(&rest[..end]));
        }
        search = at + needle.len();
    }
    None
}

/// 解码表单里常见的 HTML 实体。
fn decode_entities(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

/// 只接受不含用户凭据的 HTTPS 地址。
fn validate_https(text: &str) -> Result<String, CasError> {
    let trimmed = text.trim();
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(CasError::Decode(
            "支付地址必须是不含用户凭据的 HTTPS URL".into(),
        ));
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if host.is_empty() || host.contains('@') {
        return Err(CasError::Decode(
            "支付地址必须是不含用户凭据的 HTTPS URL".into(),
        ));
    }
    Ok(trimmed.to_string())
}

/// 解析金额（数字或数字字符串）。
fn parse_money(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

/// 校验充值金额：正数、最多两位小数、上限 1000 元。
fn validate_amount(amount: f64) -> Result<String, CasError> {
    if !amount.is_finite() || amount <= 0.0 {
        return Err(CasError::InvalidInput("充值金额必须大于 0".into()));
    }
    let cents = (amount * 100.0).round();
    if (amount * 100.0 - cents).abs() > 1e-6 {
        return Err(CasError::InvalidInput("充值金额最多两位小数".into()));
    }
    if cents > 100_000.0 {
        return Err(CasError::InvalidInput("单笔充值金额上限为 1000 元".into()));
    }
    Ok(format!("{:.2}", cents / 100.0))
}

/// 当前 UTC 毫秒时间戳。
fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_redirect_action() {
        let paymsg =
            json!({"request_type": "1", "mweb_url": "https://wx.tenpay.com/cgi-bin/x?prepay_id=1"});
        match parse_payment_action(paymsg).unwrap() {
            PaymentAction::Redirect { url, referrer } => {
                assert!(url.starts_with("https://wx.tenpay.com/"));
                assert_eq!(referrer.as_deref(), Some(CASHIER_REFERER));
            }
            other => panic!("unexpected action: {other:?}"),
        }
    }

    #[test]
    fn parses_alipay_form() {
        let html = r#"<form name="punchout_form" method="post" action="https://openapi.alipay.com/gateway.do?charset=utf-8">
<input type="hidden" name="biz_content" value="{&quot;a&quot;:1}">
<input type="hidden" name="sign" value="abc&amp;def">
<input type="submit" value="立即支付">
</form>"#;
        match parse_payment_form(html).unwrap() {
            PaymentAction::SubmitForm { url, fields } => {
                assert!(url.starts_with("https://openapi.alipay.com/"));
                // 只有带 name 的 hidden 字段会提交，submit 按钮没有 name 被跳过。
                assert_eq!(fields.len(), 2);
                assert_eq!(fields[0].name, "biz_content");
                assert_eq!(fields[0].value, r#"{"a":1}"#);
                assert_eq!(fields[1].value, "abc&def");
            }
            other => panic!("unexpected action: {other:?}"),
        }
    }

    #[test]
    fn rejects_insecure_targets() {
        assert!(validate_https("http://evil.example/x").is_err());
        assert!(validate_https("https://user:pw@evil.example/x").is_err());
        assert!(validate_https("https://ok.example/x").is_ok());
    }

    #[test]
    fn rejects_get_form() {
        let html =
            r#"<form method="get" action="https://x.example/"><input name="a" value="1"></form>"#;
        assert!(parse_payment_form(html).is_err());
    }

    #[test]
    fn amount_rules() {
        assert_eq!(validate_amount(50.0).unwrap(), "50.00");
        assert!(validate_amount(0.0).is_err());
        assert!(validate_amount(1.005).is_err());
        assert!(validate_amount(5000.0).is_err());
    }

    #[test]
    fn attr_extraction_ignores_lookalikes() {
        let tag = r#"<input data-action="x" name="pay" value="1">"#;
        assert_eq!(extract_attr(tag, "action"), None);
        assert_eq!(extract_attr(tag, "name").as_deref(), Some("pay"));
    }
}
