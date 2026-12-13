//! 一次性工具：发送短信验证码，等待 `/tmp/sms_code.txt` 出现后完成 MFA 并打印 user_token。
//!
//! 用法：先运行（会发短信），把收到的验证码写进 `/tmp/sms_code.txt`（只写 6 位数字）。

use std::time::Duration;

use zzu_cas::CasClient;

#[tokio::main]
async fn main() {
    let account = std::env::var("ZZU_ACCOUNT").expect("ZZU_ACCOUNT");
    let password = std::env::var("ZZU_PASSWORD").expect("ZZU_PASSWORD");
    let client = CasClient::new(account, password, "zzu-campus-cli").expect("client");

    match client.send_sms().await {
        Ok(challenge) => println!("sms sent to {:?}", challenge.secure_phone),
        Err(error) => {
            println!("send error: {error}");
            return;
        }
    }
    let path = std::path::Path::new("/tmp/sms_code.txt");
    for _ in 0..300 {
        if let Ok(text) = std::fs::read_to_string(path) {
            let code: String = text.chars().filter(char::is_ascii_digit).collect();
            if code.len() >= 4 {
                let _ = std::fs::remove_file(path);
                println!("code={code}");
                match client.verify_sms(&code).await {
                    Ok(()) => {}
                    Err(error) => {
                        println!("verify error: {error}");
                        return;
                    }
                }
                match client.login().await {
                    Ok(()) => {}
                    Err(error) => {
                        println!("login error: {error}");
                        return;
                    }
                }
                match client.user_token().await {
                    Ok(token) => println!("TOKEN {token}"),
                    Err(error) => println!("token error: {error}"),
                }
                return;
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    println!("timeout waiting for /tmp/sms_code.txt");
}
