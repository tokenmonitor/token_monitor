//! The app's sessions and pollers, built as the desktop apps build them.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use chrono::{DateTime, NaiveDate, TimeDelta};
use tokenmon_core::alerts::{RecordingNotifier, ThresholdNotifier};
use tokenmon_core::net::ProviderHttp;
use tokenmon_core::settings::{AppSettings, SettingsFile, THRESHOLD_RANGE};
use tokenmon_core::storage::{
    DailyQuotaDeltaStore, FileBackedStringStore, HourlyDeltaActivityStore, TextStore,
};
use tokenmon_core::usage::{Calendar, SavedResets, UsagePool, WeekOffset};
use tokenmon_core::{
    AuthSession, Clock, CookieAuthSession, CredentialStore, ProviderAuthSession,
    ProviderErrorContext, ProviderId, ProviderUsagePoller, SystemClock,
};
use tokenmon_platform::secrets::{SecretRoutingCredentialStore, Vault};
use tokenmon_provider_chatgpt::client::HttpTransport;
use tokenmon_provider_chatgpt::poller::FetchFn;
use tokenmon_provider_chatgpt::{AccessTokenCache, ChatGptPoller, ChatGptPollerConfig};
use tokenmon_provider_claude::fetch::{ClaudeUsageClient, DEFAULT_BASE_URL};
use tokenmon_provider_claude::poller::{
    ClaudePollerDeps, ClaudeUsagePoller, FetchUsageFn, no_code_usage,
};
use tokenmon_provider_grok::client::{LiveGrokFetch, ReqwestTransport};
use tokenmon_provider_grok::daily::with_counted_growth;
use tokenmon_provider_grok::history::{FileBacking, GrokHistoryStore};
use tokenmon_provider_grok::hourly::GrokHourly;
use tokenmon_provider_grok::models::{ProductCatalog, ProductUsage};
use tokenmon_provider_grok::poller::{GrokFetch, GrokUsagePoller};
use tokenmon_signin_config::{auth_config_of, sign_in_config};
use tokenmon_viewmodel::daily::{
    ChartContext, cycle_input, daily_input, grok_week_input, noun_for,
};
use tokenmon_viewmodel::kit::breakdown::{BreakdownItem, build_card};
use tokenmon_viewmodel::panels::common::{
    PanelContext, SavedResetsVm, build_daily_budget, geometry,
};
use tokenmon_viewmodel::panels::format::percent_label;
use tokenmon_viewmodel::panels::insights::SHORT_WINDOW_SECONDS;
use tokenmon_viewmodel::panels::overview::HourSeries;
use tokio::runtime::Runtime;

use tokenmon_provider_openrouter::client::DEFAULT_BASE_URL as ROUTER_BASE_URL;
use tokenmon_provider_openrouter::{ClientFactory, OpenRouterUsageClient, ReqwestFetcher};
use tokenmon_viewmodel::panels::providers::{ZenEstimator, product_color};

use crate::alerts::{Alert, AlertSettings};
use crate::chart::{self, DailyChart};
use crate::grok_days::GrokDays;
use crate::openrouter::{KeyError, OpenRouter, OpenRouterPage};
use crate::overview::{self, Overview, Source};
use crate::plan::{Breakdown, Limit, Plan, PlanState, ResetsPill};
use crate::reading_log::{EndLog, ReadingLog, claude_reading, grok_reading};
use crate::readings::{ForgetOnNewAccount, Readings};
use crate::secrets::{KeychainVault, SecretStorage};
use crate::sign_in::SignIn;
use crate::snapshot::{self, CardFigures, DayFigures, HourFigures, Pace, PlanExtras, TodayFigures};
use crate::switches::{self, ProviderSwitch};
use tokenmon_provider_grok::shared_pool::pool_shares;
use tokenmon_viewmodel::panels::insights::pool_split;

/// The app could not be set up.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum SetupError {
    /// The HTTP client or the runtime would not start.
    #[error("TokenMon could not start: {reason}")]
    Start {
        /// What failed.
        reason: String,
    },
}

impl SetupError {
    fn start(error: &impl std::fmt::Display) -> Self {
        Self::Start {
            reason: error.to_string(),
        }
    }
}

