//! A blocking test client that speaks the hub protocol over WebSocket.

use std::io::ErrorKind;
use std::net::TcpStream;
use std::time::{Duration, Instant};

use floorlight_protocol::{ClientMsg, PROTOCOL_VERSION, ServerMsg, decode, encode};
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use tungstenite::{Message, WebSocket};

/// How long [`MockHubClient::recv`] waits by default.
pub const RECV_TIMEOUT: Duration = Duration::from_secs(5);

/// Why no message arrived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecvError {
    Timeout,
    /// The hub closed the connection (or it broke).
    Closed,
    /// The hub sent something that is not a protocol message.
    Garbage(String),
}

/// A connected test client.
pub struct MockHubClient {
    ws: WebSocket<TcpStream>,
}

impl MockHubClient {
    /// Connects to `ws://host:port/ws`, with `Authorization: Bearer <token>` if given.
    pub fn connect(url: &str, token: Option<&str>) -> Result<Self, String> {
        Self::connect_with(url, token, &[])
    }

    /// [`connect`](Self::connect) with extra request headers (a proxy's `X-Forwarded-*`).
    pub fn connect_with(
        url: &str,
        token: Option<&str>,
        headers: &[(&'static str, &str)],
    ) -> Result<Self, String> {
        let mut req = url.into_client_request().map_err(|e| e.to_string())?;
        for (k, v) in headers {
            let v = HeaderValue::from_str(v).map_err(|e| e.to_string())?;
            req.headers_mut().insert(*k, v);
        }
        if let Some(t) = token {
            let v = HeaderValue::from_str(&format!("Bearer {t}")).map_err(|e| e.to_string())?;
            req.headers_mut().insert("authorization", v);
        }
        let host = req.uri().host().ok_or("no host")?.to_string();
        let port = req.uri().port_u16().unwrap_or(80);
        let stream = TcpStream::connect((host.as_str(), port)).map_err(|e| e.to_string())?;
        stream.set_nodelay(true).map_err(|e| e.to_string())?;
        // the handshake gets the full timeout (slow CI runners); reads poll afterwards
        stream
            .set_read_timeout(Some(RECV_TIMEOUT))
            .map_err(|e| e.to_string())?;
        let (ws, _) = tungstenite::client::client(req, stream).map_err(|e| e.to_string())?;
        ws.get_ref()
            .set_read_timeout(Some(Duration::from_millis(50)))
            .map_err(|e| e.to_string())?;
        Ok(Self { ws })
    }

    /// Connects and sends `Hello` with the current protocol version.
    pub fn connect_hello(url: &str, token: Option<&str>) -> Result<Self, String> {
        let mut c = Self::connect(url, token)?;
        c.send(&ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        })?;
        Ok(c)
    }

    pub fn send(&mut self, msg: &ClientMsg) -> Result<(), String> {
        self.send_raw(encode(msg))
    }

    /// Sends raw bytes as one binary frame.
    pub fn send_raw(&mut self, bytes: Vec<u8>) -> Result<(), String> {
        self.ws
            .send(Message::Binary(bytes.into()))
            .map_err(|e| e.to_string())
    }

    /// The next protocol message, waiting up to [`RECV_TIMEOUT`].
    pub fn recv(&mut self) -> Result<ServerMsg, RecvError> {
        self.recv_timeout(RECV_TIMEOUT)
    }

    pub fn recv_timeout(&mut self, timeout: Duration) -> Result<ServerMsg, RecvError> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.ws.read() {
                Ok(Message::Binary(b)) => {
                    return decode(&b).map_err(|e| RecvError::Garbage(e.to_string()));
                }
                Ok(Message::Close(_)) => return Err(RecvError::Closed),
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                {
                    if Instant::now() >= deadline {
                        return Err(RecvError::Timeout);
                    }
                }
                Err(_) => return Err(RecvError::Closed),
            }
        }
    }

    /// Receives until `pred` matches, dropping everything before it.
    pub fn recv_until(
        &mut self,
        mut pred: impl FnMut(&ServerMsg) -> bool,
    ) -> Result<ServerMsg, RecvError> {
        let deadline = Instant::now() + RECV_TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let m = self.recv_timeout(left)?;
            if pred(&m) {
                return Ok(m);
            }
        }
    }

    /// Everything that arrives within `window`.
    pub fn drain_for(&mut self, window: Duration) -> Vec<ServerMsg> {
        let deadline = Instant::now() + window;
        let mut out = Vec::new();
        while let Ok(m) = self.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            out.push(m);
        }
        out
    }

    /// `true` once the hub has closed this connection (waits up to [`RECV_TIMEOUT`]).
    pub fn wait_closed(&mut self) -> bool {
        let deadline = Instant::now() + RECV_TIMEOUT;
        loop {
            match self.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Err(RecvError::Closed) => return true,
                Err(RecvError::Timeout) => return false,
                Ok(_) | Err(RecvError::Garbage(_)) => {}
            }
        }
    }
}

/// A minimal blocking HTTP/1.1 request (`Connection: close`). Returns the status and body.
pub fn http(
    addr: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Result<(u16, Vec<u8>), String> {
    use std::io::{Read, Write};
    let mut s = TcpStream::connect(addr).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(RECV_TIMEOUT))
        .map_err(|e| e.to_string())?;
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    s.write_all(head.as_bytes()).map_err(|e| e.to_string())?;
    s.write_all(body).map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("no HTTP header end")?;
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or("no HTTP status")?;
    let mut body = raw[split + 4..].to_vec();
    if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        body = dechunk(&body);
    }
    Ok((status, body))
}

fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(eol) = b.windows(2).position(|w| w == b"\r\n") {
        let n = usize::from_str_radix(String::from_utf8_lossy(&b[..eol]).trim(), 16).unwrap_or(0);
        if n == 0 {
            break;
        }
        let start = eol + 2;
        out.extend_from_slice(&b[start..(start + n).min(b.len())]);
        b = &b[(start + n + 2).min(b.len())..];
    }
    out
}

/// `POST /pair` with a postcard body, as a native client does.
pub fn pair(
    addr: &str,
    req: &floorlight_protocol::PairRequest,
) -> Result<floorlight_protocol::PairResponse, (u16, String)> {
    let (status, body) = http(addr, "POST", "/pair", &[], &encode(req)).map_err(|e| (0, e))?;
    if status != 200 {
        return Err((status, String::from_utf8_lossy(&body).into_owned()));
    }
    decode(&body).map_err(|e| (status, e.to_string()))
}
