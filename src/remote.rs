//! The assistant over the home network.
//!
//! `insert-pizza mcp` talks to an assistant on the same computer through stdio.
//! This serves the same tools over MCP's Streamable HTTP transport, to reach
//! a cabinet across the room, or on the same machine:
//! one way to connect, wherever the app runs. It stays off until the owner
//! turns it on in Options, and every request must carry the secret code
//! shown there, at the end of the address or as a bearer token. Answers are
//! plain JSON, one request per connection. A browser opening the address
//! gets a page explaining how to connect each AI app.

mod guide;

use crate::mcp::Server;
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub const PORT: u16 = 8477;
/// Kept apart from the settings database, so a saved setup never carries
/// the code to another cabinet.
const FILE: &str = "assistant-access";
/// No 0/O, 1/I/L: easy to read on a TV and to type.
const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
const CODE_LENGTH: usize = 8;
const MAX_HEAD: u64 = 16 * 1024;
const MAX_BODY: usize = 4 << 20;
const JSON: &str = "application/json";
/// Each request must arrive whole within READ_TIME, and its answer leave
/// within WRITE_TIME, however slowly the other side sends or reads.
const READ_TIME: Duration = Duration::from_secs(10);
const WRITE_TIME: Duration = Duration::from_secs(30);
/// Connections served at once; more are closed straight away, so a slow
/// device cannot hold the assistant up for the others.
const MAX_CONNECTIONS: usize = 8;

/// Whether network access is on, and its secret code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Access {
    pub on: bool,
    pub code: String,
}

impl Access {
    pub fn load(data: &Path) -> Access {
        let text = fs::read_to_string(data.join(FILE)).unwrap_or_default();
        let mut words = text.split_whitespace();
        let on = words.next() == Some("on");
        let code = words.next().filter(|code| valid(code)).map_or_else(new_code, str::to_owned);
        Access { on, code }
    }

    pub fn save(&self, data: &Path) -> Result<()> {
        let path = data.join(FILE);
        crate::guard::write_atomic(&path, format!("{} {}\n", if self.on { "on" } else { "off" }, self.code).as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }
}

fn valid(code: &str) -> bool {
    code.len() == CODE_LENGTH && code.bytes().all(|byte| ALPHABET.contains(&byte))
}

pub fn new_code() -> String {
    let mut bytes = [0u8; CODE_LENGTH];
    let random = fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes));
    if random.is_err() {
        // No /dev/urandom (Windows): the clock, mixed by a hasher whose keys
        // the standard library draws from the system's random source.
        let clock = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x9e37_79b9_7f4a_7c15, |time| time.as_nanos() as u64)
            ^ u64::from(std::process::id()) << 32;
        let mut seed = {
            use std::hash::{BuildHasher, Hasher};
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_u64(clock);
            hasher.finish() | 1
        };
        for byte in &mut bytes {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *byte = seed as u8;
        }
    }
    bytes.iter().map(|byte| ALPHABET[*byte as usize % ALPHABET.len()] as char).collect()
}

/// This machine's address on the home network, or 127.0.0.1 when there is
/// none. Connecting a UDP socket only picks a route: nothing is sent.
pub fn address() -> String {
    UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|socket| {
            socket.connect(("192.0.2.1", 9))?;
            socket.local_addr()
        })
        .ok()
        .map(|local| local.ip())
        .filter(|ip| !ip.is_unspecified() && !ip.is_loopback())
        .map_or_else(|| "127.0.0.1".to_owned(), |ip| ip.to_string())
}

pub fn url(address: &str, code: &str) -> String {
    format!("http://{address}:{PORT}/{code}")
}

/// The running server; dropping it stops it.
pub struct Remote {
    stop: Arc<AtomicBool>,
}

