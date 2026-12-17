//! Exercise the app-side MCP settings, vault and listener lifecycle.
use std::{sync::Arc, time::Duration};
use tokenmon_app::{mcp::AppReportSource, mcp_service::McpControl, registry::ProviderRegistry};
use tokenmon_core::{
    FixedClock,
    settings::{AppSettings, SettingsFile},
};
use tokenmon_mcp::{handler::McpHandler, server::DEFAULT_PORT};
use tokenmon_platform::secrets::{FakeEncryptor, Vault};

/// An unavailable vault leaves the preference off. Rotation never puts a key in settings.
#[test]
fn credentials_stay_in_vault() {
    let dir = tempfile::tempdir().expect("temp");
    let encryptor = Arc::new(FakeEncryptor::default());
    let vault = Arc::new(Vault::new(dir.path(), encryptor.clone()));
    let file = Arc::new(SettingsFile::in_memory());
    let c = McpControl::new(vault.clone(), file.clone());
    assert!(!c.enabled());
    assert!(c.token().is_none());
    assert_eq!(c.port(), DEFAULT_PORT);
    assert!(!c.configure(true, 0, false));
    encryptor.set_fail_protect(true);
    assert!(!c.configure(true, DEFAULT_PORT, false));
    assert!(!c.enabled());
    encryptor.set_fail_protect(false);
    assert!(c.configure(true, 12345, false));
    let old = c.token().expect("token");
    assert_eq!(file.snapshot().len(), 2);
    let restored = McpControl::new(vault, file);
    assert_eq!(restored.port(), 12345);
    assert_eq!(restored.token(), Some(old.clone()));
    assert!(restored.configure(true, 12345, true));
    assert_ne!(restored.token(), Some(old));
    restored.stop();
    assert!(restored.token().is_none());
    assert!(restored.enabled());
}

async fn wait_for(condition: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("listener transition");
}

/// The same running app can enable, authenticate, change ports and disable.
#[tokio::test]
async fn rebinds_and_stops() {
    let dir = tempfile::tempdir().expect("temp");
    let file = Arc::new(SettingsFile::in_memory());
    let vault = Arc::new(Vault::new(dir.path(), Arc::new(FakeEncryptor::default())));
    let c = Arc::new(McpControl::new(vault, file.clone()));
    let handler = Arc::new(McpHandler::new(
        AppReportSource::new(
            ProviderRegistry::default(),
            Arc::new(AppSettings::new(file)),
            Arc::new(FixedClock::new(chrono::DateTime::UNIX_EPOCH)),
        ),
        "test",
    ));
    let service = c.clone();
    let task = tokio::spawn(async move { service.run(handler).await });
    let http = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("client");
    let mut old = None;
    for rotate in [false, true] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("free port");
        let port = listener.local_addr().expect("addr").port();
        drop(listener);
        assert!(c.configure(true, port, rotate));
        wait_for(|| c.bound_port() == port).await;
        let url = format!("http://127.0.0.1:{port}/mcp");
        let post = |key: &str| {
            http.post(&url)
                .bearer_auth(key)
                .header("Content-Type", "application/json")
                .body(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
                .send()
        };
        let token = c.token().expect("enabled");
        assert_eq!(
            post(old.as_deref().unwrap_or("invalid"))
                .await
                .expect("auth")
                .status(),
            401
        );
        let body = post(token.expose())
            .await
            .expect("list")
            .text()
            .await
            .expect("body");
        assert!(body.contains("get_quota") && body.contains("list_providers"));
        old = Some(token.expose().to_owned());
    }
    assert!(c.configure(false, c.port(), false));
    wait_for(|| c.bound_port() == 0).await;
    assert!(!c.enabled());
    task.abort();
}

/// A corrupt saved bearer must never cause an unauthenticated listener to start.
#[test]
fn invalid_saved_token_requires_explicit_rotation() {
    let dir = tempfile::tempdir().expect("temp");
    let file = Arc::new(SettingsFile::in_memory());
    file.set("mcpEnabled", true.into());
    let vault = Arc::new(Vault::new(dir.path(), Arc::new(FakeEncryptor::default())));
    assert!(vault.set("broken", "tokenmon.mcp.bearer.v1"));
    let control = McpControl::new(vault, file);
    assert!(control.token().is_none());
    assert_eq!(control.bound_port(), 0);
    assert!(control.configure(true, DEFAULT_PORT, true));
    assert!(control.token().is_some());
}

/// A port that is already taken leaves the listener off without ending the
/// service, and a later change to a free port serves again.
#[tokio::test]
async fn a_taken_port_is_survived() {
    let dir = tempfile::tempdir().expect("temp");
    let file = Arc::new(SettingsFile::in_memory());
    let vault = Arc::new(Vault::new(dir.path(), Arc::new(FakeEncryptor::default())));
    let c = Arc::new(McpControl::new(vault, file.clone()));
    let handler = Arc::new(McpHandler::new(
        AppReportSource::new(
            ProviderRegistry::default(),
            Arc::new(AppSettings::new(file)),
            Arc::new(FixedClock::new(chrono::DateTime::UNIX_EPOCH)),
        ),
        "test",
    ));
    let service = c.clone();
    let task = tokio::spawn(async move { service.run(handler).await });
    let taken = std::net::TcpListener::bind("127.0.0.1:0").expect("taken");
    let busy = taken.local_addr().expect("addr").port();
    assert!(c.configure(true, busy, false));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(c.bound_port(), 0);
    assert!(!task.is_finished());
    let free = {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("free");
        probe.local_addr().expect("addr").port()
    };
    assert!(c.configure(true, free, false));
    wait_for(|| c.bound_port() == free).await;
    assert!(c.configure(false, free, false));
    wait_for(|| c.bound_port() == 0).await;
    task.abort();
}
