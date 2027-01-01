//! MCP server (9 tools) over `stdio` JSON-RPC 2.0 and Bearer-authed loopback HTTP.

use std::io;
use std::sync::Arc;

use helldive_gate::evaluate_command_text;
use helldive_protocol::session::Mode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::auth::{validate_mcp_token, verify_bearer_header};

/// Maximum HTTP request body size accepted by the loopback MCP endpoint (1 MiB).
pub const MAX_HTTP_BODY_BYTES: usize = 1024 * 1024;

/// Maximum HTTP header block size (16 KiB).
pub const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;

/// Canonical names of all 9 HellDive MCP tools.
pub const MCP_TOOL_NAMES: &[&str] = &[
    "helldive_observe",
    "helldive_run_task",
    "helldive_task_status",
    "helldive_tasks",
    "helldive_act",
    "helldive_decide",
    "helldive_point",
    "helldive_stop",
    "helldive_set_mode",
];

/// Status payload returned by `helldive_task_status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpTaskStatus {
    pub id: u64,
    pub status: String,
    pub needs_input: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Host backend hooked into the MCP tool dispatcher.
///
/// The desktop/CLI runtime implements this against the live brain; offline
/// tests supply a simple fake.
pub trait McpBackend: Send + Sync {
    fn observe(&self) -> Result<Value, String>;
    fn run_task(&self, request: &str, mode: Option<Mode>) -> Result<Value, String>;
    fn task_status(&self, id: u64) -> Result<McpTaskStatus, String>;
    fn list_tasks(&self) -> Result<Value, String>;
    fn act(&self, action: &str) -> Result<Value, String>;
    fn decide(&self, context: &str) -> Result<Value, String>;
    fn point(&self, prompt: &str) -> Result<Value, String>;
    fn stop(&self) -> Result<Value, String>;
    fn set_mode(&self, mode: Mode) -> Result<Value, String>;
}

/// Dispatches one JSON-RPC 2.0 request line against `backend`.
#[must_use]
pub fn handle_jsonrpc_line(line: &str, backend: &dyn McpBackend) -> String {
    let req: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(err) => {
            return jsonrpc_err(Value::Null, -32700, &format!("parse error: {err}")).to_string();
        }
    };

    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let Some(method) = req.get("method").and_then(Value::as_str) else {
        return jsonrpc_err(id, -32600, "missing method").to_string();
    };
    let params = req.get("params").unwrap_or(&Value::Null);

    let resp = match method {
        "initialize" => jsonrpc_ok(
            id,
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "helldive", "version": env!("CARGO_PKG_VERSION") }
            }),
        ),
        "ping" => jsonrpc_ok(id, json!({})),
        "tools/list" => jsonrpc_ok(id, json!({ "tools": tool_definitions() })),
        "tools/call" => handle_tool_call(id, params, backend),
        other => jsonrpc_err(id, -32601, &format!("unknown method: {other}")),
    };

    resp.to_string()
}

