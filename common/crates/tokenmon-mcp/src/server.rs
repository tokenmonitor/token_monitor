//! The loopback HTTP transport: MCP streamable HTTP, JSON responses only.
//!
//! The server listens on `127.0.0.1` and nowhere else, at one path
//! ([`MCP_PATH`]). Each request passes [`admit`] before its body is read:
//!
//! 1. `Host` must name the loopback address or `localhost` on the server's
//!    own port, and a present `Origin` must be the same; a web page that
//!    rebinds its DNS name to 127.0.0.1 is refused here (403) before it can
//!    learn anything, even whether the token is right.
//! 2. The path must be [`MCP_PATH`] (404).
//! 3. `Authorization: Bearer <token>` must match, compared in constant time
//!    (401 with `WWW-Authenticate: Bearer`).
//! 4. Only `POST` (405 otherwise: this server opens no SSE stream and keeps
//!    no session to delete), with a JSON content type (415), and a supported
//!    `MCP-Protocol-Version` when the header is sent (400).
//!
//! Bodies over [`MAX_BODY_BYTES`] are refused (413). Connections are capped
//! at [`MAX_CONNECTIONS`] and a client gets [`HEADER_TIMEOUT`] to send its
//! headers.

use std::convert::Infallible;
use std::fmt;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http::header::{AUTHORIZATION, CONTENT_TYPE, HOST, ORIGIN, WWW_AUTHENTICATE};
use http::{HeaderMap, Method, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use thiserror::Error;
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinHandle;

use crate::handler::{McpHandler, Reply, ReportSource, SUPPORTED_PROTOCOL_VERSIONS};

/// The one path the server answers.
pub const MCP_PATH: &str = "/mcp";

/// Largest request body accepted. MCP requests to these tools are a few
/// hundred bytes.
pub const MAX_BODY_BYTES: usize = 64 * 1024;

/// Most connections served at once; further clients wait in the accept
/// queue.
pub const MAX_CONNECTIONS: usize = 16;

/// Time a client has to send its request headers.
pub const HEADER_TIMEOUT: Duration = Duration::from_secs(10);

/// Default port, chosen to be unlikely to clash.
pub const DEFAULT_PORT: u16 = 47_291;

/// Pause after a failed accept, so a persistent failure does not spin.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);

/// Bytes of randomness in a generated token (64 hex characters).
const TOKEN_BYTES: usize = 32;

/// Lowercase hex digits for the generated token.
const HEX: &[u8; 16] = b"0123456789abcdef";

/// Shortest token accepted from storage.
const MIN_TOKEN_CHARS: usize = 32;

/// The bearer token agents send. Its `Debug` form is redacted.
#[derive(Clone, PartialEq, Eq)]
pub struct BearerToken(String);

/// Returned when a stored token is unusable.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TokenError {
    /// The token is shorter than 32 characters or has characters outside
    /// visible ASCII.
    #[error("the MCP token must be at least 32 visible ASCII characters")]
    Malformed,
    /// The operating system's random source failed.
    #[error("the system random source failed")]
    Random,
}

impl BearerToken {
    /// A new random token: 32 bytes from the OS random source, hex encoded.
    pub fn generate() -> Result<Self, TokenError> {
        let mut bytes = [0u8; TOKEN_BYTES];
        getrandom::fill(&mut bytes).map_err(|_| TokenError::Random)?;
        let hex = bytes
            .iter()
            .flat_map(|b| [HEX[usize::from(b >> 4)], HEX[usize::from(b & 0xf)]])
            .map(char::from)
            .collect();
        Ok(Self(hex))
    }

    /// A token read back from storage.
    ///
    /// # Examples
    ///
    /// ```
    /// use tokenmon_mcp::server::BearerToken;
    ///
    /// assert!(BearerToken::parse("short").is_err());
    /// let t = BearerToken::parse(&"a".repeat(64)).unwrap();
    /// assert_eq!(format!("{t:?}"), "BearerToken(<redacted>)");
    /// ```
    pub fn parse(s: &str) -> Result<Self, TokenError> {
        let ok = s.len() >= MIN_TOKEN_CHARS && s.bytes().all(|b| b.is_ascii_graphic());
        ok.then(|| Self(s.to_owned())).ok_or(TokenError::Malformed)
    }

