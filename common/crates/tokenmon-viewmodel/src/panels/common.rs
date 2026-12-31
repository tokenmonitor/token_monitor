//! Types and builders shared by every panel view model: context, status,
//! header, tracks, footers, metric grids, model rows and the daily-budget bars.
//!
//! Inputs are small structs owned by this crate; `From` impls from the
//! provider crates' snapshot types are added once those land.

use chrono::{DateTime, NaiveDate, Utc};
use tokenmon_core::update::UpdateState;
use tokenmon_core::usage::{
    Calendar, DailyBudget, PaceHeadroom, SavedResets, UsageSource, api_value_text,
};
use tokenmon_core::util::format::Format;
use tokenmon_core::{ProviderId, Srgb, tr, tr_noop};

use crate::kit::week::WeekOffset;
use crate::kit::{daily as kit_daily, hover as kit_hover};

use super::format;

/// Fixed geometry from spec 04 section 3.
pub mod geometry {
    /// Panel width.
    pub const PANEL_WIDTH: f64 = 420.0;
    /// Daily bar stem height.
    pub const STEM_HEIGHT: f64 = 68.0;
    /// Daily bar stem width.
    pub const STEM_WIDTH: f64 = 12.0;
    /// Inner width available to a card's content (420 - 2*12 - 2*12).
    pub const CARD_INNER_WIDTH: f64 = 372.0;
}

/// Wall-clock inputs for display: "now" and the local calendar.
///
/// The calendar resolves the UTC offset per instant, so a reset caption on
/// the far side of a DST change uses the offset in effect at the reset.
#[derive(Debug, Clone, Copy)]
pub struct PanelContext<'a> {
    /// Current instant (from the injected clock).
    pub now: DateTime<Utc>,
    /// Local calendar used for all calendar formatting.
    pub calendar: Calendar<'a>,
}

impl PanelContext<'_> {
    /// Local calendar day containing `now`.
    pub fn today(&self) -> NaiveDate {
        self.calendar.date_of(self.now)
    }

    /// `Resets EEE dd MMMM h:mma` caption.
    pub fn reset_caption(&self, at: DateTime<Utc>) -> String {
        format::reset_caption(at, self.calendar.offset_at(at))
    }

    /// Uses a window's own reset clock, with countdown wording at full usage.
    pub fn limit_reset_caption(&self, at: Option<DateTime<Utc>>, used: f64) -> Option<String> {
        if used >= 100.0 {
            Some(format::exhausted_reset_caption(at, self.now))
        } else {
            at.map(|t| self.reset_caption(t))
        }
    }
}

/// Auth and poller state a panel needs (merged from `AuthSession` + poller).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProviderStatus {
    /// `auth.needsSignIn`.
    pub needs_sign_in: bool,
    /// `auth.lastAuthError != nil`.
    pub has_auth_error: bool,
    /// `poller.isRefreshing`.
    pub is_refreshing: bool,
    /// `poller.lastError`.
    pub last_error: Option<String>,
    /// `poller.lastRefreshedAt`.
    pub last_refreshed_at: Option<DateTime<Utc>>,
}

/// Which of the four top-level states a panel is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    /// No session; shows the sign-in prompt.
    SignedOut,
    /// Session rejected; shows the error and `Sign In Again…` (Grok).
    SessionExpired,
    /// Signed in but no snapshot yet (loading or error text).
    Waiting,
    /// A snapshot exists; the usage body is present.
    Usage,
}

/// A button that opens a provider's sign-in window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInAction {
    /// Button label.
    pub label: String,
    /// Provider whose sign-in window opens (Grokbot opens Cursor).
    pub provider: ProviderId,
}

impl SignInAction {
    /// `Sign In to <displayName>…`.
    pub fn to_provider(provider: ProviderId) -> Self {
        Self {
            label: tr!("Sign In to {}…", provider.display_name()),
            provider,
        }
    }

    /// `Sign In Again…`.
    pub fn again(provider: ProviderId) -> Self {
        Self {
            label: tr!("Sign In Again…"),
            provider,
        }
    }
}

/// Provider header row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderVm {
    /// Provider whose logo is shown.
    pub provider: ProviderId,
    /// Title text.
    pub title: String,
    /// Optional trailing meta label (plan name, budget source).
    pub meta: Option<String>,
}

impl HeaderVm {
    /// Header with the given title and no meta.
    pub fn new(provider: ProviderId, title: &str) -> Self {
        Self {
            provider,
            title: title.to_owned(),
            meta: None,
        }
    }

    /// Header with a meta label.
    #[must_use]
    pub fn with_meta(mut self, meta: Option<String>) -> Self {
        self.meta = meta;
        self
    }
}

/// A whole provider panel: frame plus an optional provider-specific body.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelVm<U> {
    /// Header row.
    pub header: HeaderVm,
    /// Top-level state.
    pub kind: PanelKind,
    /// Explanatory text for non-usage states.
    pub message: Option<String>,
    /// Primary sign-in button for non-usage states.
    pub sign_in: Option<SignInAction>,
    /// Usage body when `kind == Usage`.
    pub usage: Option<U>,
}

impl<U> PanelVm<U> {
    /// A non-usage panel.
    pub fn frame(
        header: HeaderVm,
        kind: PanelKind,
        message: Option<String>,
        sign_in: Option<SignInAction>,
    ) -> Self {
        Self {
            header,
            kind,
            message,
            sign_in,
            usage: None,
        }
    }

