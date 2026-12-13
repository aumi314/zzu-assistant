//! `zzu-campus` 集成测试：用本地 stub HTTP 服务器校验探测、登录、下线与运营商解析。

use std::{
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener},
    thread,
};

use crate::{
    CampusClient, CampusError, CampusSession, Credentials, NetworkState, PortalEncryption,
    PortalInfo,
};
use url::Url;

const LOGIN_REDIRECT: &str = "http://172.16.4.14/a79.htm?wlanuserip=10.0.0.1&wlanacip=10.0.0.2&mac=00-11-22-33-44-55&wlanacname=AC1";

/// stub 服务器的一条预设响应：状态码、响应头、响应体。
type StubResponse = (u16, Vec<(String, String)>, Vec<u8>);

/// 启动一个按序返回固定响应的 stub 服务器；返回地址与捕获到的请求行。
fn spawn_server(responses: Vec<StubResponse>) -> (SocketAddr, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        let mut requests = Vec::with_capacity(responses.len());
        for (status, headers, body) in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first_line = String::new();
            reader.read_line(&mut first_line).unwrap();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                    break;
                }
            }
            requests.push(first_line.trim_end().to_owned());
            let status_text = match status {
                200 => "200 OK",
                302 => "302 Found",
                _ => "500 Internal Server Error",
            };
            let mut head = format!(
                "HTTP/1.1 {status_text}\r\nConnection: close\r\nContent-Length: {}\r\n",
                body.len()
            );
            for (name, value) in headers {
                head.push_str(&format!("{name}: {value}\r\n"));
            }
            head.push_str("\r\n");
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
            stream.flush().unwrap();
        }
        requests
    });
    (address, handle)
}

fn client_for(address: SocketAddr, portal: Option<&PortalInfo>) -> CampusClient {
    let mut client = CampusClient::with_portal(portal, None).unwrap();
    let base = format!("http://{address}");
    client.set_urls(
        Url::parse(&format!("{base}/check")).unwrap(),
        Url::parse(&format!("{base}/login")).unwrap(),
    );
    client
}

/// 从 stub 捕获的请求行里提取 query 键值。
fn query_of(request_line: &str) -> std::collections::HashMap<String, String> {
    let target = request_line.split_ascii_whitespace().nth(1).unwrap();
    let url = Url::parse(&format!("http://stub{target}")).unwrap();
    url.query_pairs().into_owned().collect()
}

#[test]
fn validates_gateway_before_parsing_session() {
    let session = CampusSession::from_redirect(LOGIN_REDIRECT)
        .unwrap()
        .unwrap();
    assert_eq!(session.user_ip().to_string(), "10.0.0.1");
    for url in [
        "https://172.16.4.14/a79.htm?wlanuserip=10.0.0.1",
        "http://172.16.4.14@invalid.example/a79.htm?wlanuserip=10.0.0.1",
    ] {
        assert!(CampusSession::from_redirect(url).unwrap().is_none());
    }
    assert!(matches!(
        CampusSession::from_redirect("http://172.16.4.14/a79.htm?wlanuserip=10.0.0.1"),
        Err(CampusError::InvalidSession)
    ));
}

#[test]
fn credentials_allow_operator_suffix_and_reject_bad() {
    assert!(Credentials::new("2021000101@cmcc".into(), "secret".into()).is_ok());
    assert!(Credentials::new("".into(), "secret".into()).is_err());
    assert!(Credentials::new("abc def".into(), "secret".into()).is_err());
    assert!(Credentials::new("123".into(), "".into()).is_err());
}

#[tokio::test]
async fn authenticates_with_corrected_protocol_params() {
    let (address, server) = spawn_server(vec![
        (
            302,
            vec![("Location".into(), LOGIN_REDIRECT.into())],
            Vec::new(),
        ),
        (
            200,
            Vec::new(),
            b"dr1003({\"result\":1,\"msg\":\"ok\"});".to_vec(),
        ),
        (200, Vec::new(), b"Microsoft Connect Test".to_vec()),
    ]);
    let client = client_for(address, None);
    let NetworkState::LoginRequired(session) = client.probe().await.unwrap() else {
        panic!("expected login required");
    };
    let credentials = Credentials::new("12345".into(), "synthetic".into()).unwrap();
    client
        .authenticate(session, &credentials, PortalEncryption::Plain)
        .await
        .unwrap();
    let requests = server.join().unwrap();

    let query = query_of(&requests[1]);
    assert_eq!(query["user_account"], ",0,12345");
    assert_eq!(query["user_password"], "c3ludGhldGlj"); // base64("synthetic")
    assert_eq!(query["wlan_user_mac"], "000000000000"); // 固定零 MAC
    assert_eq!(query["jsVersion"], "4.2.2");
    assert_eq!(query["terminal_type"], "3");
    assert_eq!(query["wlan_user_ip"], "10.0.0.1");
    assert_eq!(query["wlan_ac_ip"], "10.0.0.2");
    assert_eq!(query["wlan_ac_name"], "AC1");
    assert!(!query.contains_key("encrypt"));
}

