//! The `OpenRouter` page: an API key in the Keychain in place of a sign-in,
//! and the figures the desktop's view model draws from it.

use std::path::Path;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use tokenmon_core::polling::PollOutcome;
use tokenmon_core::usage::Calendar;
use tokenmon_core::{
    AuthSession as _, Clock, CredentialStore, ProviderId, ProviderUsagePoller as _,
};
use tokenmon_platform::secrets::{SecretRoutingCredentialStore, Vault};
use tokenmon_provider_openrouter::{ClientFactory, OpenRouterAuthSession, OpenRouterUsagePoller};
use tokenmon_viewmodel::panels::common::{PanelContext, ProviderStatus};
use tokenmon_viewmodel::panels::format::usd;
use tokenmon_viewmodel::panels::insights::ResetInput;
use tokenmon_viewmodel::panels::opencode_openrouter::{
    OpenRouterInput, OpenRouterSnapshotInput, build_openrouter,
};
use tokenmon_viewmodel::panels::overview::{CardDetail, OverviewCardInput};
use tokenmon_viewmodel::panels::providers::reset_window;

/// Names the files of the key's store.
const STORE_PREFIX: &str = "openrouter_auth_";

/// One figure of the page's grid.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct KeyStat {
    /// `Remaining` and the like.
    pub title: String,
    /// The amount.
    pub value: String,
}

/// One model's part of the spend.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ModelLine {
    /// The model's id.
    pub name: String,
    /// The amount, with `~` where it is an estimate.
    pub cost_text: String,
    /// `revealed`, for a model served under another name.
    pub tag: Option<String>,
    /// Its share of the spend, `0..=1`.
    pub fraction: f64,
}

/// The `OpenRouter` page. The key itself is never part of it.
#[derive(Debug, Clone, Default, PartialEq, uniffi::Record)]
pub struct OpenRouterPage {
    /// A key is in the Keychain.
    pub key_saved: bool,
    /// The page asks for a key: none is saved, or the saved one was refused.
    pub needs_key: bool,
    /// Why there are no figures.
    pub message: Option<String>,
    /// `Account credits`, `Key limit` and the like.
    pub meta: Option<String>,
    /// The budget card's title.
    pub title: String,
    /// `N% Used`.
    pub used_text: Option<String>,
    /// The budget used, `0..=1`.
    pub fraction: Option<f64>,
    /// What is left of the budget.
    pub caption: Option<String>,
    /// Said in place of the budget when the key has no limit.
    pub no_limit_text: Option<String>,
    /// The money figures.
    pub stats: Vec<KeyStat>,
    /// The models card's title, when there is a card.
    pub models_title: Option<String>,
    /// The models that cost the most.
    pub models: Vec<ModelLine>,
    /// `View all` or `Show less`, when the list can change.
    pub toggle_label: Option<String>,
    /// Why the figures are old.
    pub stale: Option<String>,
    /// When the key's figures were last read, in Unix seconds.
    pub updated_at: Option<i64>,
}

/// Why a key was not saved. The words never include the key.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum KeyError {
    /// The key was empty, not shaped like a key, or the Keychain refused it.
    #[error("{reason}")]
    Refused {
        /// What to tell the user.
        reason: String,
    },
}

/// The key's session and its poller.
pub(crate) struct OpenRouter {
    session: Arc<OpenRouterAuthSession>,
    poller: Arc<OpenRouterUsagePoller>,
}

impl OpenRouter {
    /// Opens the stored key. Must run inside the runtime the poller keeps.
    pub(crate) fn open(
        vault: &Arc<Vault>,
        data_dir: &Path,
        clock: &Arc<dyn Clock>,
        factory: ClientFactory,
        is_enabled: Arc<dyn Fn() -> bool + Send + Sync>,
        poll_interval: Arc<dyn Fn(bool) -> Option<std::time::Duration> + Send + Sync>,
    ) -> Self {
        let store: Arc<dyn CredentialStore> = Arc::new(SecretRoutingCredentialStore::new(
            Arc::clone(vault),
            data_dir,
            STORE_PREFIX,
        ));
        let session = Arc::new(OpenRouterAuthSession::new(store));
        let poller = OpenRouterUsagePoller::new(
            Arc::clone(&session),
            Arc::clone(clock),
            factory,
            is_enabled,
            poll_interval,
        );
        Self { session, poller }
    }

    /// Fetches the figures, if there is a key.
    pub(crate) async fn refresh(&self) -> PollOutcome {
        self.poller.perform_refresh().await
    }

    pub(crate) fn save_key(&self, key: &str) -> Result<(), KeyError> {
        self.session
            .save_api_key(key)
            .map_err(|e| KeyError::Refused {
                reason: e.to_string(),
            })?;
        // The figures on screen belong to the key this one replaces.
        self.poller.clear_snapshot();
        Ok(())
    }

