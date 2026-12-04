use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    thread,
};

use super::*;

const LOGIN_REDIRECT: &str = "http://172.16.4.14/a79.htm?wlanuserip=10.0.0.1&wlanacip=10.0.0.2&mac=00-11-22-33-44-55&wlanacname=";

#[test]
fn validates_gateway_before_parsing_session() {
    let session = CampusSession::from_redirect(LOGIN_REDIRECT)
        .unwrap()
        .unwrap();
    assert_eq!(session.mac, "001122334455");
    assert_eq!(session.user_ip, Ipv4Addr::new(10, 0, 0, 1));
    for url in [
        "http://example.invalid/a79.htm?mac=001122334455",
        "http://172.16.4.14:801/a79.htm",
        "http://172.16.4.14@invalid.example/a79.htm",
    ] {
        assert!(CampusSession::from_redirect(url).unwrap().is_none());
    }
    assert!(matches!(
        CampusSession::from_redirect("http://172.16.4.14/a79.htm?wlanuserip=10.0.0.1"),
        Err(CampusError::InvalidSession)
    ));
}

#[test]
fn rejects_malformed_or_unsuccessful_replies() {
    assert!(parse_login_reply("dr1003({\"result\":\"1\"});").is_ok());
    assert!(matches!(
        parse_login_reply("dr1003({\"result\":0});"),
        Err(CampusError::LoginRejected)
    ));
    assert!(matches!(
        parse_login_reply("<html>Captive portal</html>"),
        Err(CampusError::InvalidReply)
    ));
}

#[tokio::test]
async fn authenticates_after_a_matching_redirect_and_rechecks_access() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for (step, stream) in listener.incoming().take(3).enumerate() {
            let mut stream = stream.unwrap();
            let mut read = BufReader::new(&mut stream);
            let mut first_line = String::new();
            read.read_line(&mut first_line).unwrap();
            loop {
                let mut line = String::new();
                read.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
            }
            if step == 1 {
                let target = first_line.split_ascii_whitespace().nth(1).unwrap();
                let url = Url::parse(&format!("http://{address}{target}")).unwrap();
                let query: std::collections::HashMap<_, _> = url.query_pairs().collect();
                assert_eq!(url.path(), "/login");
                assert_eq!(query["wlan_user_mac"], "001122334455");
                assert_eq!(query["user_account"], ",0,12345");
                assert_eq!(query["user_password"], "c3ludGhldGlj");
            }
            let (status, headers, body) = match step {
                0 => ("302 Found", format!("Location: {LOGIN_REDIRECT}\r\n"), ""),
                1 => ("200 OK", String::new(), "dr1003({\"result\":1});"),
                _ => ("200 OK", String::new(), CONNECT_TEXT),
            };
            write!(
                stream,
                "HTTP/1.1 {status}\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let mut client = CampusClient::new(None).unwrap();
    client.probe_url = Url::parse(&format!("http://{address}/check")).unwrap();
    client.login_url = Url::parse(&format!("http://{address}/login")).unwrap();
    let NetworkState::LoginRequired(session) = client.probe().await.unwrap() else {
        panic!("expected campus redirect");
    };
    let credentials = Credentials::new("12345".into(), "synthetic".into()).unwrap();
    client.authenticate(session, &credentials).await.unwrap();
    server.join().unwrap();
}
