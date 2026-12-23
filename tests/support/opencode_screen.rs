use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use expectrl::process::NonBlocking;
use expectrl::{Expect, Session};

#[derive(Clone)]
pub struct MockStep {
    pub tool: &'static str,
    pub args: serde_json::Value,
}

pub struct MockModelServer {
    addr: SocketAddr,
    results: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockModelServer {
    pub fn start(steps: Vec<MockStep>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let addr = listener.local_addr().expect("local_addr");
        let results = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let res_ref = Arc::clone(&results);
        let stop_ref = Arc::clone(&stop);
        let handle = thread::spawn(move || serve_loop(listener, steps, res_ref, stop_ref));
        Self { addr, results, stop, handle: Some(handle) }
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub fn results(&self) -> Vec<String> {
        self.results.lock().expect("lock results").clone()
    }
}

impl Drop for MockModelServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn serve_loop(listener: TcpListener, steps: Vec<MockStep>, results: Arc<Mutex<Vec<String>>>, stop: Arc<AtomicBool>) {
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else {
            continue;
        };
        let steps_clone = steps.clone();
        let results_clone = Arc::clone(&results);
        thread::spawn(move || handle_client(stream, &steps_clone, &results_clone));
    }
}

fn handle_client(mut stream: TcpStream, steps: &[MockStep], results: &Mutex<Vec<String>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let Some((path, body)) = read_http_request(&mut stream) else {
        return;
    };
    if !path.contains("/chat/completions") {
        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found");
        return;
    }
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&body) else {
        let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 8\r\nConnection: close\r\n\r\nbad json");
        return;
    };
    if parsed.get("stream").and_then(serde_json::Value::as_bool) != Some(true) {
        let reply = serde_json::json!({
            "id": "t",
            "object": "chat.completion",
            "choices": [{
                "index": 0,
                "message": { "role": "assistant", "content": "Title" },
                "finish_reason": "stop"
            }]
        })
        .to_string();
        let header =
            format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", reply.len());
        let _ = stream.write_all(header.as_bytes());
        let _ = stream.write_all(reply.as_bytes());
        return;
    }

    let tool_msgs: Vec<String> = parsed
        .get("messages")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter(|m| m.get("role").and_then(serde_json::Value::as_str) == Some("tool"))
        .map(|m| m.get("content").and_then(serde_json::Value::as_str).unwrap_or_default().to_string())
        .collect();
    let idx = tool_msgs.len();
    if idx > 0 {
        let mut locked = results.lock().expect("lock results");
        if locked.len() < idx {
            locked.resize(idx, String::new());
        }
        locked[idx - 1] = tool_msgs[idx - 1].clone();
    }

    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n");
    write_sse_chunks(&mut stream, steps.get(idx), idx);
}