    pub(crate) fn key_saved(&self) -> bool {
        self.session.api_key().is_some()
    }

    pub(crate) fn remove_key(&self) {
        self.session.sign_out();
    }

    /// The All page's card, while a key is saved.
    pub(crate) fn card(&self) -> Option<OverviewCardInput> {
        self.session.api_key()?;
        let state = self.session.state();
        let snapshot = self.poller.snapshot();
        Some(OverviewCardInput {
            provider: ProviderId::OpenRouter,
            has_snapshot: snapshot.is_some(),
            percent: self.poller.headline_used_percent(),
            reset_at: self.poller.headline_resets_at(),
            signed_in: state.is_signed_in,
            needs_sign_in: state.needs_sign_in,
            key_usage_usd: snapshot.as_ref().map(|s| s.key_usage_usd),
            has_budget_source: snapshot.as_ref().is_some_and(|s| s.budget_source.is_some()),
            remaining_usd: snapshot.and_then(|s| s.remaining_usd),
            detail: CardDetail::Single,
            shared_pool: false,
        })
    }

    /// The name of the window the key limit resets with.
    pub(crate) fn window(&self) -> Option<String> {
        self.reset()
            .map(|r| tokenmon_core::i18n::tr(r.window.label()).into_owned())
    }

    /// The share of the key's budget used; `None` without a budget.
    pub(crate) fn share(&self) -> Option<f64> {
        self.poller.headline_used_percent()
    }

    /// The credit left, as text, once a key with a budget has been read.
    pub(crate) fn left(&self) -> Option<String> {
        self.poller.snapshot()?.remaining_usd.map(usd)
    }

    /// When the figures were read, as Unix seconds.
    pub(crate) fn updated_at(&self) -> Option<i64> {
        self.poller.last_refreshed_at().map(|at| at.timestamp())
    }

    /// The key limit's reset, under the window the desktop lists it in.
    pub(crate) fn reset(&self) -> Option<ResetInput> {
        let snapshot = self.poller.snapshot()?;
        Some(ResetInput {
            provider: ProviderId::OpenRouter,
            window: reset_window(snapshot.limit_reset)?,
            at: snapshot.resets_at()?,
        })
    }

    /// The budget used and when it resets, while the key is accepted.
    pub(crate) fn headline(&self) -> Option<(f64, Option<DateTime<Utc>>)> {
        let state = self.session.state();
        let used = self.poller.headline_used_percent()?;
        (state.is_signed_in && !state.needs_sign_in)
            .then(|| (used, self.poller.headline_resets_at()))
    }

    pub(crate) fn page(&self, clock: &dyn Clock, show_all_models: bool) -> OpenRouterPage {
        let state = self.session.state();
        let status = ProviderStatus {
            needs_sign_in: state.needs_sign_in,
            has_auth_error: state.last_auth_error.is_some(),
            is_refreshing: false,
            last_error: self.poller.last_error().map(|e| e.to_string()),
            last_refreshed_at: self.poller.last_refreshed_at(),
        };
        let input = OpenRouterInput {
            status,
            snapshot: self
                .poller
                .snapshot()
                .map(|s| OpenRouterSnapshotInput::from_snapshot(&s, show_all_models)),
            key_draft: String::new(),
            is_replacing: false,
            auth_error: state.last_auth_error,
        };
        let ctx = PanelContext {
            now: clock.now(),
            calendar: Calendar::local(clock),
        };
        let vm = build_openrouter(&input, &ctx);
        let tr = |text: &str| tokenmon_core::i18n::tr(text).into_owned();
        let mut page = OpenRouterPage {
            key_saved: self.session.api_key().is_some(),
            needs_key: vm.key_entry.is_some(),
            message: vm.panel.message,
            meta: vm.panel.header.meta,
            updated_at: self.updated_at(),
            title: ProviderId::OpenRouter.display_name().to_owned(),
            ..OpenRouterPage::default()
        };
        let Some(usage) = vm.panel.usage else {
            return page;
        };
        page.title = tr(usage.budget_title);
        page.used_text = usage.used_text;
        page.no_limit_text = usage.no_limit_text.map(tr);
        if let Some(track) = usage.track {
            page.fraction = Some(track.fraction);
            page.caption = track.caption;
        }
        page.stats = usage
            .stats
            .stats
            .into_iter()
            .map(|m| KeyStat {
                title: m.title,
                value: m.value,
            })
            .collect();
        if let Some(models) = usage.models {
            page.models_title = Some(models.title);
            page.toggle_label = models.toggle_label.map(tr);
            page.models = models
                .rows
                .into_iter()
                .map(|row| ModelLine {
                    name: row.name,
                    cost_text: row.cost_text,
                    tag: row.tag,
                    fraction: row.share_fraction,
                })
                .collect();
        }
        page.stale = usage.stale.map(|s| match s.age_line {
            Some(age) => format!("{} {age}", s.message),
            None => s.message,
        });
        page
    }
}