/// The breakdown bar and legend of the pool's products, laid out as the
/// desktop does.
fn breakdown_of(products: &[ProductUsage]) -> Option<Breakdown> {
    let all = ProductCatalog::KNOWN_IDS
        .iter()
        .map(|id| (*id).to_owned())
        .collect();
    let items: Vec<BreakdownItem> = ProductCatalog::breakdown_products(products, &all)
        .into_iter()
        .map(|p| BreakdownItem {
            id: ProductCatalog::short_name(&p.id),
            label: ProductCatalog::short_name(&p.id),
            color: product_color(&p),
            amount: p.percent_of_pool,
            value_text: None,
        })
        .collect();
    if items.is_empty() {
        return None;
    }
    Some(build_card(&items, geometry::CARD_INNER_WIDTH).into())
}

/// The "Resets available" pill for `saved`.
fn pill(saved: SavedResets, provider: ProviderId, ctx: &PanelContext) -> ResetsPill {
    let vm = SavedResetsVm::new(&saved, provider, ctx);
    ResetsPill {
        label: tokenmon_core::i18n::tr(vm.label).into_owned(),
        count: vm.count_text,
        help: vm.help,
        accent: vm.accent.into(),
        expires_soon: vm.expires_soon,
    }
}

fn pool_title(pool: UsagePool) -> String {
    tokenmon_core::tr!("Usage Pool {}", pool.localized_name())
}

/// Every plan's state, and why the widget's copy could not be written.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Dashboard {
    /// In [`Plan::ALL`] order.
    pub plans: Vec<PlanState>,
    /// Every provider's switch, in the order the app shows them.
    pub providers: Vec<ProviderSwitch>,
    /// Set when the widget may be showing older figures.
    pub widget_error: Option<String>,
}

/// The network side of the pollers.
pub struct Fetchers {
    /// claude.ai usage.
    pub claude: Arc<FetchUsageFn>,
    /// chatgpt.com usage.
    pub chatgpt: Arc<FetchFn>,
    /// The ChatGPT bearer tokens `chatgpt` caches.
    pub chatgpt_tokens: Arc<AccessTokenCache>,
    /// grok.com usage.
    pub grok: Arc<dyn GrokFetch>,
    /// openrouter.ai, one client per key.
    pub openrouter: ClientFactory,
}

impl Fetchers {
    fn live(clock: &Arc<dyn Clock>) -> Result<Self, SetupError> {
        let version = Some(env!("CARGO_PKG_VERSION"));
        let http = |context, provider| {
            let hosts = auth_config_of(provider).map_or_else(Vec::new, |c| c.hosts);
            ProviderHttp::for_hosts(context, version, Arc::clone(clock), &hosts)
                .map_err(|e| SetupError::start(&e))
        };
        let tokens = Arc::new(AccessTokenCache::new());
        let router_clock = Arc::clone(clock);
        let openrouter: ClientFactory = Arc::new(move |key| {
            let fetcher = ReqwestFetcher::new(
                ROUTER_BASE_URL,
                key.clone(),
                version,
                Arc::clone(&router_clock),
            )?;
            Ok(OpenRouterUsageClient::new(
                Arc::new(fetcher),
                Arc::new(ZenEstimator),
            ))
        });
        Ok(Self {
            openrouter,
            claude: ClaudeUsageClient::new(
                http(ProviderErrorContext::Claude, ProviderId::Claude)?,
                DEFAULT_BASE_URL,
            )
            .into_fetch_fn(Arc::clone(clock)),
            chatgpt: ChatGptPoller::live_fetch(
                Arc::new(HttpTransport::new(http(
                    ProviderErrorContext::ChatGpt,
                    ProviderId::ChatGpt,
                )?)),
                Arc::clone(&tokens),
                Arc::clone(clock),
            ),
            chatgpt_tokens: tokens,
            grok: Arc::new(LiveGrokFetch::new(
                Arc::new(ReqwestTransport::new().map_err(|e| SetupError::start(&e))?),
                Arc::clone(clock),
                tokenmon_core::util::user_agent(version),
            )),
        })
    }
}

/// The runtime the requests run on. Swift may release the app's object from
/// any thread, so it shuts down without waiting.
struct Background(Option<Runtime>);

impl Background {
    fn start() -> Result<Self, SetupError> {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map(|runtime| Self(Some(runtime)))
            .map_err(|e| SetupError::start(&e))
    }

    fn get(&self) -> &Runtime {
        self.0.as_ref().expect("taken only when dropped")
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background();
        }
    }
}

