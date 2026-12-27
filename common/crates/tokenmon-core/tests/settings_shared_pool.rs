//! The settings of an account whose Grok products share one weekly pool.

use std::collections::BTreeSet;

use tokenmon_core::ProviderId::{self, Claude, Cursor, Grok, GrokAll, Grokbot, Overview};
use tokenmon_core::settings::{AppSettings, Settings, decode_settings};

fn shared() -> Settings {
    Settings::default().with_shared_pool(true)
}

/// Separate limits keep the tabs, graphs and names the account has.
#[test]
fn separate_limits_have_no_combined_tab() {
    let s = Settings::default();
    assert!(!s.visible_usage_providers().contains(&GrokAll));
    assert!(!s.is_provider_enabled(GrokAll));
    assert!(s.is_provider_enabled(Grok) && s.is_provider_enabled(Cursor));
    assert!(s.shows_menu_bar_graph(Grok));
    assert_eq!(s.provider_name(Grokbot), "Grokbot");
}

/// A shared pool starts with the combined tab and graph in Grok's place, and
/// the three tabs off.
#[test]
fn a_shared_pool_starts_with_the_combined_tab_only() {
    let s = shared();
    assert_eq!(s.visible_usage_providers().first(), Some(&GrokAll));
    assert!(
        ProviderId::SHARED_POOL_MEMBERS
            .iter()
            .all(|p| !s.is_provider_enabled(*p))
    );
    assert!(s.shows_menu_bar_graph(GrokAll) && !s.shows_menu_bar_graph(Grok));
    assert_eq!(s.selected_provider, GrokAll);
}

/// Choices made for the pool leave the ordinary ones as they were.
#[test]
fn pool_choices_do_not_change_the_separate_ones() {
    let s = shared()
        .with_provider_enabled(Grokbot, true)
        .unwrap()
        .with_menu_bar_graph(GrokAll, false)
        .with_menu_bar_graph(Cursor, true)
        .with_provider_alert(GrokAll, false);
    assert!(s.is_provider_enabled(Grokbot) && !s.shows_menu_bar_graph(GrokAll));
    assert!(s.shows_menu_bar_graph(Cursor));

    let back = s.with_shared_pool(false);
    let before = Settings::default();
    assert_eq!(back.enabled_provider_ids, before.enabled_provider_ids);
    assert_eq!(
        back.menu_bar_graph_providers,
        before.menu_bar_graph_providers
    );
    assert_eq!(back.alert_providers, before.alert_providers);
}

/// Someone with every Grok product off stays that way on a shared pool.
#[test]
fn products_that_are_all_off_stay_off() {
    let others = BTreeSet::from([Claude]);
    let s = Settings::default()
        .with_enabled_providers(&others)
        .unwrap()
        .with_shared_pool(true);
    assert!(!s.visible_usage_providers().contains(&GrokAll));
}

/// The combined tab reads all three sources; each tab also reads Grok Bot,
/// which reports the pool.
#[test]
fn the_sources_a_shared_pool_reads() {
    let s = shared();
    for p in ProviderId::SHARED_POOL_MEMBERS {
        assert!(
            s.uses_source(p) && s.may_fetch(p) && s.needs_polling(p),
            "{p}"
        );
        assert_eq!(s.headline_source(p), Grokbot);
    }
    assert!(!s.needs_polling(GrokAll));
    assert_eq!(s.headline_source(GrokAll), Grokbot);
}

/// With Grok Bot switched off its answer is still asked for, to detect a pool,
/// without it counting as a source in use.
#[test]
fn grok_bot_is_asked_about_the_pool_while_grok_is_on() {
    let s = Settings::default()
        .with_provider_enabled(Grokbot, false)
        .unwrap();
    assert!(s.may_fetch(Grokbot) && s.needs_polling(Grokbot));
    assert!(!s.uses_source(Grokbot));
}

