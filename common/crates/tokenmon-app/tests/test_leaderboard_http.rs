//! The leaderboard's HTTP edges against throwaway local servers: the standings
//! request, the status of a delivered request and the website's nickname
//! handoff listener.

use std::sync::Arc;
use std::time::Duration;

use tokenmon_app::leaderboard::handoff::{HOST, ORIGIN, watch_on};
use tokenmon_app::leaderboard::{Board, deliver, standings_at, supports_history_at};
use tokenmon_core::settings::SettingsFile;
use tokenmon_platform::secrets::{FakeEncryptor, Vault};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const ID: &str = "0123456789abcdef";

/// Serves `response` to every connection, then closes it.
async fn serve(response: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let response = response.clone();
            tokio::spawn(async move {
                let mut seen = Vec::new();
                let mut chunk = [0_u8; 1024];
                while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => seen.extend_from_slice(&chunk[..n]),
                    }
                }
                let _ = socket.write_all(&response).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    format!("http://{addr}/stats")
}

fn http(status: &str, extra: &str, body: &[u8]) -> Vec<u8> {
    let mut out = format!(
        "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    out.extend_from_slice(body);
    out
}

fn standings_body(participants: u64) -> String {
    let rows: Vec<String> = ["tokens", "peak", "days"]
        .iter()
        .map(|m| {
            format!(
                r#"{{"id":"{ID}","metric":"{m}","place":1,"participants":{participants},"below":{}}}"#,
                participants - 1
            )
        })
        .collect();
    format!("[{}]", rows.join(","))
}

/// Only a complete, sane answer for the asked identity becomes standings.
#[tokio::test]
async fn standings_describe_only_a_valid_answer() {
    let ok = serve(http("200 OK", "", standings_body(4).as_bytes())).await;
    let text = standings_at(&ok, ID).await.expect("standings");
    assert_eq!(text.lines().count(), 3);
    assert!(text.contains("#1/4"));

    let alone = serve(http("200 OK", "", standings_body(1).as_bytes())).await;
    assert!(
        standings_at(&alone, ID)
            .await
            .expect("standings")
            .contains('—')
    );

    let unknown = serve(http("200 OK", "", b"[]")).await;
    assert!(standings_at(&unknown, ID).await.is_some());

    for bad in [
        http("500 Internal Server Error", "", b"[]"),
        http("302 Found", "Location: /elsewhere\r\n", b""),
        http("200 OK", "", b"not json"),
        http("200 OK", "", &vec![b' '; 130 * 1024]),
    ] {
        let url = serve(bad).await;
        assert_eq!(standings_at(&url, ID).await, None);
    }
    assert_eq!(standings_at(&ok, "short").await, None);
    assert_eq!(standings_at("http://127.0.0.1:1/stats", ID).await, None);
}

/// A row that cannot be true is not shown as a rank.
#[tokio::test]
async fn standings_reject_impossible_rows() {
    let row = |metric: &str, place: u64, count: u64, below: u64| {
        format!(
            r#"{{"id":"{ID}","metric":"{metric}","place":{place},"participants":{count},"below":{below}}}"#
        )
    };
    let good = |metric: &str| row(metric, 1, 3, 2);
    let impossible = [
        row("tokens", 0, 3, 2),
        row("tokens", 4, 3, 0),
        row("tokens", 2, 3, 2),
        row("tokens", 1, u64::from(u32::MAX) + 1, 0),
    ];
    for bad in impossible {
        let body = format!("[{bad},{},{}]", good("peak"), good("days"));
        let url = serve(http("200 OK", "", body.as_bytes())).await;
        assert_eq!(standings_at(&url, ID).await, None, "{bad}");
    }
    let other = |metric: &str| good(metric).replace(ID, "ffffffffffffffff");
    let crowded = format!(
        "[{},{},{},{},{}]",
        other("tokens"),
        good("tokens"),
        other("peak"),
        good("peak"),
        good("days")
    );
    let url = serve(http("200 OK", "", crowded.as_bytes())).await;
    assert_eq!(
        standings_at(&url, ID)
            .await
            .expect("standings")
            .lines()
            .count(),
        3
    );
    let missing = format!("[{},{}]", good("tokens"), good("peak"));
    let url = serve(http("200 OK", "", missing.as_bytes())).await;
    assert_eq!(standings_at(&url, ID).await, None);
}

/// A delivered request reports its HTTP status, or nothing without a response.
#[tokio::test]
async fn delivery_reports_the_status_or_nothing() {
    let client = reqwest::Client::new();
    let url = serve(http("202 Accepted", "", b"")).await;
    assert_eq!(
        deliver(client.get(&url)).await,
        Some(reqwest::StatusCode::ACCEPTED)
    );
    assert_eq!(deliver(client.get("http://127.0.0.1:1/")).await, None);
}

/// Old history goes up only once the service names the all-time period.
#[tokio::test]
async fn history_support_needs_the_all_time_marker() {
    let client = reqwest::Client::new();
    let yes = serve(http("200 OK", "X-TokenMon-Period: all\r\n", b"[]")).await;
    let wrong = serve(http("200 OK", "X-TokenMon-Period: week\r\n", b"[]")).await;
    let none = serve(http("200 OK", "", b"[]")).await;
    let failing = serve(http(
        "500 Internal Server Error",
        "X-TokenMon-Period: all\r\n",
        b"",
    ))
    .await;
    assert!(supports_history_at(&client, &yes).await);
    for url in [&wrong, &none, &failing, "http://127.0.0.1:1/stats"] {
        assert!(!supports_history_at(&client, url).await, "{url}");
    }
}

async fn exchange(addr: &str, request: &str) -> String {
    for _ in 0..50 {
        if let Ok(mut socket) = TcpStream::connect(addr).await {
            socket.write_all(request.as_bytes()).await.expect("write");
            let mut out = String::new();
            let _ = socket.read_to_string(&mut out).await;
            return out;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    String::new()
}

fn status(response: &str) -> &str {
    response.lines().next().unwrap_or("")
}

/// The listener takes join requests at any time, nickname proposals only while
/// sharing is on, and refuses everything else.
#[tokio::test]
async fn handoff_listener_follows_consent_and_refuses_strangers() {
    let dir = tempfile::tempdir().expect("dir");
    let vault = Arc::new(Vault::new(dir.path(), Arc::new(FakeEncryptor::default())));
    let board = Arc::new(Board::open(vault, Arc::new(SettingsFile::in_memory())));
    let addr = {
        let probe = TcpListener::bind("127.0.0.1:0").await.expect("probe");
        probe.local_addr().expect("addr").to_string()
    };
    let watcher = board.clone();
    let bound = addr.clone();
    let task = tokio::spawn(async move { watch_on(&watcher, &bound).await });

    let preflight =
        format!("OPTIONS /nickname HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\n\r\n");
    let join = format!(
        "POST /join HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nContent-Length: 0\r\n\r\n"
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(status(&exchange(&addr, &preflight).await).contains("403"));
    assert!(status(&exchange(&addr, &join).await).contains("202"));
    let strange_join = join.replace(ORIGIN, "https://evil.example");
    assert!(status(&exchange(&addr, &strange_join).await).contains("403"));
    assert!(!board.status().0, "asking to join is not consent");
    assert!(board.enable(true));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let response = exchange(&addr, &preflight).await;
    assert!(status(&response).contains("204"), "{response}");
    assert!(
        response
            .to_lowercase()
            .contains("access-control-allow-origin")
    );

    let stranger =
        "GET /nickname HTTP/1.1\r\nHost: 127.0.0.1:47292\r\nOrigin: https://evil.example\r\n\r\n";
    assert!(status(&exchange(&addr, stranger).await).contains("403"));
    let wrong_path = format!("OPTIONS /other HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\n\r\n");
    assert!(status(&exchange(&addr, &wrong_path).await).contains("403"));
    let wrong_method =
        format!("GET /nickname HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\n\r\n");
    assert!(status(&exchange(&addr, &wrong_method).await).contains("400"));
    for header in [
        "x-tokenmon-nickname: fern",
        "x-tokenmon-nickname: name=bad name!",
    ] {
        let post = format!(
            "POST /nickname HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\n{header}\r\nContent-Length: 0\r\n\r\n"
        );
        assert!(status(&exchange(&addr, &post).await).contains("400"));
    }

    let delete = format!("DELETE /nickname HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\n\r\n");
    assert!(status(&exchange(&addr, &delete).await).contains("400"));
    let two_names = format!(
        "POST /nickname HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nx-tokenmon-nickname: name=a\r\nx-tokenmon-nickname: name=b\r\nContent-Length: 0\r\n\r\n"
    );
    assert!(status(&exchange(&addr, &two_names).await).contains("400"));
    for headers in [
        format!("Host: {HOST}\r\n"),
        format!("Origin: {ORIGIN}\r\n"),
        format!("Host: 127.0.0.1:1\r\nOrigin: {ORIGIN}\r\n"),
        format!("Host: {HOST}\r\nOrigin: {ORIGIN}\r\nOrigin: {ORIGIN}\r\n"),
        format!("Host: {HOST}\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\n"),
    ] {
        let request = format!("OPTIONS /nickname HTTP/1.1\r\n{headers}\r\n");
        let response = exchange(&addr, &request).await;
        assert!(status(&response).contains("403"), "{headers}: {response}");
    }

    assert!(board.enable(false));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        status(&exchange(&addr, &preflight).await).contains("403"),
        "consent withdrawn"
    );
    assert!(board.enable(true));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(status(&exchange(&addr, &preflight).await).contains("204"));
    task.abort();
}

/// An address that is already taken is retried later instead of crashing.
#[tokio::test(start_paused = true)]
async fn handoff_listener_waits_when_its_address_is_taken() {
    let dir = tempfile::tempdir().expect("dir");
    let vault = Arc::new(Vault::new(dir.path(), Arc::new(FakeEncryptor::default())));
    let board = Arc::new(Board::open(vault, Arc::new(SettingsFile::in_memory())));
    let taken = TcpListener::bind("127.0.0.1:0").await.expect("taken");
    let addr = taken.local_addr().expect("addr").to_string();
    assert!(board.enable(true));
    let watcher = board.clone();
    let task = tokio::spawn(async move { watch_on(&watcher, &addr).await });
    tokio::time::sleep(Duration::from_secs(70)).await;
    assert!(!task.is_finished());
    assert!(board.enable(false));
    task.abort();
}