    /// A usage panel.
    pub fn with_usage(header: HeaderVm, usage: U) -> Self {
        Self {
            header,
            kind: PanelKind::Usage,
            message: None,
            sign_in: None,
            usage: Some(usage),
        }
    }
}

/// `Refreshing…` while refreshing, else the error, else the fallback (an English
/// message id marked with `tr_noop!`; it is translated here).
pub fn waiting_message(status: &ProviderStatus, fallback: &str) -> String {
    if status.is_refreshing {
        tr!("Refreshing…")
    } else {
        status
            .last_error
            .clone()
            .unwrap_or_else(|| tokenmon_core::i18n::tr(fallback).into_owned())
    }
}

/// Builds the standard (Claude/ChatGPT/OpenCode/Cursor/Grokbot) non-usage
/// frames. With a snapshot there is none: the header and the snapshot come back
/// as the error, for the caller to build the body from.
pub fn standard_frame<'a, S, U>(
    header: HeaderVm,
    status: &ProviderStatus,
    snapshot: Option<&'a S>,
    sign_in_text: &str,
    sign_in: SignInAction,
) -> Result<PanelVm<U>, (HeaderVm, &'a S)> {
    if let Some(snapshot) = snapshot {
        return Err((header, snapshot));
    }
    if status.needs_sign_in {
        return Ok(PanelVm::frame(
            header,
            PanelKind::SignedOut,
            Some(tokenmon_core::i18n::tr(sign_in_text).into_owned()),
            Some(sign_in),
        ));
    }
    Ok(PanelVm::frame(
        header,
        PanelKind::Waiting,
        Some(waiting_message(status, tr_noop!("No usage data yet."))),
        None,
    ))
}

/// A labelled usage track (`SlimUsageTrack`).
#[derive(Debug, Clone, PartialEq)]
pub struct TrackVm {
    /// Left label.
    pub label: String,
    /// Whether the label row is drawn.
    pub show_label: bool,
    /// `N% Used`.
    pub used_text: String,
    /// Fill fraction `0..=1`.
    pub fraction: f64,
    /// Fill color.
    pub color: Srgb,
    /// Caption under the track.
    pub caption: Option<String>,
    /// Caption is drawn in the warning (orange) color.
    pub caption_is_warning: bool,
}

impl TrackVm {
    /// Builds a track from a raw percent.
    pub fn new(label: &str, percent: f64, color: Srgb, caption: Option<String>) -> Self {
        Self {
            label: label.to_owned(),
            show_label: true,
            used_text: format::percent_used(percent),
            fraction: format::clamp_percent(percent) / 100.0,
            color,
            caption,
            caption_is_warning: false,
        }
    }

    /// Hides the label row.
    #[must_use]
    pub fn without_label(mut self) -> Self {
        self.show_label = false;
        self
    }
}

/// Stale-data caption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleVm {
    /// The error message.
    pub message: String,
    /// `Showing data from <age> ago.` when a refresh time is known.
    pub age_line: Option<String>,
}

impl StaleVm {
    /// Builds from the poller state; `None` when there is no error.
    pub fn from_status(status: &ProviderStatus, ctx: &PanelContext) -> Option<Self> {
        status.last_error.as_ref().map(|message| Self {
            message: message.clone(),
            age_line: status
                .last_refreshed_at
                .map(|t| tr!("Showing data from {} ago.", format::age_text(t, ctx.now))),
        })
    }
}

/// Sign-out control (idle icon, confirm text on click).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignOutVm {
    /// Provider signed out (Grokbot names Cursor).
    pub provider: ProviderId,
    /// `Are you sure you want to sign out of <name>?`.
    pub confirm_text: String,
}

impl SignOutVm {
    /// Tooltip of the idle icon.
    pub const TOOLTIP: &'static str = tr_noop!("Sign out");
    /// Label of the confirm button.
    pub const CONFIRM_TOOLTIP: &'static str = tr_noop!("Yes");
    /// Label of the cancel button.
    pub const CANCEL_TOOLTIP: &'static str = tr_noop!("Cancel");

    /// Control for `provider`.
    pub fn new(provider: ProviderId) -> Self {
        Self {
            provider,
            confirm_text: tokenmon_core::confirm::sign_out_question(provider.display_name()),
        }
    }
}

/// Bottom-of-panel controls shared by all usage bodies.
#[derive(Debug, Clone, PartialEq)]
pub struct FooterVm {
    /// Stale caption when `lastError` is set.
    pub stale: Option<StaleVm>,
    /// `Sign In Again…` when the session needs sign-in.
    pub sign_in_again: Option<SignInAction>,
    /// Sign-out control.
    pub sign_out: Option<SignOutVm>,
    /// "Resets available" pill on the sign-out row, when the account has
    /// saved usage-limit resets.
    pub saved_resets: Option<SavedResetsVm>,
}

/// "Resets available" pill with the count of saved usage-limit resets. The
/// tooltip names the next expiry where the provider reports one.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedResetsVm {
    /// Pill label.
    pub label: &'static str,
    /// The count, as a number.
    pub count_text: String,
    /// Tooltip: `Next expires <date>`, or the generic text without a date.
    pub help: String,
    /// Provider accent the pill is tinted with; the warning orange while a
    /// reset is about to expire ([`Self::expires_soon`]).
    pub accent: Srgb,
    /// A saved reset expires within [`Self::WARNING_DAYS`] days: use it or lose it.
    pub expires_soon: bool,
}

