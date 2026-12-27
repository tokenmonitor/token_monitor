//! Right-click context menu model.

use tokenmon_core::ProviderId;
use tokenmon_core::settings::{pool_provider_name, pool_tab_order};

/// What a menu item does when chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuAction {
    /// Select this provider and open the popup.
    OpenProvider(ProviderId),
    /// Select Overview and open the popup.
    OpenOverview,
    /// Open Settings.
    Settings,
    /// Run an update check now.
    CheckForUpdates,
    /// Quit TokenMon.
    Quit,
}

impl MenuAction {
    /// Stable menu-item id (Win32 command ids are numeric; the tray crate
    /// maps this back with [`MenuAction::from_id`]).
    pub fn id(self) -> u32 {
        match self {
            Self::OpenOverview => 1,
            Self::Settings => 2,
            Self::CheckForUpdates => 3,
            Self::Quit => 4,
            Self::OpenProvider(p) => {
                100 + menu_providers().position(|q| q == p).unwrap_or(0) as u32
            }
        }
    }

    /// Inverse of [`MenuAction::id`].
    pub fn from_id(id: u32) -> Option<Self> {
        match id {
            1 => Some(Self::OpenOverview),
            2 => Some(Self::Settings),
            3 => Some(Self::CheckForUpdates),
            4 => Some(Self::Quit),
            // Every usage provider, however many there are: a hardcoded
            // range once left the newest provider (Gemini) unreachable.
            100.. => menu_providers()
                .nth((id - 100) as usize)
                .map(Self::OpenProvider),
            _ => None,
        }
    }
}

/// The providers a menu item can open, in id order.
fn menu_providers() -> impl Iterator<Item = ProviderId> {
    ProviderId::USAGE_PROVIDERS
        .into_iter()
        .chain([ProviderId::GrokAll])
}

/// One row of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuEntry {
    /// A clickable item.
    Item {
        /// Text shown.
        label: String,
        /// Action on click.
        action: MenuAction,
    },
    /// A separator line.
    Separator,
}

/// Inputs to [`build_menu`].
#[derive(Debug, Clone, Copy)]
pub struct MenuInputs<'a> {
    /// User provider order (normalized internally).
    pub provider_order: &'a [ProviderId],
    /// Enabled providers; disabled ones get no "Open" item.
    pub enabled: &'a [ProviderId],
    /// The account shares one Grok pool.
    pub shared_pool: bool,
}

fn item(label: impl Into<String>, action: MenuAction) -> MenuEntry {
    MenuEntry::Item {
        label: label.into(),
        action,
    }
}

/// Builds the menu: `Open <provider>` per enabled provider in menu order,
/// `Open Overview`, separator, `Settings…`, `Check for Updates`, separator,
/// `Quit TokenMon`.
///
/// ```
/// use tokenmon_core::ProviderId::*;
/// use tokenmon_ui::tray_icon::{build_menu, MenuInputs};
/// let m = build_menu(&MenuInputs { provider_order: &[], enabled: &[Grok], shared_pool: false });
/// assert_eq!(m.len(), 7);
/// ```
pub fn build_menu(inputs: &MenuInputs<'_>) -> Vec<MenuEntry> {
    let order = ProviderId::normalized_order(inputs.provider_order);
    pool_tab_order(&order, inputs.shared_pool)
        .into_iter()
        .filter(|p| inputs.enabled.contains(p))
        .map(|p| {
            item(
                tokenmon_core::tr!("Open {}", pool_provider_name(p, inputs.shared_pool)),
                MenuAction::OpenProvider(p),
            )
        })
        .chain([
            item(
                tokenmon_core::tr!("Open Overview"),
                MenuAction::OpenOverview,
            ),
            MenuEntry::Separator,
            item(tokenmon_core::tr!("Settings…"), MenuAction::Settings),
            item(
                tokenmon_core::tr!("Check for Updates"),
                MenuAction::CheckForUpdates,
            ),
            MenuEntry::Separator,
            item(tokenmon_core::tr!("Quit TokenMon"), MenuAction::Quit),
        ])
        .collect()
}