/// The pool has one alert, not one per product.
#[test]
fn a_shared_pool_alerts_once() {
    let mut on = shared().with_selected_provider(Overview);
    on.threshold_enabled = true;
    assert!(on.alert_watches(GrokAll));
    assert!(
        ProviderId::SHARED_POOL_MEMBERS
            .iter()
            .all(|p| !on.alert_watches(*p))
    );
    assert!(
        !on.clone()
            .with_provider_alert(GrokAll, false)
            .alert_watches(GrokAll)
    );
    assert_eq!(
        on.alert_choices()
            .iter()
            .filter(|p| p.is_in_shared_pool())
            .count(),
        1
    );
}

/// The last tab cannot be switched off.
#[test]
fn the_last_tab_cannot_be_switched_off() {
    let s = Settings::default()
        .with_enabled_providers(&BTreeSet::from([Grok]))
        .unwrap()
        .with_shared_pool(true);
    assert!(s.clone().with_provider_enabled(GrokAll, false).is_err());
    assert!(
        Settings::default()
            .with_provider_enabled(GrokAll, true)
            .is_err()
    );
}

/// The pool, its choices and the combined tab's selection survive a restart.
#[test]
fn pool_settings_are_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let first = AppSettings::open(&path);
    first.set_shared_pool(true);
    first.set_provider_enabled(Cursor, true).unwrap();
    first.set_menu_bar_graph(Cursor, true);
    first.set_provider_alert(GrokAll, false);
    drop(first);

    let saved = AppSettings::open(&path).snapshot();
    assert!(saved.shared_pool && saved.is_provider_enabled(Cursor));
    assert!(saved.shows_menu_bar_graph(Cursor));
    assert_eq!(saved.shared_pool_alert, Some(false));
    assert_eq!(saved.selected_provider, GrokAll);
}

/// A settings file cannot select the combined tab without a shared pool.
#[test]
fn the_combined_tab_needs_a_shared_pool_to_be_selected() {
    let s = decode_settings(br#"{"selectedProvider": "grokall"}"#);
    assert_eq!(s.selected_provider, Grok);
}

/// The pool alert keeps Grok Bot polled with any one product tab on, even with
/// the combined tab off and nothing Grok selected or drawn.
#[test]
fn the_pool_alert_polls_its_source_without_the_combined_tab() {
    for tab in ProviderId::SHARED_POOL_MEMBERS {
        let mut s = shared()
            .with_provider_enabled(tab, true)
            .unwrap()
            .with_provider_enabled(GrokAll, false)
            .unwrap()
            .with_selected_provider(Claude);
        assert!(!s.shows_menu_bar_graph(tab), "{tab}");
        s.threshold_enabled = true;
        assert!(s.needs_polling(Grokbot), "{tab}");
        let off = s.with_provider_alert(GrokAll, false);
        assert!(!off.needs_polling(Grokbot), "{tab}");
    }
}

/// Tabs chosen in one mode can leave the other with none. A change of mode
/// then turns on that mode's Grok tab and selects it.
#[test]
fn a_change_of_mode_never_leaves_no_provider_tab() {
    let only_claude: BTreeSet<ProviderId> = std::iter::once(Claude).collect();
    let pooled = Settings::default()
        .with_enabled_providers(&only_claude)
        .unwrap()
        .with_shared_pool(true)
        .with_provider_enabled(GrokAll, true)
        .unwrap()
        .with_provider_enabled(Claude, false)
        .unwrap()
        .with_selected_provider(GrokAll);
    let separate = pooled.with_shared_pool(false);
    assert_eq!(separate.visible_usage_providers(), [Grok]);
    assert_eq!(separate.selected_provider, Grok);

    let only_grok: BTreeSet<ProviderId> = std::iter::once(Grok).collect();
    let pooled = shared()
        .with_provider_enabled(GrokAll, false)
        .unwrap()
        .with_shared_pool(false)
        .with_enabled_providers(&only_grok)
        .unwrap()
        .with_selected_provider(Grok)
        .with_shared_pool(true);
    assert_eq!(pooled.visible_usage_providers(), [GrokAll]);
    assert_eq!(pooled.selected_provider, GrokAll);
}