impl SavedResetsVm {
    /// A reset expiring within this many days is flagged.
    pub const WARNING_DAYS: i64 = 7;
    /// The warning tint, the same orange as the other warnings in the panel.
    pub const WARNING_ACCENT: Srgb = Srgb::rgb(1.0, 140.0 / 255.0, 0.0);
    /// The pill's label.
    pub const LABEL: &'static str = tr_noop!("Resets available");
    /// Tooltip when the provider reports no expiry.
    pub const GENERIC_HELP: &'static str = tr_noop!("Saved usage-limit resets");

    /// The pill for `resets`, tinted with `provider`'s accent; the expiry is
    /// shown in the local zone of `ctx`.
    pub fn new(resets: &SavedResets, provider: ProviderId, ctx: &PanelContext) -> Self {
        let expires_soon = resets.next_expiry().is_some_and(|at| {
            at > ctx.now && at - ctx.now <= chrono::Duration::days(Self::WARNING_DAYS)
        });
        let help = resets.next_expiry().map_or_else(
            || tokenmon_core::i18n::tr(Self::GENERIC_HELP).into_owned(),
            |at| {
                let date = Format::reset_date(
                    at,
                    Format::DEFAULT_RESET_PATTERN,
                    ctx.calendar.offset_at(at),
                );
                if expires_soon {
                    tr!("Use it before it expires: {}", date)
                } else {
                    tr!("Next expires {}", date)
                }
            },
        );
        Self {
            label: Self::LABEL,
            count_text: resets.count().to_string(),
            help,
            accent: if expires_soon {
                Self::WARNING_ACCENT
            } else {
                provider.accent()
            },
            expires_soon,
        }
    }
}

/// "Update available" pill at the bottom of the panel: pressing it installs
/// the release on macOS and opens the download page on Windows and Linux; the
/// tooltip says which and names the version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatePillVm {
    /// `Update available`, or `Installing update…` while installing.
    pub label: &'static str,
    /// Tooltip with the version.
    pub help: String,
    /// The checker's status message, shown as a caption beneath the pill.
    pub status: Option<String>,
    /// False while a check or install is running.
    pub enabled: bool,
}

impl UpdatePillVm {
    /// The pill for the checker's `state`; `None` until a newer release is
    /// found.
    pub fn from_state(state: &UpdateState) -> Option<Self> {
        let release = state.available_release.as_ref()?;
        let (label, help) = if state.is_installing {
            (
                tr_noop!("Installing update\u{2026}"),
                tr!("Installing TokenMon {}", release.version),
            )
        } else {
            (
                tr_noop!("Update available"),
                if cfg!(target_os = "macos") {
                    tr!("Download, verify, and install TokenMon {}", release.version)
                } else {
                    format!("TokenMon {} · tokenmon.xyz", release.version)
                },
            )
        };
        Some(Self {
            label,
            help,
            status: state.status_message.clone(),
            enabled: state.can_act(),
        })
    }
}

impl FooterVm {
    /// Standard footer: stale caption, optional sign-in-again, sign-out of `sign_out_provider`.
    pub fn standard(
        status: &ProviderStatus,
        ctx: &PanelContext,
        sign_in_provider: ProviderId,
        sign_out_provider: ProviderId,
    ) -> Self {
        Self {
            stale: StaleVm::from_status(status, ctx),
            sign_in_again: status
                .needs_sign_in
                .then(|| SignInAction::again(sign_in_provider)),
            sign_out: Some(SignOutVm::new(sign_out_provider)),
            saved_resets: None,
        }
    }

    /// Adds the "Resets available" pill when the account has saved resets.
    #[must_use]
    pub fn with_saved_resets(
        self,
        resets: Option<SavedResets>,
        provider: ProviderId,
        ctx: &PanelContext,
    ) -> Self {
        Self {
            saved_resets: resets.map(|r| SavedResetsVm::new(&r, provider, ctx)),
            ..self
        }
    }
}

/// One cell of a metric grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricVm {
    /// Header (uppercased by the renderer).
    pub title: String,
    /// Value text.
    pub value: String,
}

impl MetricVm {
    /// Builds a cell.
    pub fn new(title: &str, value: String) -> Self {
        Self {
            title: title.to_owned(),
            value,
        }
    }
}

/// A 2x2 grid of stats and where its figures were counted. The source has no
/// default: a grid of figures read from this PC's logs says "This PC" (a tag
/// under the cells, and "on this PC" in each cell's spoken title), and a grid
/// of account figures (Cursor, OpenRouter) says nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricGridVm {
    /// Where the figures were counted.
    pub source: UsageSource,
    /// The cells, row-major.
    pub stats: Vec<MetricVm>,
}

impl MetricGridVm {
    /// A grid whose cells were counted at `source`.
    pub fn new(source: UsageSource, stats: Vec<MetricVm>) -> Self {
        Self { source, stats }
    }

    /// The small tag under the cells ("This PC"); `None` for account figures.
    pub fn tag(&self) -> Option<String> {
        self.source.tag()
    }

    /// What a screen reader says for a cell's title: "Tokens this month on
    /// this PC" for local figures, the plain title for account figures.
    pub fn spoken_title(&self, stat: &MetricVm) -> String {
        self.source.qualifying(&stat.title)
    }
}

/// One model row with a share bar.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelRowVm {
    /// Display name.
    pub name: String,
    /// Right-aligned cost text.
    pub cost_text: String,
    /// Optional small tag (`revealed`).
    pub tag: Option<String>,
    /// Share bar fraction `0..=1`.
    pub share_fraction: f64,
    /// Share bar color.
    pub color: Srgb,
    /// Floating label shown while the row is hovered (Claude's models).
    pub hover: Option<HoverCardVm>,
    /// Logo key (`Logos.image`) of the company behind the model, drawn in a
    /// round badge before the name; `None`
    /// draws no badge.
    pub logo: Option<&'static str>,
}

