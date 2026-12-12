//! The HTTP of the agent bridge: a listener on 127.0.0.1 and a thread per connection, which
//! reads its requests one after the other (keep-alive), each a JSON body POSTed to `/` with the
//! token, hands them to the server's systems (`Call`) and writes back the JSON they reply. The
//! same requests come as calls of tools from an MCP client on `/mcp` (`super::mcp`).
//!
//! Only what a local client sends is read (`fetch`, `curl`): a `Content-Length` body, no
//! chunked one, `Expect: 100-continue` answered.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde_json::Value;
use shared::claude::ThreadId;

use super::api::{error, Request};
use super::mcp::{self, Rpc};

/// The largest head of a request, its first line and headers.
const MAX_HEAD_BYTES: usize = 16 * 1024;
/// The largest body: a build of `MAX_EDIT_CELLS` cells as JSON.
const MAX_BODY_BYTES: usize = 64 * 1024 * 1024;
/// How long a connection may stay silent before it is closed.
const IDLE: Duration = Duration::from_secs(120);
/// How long a request waits for the server's answer: a large build takes seconds.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(300);

/// The path of the MCP endpoint; that of a thread of `/claude` has its id after it, `/mcp/2`.
pub const MCP_PATH: &str = "/mcp";
/// What follows the id of a thread in the path of an inspector, `/mcp/3/inspect`: it has the
/// tools that read, and none that act (`mcp::inspector_tools`).
pub const INSPECTOR_PATH: &str = "/inspect";

/// A request handed to the server's systems, with where to send the answer.
pub struct Call {
    /// The thread of `/claude` that asks; none for an agent the player runs.
    pub thread: Option<ThreadId>,
    pub request: Request,
    pub reply: Reply,
}

/// Where the answer to a call goes: the thread of its connection waits for it.
pub struct Reply(SyncSender<Value>);

impl Reply {
    /// A reply, and the end its connection waits on.
    pub fn new() -> (Self, Receiver<Value>) {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        (Self(tx), rx)
    }

    /// Sends `answer`; nothing when the connection gave up waiting.
    pub fn send(self, answer: Value) {
        let _ = self.0.send(answer);
    }
}

/// The listener of the bridge: it stops when dropped, and the connections it took end at their
/// next request.
pub struct Listener {
    port: u16,
    stop: Arc<AtomicBool>,
}

impl Listener {
    /// Listens on a free port of 127.0.0.1, for requests bearing `token`, handed to `calls`.
    pub fn start(token: String, calls: Sender<Call>) -> io::Result<Self> {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = socket.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        thread::Builder::new()
            .name("agent bridge".into())
            .spawn(move || accept(socket, token, calls, flag))?;
        Ok(Self { port, stop })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // wakes the accept up, which then sees the stop
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
    }
}

fn accept(socket: TcpListener, token: String, calls: Sender<Call>, stop: Arc<AtomicBool>) {
    for stream in socket.incoming() {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = stream else {
            continue;
        };
        let (token, calls, stop) = (token.clone(), calls.clone(), stop.clone());
        let spawned = thread::Builder::new()
            .name("agent connection".into())
            .spawn(move || serve(stream, &token, &calls, &stop));
        if let Err(err) = spawned {
            bevy::log::warn!("Agent bridge: no thread for a connection: {err}");
        }
    }
}

/// The head of a request: what the bridge reads of it.
#[derive(Debug, Default, PartialEq)]
pub struct Head {
    pub method: String,
    pub path: String,
    pub content_length: Option<usize>,
    pub authorization: Option<String>,
    pub chunked: bool,
    pub expect_continue: bool,
    /// Whether the connection closes after the answer: `Connection: close`, or HTTP/1.0.
    pub close: bool,
}

/// Reads the head of a request from its text, the lines before the empty one.
pub fn parse_head(text: &str) -> Result<Head, String> {
    let mut lines = text.split("\r\n").filter(|line| !line.is_empty());
    let first = lines.next().ok_or("no request line")?;
    let mut words = first.split(' ');
    let (Some(method), Some(path), Some(version), None) =
        (words.next(), words.next(), words.next(), words.next())
    else {
        return Err(format!("not a request line: {first}"));
    };
    if !version.starts_with("HTTP/1.") {
        return Err(format!("not HTTP/1: {version}"));
    }
    let mut head = Head {
        method: method.to_string(),
        path: path.to_string(),
        close: version == "HTTP/1.0",
        ..Default::default()
    };
    for line in lines {
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| format!("not a header: {line}"))?;
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => {
                let length = value
                    .parse()
                    .map_err(|_| format!("not a length: {value}"))?;
                head.content_length = Some(length);
            }
            "authorization" => head.authorization = Some(value.to_string()),
            "transfer-encoding" => head.chunked = !value.eq_ignore_ascii_case("identity"),
            "expect" => head.expect_continue = value.eq_ignore_ascii_case("100-continue"),
            "connection" => {
                if value.eq_ignore_ascii_case("close") {
                    head.close = true;
                } else if value.eq_ignore_ascii_case("keep-alive") {
                    head.close = false;
                }
            }
            _ => {}
        }
    }
    Ok(head)
}

