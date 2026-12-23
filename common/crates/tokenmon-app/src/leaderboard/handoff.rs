//! Browser requests are proposals only: the website can ask for the join sheet
//! to be opened, and can propose a nickname while sharing is on. Consent changes
//! drop the socket and pending proposals. Neither the key nor a signed payload
//! goes back to the browser.
use super::{Board, Consent, Duration, KeyPair, Seed, profile_post, public_id, valid_name};
use http_body_util::Empty;
use hyper::{
    Method, Request, Response, StatusCode, body::Bytes, server::conn::http1, service::service_fn,
};
use hyper_util::rt::TokioIo;
use std::convert::Infallible;
use tokenmon_ui::join::{JoinChoice, JoinOutcome, JoinReply};
use tokio::{net::TcpListener, sync::mpsc, time::timeout};

/// The loopback address the website talks to, and the `Host` it must send.
pub const HOST: &str = "127.0.0.1:47292";
/// The only origin allowed to ask for anything.
pub const ORIGIN: &str = "https://tokenmon.xyz";

pub(super) async fn watch(board: &Board) {
    watch_on(board, HOST).await;
}

/// What the join sheet and the website ask the board to do.
enum Ask {
    /// Show the join sheet.
    Open,
    /// The sheet's Join button was pressed.
    Join(JoinChoice, JoinReply),
    /// The sheet's "See my row" button was pressed.
    SeeRow,
}

/// Answer the website on `addr`. The browser still has to name [`HOST`] in its
/// `Host` header, whatever address is bound.
pub async fn watch_on(board: &Board, addr: &str) {
    let (asks, requests) = mpsc::unbounded_channel();
    tokio::join!(
        serve(board, addr, &asks),
        answer(board, &asks, requests, send_profile)
    );
}

/// Listen on `addr`, starting over whenever consent changes.
async fn serve(board: &Board, addr: &str, asks: &mpsc::UnboundedSender<Ask>) {
    let mut rx = board.changes.subscribe();
    loop {
        let current = rx.borrow_and_update().clone();
        tokio::select! {
            biased;
            changed=rx.changed()=>if changed.is_err() { break },
            ()=listen(current.as_deref(), addr, asks)=>{},
        }
    }
}

async fn listen(consent: Option<&Consent>, addr: &str, asks: &mpsc::UnboundedSender<Ask>) {
    let Ok(listener) = TcpListener::bind(addr).await else {
        tokio::time::sleep(Duration::from_secs(60)).await;
        return;
    };
    // Serialize prompts, and never allow the listener to sign arbitrary bytes.
    while let Ok((socket, _)) = listener.accept().await {
        let service = service_fn(|req| async move {
            let result = handle(&req, consent, asks).await;
            Ok::<_, Infallible>(result)
        });
        let connection = http1::Builder::new()
            .keep_alive(false)
            .max_buf_size(16384)
            .serve_connection(TokioIo::new(socket), service);
        let _ = timeout(Duration::from_secs(85), connection).await;
    }
}

/// Send a prepared profile change and report whether the service queued it.
pub async fn send_profile(post: reqwest::RequestBuilder) -> bool {
    post.send()
        .await
        .is_ok_and(|r| r.status() == StatusCode::ACCEPTED)
}

/// Carry out what the sheet asks for. The key shown on the sheet is the one
/// joined with.
async fn answer<F: Future<Output = bool>>(
    board: &Board,
    asks: &mpsc::UnboundedSender<Ask>,
    mut requests: mpsc::UnboundedReceiver<Ask>,
    send: impl Fn(reqwest::RequestBuilder) -> F,
) {
    let mut offered: Option<Seed> = None;
    while let Some(ask) = requests.recv().await {
        match ask {
            Ask::Open => {
                offered = offer(board, offered);
                let Some(id) = offered.as_ref().and_then(public_id) else {
                    continue;
                };
                let (join, row) = (asks.clone(), asks.clone());
                tokenmon_ui::join::open(
                    id,
                    board.sharing(),
                    move |choice, reply| {
                        let _ = join.send(Ask::Join(choice, reply));
                    },
                    move || {
                        let _ = row.send(Ask::SeeRow);
                    },
                );
            }
            Ask::Join(choice, reply) => {
                let outcome = join(board, offered.as_ref(), &choice, &send).await;
                reply(outcome);
            }
            Ask::SeeRow => board.open_standings(),
        }
    }
}

/// The key to show on the sheet: the stored one, else the one already offered,
/// else a new one. A second request must not change the key of an open sheet.
fn offer(board: &Board, offered: Option<Seed>) -> Option<Seed> {
    board
        .record()
        .map(|v| v.0)
        .or(offered)
        .or_else(|| board.candidate())
}

