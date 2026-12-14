//! The transport over a real loopback socket.

mod common;

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use common::{FakeSource, sample};
use http::{Request, StatusCode};
use http_body_util::{BodyExt, Full};
use serde_json::{Value, json};
use tokenmon_mcp::handler::McpHandler;
use tokenmon_mcp::server::{BearerToken, MAX_BODY_BYTES, McpServer, Policy, serve_request};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn token() -> BearerToken {
    BearerToken::parse(&"k".repeat(64)).expect("a valid token")
}

fn handler() -> Arc<McpHandler<FakeSource>> {
    Arc::new(McpHandler::new(FakeSource(sample()), "1.16.0"))
}

async fn start() -> McpServer {
    McpServer::start(0, token(), handler())
        .await
        .expect("bind a free loopback port")
}

/// Sends a raw HTTP/1.1 request and returns (status, headers text, body).
async fn raw(server: &McpServer, head: &str, body: &str) -> (u16, String, String) {
    let mut s = TcpStream::connect(server.local_addr())
        .await
        .expect("connect");
    let req = format!(
        "{head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.expect("write");
    let mut out = String::new();
    s.read_to_string(&mut out).await.expect("read");
    let (headers, body) = out.split_once("\r\n\r\n").expect("a response head");
    let status = headers[9..12].parse().expect("a status code");
    (status, headers.to_owned(), body.to_owned())
}

/// A well-formed authorized POST of `body`.
async fn post(server: &McpServer, body: &str) -> (u16, String, String) {
    let port = server.local_addr().port();
    let head = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json",
        "k".repeat(64)
    );
    raw(server, &head, body).await
}

/// The server listens on loopback only and reports its URL.
#[tokio::test]
async fn it_listens_on_loopback() {
    let server = start().await;
    assert!(server.local_addr().ip().is_loopback());
    assert_eq!(
        server.url(),
        format!("http://127.0.0.1:{}/mcp", server.local_addr().port())
    );
    assert!(format!("{server:?}").contains("127.0.0.1"));
    server.shutdown().await;
}

/// A tools/call over HTTP returns the JSON-RPC response as application/json.
#[tokio::test]
async fn a_request_gets_a_json_response() {
    let server = start().await;
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "best_provider" } });
    let (status, headers, body) = post(&server, &body.to_string()).await;
    assert_eq!(status, 200);
    assert!(
        headers
            .to_ascii_lowercase()
            .contains("content-type: application/json")
    );
    let v: Value = serde_json::from_str(&body).expect("JSON body");
    assert_eq!(
        v["result"]["structuredContent"]["ranking"][0]["provider"],
        "chatgpt"
    );
    server.shutdown().await;
}

/// A notification is accepted with 202 and no body.
#[tokio::test]
async fn a_notification_is_accepted() {
    let server = start().await;
    let (status, _, body) = post(
        &server,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    )
    .await;
    assert_eq!(status, 202);
    assert_eq!(body, "");
    server.shutdown().await;
}

/// A missing token gets 401 with a Bearer challenge.
#[tokio::test]
async fn a_missing_token_is_challenged() {
    let server = start().await;
    let port = server.local_addr().port();
    let head =
        format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json");
    let (status, headers, _) = raw(&server, &head, "{}").await;
    assert_eq!(status, 401);
    assert!(
        headers
            .to_ascii_lowercase()
            .contains("www-authenticate: bearer")
    );
    server.shutdown().await;
}

/// A rebinding page's Host is refused with 403.
#[tokio::test]
async fn a_foreign_host_is_forbidden() {
    let server = start().await;
    let head = format!(
        "POST /mcp HTTP/1.1\r\nHost: evil.example\r\nAuthorization: Bearer {}\r\nContent-Type: application/json",
        "k".repeat(64)
    );
    let (status, _, _) = raw(&server, &head, "{}").await;
    assert_eq!(status, 403);
    server.shutdown().await;
}

/// A body over the limit is refused with 413.
#[tokio::test]
async fn an_oversized_body_is_refused() {
    let server = start().await;
    let big = format!("\"{}\"", "x".repeat(MAX_BODY_BYTES));
    let (status, _, _) = post(&server, &big).await;
    assert_eq!(status, 413);
    server.shutdown().await;
}

/// A body exactly at the limit is read and handled.
#[tokio::test]
async fn a_body_at_the_limit_is_handled() {
    let server = start().await;
    let padding = MAX_BODY_BYTES - r#"{"jsonrpc":"2.0","id":1,"method":"ping","x":""}"#.len();
    let body = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"ping","x":"{}"}}"#,
        "x".repeat(padding)
    );
    assert_eq!(body.len(), MAX_BODY_BYTES);
    let (status, _, out) = post(&server, &body).await;
    assert_eq!(status, 200);
    assert!(out.contains("\"result\":{}"));
    server.shutdown().await;
}

/// Shutdown stops accepting: a new connection is refused or closed unanswered.
#[tokio::test]
async fn shutdown_stops_the_server() {
    let server = start().await;
    let addr = server.local_addr();
    server.shutdown().await;
    match TcpStream::connect(addr).await {
        Err(_) => {}
        Ok(mut s) => {
            let _ = s.write_all(b"POST /mcp HTTP/1.1\r\n\r\n").await;
            let mut buf = Vec::new();
            let read = tokio::time::timeout(Duration::from_secs(2), s.read_to_end(&mut buf)).await;
            assert!(
                matches!(read, Ok(Ok(0) | Err(_))),
                "no answer after shutdown"
            );
        }
    }
}

/// Shutdown also closes a keep-alive connection that is open and idle.
#[tokio::test]
async fn shutdown_closes_open_connections() {
    let server = start().await;
    let mut idle = TcpStream::connect(server.local_addr())
        .await
        .expect("connect");
    tokio::time::sleep(Duration::from_millis(50)).await;
    tokio::time::timeout(Duration::from_secs(5), server.shutdown())
        .await
        .expect("shutdown does not hang on an idle connection");
    let mut buf = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(2), idle.read_to_end(&mut buf)).await;
    assert!(matches!(read, Ok(Ok(0) | Err(_))));
}

/// A taken port is a bind error.
#[tokio::test]
async fn a_taken_port_fails_to_bind() {
    let server = start().await;
    let err = McpServer::start(server.local_addr().port(), token(), handler()).await;
    assert!(err.is_err());
    server.shutdown().await;
}

/// The request function works on any body: it admits, reads and handles.
#[tokio::test]
async fn serve_request_works_without_a_socket() {
    let policy = Policy {
        port: 1234,
        token: token(),
    };
    let req = Request::post("/mcp")
        .header("host", "localhost:1234")
        .header("authorization", format!("Bearer {}", "k".repeat(64)))
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from_static(
            br#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
        )))
        .expect("a request");
    let res = serve_request(req, &handler(), &policy).await;
    assert_eq!(res.status(), StatusCode::OK);
    let body = res.into_body().collect().await.expect("body").to_bytes();
    assert_eq!(&body[..], br#"{"id":2,"jsonrpc":"2.0","result":{}}"#);
}