impl Remote {
    pub fn start(data: &Path, mame: &Path, code: &str) -> Result<Remote> {
        // A server stopped a moment ago may still hold the port.
        let mut tries = 0;
        let listener = loop {
            match TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT)) {
                Ok(listener) => break listener,
                Err(_) if tries < 12 => {
                    tries += 1;
                    thread::sleep(Duration::from_millis(100));
                }
                Err(error) => return Err(error).with_context(|| format!("port {PORT} is busy")),
            }
        };
        // The selector already checked this MAME when it started.
        let server = Server::open(data.to_owned(), mame.to_owned(), true)?;
        Remote::serve(listener, server, code)
    }

    fn serve(listener: TcpListener, mut server: Server, code: &str) -> Result<Remote> {
        server.over_network();
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let code: Arc<str> = code.into();
        let server = Arc::new(Mutex::new(server));
        let busy = Arc::new(AtomicUsize::new(0));
        thread::Builder::new().name("assistant".into()).spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if busy.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                            busy.fetch_sub(1, Ordering::SeqCst);
                            continue;
                        }
                        let (server, code, done) = (Arc::clone(&server), Arc::clone(&code), Arc::clone(&busy));
                        let started = thread::Builder::new().name("assistant-request".into()).spawn(move || {
                            let _ = answer(&server, stream, &code);
                            done.fetch_sub(1, Ordering::SeqCst);
                        });
                        if started.is_err() {
                            busy.fetch_sub(1, Ordering::SeqCst);
                        }
                    }
                    Err(_) => thread::sleep(Duration::from_millis(80)),
                }
            }
        })?;
        Ok(Remote { stop })
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Request {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }
}

struct Response {
    status: &'static str,
    kind: &'static str,
    body: String,
    allow: bool,
}

/// A connection that gives up when its time is over, however the other side
/// trickles its bytes: each read or write only gets the time that is left.
struct Timed {
    stream: TcpStream,
    until: Instant,
}

impl Timed {
    fn left(&self) -> std::io::Result<Duration> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "too slow"));
        }
        Ok(left)
    }
}

impl Read for Timed {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.stream.set_read_timeout(Some(self.left()?))?;
        self.stream.read(buffer)
    }
}

impl Write for Timed {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.stream.set_write_timeout(Some(self.left()?))?;
        self.stream.write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.stream.flush()
    }
}

fn answer(server: &Mutex<Server>, stream: TcpStream, code: &str) -> Result<()> {
    stream.set_nonblocking(false)?;
    let mut reader = BufReader::new(Timed { stream: stream.try_clone()?, until: Instant::now() + READ_TIME });
    // The code is checked on the request line and headers: a body is only
    // read for a request that carries it.
    let response = match read_head(&mut reader) {
        Ok(mut request) => {
            let allowed = given_code(&request).is_some_and(|given| same_code(given, code));
            match if allowed { read_body(&mut reader, &mut request) } else { Ok(()) } {
                Ok(()) => route(server, &request, code),
                Err(error) => failure("400 Bad Request", &error.to_string()),
            }
        }
        Err(error) => failure("400 Bad Request", &error.to_string()),
    };
    let mut stream = Timed { stream, until: Instant::now() + WRITE_TIME };
    let mut head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n",
        response.status,
        response.kind,
        response.body.len()
    );
    if response.allow {
        head.push_str("Allow: POST\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(response.body.as_bytes())?;
    stream.flush()?;
    Ok(())
}

#[cfg(test)]
fn read_request(reader: &mut impl BufRead) -> Result<Request> {
    let mut request = read_head(reader)?;
    read_body(reader, &mut request)?;
    Ok(request)
}

/// The request line and headers, without the body.
fn read_head(reader: &mut impl BufRead) -> Result<Request> {
    let (method, target, headers) = {
        let mut head = reader.by_ref().take(MAX_HEAD);
        let mut line = String::new();
        head.read_line(&mut line)?;
        let mut parts = line.split_whitespace();
        let method = parts.next().context("empty request")?.to_owned();
        let target = parts.next().context("no address in the request")?.to_owned();
        let mut headers = Vec::new();
        loop {
            line.clear();
            if head.read_line(&mut line)? == 0 {
                bail!("request headers cut short");
            }
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
            }
        }
        (method, target, headers)
    };
    Ok(Request {
        method,
        target,
        headers,
        body: Vec::new(),
    })
}

