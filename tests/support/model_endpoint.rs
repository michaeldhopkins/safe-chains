//! A scripted OpenAI-compatible chat-completions endpoint for the harness e2e drives.
//!
//! Each e2e test points the real harness binary at this loopback server so no binary reaches a real
//! provider. Loopback only — no egress.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// One scripted model turn: call a tool, or say something and stop.
pub enum Turn {
    Tool { name: String, arguments: serde_json::Value },
    Text(&'static str),
}

struct State {
    turn: AtomicUsize,
    script: Vec<Turn>,
    requests: Mutex<Vec<String>>,
}

pub struct ModelEndpoint {
    pub port: u16,
    state: Arc<State>,
}

impl ModelEndpoint {
    /// Serve `script` on an ephemeral loopback port. A request past the end of the script replays
    /// the last turn, so a harness that re-asks gets a bounded answer, never a hang.
    pub fn start(script: Vec<Turn>) -> ModelEndpoint {
        assert!(!script.is_empty(), "a scripted drive needs at least one turn");
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("local addr").port();
        let state = Arc::new(State { turn: AtomicUsize::new(0), script, requests: Mutex::new(Vec::new()) });
        std::thread::spawn({
            let state = Arc::clone(&state);
            move || {
                for stream in listener.incoming() {
                    let Ok(stream) = stream else { break };
                    let state = Arc::clone(&state);
                    std::thread::spawn(move || serve(stream, &state));
                }
            }
        });
        ModelEndpoint { port, state }
    }

    /// Every raw request this server has answered, for failure diagnostics.
    pub fn requests(&self) -> Vec<String> {
        self.state.requests.lock().expect("request log").clone()
    }
}

fn serve(mut stream: TcpStream, state: &State) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let Some((path, body)) = read_request(&mut stream) else { return };
    state.requests.lock().expect("request log").push(format!("{path} {body}"));
    if !path.contains("completions") {
        let not_found = r#"{"error":{"message":"only /chat/completions is scripted"}}"#;
        write_response(&mut stream, 404, "Not Found", "application/json", not_found);
        return;
    }
    let turn = state.turn.fetch_add(1, Ordering::SeqCst);
    let scripted = state
        .script
        .get(turn)
        .unwrap_or_else(|| state.script.last().expect("script is non-empty by construction"));
    let streaming = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| v.get("stream").and_then(serde_json::Value::as_bool))
        .unwrap_or(false);
    if streaming {
        let sse = render_sse(scripted, turn + 1);
        write_response(&mut stream, 200, "OK", "text/event-stream; charset=utf-8", &sse);
    } else {
        let json = render_json(scripted, turn + 1);
        write_response(&mut stream, 200, "OK", "application/json", &json);
    }
    let _ = stream.flush();
}

fn render_json(scripted: &Turn, call_num: usize) -> String {
    match scripted {
        Turn::Tool { name, arguments } => serde_json::json!({
            "id": "scripted", "object": "chat.completion", "created": 1, "model": "scripted",
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant", "content": null,
                    "tool_calls": [{
                        "id": format!("call_{call_num}"), "type": "function",
                        "function": { "name": name, "arguments": arguments.to_string() }
                    }]
                },
                "finish_reason": "tool_calls"
            }]
        })
        .to_string(),
        Turn::Text(text) => serde_json::json!({
            "id": "scripted", "object": "chat.completion", "created": 1, "model": "scripted",
            "choices": [{
                "index": 0,
                "message": { "role": "assistant", "content": text },
                "finish_reason": "stop"
            }]
        })
        .to_string(),
    }
}

fn render_sse(scripted: &Turn, call_num: usize) -> String {
    let (delta, finish) = match scripted {
        Turn::Tool { name, arguments } => (
            serde_json::json!({
                "role": "assistant",
                "tool_calls": [{
                    "index": 0,
                    "id": format!("call_{call_num}"),
                    "type": "function",
                    "function": { "name": name, "arguments": arguments.to_string() }
                }]
            }),
            "tool_calls",
        ),
        Turn::Text(text) => (serde_json::json!({ "role": "assistant", "content": text }), "stop"),
    };
    let chunk1 = serde_json::json!({
        "id": "scripted", "object": "chat.completion.chunk", "created": 1, "model": "scripted",
        "choices": [{ "index": 0, "delta": delta, "finish_reason": null }]
    });
    let chunk2 = serde_json::json!({
        "id": "scripted", "object": "chat.completion.chunk", "created": 1, "model": "scripted",
        "choices": [{ "index": 0, "delta": {}, "finish_reason": finish }]
    });
    format!("data: {chunk1}\n\ndata: {chunk2}\n\ndata: [DONE]\n\n")
}

fn write_response(stream: &mut TcpStream, status: u16, reason: &str, content_type: &str, body: &str) {
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(format!("{head}{body}").as_bytes());
    let _ = stream.flush();
}

/// Read one HTTP request: headers, then `Content-Length` or chunked body. Returns (path, body).
fn read_request(stream: &mut TcpStream) -> Option<(String, String)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(at) = find_head_end(&buf) {
            break at;
        }
        if buf.len() > 1 << 20 {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let path = head.lines().next().unwrap_or_default().split_whitespace().nth(1).unwrap_or_default().to_string();
    let is_chunked = head.lines().any(|l| {
        l.split_once(':')
            .is_some_and(|(name, value)| name.eq_ignore_ascii_case("transfer-encoding") && value.to_ascii_lowercase().contains("chunked"))
    });
    if is_chunked {
        let mut raw = buf[head_end..].to_vec();
        while !raw.windows(5).any(|w| w == b"0\r\n\r\n") && raw.len() < (1 << 20) {
            let Ok(n) = stream.read(&mut chunk) else { break };
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&chunk[..n]);
        }
        return Some((path, decode_chunked(&raw)));
    }
    let length: usize = head
        .lines()
        .find_map(|l| {
            let (name, value) = l.split_once(':')?;
            name.eq_ignore_ascii_case("content-length").then(|| value.trim().parse().ok())?
        })
        .unwrap_or(0);
    let mut body = buf[head_end..].to_vec();
    while body.len() < length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(length);
    Some((path, String::from_utf8_lossy(&body).into_owned()))
}

fn decode_chunked(raw: &[u8]) -> String {
    let mut out = Vec::new();
    let mut cursor = raw;
    while let Some(line_end) = cursor.windows(2).position(|w| w == b"\r\n") {
        let size_hex = String::from_utf8_lossy(&cursor[..line_end]);
        let size_str = size_hex.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(size_str, 16) else { break };
        cursor = &cursor[line_end + 2..];
        if size == 0 || cursor.len() < size {
            break;
        }
        out.extend_from_slice(&cursor[..size]);
        cursor = cursor.get(size + 2..).unwrap_or(&[]);
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn find_head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|at| at + 4)
}