/// The logo key of the company behind a model name or id. Companies without
/// an asset (Muse, unknown) return `None` and get no badge.
///
/// ```
/// use tokenmon_viewmodel::panels::common::company_logo_key;
/// assert_eq!(company_logo_key("claude-opus-5-5"), Some("anthropic"));
/// assert_eq!(company_logo_key("Qwen3 Coder"), Some("alibaba"));
/// assert_eq!(company_logo_key("muse-spark"), Some("meta"));
/// assert_eq!(company_logo_key("something else"), None);
/// ```
pub fn company_logo_key(model: &str) -> Option<&'static str> {
    let id = model.to_lowercase();
    let has = |needle: &str| id.contains(needle);
    if has("muse-spark") || has("muse_spark") {
        Some("meta")
    } else if has("kimi") {
        Some("kimi")
    } else if has("qwen") {
        Some("alibaba")
    } else if has("glm") {
        Some("zai")
    } else if has("mimo") || has("minimax") {
        Some("minimax")
    } else if has("deepseek") {
        Some("deepseek")
    } else if has("nvidia") {
        Some("nvidia")
    } else if has("muse") {
        None
    } else if has("claude") || has("anthropic") {
        Some("anthropic")
    } else if has("gpt") || has("openai") {
        Some("openai")
    } else if has("llama") || has("meta") {
        Some("meta")
    } else {
        None
    }
}

/// The large token total of a hover label and where its tokens were counted,
/// which sets the unit's wording ("tokens", or "tokens on this PC"). There is
/// no default source, so every hover label's author decides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoverTotalVm {
    /// `Format.tokens(total)`.
    pub text: String,
    /// Where the tokens were counted.
    pub source: UsageSource,
}

impl HoverTotalVm {
    /// The words after the total: `tokens`, or `tokens on this PC`.
    pub fn unit(&self) -> String {
        self.source.tokens_unit()
    }
}

/// A floating hover label's text: the daily bars and the Claude model rows
/// both fill it, so every label looks the same.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HoverCardVm {
    /// First line naming what it describes.
    pub title: String,
    /// Secondary one-line summary under the title.
    pub caption: Option<String>,
    /// Large token total with where it was counted; `None` hides the token
    /// block.
    pub total: Option<HoverTotalVm>,
    /// Value beside the total (`≈ $12.40`).
    pub value: Option<String>,
    /// Breakdown rows under the total.
    pub rows: Vec<(String, String)>,
    /// A second grid under a rule (the day's top models).
    pub extra_rows: Vec<(String, String)>,
    /// Caption under a rule (last month's totals).
    pub note: Option<String>,
    /// Semibold closing line (the change against last month).
    pub verdict: Option<String>,
}

/// A models card: collapsible or not, with an optional `View all` toggle.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelsCardVm {
    /// Section title.
    pub title: String,
    /// Where the rows' figures were counted; local lists carry the "This PC"
    /// tag beside the header. Required so no list goes unlabelled by default.
    pub source: UsageSource,
    /// Header is a collapsible button.
    pub collapsible: bool,
    /// Section is expanded (always true when not collapsible).
    pub expanded: bool,
    /// Rows shown now (empty while collapsed).
    pub rows: Vec<ModelRowVm>,
    /// `View all` / `Show less` when there are more than 3 rows.
    pub toggle_label: Option<&'static str>,
}

impl ModelsCardVm {
    /// Rows shown before `View all`.
    pub const COLLAPSED_ROWS: usize = 3;

    /// What a screen reader says for the header: "Models This Month on this
    /// PC" for local lists, the plain title otherwise.
    pub fn spoken_title(&self) -> String {
        self.source.qualifying(&self.title)
    }

    /// Applies the 3-row truncation.
    pub fn new(
        title: &str,
        source: UsageSource,
        collapsible: bool,
        expanded: bool,
        mut rows: Vec<ModelRowVm>,
        show_all: bool,
    ) -> Self {
        let expanded = expanded || !collapsible;
        if !expanded {
            rows.clear();
        }
        let toggle_label = (rows.len() > Self::COLLAPSED_ROWS).then_some(if show_all {
            tr_noop!("Show less")
        } else {
            tr_noop!("View all")
        });
        if !show_all {
            rows.truncate(Self::COLLAPSED_ROWS);
        }
        Self {
            title: title.to_owned(),
            source,
            collapsible,
            expanded,
            rows,
            toggle_label,
        }
    }
}

// ---------------------------------------------------------------------------
// Daily budget bars
// ---------------------------------------------------------------------------

/// Per-day token breakdown for the hover label.
#[derive(Debug, Clone, PartialEq)]
pub struct TokensInput {
    /// Where the counts were taken; local counts read "on this PC". Required
    /// so no provider's tokens go unlabelled by default.
    pub source: UsageSource,
    /// Total tokens.
    pub total: u64,
    /// Input tokens.
    pub input: u64,
    /// Output tokens.
    pub output: u64,
    /// Cache-read tokens.
    pub cache_read: u64,
    /// Cache-write tokens.
    pub cache_write: u64,
    /// Estimated cost.
    pub cost_usd: f64,
    /// Some usage had no known price.
    pub has_unpriced: bool,
    /// `(model name, tokens)` sorted by the caller.
    pub models: Vec<(String, u64)>,
}

