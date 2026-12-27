//! The Settings rows of an account on one shared Grok pool.

use std::path::PathBuf;
use std::sync::Arc;

use tokenmon_core::ProviderId::{self, Claude, Cursor, Grok, GrokAll, Grokbot};
use tokenmon_ui::settings::fake::{FixedSaveDialog, InMemorySettings, RecordingHost};
use tokenmon_ui::settings::view_model::SettingsViewModel;
use tokenmon_ui::settings::{SettingsBackend, SettingsSnapshot};

/// A shared pool as the store reports it before the user has chosen anything.
fn shared() -> SettingsSnapshot {
    let mut s = SettingsSnapshot {
        shared_pool: true,
        ..SettingsSnapshot::default()
    };
    s.enabled_providers.retain(|p| !p.is_in_shared_pool());
    s.enabled_providers.push(GrokAll);
    s.menu_bar_graph_providers = vec![GrokAll];
    s.alert_providers.retain(|p| !p.is_in_shared_pool());
    s.alert_providers.push(GrokAll);
    s
}

fn view_model(s: SettingsSnapshot) -> (SettingsViewModel, Arc<InMemorySettings>) {
    let settings = Arc::new(InMemorySettings::new(s));
    let vm = SettingsViewModel::new(
        settings.clone(),
        Arc::new(RecordingHost::default()),
        Arc::new(FixedSaveDialog {
            answer: None::<PathBuf>,
            ..FixedSaveDialog::default()
        }),
    );
    (vm, settings)
}

fn names_in_order(vm: &SettingsViewModel) -> Vec<String> {
    let mut rows = vm.screen().providers.rows;
    rows.sort_by_key(|r| r.position);
    rows.into_iter().map(|r| r.name).collect()
}

/// The four Grok rows lead the list, the combined one with its caption.
#[test]
fn provider_rows_group_the_pool() {
    let (vm, _) = view_model(shared());
    assert_eq!(
        names_in_order(&vm)[..5],
        [
            "Grok (all)",
            "Grok Chat",
            "Grok Bot",
            "Grok Build",
            "OpenCode"
        ]
    );
    let p = vm.screen().providers;
    let detail = |id: ProviderId| {
        let row = p.rows.iter().find(|r| r.id == id.as_str()).unwrap();
        (row.enabled, row.detail.clone())
    };
    assert_eq!(
        detail(GrokAll),
        (true, "Chat, Bot and Build in one tab".to_owned())
    );
    assert_eq!(detail(Grok), (false, String::new()));
    assert!(p.footer.ends_with("Each can also have its own tab."));
}

/// Four Grok graphs come first and the Grok categories switch is not listed.
#[test]
fn menu_bar_rows_list_the_pool_graphs() {
    let (vm, _) = view_model(shared());
    let p = vm.screen().providers;
    let labels: Vec<_> = p.graph_rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(
        labels[..5],
        [
            "Grok (all) bar graph",
            "Grok Chat bar graph",
            "Grok Bot bar graph",
            "Grok Build bar graph",
            "Claude bar graph"
        ]
    );
    assert!(!labels.contains(&"Grok categories"));
    assert!(
        p.menu_bar_footer
            .ends_with("Up to four bar graphs show in the menu bar.")
    );
}

/// The alert lists the pool once.
#[test]
fn alert_rows_list_the_pool_once() {
    let (vm, _) = view_model(shared());
    let rows = vm.screen().general.alert_rows;
    let grok: Vec<_> = rows
        .iter()
        .filter(|r| r.label.starts_with("Grok"))
        .map(|r| (r.label.as_str(), r.on))
        .collect();
    assert_eq!(grok, [("Grok", true)]);
}

/// Dragging any Grok row moves the group; dragging Claude above it lands there.
#[test]
fn the_pool_rows_move_together() {
    let (vm, settings) = view_model(shared());
    vm.move_provider(Claude.as_str(), 0);
    assert_eq!(
        names_in_order(&vm)[..5],
        [
            "Claude",
            "Grok (all)",
            "Grok Chat",
            "Grok Bot",
            "Grok Build"
        ]
    );
    let before = settings.snapshot().provider_order;
    vm.move_provider(Cursor.as_str(), 2);
    assert_eq!(settings.snapshot().provider_order, before);
    vm.move_provider(Grokbot.as_str(), 0);
    assert_eq!(names_in_order(&vm)[0], "Grok (all)");
}

/// Accounts name the product as the tabs do.
#[test]
fn the_accounts_footer_names_grok_bot() {
    let (vm, _) = view_model(shared());
    assert_eq!(
        vm.screen().accounts.footer,
        "Grok Bot uses your Cursor account."
    );
    let (plain, _) = view_model(SettingsSnapshot::default());
    assert_eq!(
        plain.screen().accounts.footer,
        "Grokbot uses your Cursor account."
    );
}