/// Reads the head of the next request: none at the end of the connection.
fn read_head(reader: &mut impl BufRead) -> Result<Option<Head>, String> {
    let mut text = String::new();
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).map_err(|err| err.to_string())?;
        if read == 0 {
            return match text.is_empty() {
                true => Ok(None),
                false => Err("the connection ended in a head".to_string()),
            };
        }
        if line == "\r\n" || line == "\n" {
            if text.is_empty() {
                // the empty lines a client may send between two requests
                continue;
            }
            return parse_head(&text).map(Some);
        }
        text.push_str(line.trim_end_matches(['\r', '\n']));
        text.push_str("\r\n");
        if text.len() > MAX_HEAD_BYTES {
            return Err("the head is too large".to_string());
        }
    }
}

/// The status and the answer to the request of `head` with `body`: refused unless it is a POST
/// to `/` or `/mcp` bearing `token`, else the server's answer to it. `Null` is an answer with no
/// body (202, to an MCP notification).
pub fn answer(head: &Head, body: &[u8], token: &str, calls: &Sender<Call>) -> (u16, Value) {
    let path = head.path.as_str();
    let rest = path
        .strip_prefix(MCP_PATH)
        .and_then(|rest| rest.strip_prefix('/'));
    let inspector = rest.is_some_and(|rest| rest.ends_with(INSPECTOR_PATH));
    let thread = rest
        .map(|rest| rest.strip_suffix(INSPECTOR_PATH).unwrap_or(rest))
        .and_then(|id| id.parse::<ThreadId>().ok());
    let is_mcp = path == MCP_PATH || thread.is_some();
    if !is_mcp && path != "/" {
        return (404, error("the bridge answers on / and /mcp only"));
    }
    if head.method != "POST" {
        return (405, error("POST a JSON request"));
    }
    let bearer = head
        .authorization
        .as_deref()
        .and_then(|value| value.strip_prefix("Bearer "));
    if bearer != Some(token) {
        return (401, error("wrong token: read it in agent/session.json"));
    }
    if is_mcp {
        return match mcp::read_as(body, thread, inspector) {
            Rpc::Nothing => (202, Value::Null),
            Rpc::Answer(value) => (200, value),
            Rpc::Call { id, request } => {
                let (_, answer) = ask(calls, thread, request);
                (200, mcp::tool_result(id, &answer))
            }
        };
    }
    match serde_json::from_slice(body) {
        Ok(request) => ask(calls, None, request),
        Err(err) => (400, error(format!("not a request: {err}"))),
    }
}

/// Hands `request` to the server's systems and waits for their answer.
fn ask(calls: &Sender<Call>, thread: Option<ThreadId>, request: Request) -> (u16, Value) {
    let (reply, answer) = Reply::new();
    let call = Call {
        thread,
        request,
        reply,
    };
    if calls.send(call).is_err() {
        return (503, error("the bridge is closed"));
    }
    match answer.recv_timeout(ANSWER_TIMEOUT) {
        Ok(value) => (200, value),
        Err(RecvTimeoutError::Timeout) => (504, error("the server did not answer in time")),
        Err(RecvTimeoutError::Disconnected) => (503, error("the bridge closed")),
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        411 => "Length Required",
        413 => "Payload Too Large",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Error",
    }
}

fn write_answer(
    stream: &mut impl Write,
    status: u16,
    value: &Value,
    close: bool,
) -> io::Result<()> {
    let (body, kind) = match value {
        Value::Null => (String::new(), ""),
        value => (value.to_string(), "Content-Type: application/json\r\n"),
    };
    let connection = if close { "close" } else { "keep-alive" };
    write!(
        stream,
        "HTTP/1.1 {status} {}\r\n{kind}Content-Length: {}\r\nConnection: {connection}\r\n\r\n{body}",
        reason(status),
        body.len()
    )?;
    stream.flush()
}

/// Answers the requests of a connection, one after the other, until it ends, stays silent too
/// long, sends what is not a request, or the bridge stops.
fn serve(stream: TcpStream, token: &str, calls: &Sender<Call>, stop: &AtomicBool) {
    let _ = stream.set_read_timeout(Some(IDLE));
    let _ = stream.set_nodelay(true);
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    loop {
        let head = match read_head(&mut reader) {
            Ok(Some(head)) => head,
            Ok(None) => return,
            Err(why) => {
                let _ = write_answer(&mut writer, 400, &error(why), true);
                return;
            }
        };
        if stop.load(Ordering::SeqCst) {
            let _ = write_answer(&mut writer, 503, &error("the bridge is closed"), true);
            return;
        }
        let refusal = match head.content_length {
            _ if head.chunked => Some((411, "send the body with a Content-Length")),
            Some(length) if length > MAX_BODY_BYTES => Some((413, "the body is too large")),
            _ => None,
        };
        if let Some((status, why)) = refusal {
            let _ = write_answer(&mut writer, status, &error(why), true);
            return;
        }
        if head.expect_continue && writer.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").is_err() {
            return;
        }
        let mut body = vec![0; head.content_length.unwrap_or(0)];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let (status, value) = answer(&head, &body, token, calls);
        if write_answer(&mut writer, status, &value, head.close).is_err() || head.close {
            return;
        }
    }
}
