//! Scripted loopback model endpoints and hook-logging helpers for real-program harness tests.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub enum Turn {
    Tool { name: String, arguments: serde_json::Value },
    Text(&'static str),
}

#[derive(Clone, Copy)]
enum WireProtocol {
    CodexResponses,
    ChatCompletions,
    AnthropicMessages,
    GeminiStream,
}

impl WireProtocol {
    fn from_name(name: &str) -> Self {
        match name {
            "codex_responses" => Self::CodexResponses,
            "chat_completions" => Self::ChatCompletions,
            "anthropic_messages" => Self::AnthropicMessages,
            "gemini_stream" => Self::GeminiStream,
            other => panic!("unknown loopback wire protocol `{other}`"),
        }
    }
}

#[derive(Clone)]
pub struct RecordedRequest {
    pub path: String,
    pub headers: String,
    pub body: String,
}

struct State {
    turn: AtomicUsize,
    script: Vec<Turn>,
    protocol: WireProtocol,
    requests: Mutex<Vec<RecordedRequest>>,
}

pub struct LoopbackEndpoint {
    pub port: u16,
    state: Arc<State>,
}

impl LoopbackEndpoint {
    pub fn start(protocol: &str, script: Vec<Turn>) -> Self {
        assert!(!script.is_empty(), "a scripted drive needs at least one turn");
        let protocol = WireProtocol::from_name(protocol);
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("local addr").port();
        let state = Arc::new(State { turn: AtomicUsize::new(0), script, protocol, requests: Mutex::new(Vec::new()) });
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
        Self { port, state }
    }

    pub fn post_requests(&self, path_fragment: &str) -> Vec<RecordedRequest> {
        let recorded = self.state.requests.lock().expect("request log").clone();
        let needle = path_fragment.to_ascii_lowercase();
        recorded
            .into_iter()
            .filter(|req| req.path.to_ascii_lowercase().contains(&needle) && !req.headers.is_empty() && !req.body.is_empty())
            .collect()
    }
}

#[derive(Debug)]
pub struct HookCall {
    pub pwd: String,
    pub env_project_dir: String,
    pub stdin: serde_json::Value,
    pub stdout: String,
    pub exit_code: Option<i32>,
}

pub fn find_binary_or_skip(env_override: &str, bin_name: &str, test_file: &str) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(env_override) {
        return Some(PathBuf::from(path));
    }
    if let Some(path_var) = std::env::var_os("PATH")
        && let Some(found) = std::env::split_paths(&path_var).map(|dir| dir.join(bin_name)).find(|candidate| candidate.is_file())
    {
        return Some(found);
    }
    // Written to the handle, which the test harness does not capture, so a passing run says it.
    let _ = std::io::Write::write_fmt(
        &mut std::io::stderr(),
        format_args!(
            "SKIP (loud): {test_file} did not run — `{bin_name}` not found in PATH and {env_override} is unset. \
         Everything else still runs.\n"
        ),
    );
    None
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = std::fs::metadata(path).expect("stat").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(path, perms).expect("chmod");
}

pub fn install_logging_shim(safe_chains_bin: &str, shim_dir: &Path, log_dir: &Path) -> String {
    std::fs::create_dir_all(shim_dir).expect("mkdir shim");
    std::fs::create_dir_all(log_dir).expect("mkdir log");
    let shim = shim_dir.join("safe-chains");
    let script = format!(
        "#!/bin/sh\n\
         d=\"{}\"\n\
         i=0\n\
         while [ -e \"$d/$i.stdin\" ]; do i=$((i + 1)); done\n\
         pwd -P > \"$d/$i.pwd\"\n\
         printf '%s' \"${{CLAUDE_PROJECT_DIR:-}}\" > \"$d/$i.proj\"\n\
         cat > \"$d/$i.stdin\"\n\
         \"{}\" \"$@\" < \"$d/$i.stdin\" > \"$d/$i.stdout\" 2> \"$d/$i.stderr\"\n\
         rc=$?\n\
         printf '%s' \"$rc\" > \"$d/$i.rc\"\n\
         cat \"$d/$i.stdout\"\n\
         cat \"$d/$i.stderr\" >&2\n\
         exit $rc\n",
        log_dir.display(),
        safe_chains_bin
    );
    std::fs::write(&shim, script).expect("write shim");
    #[cfg(unix)]
    make_executable(&shim);
    format!("{}:/usr/local/bin:/usr/bin:/bin", shim_dir.display())
}

fn read_pipe(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut p) = pipe {
            let _ = p.read_to_string(&mut s);
        }
        s
    })
}

