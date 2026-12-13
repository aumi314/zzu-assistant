//! `zzu-campus-mcp`：把郑州大学助手的能力通过 stdio 以 MCP（Model Context Protocol）
//! 工具的形式暴露给 AI Agent。
//!
//! 只实现 JSON-RPC 2.0 的最小面：`initialize`、`ping`、`tools/list`、`tools/call`。
//! 所有工具都是只读的；写操作（电费充值、发邮件）刻意不注册，避免模型误触真实扣款。

use std::process::ExitCode;

use serde_json::{Value, json, to_string_pretty};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

mod session;
mod tools;

/// 与 MCP 客户端协商的协议版本。
const PROTOCOL_VERSION: &str = "2024-11-05";

#[tokio::main]
async fn main() -> ExitCode {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut out = tokio::io::stdout();
    while let Ok(Some(line)) = lines.next_line().await {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(line) {
            Ok(request) => handle(request).await,
            Err(error) => Some(error_reply(
                Value::Null,
                -32700,
                &format!("JSON 解析失败：{error}"),
            )),
        };
        let Some(reply) = reply else { continue };
        let Ok(body) = serde_json::to_string(&reply) else {
            continue;
        };
        if out.write_all(body.as_bytes()).await.is_err()
            || out.write_all(b"\n").await.is_err()
            || out.flush().await.is_err()
        {
            break;
        }
    }
    ExitCode::SUCCESS
}

/// 处理一条 JSON-RPC 请求；通知类消息返回 `None`。
async fn handle(request: Value) -> Option<Value> {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    match method.as_str() {
        "initialize" => Some(ok(
            id,
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "zzu-campus", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "郑州大学助手：校园网状态与在线终端、统一身份认证（CAS）、教务（学期/课表/成绩/考试/空教室/培养方案）、校园卡与电控、邮箱、图书馆借阅、单点登录地址。全部只读。首次使用前先运行 `zzu-campus ac login --account <学号>` 生成会话存档，或设置 ZZU_CAS_ACCOUNT / ZZU_CAS_PASSWORD 环境变量。"
            }),
        )),
        "notifications/initialized" | "notifications/cancelled" => None,
        "ping" => Some(ok(id, json!({}))),
        "tools/list" => Some(ok(id, json!({ "tools": tools::definitions() }))),
        "tools/call" => {
            let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let (text, is_error) = match tools::call(&name, &arguments).await {
                Ok(value) => (
                    to_string_pretty(&value).unwrap_or_else(|_| value.to_string()),
                    false,
                ),
                Err(message) => (message, true),
            };
            Some(ok(
                id,
                json!({
                    "content": [ { "type": "text", "text": text } ],
                    "isError": is_error
                }),
            ))
        }
        other => Some(error_reply(id, -32601, &format!("未知方法：{other}"))),
    }
}

fn ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error_reply(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}