impl TokensInput {
    /// A day with no tokens, counted from `source`.
    pub fn new(source: UsageSource) -> Self {
        Self {
            source,
            total: 0,
            input: 0,
            output: 0,
            cache_read: 0,
            cache_write: 0,
            cost_usd: 0.0,
            has_unpriced: false,
            models: Vec::new(),
        }
    }
}

/// One bar of a daily-budget chart.
#[derive(Debug, Clone, PartialEq)]
pub struct DayInput {
    /// Local calendar day.
    pub date: NaiveDate,
    /// Percent of the pool spent that day.
    pub spent: f64,
    /// Daily allowance percent.
    pub budget: f64,
    /// Day belongs to the window before an early provider reset.
    pub is_prior_window: bool,
    /// Spent exceeded the allowance.
    pub is_over_budget: bool,
    /// Optional per-day tokens.
    pub tokens: Option<TokensInput>,
}

/// `weekly` or `monthly` (hover wording).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllowanceNoun {
    /// Weekly pool.
    Weekly,
    /// Monthly pool.
    Monthly,
}

impl AllowanceNoun {
    /// Lowercase noun.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
        }
    }
}

/// Which footer rules apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FooterKind {
    /// Generic `DailyBudgetBarsView` rules.
    Generic,
    /// Grok chart: pace, else the estimate note when `show_estimate_note`.
    GrokWeek {
        /// `week.isEstimated || !week.hasDailyData`.
        show_estimate_note: bool,
    },
}

/// Which week arrows of a daily-budget chart can be pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeekArrows {
    /// Previous: the history holds days before this page.
    pub previous: bool,
    /// Next: this page is an earlier one (`offset < 0`).
    pub next: bool,
}

/// Everything a daily-budget card needs.
#[derive(Debug, Clone, PartialEq)]
pub struct DailyBudgetInput {
    /// The seven bars of the page, oldest first. The first is the first day
    /// of the provider's allowance window (or of the monthly page), and days
    /// after today are included.
    pub days: Vec<DayInput>,
    /// Whole days of the allowance period after the last bar. Monthly pages
    /// leave days behind them; the Forecast fills those before any bar.
    pub later_days: u32,
    /// Fill color (accent).
    pub accent: Srgb,
    /// Weekly or monthly.
    pub noun: AllowanceNoun,
    /// Pace headroom from `DailyBudget::pace_headroom`; its caption comes from
    /// core's `DailyBudget::pace_caption`, and the Forecast pours its
    /// overspend into the days to come.
    pub pace: Option<PaceHeadroom>,
    /// Footer rules.
    pub footer_kind: FooterKind,
    /// Live footer and Forecast shown (false for past pages).
    pub show_live_footer: bool,
    /// The week arrows; `None` hides them.
    pub arrows: Option<WeekArrows>,
    /// Minimum fill fraction that draws a fill (0.005 generic, 0 for Grok).
    pub fill_threshold: f64,
}

/// Hover label content for a day.
#[derive(Debug, Clone, PartialEq)]
pub struct HoverVm {
    /// `EEEE, MMM d`.
    pub title: String,
    /// Usage line when the provider supplied a bar for this date.
    pub usage_line: Option<String>,
    /// Token block when tokens exist.
    pub tokens: Option<HoverTokensVm>,
}

/// Token block of the hover label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoverTokensVm {
    /// `Format.tokens(total)`.
    pub total_text: String,
    /// Where the tokens were counted ("on this PC" when local).
    pub source: UsageSource,
    /// `≈ $X.XX[+]` when cost > 0.
    pub cost_text: Option<String>,
    /// Input/Output/Cache read/Cache write rows.
    pub rows: Vec<(String, String)>,
    /// Up to 3 model rows.
    pub models: Vec<(String, String)>,
}

/// How much of a day still to come earlier days have already used up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PourTone {
    /// The whole daily allowance is free.
    Free,
    /// Part of the day is used up by earlier days.
    Partial,
    /// Nothing is left of the day.
    Empty,
}

/// Colour of the footer line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FooterTone {
    /// There is pool to spare.
    Good,
    /// Little or nothing to spare.
    Warning,
    /// Over pace, or over today's allowance when no pace is known.
    Risk,
}

/// A day as the Usage view draws it on the live page: the overspend of earlier days poured into
/// it, the last day of the period first and today last.
#[derive(Debug, Clone, PartialEq)]
pub struct PouredBar {
    /// Fill height in px (0 = no fill). For a day still to come, the part
    /// already used up; for today, its own use plus that part, drawn behind
    /// today's usage fill.
    pub fill_height: f64,
    /// The label under the bar: `N%` of a day still to come already used up
    /// by earlier days (`0%` when it is clear), or today's own use.
    pub value_label: String,
    /// The column is today: its label is its own use, in the usage colour.
    pub today: bool,
    /// How much of the day is used up.
    pub tone: PourTone,
    /// Hover label of the day.
    pub hover: HoverVm,
}

/// A day still to come as the Forecast draws it: whether the current pace
/// covers it.
#[derive(Debug, Clone, PartialEq)]
pub struct AheadVm {
    /// `None` without a pace to project from, and on or after the reset.
    pub covered: Option<bool>,
    /// Hover label of the day.
    pub hover: HoverVm,
}