fn handle_tool_call(id: Value, params: &Value, backend: &dyn McpBackend) -> Value {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return jsonrpc_err(id, -32602, "missing tool name");
    };
    let args = params.get("arguments").unwrap_or(&Value::Null);

    let result: Result<Value, String> = match name {
        "helldive_observe" => backend.observe(),
        "helldive_run_task" => match args.get("request").and_then(Value::as_str) {
            Some(req) if !req.trim().is_empty() => {
                let mode = args
                    .get("mode")
                    .and_then(Value::as_str)
                    .and_then(parse_mode);
                backend.run_task(req, mode)
            }
            _ => Err("missing required argument 'request'".to_owned()),
        },
        "helldive_task_status" => match args.get("id").and_then(Value::as_u64) {
            Some(task_id) => backend
                .task_status(task_id)
                .and_then(|s| serde_json::to_value(s).map_err(|e| e.to_string())),
            None => Err("missing required argument 'id'".to_owned()),
        },
        "helldive_tasks" => backend.list_tasks(),
        "helldive_act" => match args.get("action").and_then(Value::as_str) {
            Some(action) if !action.trim().is_empty() => {
                // Every MCP action passes through the safety gate fail-closed.
                let verdict = evaluate_command_text(action);
                if verdict.is_denied() {
                    Err("blocked by HellDive safety gate".to_owned())
                } else {
                    backend.act(action)
                }
            }
            _ => Err("missing required argument 'action'".to_owned()),
        },
        "helldive_decide" => match args.get("context").and_then(Value::as_str) {
            Some(ctx) => backend.decide(ctx),
            None => Err("missing required argument 'context'".to_owned()),
        },
        "helldive_point" => match args.get("prompt").and_then(Value::as_str) {
            Some(prompt) if !prompt.trim().is_empty() => backend.point(prompt),
            _ => Err("missing required argument 'prompt'".to_owned()),
        },
        "helldive_stop" => backend.stop(),
        "helldive_set_mode" => match args
            .get("mode")
            .and_then(Value::as_str)
            .and_then(parse_mode)
        {
            Some(mode) => backend.set_mode(mode),
            None => Err("invalid or missing 'mode' (dry-run|background|drive|guide)".to_owned()),
        },
        other => return jsonrpc_err(id, -32601, &format!("unknown tool: {other}")),
    };

    match result {
        Ok(payload) => jsonrpc_ok(
            id,
            json!({
                "content": [{ "type": "text", "text": payload.to_string() }],
                "isError": false
            }),
        ),
        Err(err) => jsonrpc_ok(
            id,
            json!({
                "content": [{ "type": "text", "text": err }],
                "isError": true
            }),
        ),
    }
}