async fn join<F: Future<Output = bool>>(
    board: &Board,
    offered: Option<&Seed>,
    choice: &JoinChoice,
    send: &impl Fn(reqwest::RequestBuilder) -> F,
) -> JoinOutcome {
    if !valid_name(&choice.nickname) {
        return JoinOutcome::BadNickname;
    }
    if !offered.is_some_and(|seed| board.join_with(seed, choice.include_today)) {
        return JoinOutcome::KeyFailed;
    }
    let Some(post) = board.join_request(&choice.nickname, choice.show_mix) else {
        return JoinOutcome::ProfileFailed;
    };
    if !send(post).await {
        return JoinOutcome::ProfileFailed;
    }
    board.record_mix(choice.show_mix);
    JoinOutcome::Joined
}

/// A request the listener accepts.
#[derive(Debug, PartialEq, Eq)]
enum Proposal<'a> {
    /// A browser preflight for `/join` or `/nickname`.
    Preflight,
    /// Open the join sheet.
    Join,
    /// Publish (or, when empty, remove) a nickname.
    Nickname(&'a str),
}

fn proposal<B>(req: &Request<B>) -> Result<Proposal<'_>, StatusCode> {
    let headers = req.headers();
    let join = req.uri() == "/join";
    if !(join || req.uri() == "/nickname")
        || headers.get("host").is_none_or(|h| h != HOST)
        || headers.get("origin").is_none_or(|h| h != ORIGIN)
        || headers.get_all("origin").iter().count() != 1
        || headers.get_all("host").iter().count() != 1
    {
        return Err(StatusCode::FORBIDDEN);
    }
    if req.method() == Method::OPTIONS {
        return Ok(Proposal::Preflight);
    }
    if req.method() != Method::POST {
        return Err(StatusCode::BAD_REQUEST);
    }
    if join {
        return Ok(Proposal::Join);
    }
    if headers.get_all("x-tokenmon-nickname").iter().count() != 1 {
        return Err(StatusCode::BAD_REQUEST);
    }
    headers["x-tokenmon-nickname"]
        .to_str()
        .ok()
        .and_then(|v| v.strip_prefix("name="))
        .filter(|n| valid_name(n))
        .map(Proposal::Nickname)
        .ok_or(StatusCode::BAD_REQUEST)
}