/// One rendered column.
#[derive(Debug, Clone, PartialEq)]
pub struct DayBarVm {
    /// A date after today.
    pub future: bool,
    /// The day in the Usage view of the live page: days still to come, and
    /// today once earlier days have used part of its allowance.
    pub poured: Option<PouredBar>,
    /// The day in the Forecast: days still to come of the live page.
    pub ahead: Option<AheadVm>,
    /// Fill height in px (0 = no fill drawn).
    pub fill_height: f64,
    /// Fill opacity (0.45 prior window, else 1).
    pub fill_opacity: f64,
    /// `N%` label.
    pub value_label: String,
    /// Two-character weekday.
    pub weekday: String,
    /// Accent fill color.
    pub color: Srgb,
    /// Hover label.
    pub hover: HoverVm,
}

/// A rendered daily-budget card.
#[derive(Debug, Clone, PartialEq)]
pub struct DailyBudgetVm {
    /// The Forecast view is offered (the live page).
    pub can_forecast: bool,
    /// Colour of the footer line, or None for neutral text.
    pub footer_tone: Option<FooterTone>,
    /// Section title.
    pub title: String,
    /// What the card is about when a panel has several (a Gemini quota
    /// group's name), under the title.
    pub subtitle: Option<String>,
    /// `%.1f%%` of the daily allowance, when budget > 0.
    pub allowance_text: Option<String>,
    /// Range label (`October 13 – 19`).
    pub range_label: String,
    /// The week arrows; `None` hides them.
    pub arrows: Option<WeekArrows>,
    /// Bars.
    pub bars: Vec<DayBarVm>,
    /// Footer caption.
    pub footer: Option<String>,
}

/// Week range label: `October 13 – 19` or `September 29 – Oct 5` (delegates to the kit).
pub fn range_label(first: NaiveDate, last: NaiveDate) -> String {
    kit_daily::range_label(first, last)
}

/// Hover usage line for a non-future day (delegates to the kit).
pub fn usage_line(day: &DayInput, noun: AllowanceNoun) -> String {
    kit_hover::usage_line(
        kit_hover::DayUsage {
            spent: day.spent,
            budget: day.budget,
            is_prior_window: day.is_prior_window,
        },
        noun.as_str(),
    )
}

fn hover_tokens(t: &TokensInput) -> Option<HoverTokensVm> {
    (t.total > 0).then(|| HoverTokensVm {
        total_text: format::tokens(t.total),
        source: t.source,
        cost_text: api_value_text(Some(t.cost_usd), t.has_unpriced),
        rows: vec![
            (tr!("Input"), format::tokens(t.input)),
            (tr!("Output"), format::tokens(t.output)),
            (tr!("Cache read"), format::tokens(t.cache_read)),
            (tr!("Cache write"), format::tokens(t.cache_write)),
        ],
        models: t
            .models
            .iter()
            .take(3)
            .map(|(n, c)| (n.clone(), format::tokens(*c)))
            .collect(),
    })
}

fn build_bar(day: &DayInput, input: &DailyBudgetInput, today: NaiveDate) -> DayBarVm {
    let future = day.date > today;
    let fraction = if day.budget > 0.0 {
        day.spent / day.budget
    } else {
        0.0
    };
    // Grok draws nothing for a day at or below 0.05% of the weekly pool
    // (`GrokDailyUsageBuilder.fillFraction`); other providers use the
    // input's fraction threshold.
    let above_threshold = match input.footer_kind {
        FooterKind::GrokWeek { .. } => day.spent > GROK_MIN_DAY_PERCENT,
        FooterKind::Generic => fraction > input.fill_threshold,
    };
    let h = geometry::STEM_HEIGHT;
    DayBarVm {
        future,
        poured: None,
        ahead: None,
        fill_height: if above_threshold && !future {
            (h * fraction).max(6.0).min(h)
        } else {
            0.0
        },
        fill_opacity: if day.is_prior_window { 0.45 } else { 1.0 },
        value_label: format::percent_label(if future { 0.0 } else { day.spent }),
        weekday: day.date.format("%a").to_string().chars().take(2).collect(),
        color: input.accent,
        hover: HoverVm {
            title: day.date.format("%A, %b %-d").to_string(),
            usage_line: (!future).then(|| usage_line(day, input.noun)),
            tokens: day.tokens.as_ref().and_then(hover_tokens),
        },
    }
}

fn footer(
    input: &DailyBudgetInput,
    days: &[DayInput],
    today: NaiveDate,
    ctx: &PanelContext,
) -> Option<String> {
    if !input.show_live_footer {
        return None;
    }
    if let Some(p) = pace_line(input, ctx) {
        return Some(p);
    }
    match input.footer_kind {
        FooterKind::GrokWeek { show_estimate_note } => {
            show_estimate_note.then(|| tr!("Bars update between polls · week totals above"))
        }
        FooterKind::Generic => {
            let budget = days.last()?.budget;
            if days.iter().all(|d| d.spent <= 0.001) {
                Some(tr!("No usage yet · {}%/day", format!("{budget:.1}")))
            } else if days.iter().any(|d| d.date == today && d.is_over_budget) {
                Some(tr!("Over today's allowance"))
            } else {
                None
            }
        }
    }
}

/// Smallest weekly-pool percent a Grok day must exceed to draw a bar.
const GROK_MIN_DAY_PERCENT: f64 = 0.05;