fn parse_mode(s: &str) -> Option<Mode> {
    match s.trim().to_ascii_lowercase().as_str() {
        "dry-run" => Some(Mode::DryRun),
        "background" => Some(Mode::Background),
        "drive" => Some(Mode::Drive),
        "guide" => Some(Mode::Guide),
        _ => None,
    }
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn jsonrpc_err(id: Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// Returns JSON schemas for all 9 MCP tools.
#[must_use]
pub fn tool_definitions() -> Value {
    json!([
        { "name": "helldive_observe", "description": "Capture current screen/window metadata.", "inputSchema": { "type": "object", "properties": {} } },
        { "name": "helldive_run_task", "description": "Run a safety-gated HellDive task.", "inputSchema": { "type": "object", "required": ["request"], "properties": { "request": { "type": "string" }, "mode": { "type": "string" } } } },
        { "name": "helldive_task_status", "description": "Query status of a task (reports needs_input).", "inputSchema": { "type": "object", "required": ["id"], "properties": { "id": { "type": "integer" } } } },
        { "name": "helldive_tasks", "description": "List recent redacted tasks.", "inputSchema": { "type": "object", "properties": {} } },
        { "name": "helldive_act", "description": "Execute a single safety-gated command line.", "inputSchema": { "type": "object", "required": ["action"], "properties": { "action": { "type": "string" } } } },
        { "name": "helldive_decide", "description": "Score risk for an action context.", "inputSchema": { "type": "object", "required": ["context"], "properties": { "context": { "type": "string" } } } },
        { "name": "helldive_point", "description": "Locate a target described in natural language.", "inputSchema": { "type": "object", "required": ["prompt"], "properties": { "prompt": { "type": "string" } } } },
        { "name": "helldive_stop", "description": "Stop active execution and release held inputs.", "inputSchema": { "type": "object", "properties": {} } },
        { "name": "helldive_set_mode", "description": "Switch execution mode while idle.", "inputSchema": { "type": "object", "required": ["mode"], "properties": { "mode": { "type": "string", "enum": ["dry-run", "background", "drive", "guide"] } } } }
    ])
}

/// Ready-to-paste MCP client snippets for Claude Code, Codex, and Cursor.
#[must_use]
pub fn client_config_snippets(http_url: &str) -> Value {
    json!({
        "claude_code": {
            "mcpServers": {
                "helldive": {
                    "type": "http",
                    "url": http_url,
                    "headers": { "Authorization": "Bearer ${HELLDIVE_MCP_TOKEN}" }
                }
            }
        },
        "cursor": {
            "mcpServers": {
                "helldive": {
                    "url": http_url,
                    "headers": { "Authorization": "Bearer ${env:HELLDIVE_MCP_TOKEN}" }
                }
            }
        },
        "codex": format!("[mcp_servers.helldive]\nurl = \"{http_url}\"\nbearer_token_env_var = \"HELLDIVE_MCP_TOKEN\"\n")
    })
}

/// Serves one HTTP/1.1 MCP connection on loopback with mandatory Bearer auth.
pub async fn handle_http_connection(
    mut stream: TcpStream,
    expected_token: &str,
    backend: &dyn McpBackend,
) -> io::Result<()> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    let header_end = loop {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() > MAX_HTTP_HEADER_BYTES {
            write_http(
                &mut stream,
                431,
                "Header Too Large",
                None,
                "{\"error\":\"headers_too_large\"}",
            )
            .await?;
            return Ok(());
        }
    };

    let head = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let is_post = request_line.starts_with("POST ");

    let mut auth_header: Option<String> = None;
    let mut content_length: usize = 0;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("authorization") {
                auth_header = Some(v.trim().to_owned());
            } else if k.trim().eq_ignore_ascii_case("content-length") {
                let Ok(len) = v.trim().parse::<usize>() else {
                    write_http(
                        &mut stream,
                        400,
                        "Bad Request",
                        None,
                        "{\"error\":\"bad_content_length\"}",
                    )
                    .await?;
                    return Ok(());
                };
                if len > MAX_HTTP_BODY_BYTES {
                    write_http(
                        &mut stream,
                        413,
                        "Payload Too Large",
                        None,
                        "{\"error\":\"body_too_large\"}",
                    )
                    .await?;
                    return Ok(());
                }
                content_length = len;
            }
        }
    }

    if !verify_bearer_header(auth_header.as_deref(), expected_token) {
        write_http(
            &mut stream,
            401,
            "Unauthorized",
            Some("WWW-Authenticate: Bearer\r\n"),
            "{\"error\":\"unauthorized\"}",
        )
        .await?;
        return Ok(());
    }

    if !is_post {
        write_http(
            &mut stream,
            405,
            "Method Not Allowed",
            None,
            "{\"error\":\"method_not_allowed\"}",
        )
        .await?;
        return Ok(());
    }

    let body_start = header_end + 4;
    while buf.len() < body_start + content_length {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let body_end = (body_start + content_length).min(buf.len());
    let body = String::from_utf8_lossy(&buf[body_start..body_end]);
    let reply = handle_jsonrpc_line(&body, backend);
    write_http(&mut stream, 200, "OK", None, &reply).await
}