    /// The token text, for Settings (show and copy) and the secure store.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Whether `candidate` is this token, in time independent of where they
    /// differ.
    pub fn matches(&self, candidate: &str) -> bool {
        let (a, b) = (self.0.as_bytes(), candidate.as_bytes());
        let diff = a
            .iter()
            .zip(b)
            .fold(a.len() ^ b.len(), |acc, (x, y)| acc | usize::from(x ^ y));
        diff == 0
    }
}

impl fmt::Debug for BearerToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BearerToken(<redacted>)")
    }
}

/// Why a request was refused before its body was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    /// `Host` or `Origin` is not this server (DNS rebinding guard).
    ForeignHost,
    /// Not [`MCP_PATH`].
    NotFound,
    /// Missing or wrong bearer token.
    Unauthorized,
    /// Not `POST`.
    MethodNotAllowed,
    /// Not a JSON body.
    UnsupportedMediaType,
    /// An `MCP-Protocol-Version` this server does not speak.
    BadProtocolVersion,
    /// The body is over [`MAX_BODY_BYTES`].
    TooLarge,
}

impl Rejection {
    /// The HTTP status sent back.
    pub const fn status(self) -> StatusCode {
        match self {
            Self::ForeignHost => StatusCode::FORBIDDEN,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            Self::UnsupportedMediaType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Self::BadProtocolVersion => StatusCode::BAD_REQUEST,
            Self::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        }
    }
}

/// What a request must match: the server's port and token.
#[derive(Debug, Clone)]
pub struct Policy {
    /// The port the server listens on.
    pub port: u16,
    /// The token agents must send.
    pub token: BearerToken,
}

fn header<'a>(headers: &'a HeaderMap, name: &http::HeaderName) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// Whether `authority` (`host:port`) is this server.
fn is_local_authority(authority: &str, port: u16) -> bool {
    ["127.0.0.1", "localhost"]
        .iter()
        .any(|host| authority.eq_ignore_ascii_case(&format!("{host}:{port}")))
}

fn host_ok(headers: &HeaderMap, port: u16) -> bool {
    let host = header(headers, &HOST).is_some_and(|h| is_local_authority(h, port));
    let origin = match headers.get(ORIGIN) {
        None => true,
        Some(v) => v
            .to_str()
            .ok()
            .and_then(|o| o.strip_prefix("http://"))
            .is_some_and(|a| is_local_authority(a, port)),
    };
    host && origin
}

fn token_ok(headers: &HeaderMap, token: &BearerToken) -> bool {
    header(headers, &AUTHORIZATION)
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| token.matches(t))
}

fn json_content(headers: &HeaderMap) -> bool {
    header(headers, &CONTENT_TYPE)
        .and_then(|v| v.split(';').next())
        .is_some_and(|m| m.trim().eq_ignore_ascii_case("application/json"))
}

fn protocol_ok(headers: &HeaderMap) -> bool {
    match headers.get("mcp-protocol-version") {
        None => true,
        Some(v) => v
            .to_str()
            .is_ok_and(|v| SUPPORTED_PROTOCOL_VERSIONS.contains(&v)),
    }
}

/// Checks a request's method, path and headers, in the order the module
/// docs give.
pub fn admit(
    method: &Method,
    path: &str,
    headers: &HeaderMap,
    policy: &Policy,
) -> Result<(), Rejection> {
    if !host_ok(headers, policy.port) {
        return Err(Rejection::ForeignHost);
    }
    if path != MCP_PATH {
        return Err(Rejection::NotFound);
    }
    if !token_ok(headers, &policy.token) {
        return Err(Rejection::Unauthorized);
    }
    if method != Method::POST {
        return Err(Rejection::MethodNotAllowed);
    }
    if !json_content(headers) {
        return Err(Rejection::UnsupportedMediaType);
    }
    if !protocol_ok(headers) {
        return Err(Rejection::BadProtocolVersion);
    }
    Ok(())
}

fn respond(status: StatusCode, body: Option<String>) -> Response<Full<Bytes>> {
    let builder = Response::builder().status(status);
    let builder = if body.is_some() {
        builder.header(CONTENT_TYPE, "application/json")
    } else {
        builder
    };
    builder
        .body(Full::new(Bytes::from(body.unwrap_or_default())))
        .expect("static status and header values are valid")
}

