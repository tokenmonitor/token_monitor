//! The menu bar graphs show the figure their own section shows.

use std::sync::Arc;

use tokenmon_app::registry::{ProviderEntry, ProviderRegistry, SessionKey};
use tokenmon_app::testing::FakePoller;
use tokenmon_app::tray::{headline_percents, menu_bar_content};
use tokenmon_core::ProviderId::{self, Claude, Cursor, Grok, GrokAll, Grokbot};
use tokenmon_core::Srgb;
use tokenmon_core::settings::Settings;
use tokenmon_ui::tray_icon::TrayContent;

/// Weekly figures that differ, so a graph reading the wrong source shows it.
const WEEKLY: [(ProviderId, f64); 4] =
    [(Grok, 5.0), (Grokbot, 48.0), (Cursor, 71.0), (Claude, 63.0)];

fn registry() -> ProviderRegistry {
    let session = Arc::new(0_u8);
    ProviderRegistry::new(
        WEEKLY
            .iter()
            .map(|&(provider, used)| {
                let poller = FakePoller::new(provider);
                poller.set_headline(used, None);
                ProviderEntry {
                    provider,
                    poller,
                    session: SessionKey::of(&session),
                }
            })
            .collect(),
    )
}

fn graphs(settings: &Settings) -> Vec<(ProviderId, Option<f64>, Srgb)> {
    let used = headline_percents(&registry(), settings);
    match menu_bar_content(settings, &used, true) {
        TrayContent::Bars(bars) => bars
            .iter()
            .map(|b| (b.provider, b.used, b.color()))
            .collect(),
        other => panic!("expected bars, got {other:?}"),
    }
}

fn with_tabs(mut settings: Settings, tabs: &[ProviderId]) -> Settings {
    for &p in tabs {
        settings = settings.with_provider_enabled(p, true).expect("enable");
    }
    settings
}

/// The combined graph is one bar in Grok's blue carrying the pool figure, which
/// is Grok Bot's weekly reading.
#[test]
fn the_combined_graph_is_one_blue_bar_of_the_pool() {
    let settings = Settings::default().with_shared_pool(true);
    let drawn = graphs(&settings);
    assert_eq!(drawn[0], (GrokAll, Some(48.0), Srgb::POOL_GROK));
    assert!(
        drawn
            .iter()
            .all(|(p, ..)| !ProviderId::SHARED_POOL_MEMBERS.contains(p))
    );
}

/// Each product's graph has its own colour and the one shared figure.
#[test]
fn product_graphs_share_the_figure_and_keep_their_colours() {
    let mut settings = with_tabs(
        Settings::default().with_shared_pool(true),
        &[Grok, Grokbot, Cursor],
    )
    .with_provider_enabled(GrokAll, false)
    .expect("disable");
    for p in [Grok, Grokbot, Cursor] {
        settings = settings.with_menu_bar_graph(p, true);
    }
    assert_eq!(
        graphs(&settings)[..3],
        [
            (Grok, Some(48.0), Srgb::POOL_GROK),
            (Grokbot, Some(48.0), Grokbot.accent()),
            (Cursor, Some(48.0), Srgb::POOL_BUILD),
        ]
    );
}

/// Separate limits draw each provider's own reading in its own colour.
#[test]
fn separate_limits_draw_each_provider() {
    let settings = Settings::default().with_menu_bar_graph(Cursor, true);
    let drawn = graphs(&settings);
    for (p, used) in [(Grok, 5.0), (Cursor, 71.0)] {
        assert!(
            drawn.contains(&(p, Some(used), p.accent())),
            "{p}: {drawn:?}"
        );
    }
}