fn read_body(reader: &mut impl BufRead, request: &mut Request) -> Result<()> {
    let length: usize = request.header("content-length").and_then(|value| value.parse().ok()).unwrap_or(0);
    ensure!(length <= MAX_BODY, "request too large");
    request.body = vec![0; length];
    reader.read_exact(&mut request.body)?;
    Ok(())
}

/// The secret code a request carries: at the end of the address, or as a
/// bearer token for /mcp.
fn given_code(request: &Request) -> Option<&str> {
    match request.target.split('?').next().unwrap_or_default().trim_matches('/') {
        "mcp" | "" => request
            .header("authorization")
            .and_then(|value| value.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .map(|(_, token)| token.trim()),
        other => Some(other),
    }
}

fn route(server: &Mutex<Server>, request: &Request, code: &str) -> Response {
    // Web pages send an Origin: none may drive the cabinet from a browser.
    if request.header("origin").is_some() {
        return failure("403 Forbidden", "Browsers may not use this server.");
    }
    if !given_code(request).is_some_and(|given| same_code(given, code)) {
        // Slow down anyone guessing codes.
        thread::sleep(Duration::from_millis(300));
        return failure(
            "401 Unauthorized",
            "Wrong or missing secret code: copy the address shown in Options > AI ASSISTANT on the arcade.",
        );
    }
    let browser = request.header("accept").is_some_and(|accept| accept.contains("text/html"));
    if request.method == "GET" && browser {
        let french = request
            .header("accept-language")
            .is_some_and(|languages| languages.trim_start().to_ascii_lowercase().starts_with("fr"));
        return Response {
            status: "200 OK",
            kind: "text/html; charset=utf-8",
            body: guide::page(&url(&address(), code), french),
            allow: false,
        };
    }
    if request.method != "POST" {
        return Response {
            allow: true,
            ..failure("405 Method Not Allowed", "Send MCP messages with POST.")
        };
    }
    // One request at a time reaches the tools (they share the database).
    let reply = server.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).reply(&String::from_utf8_lossy(&request.body));
    match reply {
        Some(reply) => Response {
            status: "200 OK",
            kind: JSON,
            body: reply.to_string(),
            allow: false,
        },
        None => Response {
            status: "202 Accepted",
            kind: JSON,
            body: String::new(),
            allow: false,
        },
    }
}

fn failure(status: &'static str, message: &str) -> Response {
    Response {
        status,
        kind: JSON,
        body: serde_json::json!({ "error": message }).to_string(),
        allow: false,
    }
}