fn write_sse_chunks(stream: &mut TcpStream, step: Option<&MockStep>, idx: usize) {
    let chunks = if let Some(step) = step {
        vec![
            serde_json::json!({
                "id": format!("c_{idx}"),
                "object": "chat.completion.chunk",
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "tool_calls": [{
                            "index": 0,
                            "id": format!("call_{idx}"),
                            "type": "function",
                            "function": { "name": step.tool, "arguments": "" }
                        }]
                    }
                }]
            }),
            serde_json::json!({
                "id": format!("c_{idx}"),
                "object": "chat.completion.chunk",
                "choices": [{
                    "index": 0,
                    "delta": {
                        "tool_calls": [{
                            "index": 0,
                            "function": { "arguments": step.args.to_string() }
                        }]
                    }
                }]
            }),
            serde_json::json!({
                "id": format!("c_{idx}"),
                "object": "chat.completion.chunk",
                "choices": [{ "index": 0, "delta": {}, "finish_reason": "tool_calls" }]
            }),
        ]
    } else {
        vec![
            serde_json::json!({
                "id": "c_done",
                "object": "chat.completion.chunk",
                "choices": [{ "index": 0, "delta": { "role": "assistant", "content": "ALL_DONE" } }]
            }),
            serde_json::json!({
                "id": "c_done",
                "object": "chat.completion.chunk",
                "choices": [{ "index": 0, "delta": {}, "finish_reason": "stop" }]
            }),
        ]
    };
    for chunk in chunks {
        let line = format!("data: {chunk}\n\n");
        let _ = stream.write_all(line.as_bytes());
    }
    let _ = stream.write_all(b"data: [DONE]\n\n");
}

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String)> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let path = head.lines().next()?.split_whitespace().nth(1)?.to_string();
    let mut content_len = None;
    let mut is_chunked = false;
    for line in head.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_ascii_lowercase();
            if key == "content-length" {
                content_len = val.parse::<usize>().ok();
            } else if key == "transfer-encoding" && val.contains("chunked") {
                is_chunked = true;
            }
        }
    }
    let body_start = header_end + 4;
    if is_chunked {
        let mut raw = buf[body_start..].to_vec();
        while !chunked_complete(&raw) {
            let n = stream.read(&mut tmp).ok()?;
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&tmp[..n]);
        }
        return Some((path, decode_chunked(&raw)));
    }
    let needed = content_len.unwrap_or(0);
    while buf.len() < body_start + needed {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let end = (body_start + needed).min(buf.len());
    Some((path, String::from_utf8_lossy(&buf[body_start..end]).into_owned()))
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn chunked_complete(raw: &[u8]) -> bool {
    raw.windows(5).any(|w| w == b"0\r\n\r\n")
}

fn decode_chunked(raw: &[u8]) -> String {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < raw.len() {
        let Some(rel_end) = raw[pos..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let line = String::from_utf8_lossy(&raw[pos..pos + rel_end]);
        let hex = line.split(';').next().unwrap_or("").trim();
        let Ok(len) = usize::from_str_radix(hex, 16) else {
            break;
        };
        pos += rel_end + 2;
        if len == 0 || pos + len > raw.len() {
            break;
        }
        out.extend_from_slice(&raw[pos..pos + len]);
        pos += len + 2;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Clone, Copy)]
enum StringTerm {
    BelOrSt,
    StOnly,
}

enum EscState {
    Normal,
    Esc,
    Csi(Vec<u8>),
    StringSeq(StringTerm, bool),
    IgnoreNext,
}

pub struct TerminalScreen {
    cols: usize,
    rows: usize,
    cells: Vec<Vec<char>>,
    cursor_row: usize,
    cursor_col: usize,
    utf8_buf: Vec<u8>,
    state: EscState,
}

impl TerminalScreen {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self { cols, rows, cells: vec![vec![' '; cols]; rows], cursor_row: 0, cursor_col: 0, utf8_buf: Vec::new(), state: EscState::Normal }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.utf8_buf.extend_from_slice(bytes);
        loop {
            match std::str::from_utf8(&self.utf8_buf) {
                Ok(text) => {
                    let owned = text.to_string();
                    self.utf8_buf.clear();
                    self.feed_str(&owned);
                    break;
                }
                Err(err) => {
                    let valid = err.valid_up_to();
                    if valid > 0 {
                        let owned = String::from_utf8_lossy(&self.utf8_buf[..valid]).into_owned();
                        self.feed_str(&owned);
                    }
                    if let Some(bad_len) = err.error_len() {
                        self.utf8_buf.drain(..valid + bad_len);
                    } else {
                        self.utf8_buf.drain(..valid);
                        break;
                    }
                }
            }
        }
    }

    fn feed_str(&mut self, text: &str) {
        for ch in text.chars() {
            self.step_char(ch);
        }
    }

    fn step_char(&mut self, ch: char) {
        match &mut self.state {
            EscState::Normal => self.handle_normal(ch),
            EscState::Esc => self.handle_esc(ch),
            EscState::IgnoreNext => {
                self.state = EscState::Normal;
            }
            EscState::StringSeq(term, saw_esc) => {
                let allow_bel = matches!(term, StringTerm::BelOrSt);
                if (allow_bel && ch == '\x07') || (*saw_esc && ch == '\\') {
                    self.state = EscState::Normal;
                } else {
                    *saw_esc = ch == '\x1b';
                }
            }
            EscState::Csi(params) => {
                let byte = if ch.is_ascii() { ch as u8 } else { 0 };
                if (0x40..=0x7e).contains(&byte) {
                    let collected = std::mem::take(params);
                    self.state = EscState::Normal;
                    self.apply_csi(&collected, byte);
                } else if byte != 0 {
                    params.push(byte);
                }
            }
        }
    }

    fn handle_normal(&mut self, ch: char) {
        match ch {
            '\x1b' => self.state = EscState::Esc,
            '\r' => self.cursor_col = 0,
            '\n' => self.line_feed(),
            '\x08' => self.cursor_col = self.cursor_col.saturating_sub(1),
            '\t' => {
                let next = ((self.cursor_col / 8) + 1) * 8;
                self.cursor_col = next.min(self.cols.saturating_sub(1));
            }
            c if c.is_control() => {}
            c => {
                if self.cursor_col >= self.cols {
                    self.cursor_col = 0;
                    self.line_feed();
                }
                if self.cursor_row < self.rows && self.cursor_col < self.cols {
                    self.cells[self.cursor_row][self.cursor_col] = c;
                }
                self.cursor_col += 1;
            }
        }
    }

    fn handle_esc(&mut self, ch: char) {
        match ch {
            '[' => self.state = EscState::Csi(Vec::new()),
            ']' => self.state = EscState::StringSeq(StringTerm::BelOrSt, false),
            'P' | '_' | '^' | 'X' => self.state = EscState::StringSeq(StringTerm::StOnly, false),
            '(' | ')' | '*' | '+' => self.state = EscState::IgnoreNext,
            'c' => {
                self.clear_all();
                self.cursor_row = 0;
                self.cursor_col = 0;
                self.state = EscState::Normal;
            }
            'M' => {
                if self.cursor_row == 0 {
                    self.cells.pop();
                    self.cells.insert(0, vec![' '; self.cols]);
                } else {
                    self.cursor_row -= 1;
                }
                self.state = EscState::Normal;
            }
            _ => self.state = EscState::Normal,
        }
    }

    fn line_feed(&mut self) {
        if self.cursor_row + 1 < self.rows {
            self.cursor_row += 1;
        } else {
            self.cells.remove(0);
            self.cells.push(vec![' '; self.cols]);
        }
    }

    fn clear_all(&mut self) {
        for row in &mut self.cells {
            row.fill(' ');
        }
    }

    fn apply_csi(&mut self, raw: &[u8], final_byte: u8) {
        let text = String::from_utf8_lossy(raw);
        let private = text.starts_with('?');
        let cleaned = text.trim_start_matches('?');
        let nums: Vec<usize> = cleaned.split(';').map(|p| p.parse::<usize>().unwrap_or(0)).collect();
        let p0 = nums.first().copied().unwrap_or(0);
        let p1 = nums.get(1).copied().unwrap_or(0);
        match final_byte {
            b'H' | b'f' if !private => {
                self.cursor_row = p0.saturating_sub(1).min(self.rows.saturating_sub(1));
                self.cursor_col = p1.saturating_sub(1).min(self.cols.saturating_sub(1));
            }
            b'A' => self.cursor_row = self.cursor_row.saturating_sub(p0.max(1)),
            b'B' => self.cursor_row = (self.cursor_row + p0.max(1)).min(self.rows.saturating_sub(1)),
            b'C' => self.cursor_col = (self.cursor_col + p0.max(1)).min(self.cols.saturating_sub(1)),
            b'D' => self.cursor_col = self.cursor_col.saturating_sub(p0.max(1)),
            b'G' => self.cursor_col = p0.saturating_sub(1).min(self.cols.saturating_sub(1)),
            b'd' => self.cursor_row = p0.saturating_sub(1).min(self.rows.saturating_sub(1)),
            b'J' => self.erase_display(p0),
            b'K' => self.erase_line(p0),
            b'X' => {
                let count = p0.max(1);
                let end = (self.cursor_col + count).min(self.cols);
                self.cells[self.cursor_row][self.cursor_col..end].fill(' ');
            }
            b'h' if private && matches!(p0, 47 | 1047 | 1049) => {
                self.clear_all();
                self.cursor_row = 0;
                self.cursor_col = 0;
            }
            _ => {}
        }
    }

    fn erase_display(&mut self, mode: usize) {
        match mode {
            0 => {
                self.erase_line(0);
                for row in &mut self.cells[(self.cursor_row + 1)..] {
                    row.fill(' ');
                }
            }
            1 => {
                for row in &mut self.cells[..self.cursor_row] {
                    row.fill(' ');
                }
                self.erase_line(1);
            }
            2 | 3 => self.clear_all(),
            _ => {}
        }
    }

    fn erase_line(&mut self, mode: usize) {
        let col = self.cursor_col.min(self.cols);
        match mode {
            0 => self.cells[self.cursor_row][col..].fill(' '),
            1 => self.cells[self.cursor_row][..col].fill(' '),
            2 => self.cells[self.cursor_row].fill(' '),
            _ => {}
        }
    }

    pub fn render_text(&self) -> String {
        let mut lines: Vec<String> = self.cells.iter().map(|row| row.iter().collect::<String>().trim_end().to_string()).collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines.join("\n")
    }
}

pub struct PtyEnv<'a> {
    pub opencode: &'a Path,
    pub workdir: &'a Path,
    pub home: &'a Path,
    pub xdg_cfg: &'a Path,
    pub base: &'a Path,
    pub path_env: &'a str,
}