/// The signed-in plans and their usage.
#[derive(uniffi::Object)]
pub struct TokenMon {
    runtime: Background,
    widget_dir: PathBuf,
    clock: Arc<dyn Clock>,
    readings: Arc<Readings>,
    log: Arc<ReadingLog>,
    /// Makes reading the plans and writing the snapshot one step.
    publishing: Mutex<()>,
    /// Lets one refresh run at a time.
    refreshing: tokio::sync::Mutex<()>,
    claude_session: Arc<CookieAuthSession>,
    chatgpt_session: Arc<CookieAuthSession>,
    grok_session: Arc<CookieAuthSession>,
    claude: Arc<ClaudeUsagePoller>,
    chatgpt: Arc<ChatGptPoller>,
    grok: Arc<GrokUsagePoller>,
    grok_hourly: Arc<GrokHourly>,
    grok_days: Arc<GrokDays>,
    settings: Arc<AppSettings>,
    openrouter: Arc<OpenRouter>,
}

impl TokenMon {
    /// [`TokenMon::open`] with the network and the clock passed in.
    ///
    /// # Errors
    /// The runtime would not start.
    pub fn with_fetchers(
        data_dir: &Path,
        widget_dir: &Path,
        storage: Arc<dyn SecretStorage>,
        clock: &Arc<dyn Clock>,
        fetchers: Fetchers,
    ) -> Result<Arc<Self>, SetupError> {
        let runtime = Background::start()?;
        // The pollers keep the runtime they are built on.
        let entered = runtime.get().enter();

        let vault = Arc::new(Vault::with_store(
            data_dir,
            Arc::new(KeychainVault(storage)),
        ));
        let session = |plan: Plan| {
            let config = auth_config_of(plan.provider()).expect("every plan signs in with cookies");
            let store: Arc<dyn CredentialStore> = Arc::new(SecretRoutingCredentialStore::new(
                Arc::clone(&vault),
                data_dir,
                &config.store_filename_prefix,
            ));
            Arc::new(CookieAuthSession::new(config, store, Arc::clone(clock)))
        };
        let claude_session = session(Plan::Claude);
        let chatgpt_session = session(Plan::ChatGpt);
        let grok_session = session(Plan::Grok);
        let readings = Arc::new(Readings::open(data_dir));
        for (plan, session) in [
            (Plan::Claude, &claude_session),
            (Plan::ChatGpt, &chatgpt_session),
            (Plan::Grok, &grok_session),
        ] {
            session.add_listener(Arc::new(ForgetOnNewAccount {
                readings: Arc::clone(&readings),
                plan,
            }));
        }
        let log = Arc::new(ReadingLog::open(data_dir, Arc::clone(clock)));
        // The plans whose history a Mac can hand over.
        for (plan, session) in [(Plan::Claude, &claude_session), (Plan::Grok, &grok_session)] {
            session.add_listener(Arc::new(EndLog {
                log: Arc::clone(&log),
                plan,
            }));
        }

        let settings = Arc::new(AppSettings::new(Arc::new(SettingsFile::open(
            data_dir.join("settings.json"),
        ))));
        let text: Arc<dyn TextStore> = Arc::new(FileBackedStringStore::new(data_dir, "usage_"));
        let claude = ClaudeUsagePoller::new(ClaudePollerDeps {
            settings: Arc::clone(&settings),
            auth: claude_session.clone(),
            hourly: HourlyDeltaActivityStore::new(
                Arc::clone(&text),
                "claude_hourly_today",
                Arc::clone(clock),
            ),
            daily: DailyQuotaDeltaStore::new(
                Arc::clone(&text),
                "claude_daily_usage",
                Arc::clone(clock),
            ),
            clock: Arc::clone(clock),
            fetch_usage: fetchers.claude,
            // There are no Claude Code logs on a phone.
            load_code_usage: no_code_usage(),
        });
        let (enabled, interval) = (Arc::clone(&settings), Arc::clone(&settings));
        let chatgpt = ChatGptPoller::new(ChatGptPollerConfig {
            session: chatgpt_session.clone(),
            clock: Arc::clone(clock),
            token_cache: fetchers.chatgpt_tokens,
            fetch: fetchers.chatgpt,
            is_enabled: Arc::new(move || enabled.snapshot().may_fetch(ProviderId::ChatGpt)),
            poll_interval: Arc::new(move |open| {
                interval.snapshot().poll_interval(ProviderId::ChatGpt, open)
            }),
            daily: DailyQuotaDeltaStore::new(
                Arc::clone(&text),
                "chatgpt_daily_usage",
                Arc::clone(clock),
            ),
        });
        let grok_hourly = Arc::new(GrokHourly::open(Arc::clone(&text), clock));
        let grok_days = Arc::new(GrokDays::open(
            Arc::clone(&grok_hourly),
            Arc::clone(&text),
            Arc::clone(clock),
        ));
        let grok = Arc::new(GrokUsagePoller::new(
            grok_session.clone(),
            GrokHistoryStore::open(
                Some(Box::new(FileBacking::in_dir(data_dir))),
                Arc::clone(clock),
            ),
            Arc::clone(clock),
            fetchers.grok,
            Some(grok_days.clone()),
        ));
        let (enabled, interval) = (Arc::clone(&settings), Arc::clone(&settings));
        let openrouter = Arc::new(OpenRouter::open(
            &vault,
            data_dir,
            clock,
            fetchers.openrouter,
            Arc::new(move || enabled.snapshot().may_fetch(ProviderId::OpenRouter)),
            Arc::new(move |open| {
                interval
                    .snapshot()
                    .poll_interval(ProviderId::OpenRouter, open)
            }),
        ));
        drop(entered);

        Ok(Arc::new(Self {
            runtime,
            widget_dir: widget_dir.to_owned(),
            clock: Arc::clone(clock),
            readings,
            log,
            publishing: Mutex::new(()),
            refreshing: tokio::sync::Mutex::new(()),
            claude_session,
            chatgpt_session,
            grok_session,
            claude,
            chatgpt,
            grok,
            grok_hourly,
            grok_days,
            settings,
            openrouter,
        }))
    }