/// Codes are compared without case or dashes: "k7rm-2qxp" is "K7RM2QXP".
fn same_code(given: &str, code: &str) -> bool {
    let given: String = given.chars().filter(|c| *c != '-').map(|c| c.to_ascii_uppercase()).collect();
    // Same work whatever the first wrong letter, so timing tells nothing.
    given.len() == code.len() && given.bytes().zip(code.bytes()).fold(0u8, |wrong, (a, b)| wrong | (a ^ b)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_readable_and_checked_loosely() {
        let code = new_code();
        assert!(valid(&code), "{code}");
        assert_ne!(code, new_code());
        assert!(same_code(&code.to_lowercase(), &code));
        assert!(same_code(&format!("{}-{}", &code[..4], &code[4..]), &code));
        assert!(!same_code("", &code));
        assert!(!same_code(&code[..7], &code));
    }

    #[test]
    fn answers_mcp_only_with_the_code() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let server = Mutex::new(Server::open(folder.path().to_owned(), "mame".into(), true)?);
        let code = "K7RM2QXP";
        let request = |method: &str, target: &str, headers: &[(&str, &str)], body: &str| Request {
            method: method.into(),
            target: target.into(),
            headers: headers.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect(),
            body: body.as_bytes().to_vec(),
        };
        let hello = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#;
        let ok = route(&server, &request("POST", "/k7rm-2qxp", &[], hello), code);
        assert_eq!(ok.status, "200 OK");
        assert!(ok.body.contains("2025-06-18"), "{}", ok.body);
        let bearer = route(&server, &request("POST", "/mcp", &[("authorization", "Bearer K7RM2QXP")], hello), code);
        assert_eq!(bearer.status, "200 OK");
        let note = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        assert_eq!(route(&server, &request("POST", "/K7RM2QXP", &[], note), code).status, "202 Accepted");
        assert_eq!(route(&server, &request("GET", "/K7RM2QXP", &[], ""), code).status, "405 Method Not Allowed");
        let browser = route(&server, &request("GET", "/K7RM2QXP", &[("accept", "text/html"), ("accept-language", "fr-FR,fr")], ""), code);
        assert_eq!((browser.status, browser.kind), ("200 OK", "text/html; charset=utf-8"));
        assert!(browser.body.contains("claude mcp add -s user -t http arcade http://") && browser.body.contains("/K7RM2QXP"));
        assert!(browser.body.contains("Branche ton IA"));
        let stranger = route(&server, &request("GET", "/WRONG234", &[("accept", "text/html")], ""), code);
        assert_eq!(stranger.status, "401 Unauthorized");
        assert_eq!(route(&server, &request("POST", "/WRONG234", &[], hello), code).status, "401 Unauthorized");
        assert_eq!(route(&server, &request("POST", "/mcp", &[], hello), code).status, "401 Unauthorized");
        let page = request("POST", "/K7RM2QXP", &[("origin", "http://evil.example")], hello);
        assert_eq!(route(&server, &page, code).status, "403 Forbidden");
        Ok(())
    }

    #[test]
    fn reads_a_request_from_the_wire() -> Result<()> {
        let wire = "POST /K7RM2QXP HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\n\r\n{}";
        let request = read_request(&mut BufReader::new(wire.as_bytes()))?;
        assert_eq!((request.method.as_str(), request.target.as_str()), ("POST", "/K7RM2QXP"));
        assert_eq!(request.body, b"{}");
        Ok(())
    }

    #[test]
    fn serves_over_a_real_socket() -> Result<()> {
        // Loopback only: no firewall question on a Mac.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let folder = tempfile::tempdir()?;
        let remote = Remote::serve(listener, Server::open(folder.path().to_owned(), "mame".into(), true)?, "K7RM2QXP")?;
        let call = |body: &str| -> Result<String> {
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
            write!(stream, "POST /K7RM2QXP HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len())?;
            let mut reply = String::new();
            stream.read_to_string(&mut reply)?;
            Ok(reply)
        };
        let reply = call(r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"status","arguments":{}}}"#)?;
        assert!(reply.starts_with("HTTP/1.1 200 OK"), "{reply}");
        assert!(reply.contains(r#""id":7"#), "{reply}");
        drop(remote);
        Ok(())
    }

    #[test]
    fn a_slow_or_wrong_client_holds_nobody_up() -> Result<()> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let folder = tempfile::tempdir()?;
        let remote = Remote::serve(listener, Server::open(folder.path().to_owned(), "mame".into(), true)?, "K7RM2QXP")?;
        // A client that starts a request and then sends nothing more.
        let mut slow = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
        write!(slow, "POST /K7RM2QXP HTTP/1.1\r\nHost: x\r\n")?;
        // A stranger announcing a huge body is turned away without it.
        let started = Instant::now();
        let mut stranger = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
        write!(stranger, "POST /WRONG234 HTTP/1.1\r\nHost: x\r\nContent-Length: 4000000\r\n\r\n")?;
        let mut reply = String::new();
        stranger.read_to_string(&mut reply)?;
        assert!(reply.starts_with("HTTP/1.1 401"), "{reply}");
        // The owner's assistant is answered at once.
        let body = r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"status","arguments":{}}}"#;
        let mut owner = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
        write!(owner, "POST /K7RM2QXP HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}", body.len())?;
        let mut reply = String::new();
        owner.read_to_string(&mut reply)?;
        assert!(reply.starts_with("HTTP/1.1 200 OK"), "{reply}");
        assert!(started.elapsed() < READ_TIME / 2, "{:?}", started.elapsed());
        drop(slow);
        drop(remote);
        Ok(())
    }

    #[test]
    fn access_is_kept_on_disk() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let fresh = Access::load(folder.path());
        assert!(!fresh.on);
        let on = Access { on: true, ..fresh };
        on.save(folder.path())?;
        assert_eq!(Access::load(folder.path()), on);
        Ok(())
    }
}
