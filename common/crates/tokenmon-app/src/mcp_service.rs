//! Settings and lifecycle for the optional, read-only local MCP listener.
//! Only the enable bit and port live in settings. The bearer lives in the vault.

use std::sync::{
    Arc,
    atomic::{AtomicU16, Ordering},
};
use tokenmon_core::settings::SettingsFile;
use tokenmon_mcp::{
    handler::{McpHandler, ReportSource},
    server::{BearerToken, DEFAULT_PORT, McpServer},
};
use tokenmon_platform::secrets::Vault;
use tokio::sync::watch;

const SECRET: &str = "tokenmon.mcp.bearer.v1";
const ENABLED: &str = "mcpEnabled";
const PORT: &str = "mcpPort";

/// One controller per app. A single task serializes stop, rotation and rebind.
pub struct McpControl {
    vault: Arc<Vault>,
    file: Arc<SettingsFile>,
    changes: watch::Sender<Option<(u16, BearerToken)>>,
    bound: AtomicU16,
}

impl McpControl {
    /// Read the saved opt-in. A missing or inaccessible vault fails closed.
    pub fn new(vault: Arc<Vault>, file: Arc<SettingsFile>) -> Self {
        let this = Self {
            vault,
            file,
            changes: watch::channel(None).0,
            bound: AtomicU16::new(0),
        };
        if this.enabled() && !this.configure(true, this.port(), false) {
            tracing::warn!("MCP cannot access the secure store");
        }
        this
    }

    /// User preference, independent of listener availability.
    pub fn enabled(&self) -> bool {
        self.file
            .get(ENABLED)
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }
    /// Configured loopback port.
    pub fn port(&self) -> u16 {
        self.file
            .get(PORT)
            .and_then(|v| u16::try_from(v.as_u64()?).ok())
            .filter(|p| *p != 0)
            .unwrap_or(DEFAULT_PORT)
    }
    /// Successfully bound port, zero when stopped.
    pub fn bound_port(&self) -> u16 {
        self.bound.load(Ordering::Acquire)
    }
    /// Reveal only on an explicit user action.
    pub fn token(&self) -> Option<BearerToken> {
        self.changes.borrow().as_ref().map(|(_, t)| t.clone())
    }

    fn load_token(&self, rotate: bool) -> Option<BearerToken> {
        if !rotate && let Some(raw) = self.vault.value(SECRET) {
            return BearerToken::parse(&raw).ok();
        }
        let token = BearerToken::generate().ok()?;
        self.vault.set(token.expose(), SECRET).then_some(token)
    }

    /// Save a requested configuration. A failed rotation keeps the old token.
    pub fn configure(&self, enabled: bool, port: u16, rotate: bool) -> bool {
        if port == 0 {
            return false;
        }
        let config = if enabled {
            let Some(token) = self.load_token(rotate) else {
                return false;
            };
            Some((port, token))
        } else {
            None
        };
        self.file.apply([
            (ENABLED.to_owned(), Some(enabled.into())),
            (PORT.to_owned(), Some(port.into())),
        ]);
        self.changes.send_replace(config);
        true
    }

    /// Stop on application quit without forgetting the preference.
    pub fn stop(&self) {
        self.changes.send_replace(None);
    }

    /// Serve until cancelled. Stop the previous listener before rebinding.
    pub async fn run<S: ReportSource + 'static>(&self, handler: Arc<McpHandler<S>>) {
        let mut changes = self.changes.subscribe();
        loop {
            let next = changes.borrow_and_update().clone();
            let server = if let Some((port, token)) = next {
                match McpServer::start(port, token, handler.clone()).await {
                    Ok(server) => {
                        self.bound.store(port, Ordering::Release);
                        tracing::info!("MCP listening on {}", server.url());
                        Some(server)
                    }
                    Err(e) => {
                        tracing::warn!("MCP bind failed on {port}: {e}");
                        None
                    }
                }
            } else {
                None
            };
            if changes.changed().await.is_err() {
                return;
            }
            if let Some(server) = server {
                server.shutdown().await;
                self.bound.store(0, Ordering::Release);
            }
        }
    }
}