#[tokio::test]
async fn login_with_xor_encodes_and_marks_encrypt() {
    let (address, server) = spawn_server(vec![
        (
            302,
            vec![("Location".into(), LOGIN_REDIRECT.into())],
            Vec::new(),
        ),
        (
            200,
            Vec::new(),
            b"dr1003({\"result\":1,\"msg\":\"ok\"});".to_vec(),
        ),
        (200, Vec::new(), b"Microsoft Connect Test".to_vec()),
    ]);
    let client = client_for(address, None);
    let NetworkState::LoginRequired(session) = client.probe().await.unwrap() else {
        panic!();
    };
    let credentials = Credentials::new("12345".into(), "synthetic".into()).unwrap();
    client
        .authenticate(session, &credentials, PortalEncryption::Xor)
        .await
        .unwrap();
    let requests = server.join().unwrap();
    let query = query_of(&requests[1]);
    assert_eq!(query["encrypt"], "1");
    // XOR 后 wlan_user_ip 不再是明文。
    assert_ne!(query["wlan_user_ip"], "10.0.0.1");
    // 全为十六进制。
    assert!(query["wlan_user_ip"].chars().all(|c| c.is_ascii_hexdigit()));
}

#[tokio::test]
async fn rejected_login_maps_to_login_rejected() {
    let (address, server) = spawn_server(vec![
        (
            302,
            vec![("Location".into(), LOGIN_REDIRECT.into())],
            Vec::new(),
        ),
        (
            200,
            Vec::new(),
            b"dr1003({\"result\":0,\"msg\":\"password error\"});".to_vec(),
        ),
    ]);
    let client = client_for(address, None);
    let NetworkState::LoginRequired(session) = client.probe().await.unwrap() else {
        panic!();
    };
    let credentials = Credentials::new("12345".into(), "synthetic".into()).unwrap();
    let error = client
        .authenticate(session, &credentials, PortalEncryption::Plain)
        .await
        .unwrap_err();
    assert!(matches!(error, CampusError::LoginRejected));
    server.join().unwrap();
}

#[tokio::test]
async fn logout_sends_expected_params_and_reports_success() {
    let (address, server) = spawn_server(vec![(
        200,
        Vec::new(),
        b"dr1004({\"result\":1,\"msg\":\"bye\"});".to_vec(),
    )]);
    let client = client_for(address, None);
    let session = CampusSession::from_redirect(LOGIN_REDIRECT)
        .unwrap()
        .unwrap();
    let reply = client
        .logout(&session, PortalEncryption::Plain)
        .await
        .unwrap();
    assert!(reply.is_success);
    let requests = server.join().unwrap();
    let query = query_of(&requests[0]);
    assert_eq!(query["callback"], "dr1004");
    assert_eq!(query["user_account"], "drcom");
    assert_eq!(query["ac_logout"], "1");
    assert_eq!(query["wlan_user_ip"], "10.0.0.1");
    assert!(requests[0].contains("/eportal/portal/logout"));
}

#[tokio::test]
async fn isps_parses_options_and_skips_placeholder() {
    let body = r#"dr1001({"data":{"bodyContent":"<select name=\"ISP_select\"><option value=\"-1\">请选择</option><option value=\"\"> 校园网 </option><option value=\"@cmcc\">中国移动</option></select>"}});"#;
    let (address, server) = spawn_server(vec![(200, Vec::new(), body.as_bytes().to_vec())]);
    let client = client_for(address, None);
    let isps = client.isps().await.unwrap();
    server.join().unwrap();
    assert_eq!(isps.len(), 2);
    assert_eq!(isps[0].name, "校园网");
    assert_eq!(isps[0].suffix, "");
    assert_eq!(isps[1].name, "中国移动");
    assert_eq!(isps[1].suffix, "@cmcc");
}

#[tokio::test]
async fn online_when_connect_text_matches() {
    let (address, server) =
        spawn_server(vec![(200, Vec::new(), b"Microsoft Connect Test".to_vec())]);
    let client = client_for(address, None);
    assert!(matches!(
        client.probe().await.unwrap(),
        NetworkState::Online
    ));
    server.join().unwrap();
}

#[test]
fn parses_eportal_online_list() {
    let body = r#"dr1005({"result":1,"msg":"ok","total":2,"list":[{"online_session":52063,"online_time":"2026-12-13 16:16:08","online_ip":"10.166.209.105","online_mac":"eefc9fa30110","time_long":"10617","uplink_bytes":"181318","downlink_bytes":"13277","user_account":"202510010119","is_owner_ip":"0"},{"online_session":54220,"online_time":"2026-12-13 16:44:10","online_ip":"10.166.210.200","online_mac":"901057d0877f","time_long":"8935","uplink_bytes":"1299884","downlink_bytes":"1399305","user_account":"202510010119","is_owner_ip":1}]});"#;
    let sessions = crate::client::parse_online_sessions(body).unwrap();
    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0].session_id, 52063);
    assert_eq!(sessions[0].online_seconds, 10617);
    assert_eq!(sessions[0].uplink_bytes, 181_318);
    assert!(!sessions[0].is_owner);
    assert!(sessions[1].is_owner);
    assert_eq!(sessions[1].mac, "901057d0877f");
}

#[test]
fn rejects_online_list_without_result() {
    let body = r#"dr1005({"result":0,"msg":"no"})"#;
    assert!(crate::client::parse_online_sessions(body).is_err());
}