/// Starts the loopback-only MCP HTTP server after validating `token` and the
/// listener address (`127.0.0.1` / `::1` only).
pub async fn serve_mcp_http(
    listener: TcpListener,
    token: String,
    backend: Arc<dyn McpBackend>,
) -> io::Result<()> {
    validate_mcp_token(&token).map_err(|msg| io::Error::new(io::ErrorKind::InvalidInput, msg))?;
    if !listener.local_addr()?.ip().is_loopback() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "MCP HTTP server must bind strictly to loopback",
        ));
    }
    let token = Arc::new(token);
    loop {
        let (stream, _) = listener.accept().await?;
        let tok = Arc::clone(&token);
        let be = Arc::clone(&backend);
        tokio::spawn(async move {
            let _ = handle_http_connection(stream, &tok, be.as_ref()).await;
        });
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

async fn write_http(
    stream: &mut TcpStream,
    code: u16,
    reason: &str,
    extra_header: Option<&str>,
    body: &str,
) -> io::Result<()> {
    let extra = extra_header.unwrap_or("");
    let resp = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(resp.as_bytes()).await?;
    stream.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    struct FakeMcp;
    impl McpBackend for FakeMcp {
        fn observe(&self) -> Result<Value, String> {
            Ok(json!({ "ok": true }))
        }
        fn run_task(&self, request: &str, _mode: Option<Mode>) -> Result<Value, String> {
            Ok(json!({ "accepted": request }))
        }
        fn task_status(&self, id: u64) -> Result<McpTaskStatus, String> {
            Ok(McpTaskStatus {
                id,
                status: "active".to_owned(),
                needs_input: true,
                message: Some("confirm send".to_owned()),
            })
        }
        fn list_tasks(&self) -> Result<Value, String> {
            Ok(json!([]))
        }
        fn act(&self, action: &str) -> Result<Value, String> {
            Ok(json!({ "ran": action }))
        }
        fn decide(&self, _context: &str) -> Result<Value, String> {
            Ok(json!({ "score": 0.1 }))
        }
        fn point(&self, prompt: &str) -> Result<Value, String> {
            Ok(json!({ "prompt": prompt }))
        }
        fn stop(&self) -> Result<Value, String> {
            Ok(json!({ "stopped": true }))
        }
        fn set_mode(&self, mode: Mode) -> Result<Value, String> {
            Ok(json!({ "mode": format!("{mode:?}") }))
        }
    }

    #[test]
    fn lists_all_nine_tools_reports_needs_input_and_gates_act() {
        let be = FakeMcp;
        let list_raw =
            handle_jsonrpc_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#, &be);
        let list: Value = serde_json::from_str(&list_raw).unwrap();
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, MCP_TOOL_NAMES);

        let status_raw = handle_jsonrpc_line(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"helldive_task_status","arguments":{"id":5}}}"#,
            &be,
        );
        let status: Value = serde_json::from_str(&status_raw).unwrap();
        assert_eq!(status["result"]["isError"], false);
        assert!(
            status["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("\"needs_input\":true")
        );

        let blocked_raw = handle_jsonrpc_line(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"helldive_act","arguments":{"action":"del /f /q C:\\\\important"}}}"#,
            &be,
        );
        let blocked: Value = serde_json::from_str(&blocked_raw).unwrap();
        assert_eq!(blocked["result"]["isError"], true);
    }

    #[tokio::test]
    async fn http_mcp_enforces_bearer_auth_and_returns_401() {
        let token = "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (sock, _) = listener.accept().await.unwrap();
            handle_http_connection(sock, token, &FakeMcp).await.unwrap();
        });

        let mut client = TcpStream::connect(addr).await.unwrap();
        let req = "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 2\r\n\r\n{}";
        client.write_all(req.as_bytes()).await.unwrap();
        let mut resp = Vec::new();
        client.read_to_end(&mut resp).await.unwrap();
        server.await.unwrap();

        let text = String::from_utf8_lossy(&resp);
        assert!(text.starts_with("HTTP/1.1 401 Unauthorized"));
        assert!(text.contains("WWW-Authenticate: Bearer"));

        let listener2 = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr2 = listener2.local_addr().unwrap();
        let server2 = tokio::spawn(async move {
            let (sock, _) = listener2.accept().await.unwrap();
            handle_http_connection(sock, token, &FakeMcp).await.unwrap();
        });
        let body = r#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#;
        let req2 = format!(
            "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let mut client2 = TcpStream::connect(addr2).await.unwrap();
        client2.write_all(req2.as_bytes()).await.unwrap();
        let mut resp2 = Vec::new();
        client2.read_to_end(&mut resp2).await.unwrap();
        server2.await.unwrap();

        let text2 = String::from_utf8_lossy(&resp2);
        assert!(text2.starts_with("HTTP/1.1 200 OK"));
        assert!(text2.contains("\"id\":9"));
    }
}