pub fn wait_child(mut child: Child, secs: u64) -> (String, String, Option<i32>) {
    let out = read_pipe(child.stdout.take());
    let err = read_pipe(child.stderr.take());
    let deadline = Instant::now() + Duration::from_secs(secs);
    let code = loop {
        match child.try_wait().expect("poll child") {
            Some(status) => break status.code(),
            None if Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    (out.join().expect("stdout"), err.join().expect("stderr"), code)
}

/// The program starts from an empty environment, so it cannot pick up this machine's sign-ins,
/// keys or settings, and anything it sends past the stand-in goes to a port nothing listens on.
pub fn sealed_command(program: &Path, home: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .env_clear()
        .env("HOME", home)
        .env("SHELL", "/bin/sh")
        .env("HTTP_PROXY", "http://127.0.0.1:9")
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env("NO_PROXY", "127.0.0.1,localhost");
    command
}

pub fn run_child(cmd: &mut Command, secs: u64) -> (String, String, Option<i32>) {
    let child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("spawn");
    wait_child(child, secs)
}

pub fn read_hook_calls(log_dir: &Path) -> Vec<HookCall> {
    let mut calls = Vec::new();
    let mut idx = 0usize;
    loop {
        let stdin_path = log_dir.join(format!("{idx}.stdin"));
        if !stdin_path.exists() {
            break;
        }
        let pwd = std::fs::read_to_string(log_dir.join(format!("{idx}.pwd"))).unwrap_or_default().trim().to_string();
        let env_project_dir = std::fs::read_to_string(log_dir.join(format!("{idx}.proj"))).unwrap_or_default();
        let raw_stdin = std::fs::read_to_string(&stdin_path).unwrap_or_default();
        let stdin = serde_json::from_str(&raw_stdin).unwrap_or(serde_json::Value::Null);
        let stdout = std::fs::read_to_string(log_dir.join(format!("{idx}.stdout"))).unwrap_or_default();
        let exit_code = std::fs::read_to_string(log_dir.join(format!("{idx}.rc")))
            .ok()
            .and_then(|s| s.trim().parse::<i32>().ok());
        calls.push(HookCall { pwd, env_project_dir, stdin, stdout, exit_code });
        idx += 1;
    }
    calls
}

fn serve(mut stream: TcpStream, state: &State) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let Some((method, path, headers, body)) = read_request(&mut stream) else { return };
    state
        .requests
        .lock()
        .expect("request log")
        .push(RecordedRequest { path: path.clone(), headers, body: body.clone() });
    if method == "HEAD" || (method == "GET" && path == "/") {
        write_response(&mut stream, 200, "OK", "application/json", "{}");
        return;
    }
    match state.protocol {
        WireProtocol::CodexResponses => serve_codex_responses(&mut stream, state, &path),
        WireProtocol::ChatCompletions => serve_chat_completions(&mut stream, state, &path, &body),
        WireProtocol::AnthropicMessages => serve_anthropic(&mut stream, state, &path),
        WireProtocol::GeminiStream => serve_gemini(&mut stream, state, &path),
    }
}

fn next_turn(state: &State) -> (usize, &Turn) {
    let idx = state.turn.fetch_add(1, Ordering::SeqCst);
    let turn = state.script.get(idx).unwrap_or_else(|| state.script.last().expect("non-empty script"));
    (idx, turn)
}

fn serve_codex_responses(stream: &mut TcpStream, state: &State, path: &str) {
    if !path.contains("responses") {
        write_response(stream, 404, "Not Found", "application/json", r#"{"error":{"message":"expected /responses"}}"#);
        return;
    }
    let (idx, scripted) = next_turn(state);
    let resp_id = format!("resp_{idx}");
    let item_id = format!("item_{idx}");
    let call_id = format!("call_{idx}");
    let mut sse = String::new();
    let created = serde_json::json!({
        "type": "response.created",
        "response": { "id": resp_id, "object": "response", "status": "in_progress", "output": [] }
    });
    sse.push_str(&format!("event: response.created\ndata: {created}\n\n"));

    let output_item = match scripted {
        Turn::Tool { name, arguments } => {
            let args_str = arguments.to_string();
            let added = serde_json::json!({
                "type": "response.output_item.added",
                "output_index": 0,
                "item": { "id": item_id, "type": "function_call", "status": "in_progress", "call_id": call_id, "name": name, "arguments": "" }
            });
            let delta = serde_json::json!({
                "type": "response.function_call_arguments.delta",
                "item_id": item_id, "output_index": 0, "delta": args_str
            });
            let args_done = serde_json::json!({
                "type": "response.function_call_arguments.done",
                "item_id": item_id, "output_index": 0, "arguments": args_str
            });
            let item = serde_json::json!({
                "id": item_id, "type": "function_call", "status": "completed", "call_id": call_id, "name": name, "arguments": args_str
            });
            let done = serde_json::json!({ "type": "response.output_item.done", "output_index": 0, "item": item });
            sse.push_str(&format!("event: response.output_item.added\ndata: {added}\n\n"));
            sse.push_str(&format!("event: response.function_call_arguments.delta\ndata: {delta}\n\n"));
            sse.push_str(&format!("event: response.function_call_arguments.done\ndata: {args_done}\n\n"));
            sse.push_str(&format!("event: response.output_item.done\ndata: {done}\n\n"));
            item
        }
        Turn::Text(text) => {
            let added = serde_json::json!({
                "type": "response.output_item.added",
                "output_index": 0,
                "item": { "id": item_id, "type": "message", "status": "in_progress", "role": "assistant", "content": [] }
            });
            let part_added = serde_json::json!({
                "type": "response.content_part.added",
                "item_id": item_id, "output_index": 0, "content_index": 0,
                "part": { "type": "output_text", "text": "" }
            });
            let delta = serde_json::json!({
                "type": "response.output_text.delta",
                "item_id": item_id, "output_index": 0, "content_index": 0, "delta": text
            });
            let text_done = serde_json::json!({
                "type": "response.output_text.done",
                "item_id": item_id, "output_index": 0, "content_index": 0, "text": text
            });
            let part_done = serde_json::json!({
                "type": "response.content_part.done",
                "item_id": item_id, "output_index": 0, "content_index": 0,
                "part": { "type": "output_text", "text": text }
            });
            let item = serde_json::json!({
                "id": item_id, "type": "message", "status": "completed", "role": "assistant",
                "content": [{ "type": "output_text", "text": text }]
            });
            let done = serde_json::json!({ "type": "response.output_item.done", "output_index": 0, "item": item });
            sse.push_str(&format!("event: response.output_item.added\ndata: {added}\n\n"));
            sse.push_str(&format!("event: response.content_part.added\ndata: {part_added}\n\n"));
            sse.push_str(&format!("event: response.output_text.delta\ndata: {delta}\n\n"));
            sse.push_str(&format!("event: response.output_text.done\ndata: {text_done}\n\n"));
            sse.push_str(&format!("event: response.content_part.done\ndata: {part_done}\n\n"));
            sse.push_str(&format!("event: response.output_item.done\ndata: {done}\n\n"));
            item
        }
    };
    let completed = serde_json::json!({
        "type": "response.completed",
        "response": { "id": resp_id, "object": "response", "status": "completed", "output": [output_item] }
    });
    sse.push_str(&format!("event: response.completed\ndata: {completed}\n\n"));
    write_response(stream, 200, "OK", "text/event-stream; charset=utf-8", &sse);
}

fn serve_chat_completions(stream: &mut TcpStream, state: &State, path: &str, body: &str) {
    if !path.contains("completions") {
        write_response(stream, 404, "Not Found", "application/json", r#"{"error":{"message":"expected /chat/completions"}}"#);
        return;
    }
    if body.contains("Session Title") {
        let sse = concat!(
            "data: {\"id\":\"t\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"scripted\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"tool_calls\":[{\"index\":0,\"id\":\"call_title\",\"type\":\"function\",\"function\":{\"name\":\"session_title\",\"arguments\":\"{\\\"session_title\\\":\\\"Probe Session\\\"}\"}}]},\"finish_reason\":null}]}\n\n",
            "data: {\"id\":\"t\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"scripted\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        write_response(stream, 200, "OK", "text/event-stream; charset=utf-8", sse);
        return;
    }
    let (idx, scripted) = next_turn(state);
    let call_num = idx + 1;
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
    let c1 = serde_json::json!({
        "id": "scripted", "object": "chat.completion.chunk", "created": 1, "model": "scripted",
        "choices": [{ "index": 0, "delta": delta, "finish_reason": null }]
    });
    let c2 = serde_json::json!({
        "id": "scripted", "object": "chat.completion.chunk", "created": 1, "model": "scripted",
        "choices": [{ "index": 0, "delta": {}, "finish_reason": finish }]
    });
    let sse = format!("data: {c1}\n\ndata: {c2}\n\ndata: [DONE]\n\n");
    write_response(stream, 200, "OK", "text/event-stream; charset=utf-8", &sse);
}

fn serve_anthropic(stream: &mut TcpStream, state: &State, path: &str) {
    if !path.contains("messages") {
        write_response(stream, 404, "Not Found", "application/json", r#"{"error":{"message":"expected /v1/messages"}}"#);
        return;
    }
    let (idx, scripted) = next_turn(state);
    let mut sse = String::new();
    let msg_start = serde_json::json!({
        "type": "message_start",
        "message": {
            "id": format!("msg_{idx}"), "type": "message", "role": "assistant",
            "content": [], "model": "claude-haiku-4-5", "stop_reason": null, "stop_sequence": null,
            "usage": { "input_tokens": 10, "output_tokens": 1 }
        }
    });
    sse.push_str(&format!("event: message_start\ndata: {msg_start}\n\n"));
    let stop_reason = match scripted {
        Turn::Tool { name, arguments } => {
            let start = serde_json::json!({
                "type": "content_block_start", "index": 0,
                "content_block": { "type": "tool_use", "id": format!("toolu_{idx}"), "name": name, "input": {} }
            });
            let delta = serde_json::json!({
                "type": "content_block_delta", "index": 0,
                "delta": { "type": "input_json_delta", "partial_json": arguments.to_string() }
            });
            let stop = serde_json::json!({ "type": "content_block_stop", "index": 0 });
            sse.push_str(&format!("event: content_block_start\ndata: {start}\n\n"));
            sse.push_str(&format!("event: content_block_delta\ndata: {delta}\n\n"));
            sse.push_str(&format!("event: content_block_stop\ndata: {stop}\n\n"));
            "tool_use"
        }
        Turn::Text(text) => {
            let start = serde_json::json!({
                "type": "content_block_start", "index": 0,
                "content_block": { "type": "text", "text": "" }
            });
            let delta = serde_json::json!({
                "type": "content_block_delta", "index": 0,
                "delta": { "type": "text_delta", "text": text }
            });
            let stop = serde_json::json!({ "type": "content_block_stop", "index": 0 });
            sse.push_str(&format!("event: content_block_start\ndata: {start}\n\n"));
            sse.push_str(&format!("event: content_block_delta\ndata: {delta}\n\n"));
            sse.push_str(&format!("event: content_block_stop\ndata: {stop}\n\n"));
            "end_turn"
        }
    };
    let msg_delta = serde_json::json!({
        "type": "message_delta",
        "delta": { "stop_reason": stop_reason, "stop_sequence": null },
        "usage": { "output_tokens": 5 }
    });
    sse.push_str(&format!("event: message_delta\ndata: {msg_delta}\n\n"));
    sse.push_str("event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n");
    write_response(stream, 200, "OK", "text/event-stream; charset=utf-8", &sse);
}

fn serve_gemini(stream: &mut TcpStream, state: &State, path: &str) {
    if !path.contains("generateContent") && !path.contains("GenerateContent") {
        write_response(stream, 404, "Not Found", "application/json", r#"{"error":{"message":"expected generateContent"}}"#);
        return;
    }
    let (_idx, scripted) = next_turn(state);
    let part = match scripted {
        Turn::Tool { name, arguments } => serde_json::json!({
            "functionCall": { "name": name, "args": arguments }
        }),
        Turn::Text(text) => serde_json::json!({ "text": text }),
    };
    let payload = serde_json::json!({
        "candidates": [{
            "content": { "role": "model", "parts": [part] },
            "finishReason": "STOP"
        }]
    });
    let sse = format!("data: {payload}\n\n");
    write_response(stream, 200, "OK", "text/event-stream; charset=utf-8", &sse);
}

fn write_response(stream: &mut TcpStream, status: u16, reason: &str, content_type: &str, body: &str) {
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(format!("{head}{body}").as_bytes());
    let _ = stream.flush();
}

fn read_request(stream: &mut TcpStream) -> Option<(String, String, String, String)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4) {
            break at;
        }
        if buf.len() > 2 << 20 {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let first = head.lines().next().unwrap_or_default();
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    let is_chunked = head.lines().any(|l| {
        l.split_once(':')
            .is_some_and(|(name, value)| name.eq_ignore_ascii_case("transfer-encoding") && value.to_ascii_lowercase().contains("chunked"))
    });
    if is_chunked {
        let mut raw = buf[head_end..].to_vec();
        while !raw.windows(5).any(|w| w == b"0\r\n\r\n") && raw.len() < (2 << 20) {
            let Ok(n) = stream.read(&mut chunk) else { break };
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&chunk[..n]);
        }
        return Some((method, path, head, decode_chunked(&raw)));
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
    Some((method, path, head, String::from_utf8_lossy(&body).into_owned()))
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
