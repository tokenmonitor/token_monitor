//! Browser requests are proposals only. Consent changes drop the socket and all
//! pending work. Neither the key nor the signed payload goes back to the browser.
use super::{Board, Consent, Duration, KeyPair, profile_post, valid_name};
use http_body_util::Empty;
use hyper::{
    Method, Request, Response, StatusCode, body::Bytes, server::conn::http1, service::service_fn,
};
use hyper_util::rt::TokioIo;
use std::convert::Infallible;
use tokio::{net::TcpListener, time::timeout};

/// The loopback address the website talks to, and the `Host` it must send.
pub const HOST: &str = "127.0.0.1:47292";
/// The only origin allowed to propose a nickname.
pub const ORIGIN: &str = "https://tokenmon.xyz";

pub(super) async fn watch(board: &Board) {
    watch_on(board, HOST).await;
}

/// Answer nickname proposals on `addr` while sharing is on. The browser still
/// has to name [`HOST`] in its `Host` header, whatever address is bound.
pub async fn watch_on(board: &Board, addr: &str) {
    let mut rx = board.changes.subscribe();
    loop {
        let current = rx.borrow_and_update().clone();
        if let Some(consent) = current {
            tokio::select! {
                biased;
                _=rx.changed()=>{},
                ()=listen(&consent, addr)=>{},
            }
        } else if rx.changed().await.is_err() {
            break;
        }
    }
}

async fn listen(consent: &Consent, addr: &str) {
    let Ok(listener) = TcpListener::bind(addr).await else {
        tokio::time::sleep(Duration::from_secs(60)).await;
        return;
    };
    // Serialize prompts, and never allow the listener to sign arbitrary bytes.
    while let Ok((socket, _)) = listener.accept().await {
        let service = service_fn(|req| async move {
            let result = handle(&req, consent).await;
            Ok::<_, Infallible>(result)
        });
        let connection = http1::Builder::new()
            .keep_alive(false)
            .max_buf_size(16384)
            .serve_connection(TokioIo::new(socket), service);
        let _ = timeout(Duration::from_secs(85), connection).await;
    }
}

fn proposal<B>(req: &Request<B>) -> Result<Option<&str>, StatusCode> {
    let headers = req.headers();
    if req.uri() != "/nickname"
        || headers.get("host").is_none_or(|h| h != HOST)
        || headers.get("origin").is_none_or(|h| h != ORIGIN)
        || headers.get_all("origin").iter().count() != 1
        || headers.get_all("host").iter().count() != 1
    {
        return Err(StatusCode::FORBIDDEN);
    }
    if req.method() == Method::OPTIONS {
        return Ok(None);
    }
    if req.method() != Method::POST || headers.get_all("x-tokenmon-nickname").iter().count() != 1 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let name = headers["x-tokenmon-nickname"]
        .to_str()
        .ok()
        .and_then(|v| v.strip_prefix("name="))
        .filter(|n| valid_name(n))
        .ok_or(StatusCode::BAD_REQUEST)?;
    Ok(Some(name))
}

async fn handle<B>(req: &Request<B>, consent: &Consent) -> Response<Empty<Bytes>> {
    let code = match proposal(req) {
        Err(code) => code,
        Ok(None) => StatusCode::NO_CONTENT,
        Ok(Some(name)) => {
            confirm_change(consent, name, ask, async |post: reqwest::RequestBuilder| {
                post.send()
                    .await
                    .is_ok_and(|r| r.status() == StatusCode::ACCEPTED)
            })
            .await
        }
    };
    let mut response = Response::new(Empty::new());
    *response.status_mut() = code;
    let headers = response.headers_mut();
    headers.insert(
        "access-control-allow-origin",
        ORIGIN.parse().expect("static origin"),
    );
    headers.insert(
        "access-control-allow-methods",
        "POST".parse().expect("method"),
    );
    headers.insert(
        "access-control-allow-headers",
        "X-TokenMon-Nickname".parse().expect("header"),
    );
    headers.insert(
        "access-control-allow-private-network",
        "true".parse().expect("permission"),
    );
    response
}