pub fn spawn_opencode_pty(env: &PtyEnv<'_>, args: &[&str]) -> expectrl::session::OsSession {
    let mut cmd = Command::new(env.opencode);
    cmd.args(args)
        .current_dir(env.workdir)
        .env_clear()
        .env("HOME", env.home)
        .env("OPENCODE_TEST_HOME", env.home)
        .env("XDG_CONFIG_HOME", env.xdg_cfg)
        .env("XDG_DATA_HOME", env.base.join("data"))
        .env("XDG_STATE_HOME", env.base.join("state"))
        .env("XDG_CACHE_HOME", env.base.join("cache"))
        .env("OPENCODE_DB", env.base.join("data/opencode.db"))
        .env("FAKE_API_KEY", "sk-fake")
        .env("PATH", env.path_env)
        .env("TERM", "xterm-256color")
        .env("LANG", "en_US.UTF-8")
        .env("LC_ALL", "en_US.UTF-8");
    let mut session = Session::spawn(cmd).expect("spawn opencode pty");
    session.get_process_mut().set_window_size(120, 40).expect("set window size");
    session.get_stream_mut().set_blocking(false).expect("set nonblocking");
    session
}

pub fn drain_until<F>(
    session: &mut expectrl::session::OsSession,
    screen: &mut TerminalScreen,
    raw: &mut Vec<u8>,
    timeout: Duration,
    mut pred: F,
) -> bool
where
    F: FnMut(&str) -> bool,
{
    let deadline = Instant::now() + timeout;
    let mut buf = [0u8; 8192];
    loop {
        let mut got_data = false;
        let mut eof = false;
        loop {
            match session.get_stream_mut().read(&mut buf) {
                Ok(0) => {
                    eof = true;
                    break;
                }
                Ok(n) => {
                    got_data = true;
                    raw.extend_from_slice(&buf[..n]);
                    screen.feed(&buf[..n]);
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => {
                    eof = true;
                    break;
                }
            }
        }
        let rendered = screen.render_text();
        if pred(&rendered) {
            return true;
        }
        if eof || Instant::now() >= deadline {
            return false;
        }
        if !got_data {
            thread::sleep(Duration::from_millis(25));
        }
    }
}

pub fn drain_for(session: &mut expectrl::session::OsSession, screen: &mut TerminalScreen, raw: &mut Vec<u8>, duration: Duration) {
    let _ = drain_until(session, screen, raw, duration, |_| false);
}

pub fn finish_pty(mut session: expectrl::session::OsSession) {
    let _ = session.send("\x03");
    thread::sleep(Duration::from_millis(200));
    let _ = session.get_process_mut().exit(true);
}