fn reject(r: Rejection) -> Response<Full<Bytes>> {
    let builder = Response::builder().status(r.status());
    let builder = if r == Rejection::Unauthorized {
        builder.header(WWW_AUTHENTICATE, "Bearer")
    } else {
        builder
    };
    builder
        .body(Full::new(Bytes::new()))
        .expect("static status and header values are valid")
}

/// Serves one request: admit, read at most [`MAX_BODY_BYTES`], handle.
///
/// The accept loop calls this for every request; it takes any body type so
/// it can be driven without a socket.
pub async fn serve_request<S, B>(
    req: Request<B>,
    handler: &McpHandler<S>,
    policy: &Policy,
) -> Response<Full<Bytes>>
where
    S: ReportSource,
    B: hyper::body::Body<Data = Bytes>,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    if let Err(r) = admit(req.method(), req.uri().path(), req.headers(), policy) {
        return reject(r);
    }
    let Ok(body) = Limited::new(req.into_body(), MAX_BODY_BYTES)
        .collect()
        .await
    else {
        return reject(Rejection::TooLarge);
    };
    match handler.handle(&body.to_bytes()) {
        Reply::Accepted => respond(StatusCode::ACCEPTED, None),
        reply @ Reply::Json(_) => respond(StatusCode::OK, reply.body()),
    }
}

/// A running server. Dropping it does not stop it; call
/// [`McpServer::shutdown`].
pub struct McpServer {
    addr: SocketAddr,
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl fmt::Debug for McpServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("McpServer")
            .field("addr", &self.addr)
            .finish_non_exhaustive()
    }
}

impl McpServer {
    /// Binds `127.0.0.1:port` (`0` picks a free port) and starts serving on
    /// the current Tokio runtime.
    ///
    /// # Errors
    ///
    /// The bind error, for example when the port is taken.
    pub async fn start<S: ReportSource + 'static>(
        port: u16,
        token: BearerToken,
        handler: Arc<McpHandler<S>>,
    ) -> std::io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
        let addr = listener.local_addr()?;
        let policy = Arc::new(Policy {
            port: addr.port(),
            token,
        });
        let (stop, stopped) = watch::channel(false);
        let task = tokio::spawn(accept_loop(listener, handler, policy, stopped));
        Ok(Self { addr, stop, task })
    }

    /// The address the server listens on.
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// The URL agents connect to, `http://127.0.0.1:<port>/mcp`.
    pub fn url(&self) -> String {
        format!("http://{}{MCP_PATH}", self.addr)
    }

    /// Stops accepting, closes open connections and waits for the server
    /// task to end.
    pub async fn shutdown(self) {
        // The receiver lives in the accept task; a send error means it ended.
        let _ = self.stop.send(true);
        let _ = self.task.await;
    }
}

async fn accept_loop<S: ReportSource + 'static>(
    listener: TcpListener,
    handler: Arc<McpHandler<S>>,
    policy: Arc<Policy>,
    mut stopped: watch::Receiver<bool>,
) {
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let permit = tokio::select! {
            _ = stopped.changed() => return,
            permit = Arc::clone(&slots).acquire_owned() => permit,
        };
        let Ok(permit) = permit else { return };
        let stream = tokio::select! {
            _ = stopped.changed() => return,
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else {
                    // Out of file descriptors and the like: back off, then retry.
                    tokio::time::sleep(ACCEPT_BACKOFF).await;
                    continue;
                };
                stream
            }
        };
        let (handler, policy, mut stop) =
            (Arc::clone(&handler), Arc::clone(&policy), stopped.clone());
        tokio::spawn(async move {
            let service = service_fn(move |req: Request<Incoming>| {
                let (handler, policy) = (Arc::clone(&handler), Arc::clone(&policy));
                async move { Ok::<_, Infallible>(serve_request(req, &handler, &policy).await) }
            });
            let conn = http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(HEADER_TIMEOUT)
                .serve_connection(TokioIo::new(stream), service);
            let mut conn = std::pin::pin!(conn);
            tokio::select! {
                _ = conn.as_mut() => {}
                _ = stop.changed() => {
                    conn.as_mut().graceful_shutdown();
                    let _ = conn.await;
                }
            }
            drop(permit);
        });
    }
}