    fn session(&self, plan: Plan) -> &Arc<CookieAuthSession> {
        match plan {
            Plan::Claude => &self.claude_session,
            Plan::ChatGpt => &self.chatgpt_session,
            Plan::Grok => &self.grok_session,
        }
    }

    fn is_on(&self, provider: ProviderId) -> bool {
        self.settings.snapshot().is_provider_enabled(provider)
    }

    fn state(&self, plan: Plan) -> PlanState {
        let session = self.session(plan).state();
        let mut breakdown = None;
        let mut pool = None;
        let mut saved = None;
        let (plan_name, mut limits, updated_at, error) = match plan {
            Plan::Claude => {
                let snapshot = self.claude.snapshot();
                pool = snapshot.as_ref().map(|s| pool_title(s.usage_pool()));
                saved = snapshot.as_ref().and_then(|s| s.saved_resets);
                let limits = snapshot.as_ref().map_or_else(Vec::new, |s| {
                    let window =
                        |w: &tokenmon_provider_claude::ClaudeUsageWindow, label, weekly| Limit {
                            label,
                            used_percent: w.used_percent,
                            resets_at: w.resets_at.map(|t| t.timestamp()),
                            caption: None,
                            weekly,
                            short: !weekly,
                        };
                    let five = s
                        .five_hour
                        .as_ref()
                        .map(|w| window(w, tokenmon_core::tr!("5-Hour Window"), false));
                    let week = s
                        .seven_day
                        .as_ref()
                        .map(|w| window(w, s.weekly_label(), true));
                    five.into_iter().chain(week).collect()
                });
                (
                    None,
                    limits,
                    snapshot.map(|s| s.fetched_at.timestamp()),
                    self.claude.last_error(),
                )
            }
            Plan::ChatGpt => {
                let snapshot = self.chatgpt.snapshot();
                pool = snapshot.as_ref().map(|s| pool_title(s.usage_pool()));
                saved = snapshot.as_ref().and_then(|s| s.saved_resets);
                let limits = snapshot.as_ref().map_or_else(Vec::new, |s| {
                    let weekly = s.weekly_window();
                    [
                        (&s.primary, tokenmon_core::tr!("5-Hour Window")),
                        (&s.secondary, tokenmon_core::tr!("Weekly")),
                    ]
                    .into_iter()
                    .filter_map(|(slot, fallback)| {
                        slot.as_ref().map(|w| Limit {
                            label: w.label(&fallback),
                            used_percent: w.used_percent,
                            resets_at: w.resets_at.map(|t| t.timestamp()),
                            caption: None,
                            weekly: weekly.is_some_and(|week| std::ptr::eq(week, w)),
                            short: w.window_seconds.is_some_and(|s| s <= SHORT_WINDOW_SECONDS),
                        })
                    })
                    .collect()
                });
                (
                    snapshot
                        .as_ref()
                        .map(tokenmon_provider_chatgpt::ChatGptSnapshot::display_plan_name),
                    limits,
                    snapshot.map(|s| s.fetched_at.timestamp()),
                    self.chatgpt.last_error(),
                )
            }
            Plan::Grok => {
                let snapshot = self.grok.snapshot();
                let limits = snapshot.as_ref().map_or_else(Vec::new, |s| {
                    vec![Limit {
                        label: tokenmon_core::tr!("Weekly"),
                        used_percent: s.used_percent,
                        resets_at: s.resets_at.map(|t| t.timestamp()),
                        caption: None,
                        weekly: true,
                        short: false,
                    }]
                });
                if let Some(s) = &snapshot {
                    breakdown = breakdown_of(&s.products);
                    pool = Some(tokenmon_core::tr!("Usage Pool Weekly"));
                    saved = self.grok.saved_resets();
                }
                (
                    None,
                    limits,
                    snapshot.map(|s| s.fetched_at.timestamp()),
                    self.grok.last_error(),
                )
            }
        };
        let ctx = PanelContext {
            now: self.clock.now(),
            calendar: Calendar::local(self.clock.as_ref()),
        };
        for limit in &mut limits {
            let at = limit
                .resets_at
                .and_then(|at| DateTime::from_timestamp(at, 0));
            limit.caption = ctx.limit_reset_caption(at, limit.used_percent);
        }
        PlanState {
            plan,
            on: self.is_on(plan.provider()),
            signed_in: session.is_signed_in,
            email: session.account_email,
            plan_name,
            limits,
            pool_title: pool,
            breakdown,
            resets: saved.map(|r| pill(r, plan.provider(), &ctx)),
            updated_at,
            // Being signed out is a state the app draws, not a failure.
            error: if session.is_signed_in {
                error.map(|e| e.to_string())
            } else {
                session.last_auth_error
            },
        }
    }

