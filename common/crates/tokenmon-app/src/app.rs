//! The composition root: assembles settings, secrets, sessions, sign-in,
//! pollers, alerts and the lifecycle model in the order spec 01 section 6.1
//! requires, from injected platform collaborators.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock, Weak};

use tokenmon_core::alerts::{Notifier, ThresholdNotifier};
use tokenmon_core::settings::{AppSettings, SettingsFile};
use tokenmon_core::storage::AppPaths;
use tokenmon_core::{BrowserStateCleaner, Clock, ProviderId};
use tokenmon_platform::power::GateCallbacks;
use tokenmon_platform::secrets::{Vault, VaultBacking};
use tokenmon_platform::webauth::WebAuthHost;
use tokenmon_provider_opencode::db::DataDirEnv;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

use crate::alerts::AlertWatcher;
use crate::flush::{flush_on_quit, spawn_history_flusher};
use crate::model::AppModel;
use crate::providers::{BuildError, ProviderDeps, build_registry};
use crate::sessions::{HostBrowserCleaner, Sessions};
use crate::signin::SignInService;
use crate::sync::{EndMark, PhoneSync};

/// Everything the app needs from its environment. Production fills these
/// with the Windows implementations, tests with fakes.
pub struct AppInputs {
    /// The data directory.
    pub paths: AppPaths,
    /// Where the vault is kept: a DPAPI-encrypted file on Windows, the
    /// Keychain item on macOS, a fake-encrypted file in tests.
    pub vault: VaultBacking,
    /// The embedded sign-in browser.
    pub web_host: Arc<dyn WebAuthHost>,
    /// Delivers threshold alerts (toasts).
    pub notifier: Arc<dyn Notifier>,
    /// The time source.
    pub clock: Arc<dyn Clock>,
    /// App version.
    pub version: String,
    /// The user's home directory.
    pub home: Option<PathBuf>,
    /// Raw `CLAUDE_CONFIG_DIR` (comma-separated config directories).
    pub claude_config_dir: Option<String>,
    /// Where OpenCode's database is looked up.
    pub opencode_env: DataDirEnv,
}

/// The assembled application.
pub struct App {
    /// The lifecycle model.
    pub model: Arc<AppModel>,
    /// The credential sessions.
    pub sessions: Arc<Sessions>,
    /// Sign-in and sign-out.
    pub signin: Arc<SignInService>,
    /// The settings store.
    pub settings: Arc<AppSettings>,
    /// The key and sign-in marks of iPhone sync.
    pub phone_sync: Arc<PhoneSync>,
    mcp_handler: Arc<tokenmon_mcp::handler::McpHandler<crate::mcp::AppReportSource>>,
    alerts: AlertWatcher,
    report_cooldown: crate::leaderboard::cooldown::Cooldown,
    handle: Handle,
}

impl App {
    /// Assembles the app. Must run inside the tokio runtime (`handle`'s):
    /// pollers capture the current handle.
    ///
    /// Order: settings, vault and sessions (which migrate legacy secrets),
    /// stores and pollers, the model, the alert notifier.
    ///
    /// # Errors
    /// The data directory or an HTTP stack could not be prepared.
    pub fn build(inputs: AppInputs, handle: Handle) -> Result<Self, BuildError> {
        let dir = inputs.paths.directory()?;
        let settings = Arc::new(AppSettings::new(Arc::new(SettingsFile::in_app_directory(
            &inputs.paths,
        )?)));

        let vault = Arc::new(Vault::open(dir.clone(), inputs.vault));
        let cleaner: Arc<dyn BrowserStateCleaner> =
            Arc::new(HostBrowserCleaner::new(Arc::clone(&inputs.web_host)));
        let sessions = Arc::new(Sessions::open(&dir, &vault, &inputs.clock, &cleaner));
        let phone_sync = Arc::new(PhoneSync::new(Arc::clone(&vault)));
        for provider in [ProviderId::Claude, ProviderId::Grok, ProviderId::Cursor] {
            if let Some(session) = sessions.cookie_session(provider) {
                session.add_listener(Arc::new(EndMark {
                    sync: Arc::clone(&phone_sync),
                    provider,
                }));
            }
        }

        let registry = build_registry(&ProviderDeps {
            settings: &settings,
            sessions: &sessions,
            paths: &inputs.paths,
            clock: &inputs.clock,
            version: Some(&inputs.version),
            home: inputs.home,
            claude_config_dir: inputs.claude_config_dir,
            opencode_env: inputs.opencode_env,
        })?;
        let source =
            crate::mcp::AppReportSource::new(registry.clone(), settings.clone(), inputs.clock);
        let mcp_handler = Arc::new(tokenmon_mcp::handler::McpHandler::new(
            source,
            inputs.version,
        ));
        let model = AppModel::new(registry, Arc::clone(&settings), handle.clone());
        let board = Arc::new(crate::leaderboard::Board::open(
            vault.clone(),
            settings.file(),
        ));
        let _ = model.leaderboard.set(board.clone());
        model.on_quit(move || board.stop());
        let control = Arc::new(crate::mcp_service::McpControl::new(vault, settings.file()));
        let _ = model.mcp.set(control.clone());
        model.on_quit(move || control.stop());
        // Rows appended since the last debounced flush must survive a quit.
        flush_on_quit(&model, model.registry().history());

        // Sign-in completion refreshes the pollers sharing the session; the
        // model exists only after the sessions, hence the late binding.
        let late: Arc<OnceLock<Weak<AppModel>>> = Arc::new(OnceLock::new());
        let _ = late.set(Arc::downgrade(&model));
        let completed = Arc::clone(&late);
        let marks = Arc::clone(&phone_sync);
        let signin = Arc::new(SignInService::new(
            inputs.web_host,
            Arc::clone(&sessions),
            Arc::new(move |provider| {
                // Whoever signed in, a phone's answer about the last sign-in
                // is over. The session reports a change of account only where
                // it had an identity stored.
                marks.sign_in_changed(provider);
                if let Some(model) = completed.get().and_then(Weak::upgrade) {
                    model.sign_in_completed(provider);
                }
            }),
        ));

        let alerts = AlertWatcher::new(
            model.registry().clone(),
            Arc::clone(&settings),
            ThresholdNotifier::new(settings.file(), inputs.notifier),
        );
        Ok(Self {
            model,
            sessions,
            signin,
            settings,
            phone_sync,
            mcp_handler,
            alerts,
            report_cooldown: crate::leaderboard::cooldown::Cooldown::default(),
            handle,
        })
    }