async fn handle<B>(
    req: &Request<B>,
    consent: Option<&Consent>,
    asks: &mpsc::UnboundedSender<Ask>,
) -> Response<Empty<Bytes>> {
    let code = match proposal(req) {
        Err(code) => code,
        Ok(Proposal::Join) if req.method() == Method::POST => {
            if asks.send(Ask::Open).is_ok() {
                StatusCode::ACCEPTED
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            }
        }
        // Nicknames are proposed only for a key that is sharing.
        Ok(_) if req.uri() == "/nickname" && consent.is_none() => StatusCode::FORBIDDEN,
        Ok(Proposal::Nickname(name)) => match consent {
            Some(consent) => confirm_change(consent, name, ask, send_profile).await,
            None => StatusCode::FORBIDDEN,
        },
        Ok(_) => StatusCode::NO_CONTENT,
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
    if let Some(post) = profile_post(&consent.key, Some(name), None)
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
        let (asks, mut requests) = mpsc::unbounded_channel();
        let response = handle(&preflight, Some(&consent), &asks).await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(response.headers()["access-control-allow-origin"], ORIGIN);
        assert_eq!(
            handle(&Request::new(()), Some(&consent), &asks)
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            handle(&preflight, None, &asks).await.status(),
            StatusCode::FORBIDDEN,
            "no nickname proposals without consent"
        );
        let join = Request::builder()
            .method(Method::POST)
            .uri("/join")
            .header("origin", ORIGIN)
            .header("host", HOST)
            .body(())
            .expect("request");
        for consent in [None, Some(&consent)] {
            assert_eq!(
                handle(&join, consent, &asks).await.status(),
                StatusCode::ACCEPTED
            );
            assert!(matches!(requests.try_recv(), Ok(Ask::Open)));
        }
        assert!(requests.try_recv().is_err());
        let cancelled = confirm_change(
            &consent,
            "fern",
            async |message| {
                assert!(message.contains(&id), "{message}");
                assert!(message.contains("fern"), "{message}");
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
    #[tokio::test]
    async fn joining_shares_from_the_chosen_day_and_publishes_the_choices() {
        use std::sync::Mutex;
        for (include_today, offset) in [(true, 0), (false, 1)] {
            let dir = tempfile::tempdir().expect("dir");
            let board = Board::open(
                std::sync::Arc::new(tokenmon_platform::secrets::Vault::new(
                    dir.path(),
                    std::sync::Arc::new(tokenmon_platform::secrets::FakeEncryptor::default()),
                )),
                std::sync::Arc::new(tokenmon_core::settings::SettingsFile::in_memory()),
            );
            let seed = board.candidate().expect("seed");
            assert!(!board.sharing(), "offering a key is not consent");
            let again = offer(&board, Some(seed.clone())).expect("seed");
            assert_eq!(public_id(&again), public_id(&seed), "the key stays");
            let choice = JoinChoice {
                nickname: "fern".into(),
                include_today,
                show_mix: true,
            };
            let sent = Mutex::new(Vec::new());
            let send = |post: reqwest::RequestBuilder| {
                let request = post.build().expect("request");
                let body = request
                    .body()
                    .and_then(reqwest::Body::as_bytes)
                    .expect("body");
                sent.lock()
                    .expect("lock")
                    .push(serde_json::from_slice::<serde_json::Value>(body).expect("json"));
                std::future::ready(true)
            };
            let outcome = join(&board, Some(&seed), &choice, &send).await;
            assert_eq!(outcome, JoinOutcome::Joined);
            assert_eq!(board.status(), (true, public_id(&seed).expect("id")));
            assert!(board.shows_mix());
            let body = sent.lock().expect("lock").pop().expect("one profile");
            assert_eq!(body["nickname"], "fern");
            assert_eq!(body["show_mix"], true);
            let first = board.changes.borrow().as_ref().expect("consent").first;
            assert_eq!(
                first,
                chrono::Utc::now().date_naive() + chrono::Days::new(offset)
            );

            let bad = JoinChoice {
                nickname: "two words".into(),
                ..choice.clone()
            };
            assert_eq!(
                join(&board, Some(&seed), &bad, &send).await,
                JoinOutcome::BadNickname
            );
            let unnamed = JoinChoice {
                nickname: String::new(),
                show_mix: false,
                ..choice
            };
            let offline = |post: reqwest::RequestBuilder| {
                let request = post.build().expect("request");
                let body = request
                    .body()
                    .and_then(reqwest::Body::as_bytes)
                    .expect("body");
                let body: serde_json::Value = serde_json::from_slice(body).expect("json");
                assert!(body.get("nickname").is_none(), "an empty name is kept");
                std::future::ready(false)
            };
            assert_eq!(
                join(&board, Some(&seed), &unnamed, &offline).await,
                JoinOutcome::ProfileFailed
            );
            assert!(
                board.shows_mix(),
                "a choice that was not accepted is not kept"
            );
            assert!(board.rotate());
            assert!(!board.shows_mix(), "the choice belongs to the replaced key");
        }
    }

    fn board(dir: &std::path::Path) -> Board {
        Board::open(
            std::sync::Arc::new(tokenmon_platform::secrets::Vault::new(
                dir,
                std::sync::Arc::new(tokenmon_platform::secrets::FakeEncryptor::default()),
            )),
            std::sync::Arc::new(tokenmon_core::settings::SettingsFile::in_memory()),
        )
    }

    /// Open, Join and See my row reach the board in order.
    #[tokio::test]
    async fn the_sheet_requests_are_carried_out() {
        use std::sync::{Arc, Mutex};
        let dir = tempfile::tempdir().expect("dir");
        let board = board(dir.path());
        let opened = Arc::new(Mutex::new(Vec::new()));
        let seen = opened.clone();
        board.set_opener(move |url| seen.lock().expect("lock").push(url.to_owned()));
        let (asks, requests) = mpsc::unbounded_channel();
        let (done, outcome) = tokio::sync::oneshot::channel();
        let choice = JoinChoice {
            nickname: "fern".into(),
            include_today: true,
            show_mix: false,
        };
        let reply: JoinReply = Box::new(move |result| {
            let _ = done.send(result);
        });
        assert!(asks.send(Ask::Open).is_ok());
        assert!(asks.send(Ask::Join(choice, reply)).is_ok());
        assert!(asks.send(Ask::SeeRow).is_ok());
        let answering = answer(&board, &asks, requests, |_| std::future::ready(true));
        assert!(
            timeout(Duration::from_millis(500), answering)
                .await
                .is_err(),
            "the loop waits for more requests"
        );
        assert_eq!(outcome.await, Ok(JoinOutcome::Joined));
        assert!(board.sharing());
        let pages = opened.lock().expect("lock");
        assert!(pages[0].starts_with("https://tokenmon.xyz/leaderboard#me="));
    }

    #[tokio::test]
    async fn a_join_that_cannot_finish_says_why() {
        let dir = tempfile::tempdir().expect("dir");
        let board = board(dir.path());
        let choice = JoinChoice {
            nickname: "fern".into(),
            include_today: false,
            show_mix: false,
        };
        let send = |_| std::future::ready(false);
        assert_eq!(
            join(&board, None, &choice, &send).await,
            JoinOutcome::KeyFailed
        );
        let seed = board.candidate().expect("seed");
        assert_eq!(
            join(&board, Some(&seed), &choice, &send).await,
            JoinOutcome::ProfileFailed
        );
        assert!(
            board.sharing(),
            "sharing starts even if the profile is refused"
        );
        let stored = offer(&board, None).expect("seed");
        assert_eq!(public_id(&stored), public_id(&seed));
    }

    /// Without a window to confirm in, a proposal is refused.
    #[tokio::test]
    async fn an_unconfirmed_nickname_proposal_is_refused() {
        let consent = Consent {
            first: chrono::Utc::now().date_naive(),
            key: ring::signature::Ed25519KeyPair::from_seed_unchecked(&[8; 32]).expect("seed"),
        };
        let (asks, _requests) = mpsc::unbounded_channel();
        let request = |value| {
            Request::builder()
                .method(Method::POST)
                .uri("/nickname")
                .header("origin", ORIGIN)
                .header("host", HOST)
                .header("x-tokenmon-nickname", value)
                .body(())
                .expect("request")
        };
        assert_eq!(
            handle(&request("name=fern"), Some(&consent), &asks)
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            handle(&request("name=two words"), Some(&consent), &asks)
                .await
                .status(),
            StatusCode::BAD_REQUEST
        );
        let unreachable = reqwest::Client::new().post("http://127.0.0.1:1/");
        assert!(!send_profile(unreachable).await);
    }

    #[tokio::test]
    async fn a_preflight_opens_nothing_and_a_stopped_loop_says_so() {
        let (asks, mut requests) = mpsc::unbounded_channel();
        let request = |method| {
            Request::builder()
                .method(method)
                .uri("/join")
                .header("origin", ORIGIN)
                .header("host", HOST)
                .body(())
                .expect("request")
        };
        assert_eq!(
            handle(&request(Method::OPTIONS), None, &asks)
                .await
                .status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            handle(&request(Method::GET), None, &asks).await.status(),
            StatusCode::BAD_REQUEST
        );
        assert!(requests.try_recv().is_err());
        // The loop ends once nothing can ask it anything.
        let dir = tempfile::tempdir().expect("dir");
        let (unused, _) = mpsc::unbounded_channel();
        let (closed, ended) = mpsc::unbounded_channel();
        drop(closed);
        answer(&board(dir.path()), &unused, ended, |_| {
            std::future::ready(false)
        })
        .await;
        drop(requests);
        assert_eq!(
            handle(&request(Method::POST), None, &asks).await.status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    /// A vault that cannot be written shares nothing new.
    #[tokio::test]
    async fn a_failing_vault_stops_a_join() {
        let dir = tempfile::tempdir().expect("dir");
        let encryptor = std::sync::Arc::new(tokenmon_platform::secrets::FakeEncryptor::default());
        let board = Board::open(
            std::sync::Arc::new(tokenmon_platform::secrets::Vault::new(
                dir.path(),
                encryptor.clone(),
            )),
            std::sync::Arc::new(tokenmon_core::settings::SettingsFile::in_memory()),
        );
        board.open_standings();
        let choice = JoinChoice {
            nickname: String::new(),
            include_today: true,
            show_mix: false,
        };
        let never = |_| std::future::ready(false);
        let seed = board.candidate().expect("seed");
        encryptor.set_fail_protect(true);
        assert_eq!(
            join(&board, Some(&seed), &choice, &never).await,
            JoinOutcome::KeyFailed
        );
        assert!(!board.sharing());
        encryptor.set_fail_protect(false);
        assert!(board.enable(true));
        encryptor.set_fail_protect(true);
        assert!(!board.rotate());
        encryptor.set_fail_protect(false);
        // A stored key that is not the consented one publishes nothing.
        assert!(board.vault.set(
            &format!("2026-12-01:{}", "cd".repeat(32)),
            "tokenmon.leaderboard.v1"
        ));
        assert!(board.mix_request(true).is_none());
        assert!(board.mix_request(false).is_some());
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
            Ok(Proposal::Preflight)
        );
        for name in ["", "fox_1-a"] {
            assert_eq!(
                proposal(&request(
                    Method::POST,
                    ORIGIN,
                    HOST,
                    &format!("name={name}")
                )),
                Ok(Proposal::Nickname(name))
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