/// Grok's week range, abbreviated on both ends: `Nov 3 – Nov 9`.
///
/// ```
/// use chrono::NaiveDate;
/// use tokenmon_viewmodel::panels::common::grok_range_label;
/// let d = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
/// assert_eq!(grok_range_label(d(11, 3), d(11, 9)), "Nov 3 \u{2013} Nov 9");
/// ```
pub fn grok_range_label(first: NaiveDate, last: NaiveDate) -> String {
    if first == last {
        return first.format("%b %-d").to_string();
    }
    format!(
        "{} \u{2013} {}",
        first.format("%b %-d"),
        last.format("%b %-d")
    )
}

/// Part of a day's allowance below which it counts as untouched, and above
/// which a day with nothing left still counts as having some left.
const POUR_EPSILON: f64 = 0.05;

/// The days still to come and today as the Usage view draws them: the overspend so far
/// pours into the days ahead, the last day of the period first, and into
/// today last. The overspend assumes today uses at least its full allowance:
/// it is the pool used before today beyond the allowance earned before today,
/// plus whatever today uses beyond its own allowance. A monthly page's later
/// days take it before any bar does. Nothing pours while the pool is on pace.
fn poured_bars(input: &DailyBudgetInput, today: NaiveDate) -> Vec<Option<PouredBar>> {
    let mut bars = vec![None; input.days.len()];
    if !input.show_live_footer {
        return bars;
    }
    let overspend = input.pace.map_or(0.0, |p| {
        (today_unspent(input, today) - (p.earned - p.period_consumed)).max(0.0)
    });
    let later = input
        .days
        .last()
        .map_or(0.0, |d| d.budget * f64::from(input.later_days));
    let mut left = (overspend - later).max(0.0);
    for (slot, day) in bars.iter_mut().zip(&input.days).rev() {
        if day.date < today {
            break;
        }
        if day.budget <= 0.0 {
            continue;
        }
        if day.date == today {
            if day.is_prior_window {
                break;
            }
            let used_up = left.min((day.budget - day.spent).max(0.0));
            if used_up > POUR_EPSILON {
                *slot = Some(poured_today(day, used_up));
            }
            break;
        }
        let used_up = left.min(day.budget);
        left -= used_up;
        *slot = Some(poured_bar(day, used_up));
    }
    bars
}

/// The part of today's allowance not used yet (0 when today has no bar in the
/// current window or is already past its allowance).
fn today_unspent(input: &DailyBudgetInput, today: NaiveDate) -> f64 {
    input
        .days
        .iter()
        .find(|d| d.date == today && !d.is_prior_window)
        .map_or(0.0, |d| (d.budget - d.spent).max(0.0))
}

fn pour_tone(free: f64, used_up: f64) -> PourTone {
    if free <= POUR_EPSILON {
        PourTone::Empty
    } else if used_up > POUR_EPSILON {
        PourTone::Partial
    } else {
        PourTone::Free
    }
}

fn poured_bar(day: &DayInput, used_up: f64) -> PouredBar {
    let free = (day.budget - used_up).max(0.0);
    let tone = pour_tone(free, used_up);
    let h = geometry::STEM_HEIGHT;
    let usage_line = match tone {
        PourTone::Free => tr!("Full {}% allowance free", format!("{:.1}", day.budget)),
        PourTone::Partial | PourTone::Empty => tr!(
            "{}% used by earlier days · {}% left",
            format!("{used_up:.1}"),
            format!("{free:.1}")
        ),
    };
    PouredBar {
        fill_height: if used_up > POUR_EPSILON {
            (h * used_up / day.budget).max(6.0).min(h)
        } else {
            0.0
        },
        value_label: format::percent_label(used_up),
        today: false,
        tone,
        hover: HoverVm {
            title: day.date.format("%A, %b %-d").to_string(),
            usage_line: Some(usage_line),
            tokens: None,
        },
    }
}

/// Today in the Usage view once earlier days have used `used_up` of its
/// allowance: the fill reaches its own use plus that share, and the label
/// stays its own use.
fn poured_today(day: &DayInput, used_up: f64) -> PouredBar {
    let spent = day.spent.max(0.0);
    let free = (day.budget - spent - used_up).max(0.0);
    let h = geometry::STEM_HEIGHT;
    PouredBar {
        fill_height: (h * (spent + used_up) / day.budget).max(6.0).min(h),
        value_label: format::percent_label(spent),
        today: true,
        tone: pour_tone(free, used_up),
        hover: HoverVm {
            title: day.date.format("%A, %b %-d").to_string(),
            usage_line: Some(tr!(
                "{}% used by earlier days · {}% used today · {}% left",
                format!("{used_up:.1}"),
                format!("{spent:.1}"),
                format!("{free:.1}")
            )),
            tokens: day.tokens.as_ref().and_then(hover_tokens),
        },
    }
}

/// Whether the pool lasts through the day `ahead` days from today at the
/// average daily use of the period so far, and that average. `None` before
/// there is a pace to project from.
fn projection(pace: PaceHeadroom, ahead: i64) -> Option<(bool, f64)> {
    if pace.daily_budget <= 0.0 || pace.earned <= 0.0 {
        return None;
    }
    // A part of a day counts as a whole one, as in the pace headroom.
    let elapsed = (pace.earned / pace.daily_budget).round().max(1.0);
    let rate = pace.period_consumed / elapsed;
    let projected = pace.period_consumed + rate * ahead as f64;
    Some((projected <= 100.0 + 1e-9, rate))
}