async fn confirm_change(
    consent: &Consent,
    name: &str,
    confirm: impl AsyncFnOnce(String) -> bool,
    send: impl AsyncFnOnce(reqwest::RequestBuilder) -> bool,
) -> StatusCode {
    let id = hex::encode(&consent.key.public_key().as_ref()[..8]);
    let question = if name.is_empty() {
        tokenmon_core::tr!("Remove public nickname?").to_string()
    } else {
        format!("{}\n“{name}”", tokenmon_core::tr!("Publish nickname?"))
    };
    let message = format!("tokenmon.xyz/leaderboard\nEd25519 · {id}\n\n{question}");
    if !confirm(message).await {
        return StatusCode::FORBIDDEN;
    }
    if let Some(post) = profile_post(&consent.key, name)
        && send(post).await
    {
        StatusCode::ACCEPTED
    } else {
        StatusCode::BAD_GATEWAY
    }
}

pub(super) async fn ask(message: String) -> bool {
    let (tx, rx) = tokio::sync::oneshot::channel();
    tokenmon_ui::dialog::ask_async(message, move |ok| {
        let _ = tx.send(ok);
    });
    matches!(timeout(Duration::from_secs(61), rx).await, Ok(Ok(true)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn confirmation_controls_submission() {
        let consent = Consent {
            first: chrono::Utc::now().date_naive(),
            key: ring::signature::Ed25519KeyPair::from_seed_unchecked(&[9; 32]).expect("seed"),
        };
        let id = hex::encode(&consent.key.public_key().as_ref()[..8]);
        let preflight = Request::builder()
            .method(Method::OPTIONS)
            .uri("/nickname")
            .header("origin", ORIGIN)
            .header("host", HOST)
            .body(())
            .expect("request");
        let response = handle(&preflight, &consent).await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(response.headers()["access-control-allow-origin"], ORIGIN);
        assert_eq!(
            handle(&Request::new(()), &consent).await.status(),
            StatusCode::FORBIDDEN
        );
        let cancelled = confirm_change(
            &consent,
            "fern",
            async |message| {
                assert!(message.contains(&id) && message.contains("fern"));
                false
            },
            async |_| panic!("cancelled proposal must not be sent"),
        )
        .await;
        assert_eq!(cancelled, StatusCode::FORBIDDEN);
        for (name, ok, expected) in [
            ("", true, StatusCode::ACCEPTED),
            ("fern", false, StatusCode::BAD_GATEWAY),
        ] {
            let status = confirm_change(
                &consent,
                name,
                async |_| true,
                async |post| {
                    let request = post.build().expect("request");
                    assert_eq!(
                        request.url().as_str(),
                        "https://tokenmon.xyz/api/v1/stats/profile"
                    );
                    let body = request
                        .body()
                        .and_then(reqwest::Body::as_bytes)
                        .expect("body");
                    let json: serde_json::Value = serde_json::from_slice(body).expect("json");
                    assert_eq!(json["nickname"], name);
                    assert!(request.headers().contains_key("X-TokenMon-Signature"));
                    ok
                },
            )
            .await;
            assert_eq!(status, expected);
        }
    }
    #[test]
    fn only_explicit_local_proposals() {
        let request = |method, origin: &str, host: &str, value: &str| {
            Request::builder()
                .method(method)
                .uri("/nickname")
                .header("host", host)
                .header("origin", origin)
                .header("x-tokenmon-nickname", value)
                .body(())
                .expect("request")
        };
        assert_eq!(
            proposal(&request(Method::OPTIONS, ORIGIN, HOST, "")),
            Ok(None)
        );
        for name in ["", "fox_1-a"] {
            assert_eq!(
                proposal(&request(
                    Method::POST,
                    ORIGIN,
                    HOST,
                    &format!("name={name}")
                )),
                Ok(Some(name))
            );
        }
        for bad in [
            request(Method::GET, ORIGIN, HOST, "name=fox"),
            request(Method::POST, "https://example.org", HOST, "name=fox"),
            request(Method::POST, ORIGIN, "localhost", "name=fox"),
            request(Method::POST, ORIGIN, HOST, "name=two words"),
            request(Method::POST, ORIGIN, HOST, "arbitrary"),
        ] {
            assert!(proposal(&bad).is_err());
        }
    }
}