    /// Notes the day of each plan's latest reading.
    fn note_readings(&self) {
        let calendar = Calendar::local(self.clock.as_ref());
        for state in Plan::ALL.into_iter().map(|p| self.state(p)) {
            let read_at = state
                .updated_at
                .and_then(|at| DateTime::from_timestamp(at, 0));
            if let Some(at) = read_at.filter(|_| state.signed_in) {
                self.readings.record(state.plan, calendar.date_of(at));
            }
        }
    }

    /// The days `plan`'s own history has a reading for. Grok's keeps them
    /// longer than the list of days read does. Claude's and ChatGPT's keep
    /// only totals, and a day with a total is drawn without one.
    fn history_days(&self, plan: Plan, calendar: &Calendar<'_>) -> BTreeSet<NaiveDate> {
        match plan {
            Plan::Grok => self.grok.with_history(|history| {
                history
                    .recent()
                    .iter()
                    .map(|row| calendar.date_of(row.fetched_at))
                    .collect()
            }),
            Plan::Claude | Plan::ChatGpt => BTreeSet::new(),
        }
    }

    /// What the widgets show: the plans, the All page's cards and each plan's
    /// week and advice.
    fn write_snapshot(&self, plans: &[PlanState]) -> io::Result<()> {
        let now = self.clock.now();
        let calendar = Calendar::local(self.clock.as_ref());
        let tomorrow = calendar
            .start_of_day(calendar.start_of_day(now) + TimeDelta::hours(36))
            .timestamp();
        let page = self.overview();
        let today = TodayFigures {
            until: tomorrow,
            hours: page
                .hours
                .into_iter()
                .map(|hour| HourFigures {
                    segments: hour.segments,
                    label: hour.label,
                })
                .collect(),
            legend: page.legend,
            empty: page.empty,
        };
        let cards = page
            .cards
            .into_iter()
            .filter_map(|card| {
                // The share alone, which is all a widget has room for. A
                // provider with no limit keeps its dollar figure.
                let used = match card.source {
                    Source::OpenRouter if self.openrouter.share().is_none() => card.used_text,
                    _ => card.used_text.map(|_| percent_label(card.fraction * 100.0)),
                };
                let (left, updated_at) = match card.source {
                    Source::OpenRouter => (self.openrouter.left(), self.openrouter.updated_at()),
                    Source::Plan { plan } => {
                        let state = plans.iter().find(|s| s.plan == plan && s.signed_in)?;
                        (None, state.updated_at)
                    }
                };
                Some(CardFigures {
                    provider: card.source.provider().as_str().to_owned(),
                    title: card.title,
                    used,
                    fraction: card.fraction,
                    resets_at: card.resets_at,
                    window: match card.source {
                        Source::OpenRouter => self.openrouter.window(),
                        Source::Plan { .. } => None,
                    },
                    left,
                    updated_at,
                })
            })
            .collect();
        // The widgets list the plans, and start on the first, in the order of
        // the settings.
        let order = self.settings.snapshot().ordered_usage_providers();
        let mut plans = plans.to_vec();
        plans.sort_by_key(|state| order.iter().position(|p| *p == state.plan.provider()));
        snapshot::write(&self.widget_dir, &plans, cards, today, |state| {
            let week = self.daily_chart(state.plan, 0);
            let pace = week
                .as_ref()
                .and_then(|c| Some((c.tone?, c.footer.as_deref()?)));
            PlanExtras {
                advice: snapshot::advice(state, pace, tomorrow),
                pace: pace.map(|(tone, line)| Pace {
                    line: line.to_owned(),
                    tone,
                    until: tomorrow,
                }),
                days: week
                    .iter()
                    .flat_map(|c| c.columns.iter().map(DayFigures::from))
                    .collect(),
            }
        })
    }