/// The Forecast of `day`, for a day still to come of the live page.
fn ahead_day(day: &DayInput, input: &DailyBudgetInput, ctx: &PanelContext) -> Option<AheadVm> {
    let today = ctx.today();
    if !input.show_live_footer || day.date <= today {
        return None;
    }
    let estimate = input
        .pace
        .filter(|pace| {
            pace.resets_at
                .is_none_or(|reset| day.date < ctx.calendar.date_of(reset))
        })
        .and_then(|pace| projection(pace, (day.date - today).num_days()));
    Some(AheadVm {
        covered: estimate.map(|(covered, _)| covered),
        hover: HoverVm {
            title: day.date.format("%A, %b %-d").to_string(),
            usage_line: estimate.map(|(covered, rate)| {
                let label = if covered {
                    tr!("On track")
                } else {
                    tr!("At risk")
                };
                format!("{label} \u{b7} \u{2248}{rate:.1}% / 24h")
            }),
            tokens: None,
        },
    })
}

/// Pool left at or below this is shown as nothing to spare.
const PACE_EPSILON: f64 = 0.05;

/// Share of one day's allowance below which the spare pool is a warning.
const WARNING_SHARE: f64 = 0.2;

/// What is left of the pool on the last day of the period, and the reset it
/// lasts until, while some is left and the reset is still ahead.
fn left_until_reset(input: &DailyBudgetInput, ctx: &PanelContext) -> Option<(f64, DateTime<Utc>)> {
    let pace = input.pace.as_ref()?;
    let last_day =
        input.later_days == 0 && input.days.last().is_some_and(|d| d.date == ctx.today());
    let left = pace.earned - pace.period_consumed;
    let reset = pace.resets_at.filter(|r| *r > ctx.now)?;
    (last_day && left > PACE_EPSILON).then_some((left, reset))
}

/// The pace line of the live page. On the last day of the period, while
/// some of the pool is left, it says how much is left before the reset;
/// otherwise it is core's pace caption.
fn pace_line(input: &DailyBudgetInput, ctx: &PanelContext) -> Option<String> {
    let pace = input.pace.as_ref().filter(|_| input.show_live_footer)?;
    if let Some((left, reset)) = left_until_reset(input, ctx) {
        return Some(tr!(
            "{}% left until the reset at {}",
            format!("{left:.1}"),
            Format::reset_date(reset, "h:mma", ctx.calendar.offset_at(reset))
        ));
    }
    DailyBudget::pace_caption(pace)
}

/// Colour of the footer. With a pace it follows the same spare pool as the
/// pace line: red over pace, amber with under a fifth of a day's allowance to
/// spare, else green. A line saying what is left before the reset is never
/// red. Without a pace it follows today's use of its allowance.
fn footer_tone(input: &DailyBudgetInput, ctx: &PanelContext) -> Option<FooterTone> {
    if !input.show_live_footer {
        return None;
    }
    if let Some(pace) = input.pace.as_ref() {
        let spare = pace.headroom_today;
        return Some(if spare < 0.0 && left_until_reset(input, ctx).is_none() {
            FooterTone::Risk
        } else if spare < (pace.daily_budget * WARNING_SHARE).max(PACE_EPSILON) {
            FooterTone::Warning
        } else {
            FooterTone::Good
        });
    }
    let today = ctx.today();
    let day = input
        .days
        .iter()
        .find(|d| d.date == today && !d.is_prior_window && d.budget > 0.0)?;
    let used = day.spent / day.budget;
    Some(if used >= 1.0 {
        FooterTone::Risk
    } else if used >= 0.8 {
        FooterTone::Warning
    } else {
        FooterTone::Good
    })
}

/// `ModelPalette.orange` (OpenCode Go, 5-hour bar).
pub const ORANGE: Srgb = Srgb::rgb(1.0, 0.55, 0.0);
/// `ModelPalette.purple` (weekly/monthly bars, Zen).
pub const PURPLE: Srgb = Srgb::rgb(0.58, 0.44, 0.86);

/// Build the daily-budget card: every bar of the page, and for the live page
/// the overspend poured into the days still to come and their Forecast.
pub fn build_daily_budget(input: &DailyBudgetInput, ctx: &PanelContext) -> Option<DailyBudgetVm> {
    let today = ctx.today();
    let first = input.days.first()?.date;
    let last = input.days.last()?.date;
    let through_today = &input.days[..input.days.partition_point(|day| day.date <= today)];
    let budget = input.days.last().map_or(0.0, |d| d.budget);
    let range = match input.footer_kind {
        FooterKind::GrokWeek { .. } => grok_range_label(first, last),
        FooterKind::Generic => range_label(first, last),
    };
    let bars = input
        .days
        .iter()
        .zip(poured_bars(input, today))
        .map(|(day, poured)| DayBarVm {
            poured,
            ahead: ahead_day(day, input, ctx),
            ..build_bar(day, input, today)
        })
        .collect();
    Some(DailyBudgetVm {
        can_forecast: input.show_live_footer,
        footer_tone: footer_tone(input, ctx),
        title: tr!("Daily Budget"),
        subtitle: None,
        allowance_text: (budget > 0.0).then(|| format!("{budget:.1}%")),
        range_label: range,
        arrows: input.arrows,
        bars,
        footer: footer(input, through_today, today, ctx),
    })
}

/// `WeekOffset.previous`: unbounded (delegates to the kit).
pub fn week_previous(offset: i32) -> i32 {
    WeekOffset(offset).previous().0
}

/// `WeekOffset.next`: never past the current week (delegates to the kit).
pub fn week_next(offset: i32) -> i32 {
    WeekOffset(offset).next().0
}

/// `WeekOffset.canGoNext` (delegates to the kit).
pub fn week_can_go_next(offset: i32) -> bool {
    WeekOffset(offset).can_go_next()
}