    /// Real-app start (spec 01 section 6.1 step 10): starts every polling
    /// loop and the settings and alert watchers. Returns the watcher tasks.
    pub fn launch(&self) -> Vec<JoinHandle<()>> {
        self.model.start_all();
        let control = self.model.mcp.get().cloned();
        let handler = self.mcp_handler.clone();
        let board = self.model.leaderboard.get().cloned();
        let history = self.model.registry().history();
        vec![
            self.handle.spawn(async move {
                if let Some(board) = board {
                    board.run(history).await;
                }
            }),
            self.handle.spawn(async move {
                if let Some(control) = control {
                    control.run(handler).await;
                }
            }),
            self.model.watch_settings(),
            self.alerts.clone().spawn(&self.handle),
            spawn_history_flusher(&self.handle, self.model.registry().history()),
        ]
    }

    /// Explicitly send a snapshot of all local daily token totals under the
    /// existing leaderboard identity. Never enable sharing implicitly.
    pub fn send_leaderboard_history(&self) {
        if let Some(board) = self.model.leaderboard.get() {
            self.handle
                .spawn(board.backfill(self.model.registry().history()));
        }
    }

    /// Open the standings on every press, even without a reporting identity.
    /// Returns whether this press also started a submission.
    pub fn open_leaderboard(&self, open: impl FnOnce(&str)) -> bool {
        let Some(board) = self.model.leaderboard.get() else {
            open(crate::leaderboard::STANDINGS_URL);
            return false;
        };
        let started = board.sharing() && self.send_leaderboard_report(board);
        open(&board.standings_url());
        started
    }

    /// Send today's signed report,
    /// at most once per [`REPORT_COOLDOWN`](crate::leaderboard::cooldown::REPORT_COOLDOWN)
    /// whatever the outcome. Returns whether a send started. Never enables
    /// sharing; on the opt-in day the usual confirmation still appears.
    fn send_leaderboard_report(&self, board: &crate::leaderboard::Board) -> bool {
        if !self.report_cooldown.try_start(std::time::Instant::now()) {
            tracing::info!("panel leaderboard report ignored during cooldown");
            return false;
        }
        tracing::info!("panel leaderboard report requested");
        let submission = board.send_today(self.model.registry().history());
        self.handle.spawn(async move {
            let outcome = submission.await;
            tracing::info!(?outcome, "panel leaderboard report finished");
        });
        true
    }

    /// Callbacks for the system wake gate: sleep pauses every loop, ready
    /// resumes them.
    pub fn wake_callbacks(&self) -> GateCallbacks {
        let (sleep, ready) = (Arc::clone(&self.model), Arc::clone(&self.model));
        GateCallbacks {
            on_sleep: Arc::new(move || sleep.pause_all()),
            on_ready: Arc::new(move || ready.resume_all()),
        }
    }
}