    /// Reads every plan and gives the widget its copy.
    fn publish(&self) -> Dashboard {
        let _one_writer = self
            .publishing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let plans: Vec<PlanState> = Plan::ALL.into_iter().map(|p| self.state(p)).collect();
        let written = self.write_snapshot(&plans);
        let widget_error = written.err().map(|e| {
            tracing::warn!(error = %e, "the widget snapshot was not written");
            e.to_string()
        });
        Dashboard {
            plans,
            providers: switches::switches(&self.settings.snapshot()),
            widget_error,
        }
    }
}

#[uniffi::export]
impl TokenMon {
    /// Opens the stored sessions. `data_dir` is the app's own folder;
    /// `widget_dir` is the folder the widget reads.
    ///
    /// # Errors
    /// The HTTP client or the runtime would not start.
    #[uniffi::constructor]
    pub fn open(
        data_dir: &str,
        widget_dir: &str,
        storage: Arc<dyn SecretStorage>,
    ) -> Result<Arc<Self>, SetupError> {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let fetchers = Fetchers::live(&clock)?;
        Self::with_fetchers(
            Path::new(data_dir),
            Path::new(widget_dir),
            storage,
            &clock,
            fetchers,
        )
    }

    /// The plans as they are now, without a request.
    pub fn dashboard(&self) -> Dashboard {
        self.publish()
    }

    /// Fetches every signed-in plan. A call made while another runs waits its
    /// turn and fetches again: the pollers skip a fetch already in flight, so
    /// a plan signed in meanwhile would otherwise be missed.
    pub async fn refresh(&self) -> Dashboard {
        let _in_turn = self.refreshing.lock().await;
        let (claude, chatgpt) = (Arc::clone(&self.claude), Arc::clone(&self.chatgpt));
        let grok = Arc::clone(&self.grok);
        let openrouter = Arc::clone(&self.openrouter);
        // The other pollers check their switch themselves.
        let grok_on = self.is_on(ProviderId::Grok);
        let log = Arc::clone(&self.log);
        let work = self.runtime.get().spawn(async move {
            // Each plan is logged as soon as it is read: iOS can end the app
            // while another is still being asked.
            tokio::join!(
                log.during(Plan::Claude, claude.refresh_now(), || claude
                    .snapshot()
                    .and_then(claude_reading)),
                chatgpt.refresh_now(),
                async {
                    if grok_on {
                        let refresh = async {
                            grok.perform_refresh().await;
                            // Grok's history holds a new row in memory until it
                            // is flushed.
                            grok.flush_history();
                        };
                        log.during(Plan::Grok, refresh, || {
                            grok.snapshot().map(|s| grok_reading(&s))
                        })
                        .await;
                    }
                },
                openrouter.refresh()
            );
        });
        if let Err(e) = work.await {
            tracing::warn!(error = %e, "a refresh did not finish");
        }
        self.note_readings();
        self.publish()
    }

