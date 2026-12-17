//! Gemini panel: one pool card per model group, each with the 5-hour and the
//! weekly window, read from the Antigravity CLI.

use chrono::{DateTime, Utc};
use tokenmon_core::{ProviderId, tr, tr_noop};

use super::common::{
    DailyBudgetInput, DailyBudgetVm, FooterVm, HeaderVm, PanelContext, PanelVm, ProviderStatus,
    SignInAction, TrackVm, build_daily_budget, standard_frame,
};

/// What the panel says when `agy` is not installed; also the wording of the
/// matching provider error.
pub const SETUP_TEXT: &str =
    tr_noop!("Gemini usage comes from the Antigravity CLI. Install it, run agy once and sign in.");
/// What the panel says when `agy` is installed but signed out (the session
/// carries an auth error); the wording of the Gemini `Unauthorized` error.
pub const SIGNED_OUT_TEXT: &str =
    tr_noop!("The Antigravity CLI is signed out. Run agy and sign in.");
/// The setup button.
pub const SETUP_BUTTON: &str = tr_noop!("Get the Antigravity CLI…");
/// Where the setup button goes.
pub const ANTIGRAVITY_URL: &str = "https://antigravity.google/";

/// One quota window.
#[derive(Debug, Clone, PartialEq)]
pub struct GeminiWindowInput {
    /// Used percent, `0..=100`.
    pub used_percent: f64,
    /// When the window refreshes.
    pub resets_at: Option<DateTime<Utc>>,
}

/// One model group.
#[derive(Debug, Clone, PartialEq)]
pub struct GeminiGroupInput {
    /// `Gemini Models`.
    pub name: String,
    /// The models in the group, as `agy` words it.
    pub description: Option<String>,
    /// The 5-hour window.
    pub five_hour: Option<GeminiWindowInput>,
    /// The weekly window.
    pub weekly: Option<GeminiWindowInput>,
    /// No window of the group has been used.
    pub untouched: bool,
    /// The group's weekly window as Daily Budget bars, when it has one.
    pub daily: Option<DailyBudgetInput>,
}

/// The panel's snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct GeminiSnapshotInput {
    /// The groups, in `agy`'s order.
    pub groups: Vec<GeminiGroupInput>,
}

/// Gemini panel input.
#[derive(Debug, Clone, PartialEq)]
pub struct GeminiInput {
    /// Whether `agy` is available, and the poller's state.
    pub status: ProviderStatus,
    /// Snapshot.
    pub snapshot: Option<GeminiSnapshotInput>,
}

/// One pool card.
#[derive(Debug, Clone, PartialEq)]
pub struct GeminiGroupVm {
    /// Group name.
    pub title: String,
    /// The models in the group.
    pub description: Option<String>,
    /// 5-hour then weekly.
    pub tracks: Vec<TrackVm>,
    /// The Daily Budget card of the group's weekly window.
    pub daily: Option<DailyBudgetVm>,
}

/// Gemini usage body.
#[derive(Debug, Clone, PartialEq)]
pub struct GeminiUsage {
    /// The pool cards.
    pub groups: Vec<GeminiGroupVm>,
    /// Footer (stale caption; nothing to sign out of).
    pub footer: FooterVm,
}

/// The group names and the model-list line come from `agy` in English; the ones
/// it is known to send are translated, anything else is shown as sent.
fn group_title(name: &str) -> String {
    match name {
        "Gemini Models" => tr!("Gemini Models"),
        "Claude and GPT models" => tr!("Claude and GPT Models"),
        other => other.to_owned(),
    }
}

fn group_description(text: &str) -> String {
    match text.strip_prefix("Models within this group: ") {
        Some(models) => tr!("Models in this group: {}", models),
        None => text.to_owned(),
    }
}

fn track(
    label: &str,
    window: Option<&GeminiWindowInput>,
    accent: tokenmon_core::Srgb,
    ctx: &PanelContext,
) -> TrackVm {
    let used = window.map_or(0.0, |w| w.used_percent);
    let caption = ctx.limit_reset_caption(window.and_then(|w| w.resets_at), used);
    TrackVm::new(label, used, accent, caption)
}

/// Builds the Gemini panel.
pub fn build_gemini(input: &GeminiInput, ctx: &PanelContext) -> PanelVm<GeminiUsage> {
    let header = HeaderVm::new(ProviderId::Gemini, "Gemini");
    let s = &input.status;
    let header = match standard_frame(
        header,
        s,
        input.snapshot.is_some(),
        if s.has_auth_error {
            SIGNED_OUT_TEXT
        } else {
            SETUP_TEXT
        },
        SignInAction {
            label: tr!("Get the Antigravity CLI…"),
            provider: ProviderId::Gemini,
        },
    ) {
        Ok(frame) => return frame,
        Err(h) => h,
    };
    let Some(snap) = &input.snapshot else {
        unreachable!("standard_frame handles the no-snapshot case")
    };
    let accent = ProviderId::Gemini.panel_accent();
    // A group nobody used (Claude and GPT for a Gemini-only account) is noise,
    // unless it is all there is.
    let used: Vec<&GeminiGroupInput> = snap.groups.iter().filter(|g| !g.untouched).collect();
    let shown: Vec<&GeminiGroupInput> = if used.is_empty() {
        snap.groups.iter().take(1).collect()
    } else {
        used
    };
    let several = shown.len() > 1;
    let groups = shown
        .into_iter()
        .map(|g| GeminiGroupVm {
            title: group_title(&g.name),
            description: g.description.as_deref().map(group_description),
            tracks: vec![
                track(&tr!("5-Hour Window"), g.five_hour.as_ref(), accent, ctx),
                track(&tr!("Weekly"), g.weekly.as_ref(), accent, ctx),
            ],
            daily: g
                .daily
                .as_ref()
                .and_then(|input| build_daily_budget(input, ctx))
                .map(|card| DailyBudgetVm {
                    subtitle: several.then(|| group_title(&g.name)),
                    ..card
                }),
        })
        .collect();
    let mut footer = FooterVm::standard(s, ctx, ProviderId::Gemini, ProviderId::Gemini);
    // `agy` holds the login; there is nothing to sign out of or in again.
    footer.sign_out = None;
    footer.sign_in_again = None;
    PanelVm::with_usage(header, GeminiUsage { groups, footer })
}
