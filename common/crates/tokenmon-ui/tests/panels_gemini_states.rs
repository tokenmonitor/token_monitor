//! Gemini panel wording for a missing Antigravity CLI versus a signed-out one.

mod panels_common;

use panels_common::{daily, week};
use tokenmon_core::ProviderId;
use tokenmon_ui::panels::common::{PanelContext, PanelKind, ProviderStatus, WeekArrows};
use tokenmon_ui::panels::gemini::{
    GeminiGroupInput, GeminiInput, GeminiSnapshotInput, GeminiUsage, GeminiWindowInput, SETUP_TEXT,
    SIGNED_OUT_TEXT, build_gemini,
};

fn ctx() -> PanelContext<'static> {
    PanelContext {
        now: chrono::DateTime::from_timestamp(1_783_900_800, 0).expect("a valid instant"),
        calendar: tokenmon_core::usage::Calendar::utc(),
    }
}

fn panel(
    has_auth_error: bool,
) -> tokenmon_ui::panels::common::PanelVm<tokenmon_ui::panels::gemini::GeminiUsage> {
    let input = GeminiInput {
        status: ProviderStatus {
            needs_sign_in: true,
            has_auth_error,
            ..ProviderStatus::default()
        },
        snapshot: None,
    };
    build_gemini(&input, &ctx())
}

/// Without `agy` (no auth error) the panel asks to install the CLI, and its
/// button opens the Antigravity CLI page.
#[test]
fn test_missing_agy_asks_to_install_it() {
    let vm = panel(false);
    assert_eq!(vm.kind, PanelKind::SignedOut);
    assert_eq!(vm.message.as_deref(), Some(SETUP_TEXT));
    assert_eq!(
        vm.sign_in.expect("a setup button").provider,
        ProviderId::Gemini
    );
}

/// Regression: a signed-out `agy` (the session carries agy's auth error) used
/// to show the same install text; it now says the CLI is signed out.
#[test]
fn test_signed_out_agy_asks_to_sign_in_not_to_install() {
    let vm = panel(true);
    assert_eq!(vm.kind, PanelKind::SignedOut);
    assert_eq!(vm.message.as_deref(), Some(SIGNED_OUT_TEXT));
    assert_ne!(SIGNED_OUT_TEXT, SETUP_TEXT);
}

fn group(name: &str, description: Option<&str>, used: Option<f64>) -> GeminiGroupInput {
    let window = used.map(|used_percent| GeminiWindowInput {
        used_percent,
        resets_at: None,
    });
    GeminiGroupInput {
        name: name.to_owned(),
        description: description.map(str::to_owned),
        five_hour: window.clone(),
        weekly: window,
        untouched: used.is_none(),
        daily: None,
    }
}

fn usage_panel(groups: Vec<GeminiGroupInput>) -> GeminiUsage {
    let input = GeminiInput {
        status: ProviderStatus::default(),
        snapshot: Some(GeminiSnapshotInput { groups }),
    };
    let vm = build_gemini(&input, &ctx());
    assert_eq!(vm.kind, PanelKind::Usage);
    vm.usage.expect("a usage body")
}

/// Unused groups are hidden next to a used one; when none was used, the first
/// group still shows so the panel is never empty.
#[test]
fn test_unused_groups_hide_unless_nothing_was_used() {
    let shown = usage_panel(vec![
        group("Claude and GPT models", None, None),
        group("Gemini Models", None, Some(40.0)),
    ]);
    assert_eq!(shown.groups.len(), 1);
    assert_eq!(shown.groups[0].title, "Gemini Models");
    assert_eq!(shown.groups[0].tracks.len(), 2);
    assert!(
        shown.footer.sign_out.is_none(),
        "agy has nothing to sign out of"
    );

    let idle = usage_panel(vec![
        group("Gemini Models", None, None),
        group("Claude and GPT models", None, None),
    ]);
    assert_eq!(idle.groups.len(), 1);
    assert_eq!(idle.groups[0].title, "Gemini Models");
}

/// Known group names and the model-list prefix are reworded; anything else
/// agy sends is shown as sent.
#[test]
fn test_group_titles_and_descriptions() {
    let g = usage_panel(vec![
        group(
            "Claude and GPT models",
            Some("Models within this group: Claude Opus 5.5"),
            Some(10.0),
        ),
        group("Future Pool", Some("Something new"), Some(20.0)),
    ]);
    assert_eq!(g.groups[0].title, "Claude and GPT Models");
    assert_eq!(
        g.groups[0].description.as_deref(),
        Some("Models in this group: Claude Opus 5.5")
    );
    assert_eq!(g.groups[1].title, "Future Pool");
    assert_eq!(g.groups[1].description.as_deref(), Some("Something new"));
}

fn with_daily(mut g: GeminiGroupInput, can_go_previous: bool) -> GeminiGroupInput {
    let mut input = daily(week([5.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
    input.arrows = Some(WeekArrows {
        previous: can_go_previous,
        next: false,
    });
    g.daily = Some(input);
    g
}

/// Each shown group carries the Daily Budget card of its own weekly window,
/// named only when the panel has more than one.
#[test]
fn test_each_group_has_a_daily_budget_card_named_when_there_are_several() {
    let one = usage_panel(vec![with_daily(
        group("Gemini Models", None, Some(40.0)),
        true,
    )]);
    let card = one.groups[0].daily.as_ref().expect("a chart");
    assert_eq!(card.bars.len(), 7);
    assert_eq!(card.subtitle, None);

    let two = usage_panel(vec![
        with_daily(group("Gemini Models", None, Some(40.0)), true),
        with_daily(group("Claude and GPT models", None, Some(10.0)), true),
    ]);
    let names: Vec<_> = two
        .groups
        .iter()
        .map(|g| g.daily.as_ref().and_then(|d| d.subtitle.clone()))
        .collect();
    assert_eq!(
        names,
        [
            Some("Gemini Models".to_owned()),
            Some("Claude and GPT Models".to_owned())
        ]
    );
}

/// A group with no earlier history has its Previous arrow disabled; one
/// without a chart input shows no card.
#[test]
fn test_previous_arrow_follows_the_history_and_a_missing_chart_hides_the_card() {
    let g = usage_panel(vec![
        with_daily(group("Gemini Models", None, Some(40.0)), false),
        group("Claude and GPT models", None, Some(10.0)),
    ]);
    let first = g.groups[0].daily.as_ref().unwrap();
    assert_eq!(
        first.arrows,
        Some(WeekArrows {
            previous: false,
            next: false
        })
    );
    assert!(g.groups[1].daily.is_none());
}