    /// The plan's windows, with each reset worded for this moment.
    pub fn limits(&self, plan: Plan) -> Vec<Limit> {
        self.state(plan).limits
    }

    /// The daily budget of the plan's week `week_offset` weeks from this one
    /// (0 or less), or `None` while there are no figures to draw.
    pub fn daily_chart(&self, plan: Plan, week_offset: i32) -> Option<DailyChart> {
        if !self.session(plan).state().is_signed_in {
            return None;
        }
        let now = self.clock.now();
        let calendar = Calendar::local(self.clock.as_ref());
        let context = |used, resets_at| ChartContext {
            provider: plan.provider(),
            noun: noun_for(plan.provider()),
            period_used_percent: used,
            period_start: None,
            resets_at,
            week_offset,
            now,
            calendar: &calendar,
        };
        let input = match plan {
            Plan::Claude => {
                let snapshot = self.claude.snapshot()?;
                let used = snapshot.seven_day.as_ref().map(|w| w.used_percent);
                let ctx = context(used, self.claude.weekly_resets_at(now));
                cycle_input(&ctx, |offset: WeekOffset| {
                    daily_input(&self.claude.daily_budget_days_at(offset), &ctx)
                })
            }
            Plan::ChatGpt => {
                let snapshot = self.chatgpt.snapshot()?;
                let used = snapshot.weekly_window().map(|w| w.used_percent);
                let ctx = context(used, self.chatgpt.weekly_resets_at(now));
                cycle_input(&ctx, |offset| {
                    daily_input(&self.chatgpt.daily_budget_days_at(offset), &ctx)
                })
            }
            Plan::Grok => {
                let snapshot = self.grok.snapshot()?;
                let ctx = context(Some(snapshot.used_percent), snapshot.resets_at);
                cycle_input(&ctx, |offset| {
                    let week = self.grok.week(i64::from(offset.get()))?;
                    let week = with_counted_growth(week, &self.grok_days.spent_by_day());
                    grok_week_input(&week, &ctx)
                })
            }
        }?;
        let panel = PanelContext {
            now,
            calendar: Calendar::local(self.clock.as_ref()),
        };
        let vm = build_daily_budget(&input, &panel)?;
        let kept = self.history_days(plan, &panel.calendar);
        Some(chart::chart(&input, vm, |day| {
            self.readings.was_read(plan, day) || kept.contains(&day)
        }))
    }

    /// The alert setting.
    pub fn alert_settings(&self) -> AlertSettings {
        let (lowest, highest) = THRESHOLD_RANGE;
        let settings = self.settings.snapshot();
        AlertSettings {
            enabled: settings.threshold_enabled,
            percent: settings.threshold_percent.round() as u32,
            lowest: lowest as u32,
            highest: highest as u32,
        }
    }

    /// Turns the alert on or off.
    pub fn set_alerts_enabled(&self, on: bool) {
        self.settings.set_threshold_enabled(on);
    }

    /// Sets the share used that raises an alert.
    pub fn set_alert_percent(&self, percent: u32) {
        self.settings.set_threshold_percent(f64::from(percent));
    }

    /// The alerts due from the figures held, each one once per window. Call
    /// only when a notification can be shown: an alert returned here counts as
    /// delivered.
    pub fn due_alerts(&self) -> Vec<Alert> {
        let sink = Arc::new(RecordingNotifier::default());
        let notifier = ThresholdNotifier::new(self.settings.file(), sink.clone());
        let settings = self.settings.snapshot();
        let figures = [
            (
                Plan::Claude,
                self.claude.headline_used_percent(),
                self.claude.headline_resets_at(),
            ),
            (
                Plan::ChatGpt,
                self.chatgpt.headline_used_percent(),
                self.chatgpt.headline_resets_at(),
            ),
            (
                Plan::Grok,
                self.grok.headline_used_percent(),
                self.grok.headline_resets_at(),
            ),
        ];
        for (plan, used, resets_at) in figures {
            let state = self.session(plan).state();
            let used = used.filter(|_| self.is_on(plan.provider()));
            // A window that has ended says nothing about the one now.
            let ended = resets_at.is_some_and(|at| at <= self.clock.now());
            if let Some(used) = used.filter(|_| state.is_signed_in && !ended) {
                notifier.evaluate(
                    plan.provider(),
                    used,
                    &settings,
                    state.account_email.as_deref(),
                    resets_at,
                );
            }
        }
        if let Some((used, resets_at)) = self.openrouter.headline()
            && self.is_on(ProviderId::OpenRouter)
            && resets_at.is_none_or(|at| at > self.clock.now())
        {
            notifier.evaluate(ProviderId::OpenRouter, used, &settings, None, resets_at);
        }
        sink.alerts().iter().map(Alert::from).collect()
    }

    /// The All page.
    pub fn overview(&self) -> Overview {
        let states: Vec<(PlanState, bool)> = Plan::ALL
            .into_iter()
            .map(|p| (self.state(p), self.session(p).state().needs_sign_in))
            .filter(|(state, _)| state.on)
            .collect();
        let calendar = Calendar::local(self.clock.as_ref());
        let today = calendar.date_of(self.clock.now());
        let hourly = [
            (
                HourSeries::Claude,
                Plan::Claude,
                self.claude.hourly_weights(),
            ),
            (HourSeries::Grok, Plan::Grok, self.grok_hourly.read()),
        ];
        // Only a signed-in plan's hours, and only when they are today's.
        let series: Vec<(HourSeries, [f64; 24])> = hourly
            .into_iter()
            .filter(|(_, plan, (start, _))| {
                self.is_on(plan.provider())
                    && self.session(*plan).state().is_signed_in
                    && calendar.date_of(*start) == today
            })
            .map(|(series, _, (_, weights))| (series, weights))
            .collect();
        let ctx = PanelContext {
            now: self.clock.now(),
            calendar,
        };
        let router_on = self.is_on(ProviderId::OpenRouter);
        // Grok's card splits its pool between the products, as the desktop's does.
        let grok_split = pool_split(self.grok.snapshot().and_then(|s| pool_shares(&s)));
        let mut page = overview::overview(
            &states,
            grok_split.as_ref(),
            self.openrouter.card().filter(|_| router_on).as_ref(),
            self.openrouter.reset().filter(|_| router_on),
            &series,
            &ctx,
        );
        let order = switches::switches(&self.settings.snapshot());
        page.cards
            .sort_by_key(|card| order.iter().position(|s| s.source == card.source));
        page
    }

    /// A new sign-in window for `plan`.
    pub fn sign_in(&self, plan: Plan) -> Arc<SignIn> {
        let config = sign_in_config(plan.provider()).expect("every plan has a sign-in window");
        let settings = Arc::clone(&self.settings);
        let log = Arc::clone(&self.log);
        SignIn::new(
            &config,
            Arc::clone(self.session(plan)),
            Box::new(move || {
                log.forget(plan);
                switches::set(&settings, plan.provider(), true);
            }),
        )
    }

    /// The `OpenRouter` page as it is now.
    pub fn open_router_page(&self, show_all_models: bool) -> OpenRouterPage {
        self.openrouter.page(self.clock.as_ref(), show_all_models)
    }

    /// Keeps an API key in the Keychain. The next refresh uses it.
    ///
    /// # Errors
    /// The key is empty, is not an `OpenRouter` key or could not be stored.
    pub fn save_open_router_key(&self, key: &str) -> Result<(), KeyError> {
        self.openrouter.save_key(key)?;
        switches::set(&self.settings, ProviderId::OpenRouter, true);
        Ok(())
    }

    /// Forgets the API key and its figures.
    pub fn remove_open_router_key(&self) {
        self.openrouter.remove_key();
    }

    /// Turns a provider on or off; the only one on stays on. A provider that is
    /// off stays signed in.
    pub fn set_provider_on(&self, source: Source, on: bool) -> Dashboard {
        switches::set(&self.settings, source.provider(), on);
        self.publish()
    }

    /// Ends the first run: the providers signed in to are on, the others off.
    pub fn finish_setup(&self) -> Dashboard {
        let signed_in = Plan::ALL
            .into_iter()
            .filter(|p| self.session(*p).state().is_signed_in)
            .map(Plan::provider)
            .chain(
                self.openrouter
                    .key_saved()
                    .then_some(ProviderId::OpenRouter),
            )
            .collect();
        switches::choose(&self.settings, &signed_in);
        self.publish()
    }

    /// Forgets the plan's session and figures.
    pub fn sign_out(&self, plan: Plan) -> Dashboard {
        self.session(plan).sign_out();
        self.publish()
    }
}
