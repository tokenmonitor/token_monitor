//! The X Subscription's shared weekly pool: which Grok tabs, menu-bar graphs
//! and alert apply while Grok, Grok Bot and Grok Build draw on one limit.
//!
//! The choices made for a shared pool are stored apart from the ordinary ones,
//! which stay as they are for accounts with separate limits. Until the user
//! chooses, they follow the ordinary ones: the combined Grok tab, graph and
//! alert are on when any of the three is.

use std::collections::BTreeSet;

use super::model::{InvalidEnabledProviders, Settings};
use crate::provider::{ProviderId, Srgb};

/// The tab order for `order`. A shared pool keeps its tabs together at Grok's
/// place: the combined one, then Grok, Grok Bot and Grok Build.
pub fn pool_tab_order(order: &[ProviderId; 8], shared_pool: bool) -> Vec<ProviderId> {
    if !shared_pool {
        return order.to_vec();
    }
    order
        .iter()
        .filter(|p| **p == ProviderId::Grok || !p.is_in_shared_pool())
        .flat_map(|p| match p {
            ProviderId::Grok => std::iter::once(ProviderId::GrokAll)
                .chain(ProviderId::SHARED_POOL_MEMBERS)
                .collect(),
            other => vec![*other],
        })
        .collect()
}

/// The name of `p` on tabs, cards and settings rows.
pub fn pool_provider_name(p: ProviderId, shared_pool: bool) -> &'static str {
    match (shared_pool, p) {
        (true, ProviderId::Grok) => "Grok Chat",
        (true, ProviderId::Grokbot) => "Grok Bot",
        _ => p.display_name(),
    }
}

/// The colour of `p`'s own tab and menu-bar graph.
pub fn pool_provider_accent(p: ProviderId, shared_pool: bool) -> Srgb {
    match (shared_pool, p) {
        (true, ProviderId::Cursor) => Srgb::POOL_BUILD,
        _ => p.accent(),
    }
}

impl Settings {
    /// Whether any member of the pool is in `set`.
    fn any_member_in(set: &BTreeSet<ProviderId>) -> bool {
        ProviderId::SHARED_POOL_MEMBERS
            .iter()
            .any(|p| set.contains(p))
    }

    /// The Grok tabs on while the pool is shared.
    fn pool_tabs(&self) -> BTreeSet<ProviderId> {
        self.shared_pool_tabs.clone().unwrap_or_else(|| {
            Self::any_member_in(&self.enabled_provider_ids)
                .then_some(ProviderId::GrokAll)
                .into_iter()
                .collect()
        })
    }

    /// The Grok menu-bar graphs on while the pool is shared.
    fn pool_graphs(&self) -> BTreeSet<ProviderId> {
        self.shared_pool_graphs.clone().unwrap_or_else(|| {
            Self::any_member_in(&self.menu_bar_graph_providers)
                .then_some(ProviderId::GrokAll)
                .into_iter()
                .collect()
        })
    }

    pub(super) fn pool_tab_on(&self, p: ProviderId) -> bool {
        self.pool_tabs().contains(&p)
    }

    pub(super) fn pool_graph_on(&self, p: ProviderId) -> bool {
        self.pool_graphs().contains(&p)
    }

    fn pool_alert_on(&self) -> bool {
        self.shared_pool_alert
            .unwrap_or_else(|| Self::any_member_in(&self.alert_providers))
    }

    pub(super) fn with_pool_graph(self, p: ProviderId, shown: bool) -> Self {
        let mut graphs = self.pool_graphs();
        if shown {
            graphs.insert(p);
        } else {
            graphs.remove(&p);
        }
        Self {
            shared_pool_graphs: Some(graphs),
            ..self
        }
    }

    /// Every tab in order, on or off; see [`pool_tab_order`].
    pub fn tab_order(&self) -> Vec<ProviderId> {
        pool_tab_order(&self.ordered_usage_providers(), self.shared_pool)
    }

    /// Whether `p`'s data belongs on screen: its own tab is on, or the combined
    /// Grok tab is and reads it. Grok Bot's snapshot also carries the pool
    /// figures that the Grok and Grok Build tabs show.
    pub fn uses_source(&self, p: ProviderId) -> bool {
        self.is_provider_enabled(p)
            || (self.shared_pool
                && p.is_in_shared_pool()
                && (self.is_provider_enabled(ProviderId::GrokAll) || self.serves_pool_figures(p)))
    }

    /// Whether `p` may be requested at all: everything [`Self::uses_source`]
    /// names, plus Grok Bot while Grok or Grok Build is on, because its answer
    /// is how a shared pool is detected.
    pub fn may_fetch(&self, p: ProviderId) -> bool {
        self.uses_source(p) || self.serves_pool_figures(p)
    }

    fn serves_pool_figures(&self, p: ProviderId) -> bool {
        p == ProviderId::Grokbot
            && (self.is_provider_enabled(ProviderId::Grok)
                || self.is_provider_enabled(ProviderId::Cursor))
    }

    /// The provider whose weekly figure `p` shows: with a shared pool every
    /// Grok tab and graph shows Grok Bot's, which reports the whole pool.
    pub fn headline_source(&self, p: ProviderId) -> ProviderId {
        if self.shared_pool && p.is_in_shared_pool() {
            ProviderId::Grokbot
        } else {
            p
        }
    }

    /// The name of `p` on tabs, cards and settings rows.
    ///
    /// ```
    /// use tokenmon_core::ProviderId;
    /// use tokenmon_core::settings::Settings;
    ///
    /// let shared = Settings::default().with_shared_pool(true);
    /// assert_eq!(shared.provider_name(ProviderId::Grok), "Grok Chat");
    /// assert_eq!(shared.provider_name(ProviderId::GrokAll), "Grok");
    /// assert_eq!(Settings::default().provider_name(ProviderId::Grok), "Grok");
    /// ```
    pub fn provider_name(&self, p: ProviderId) -> &'static str {
        pool_provider_name(p, self.shared_pool)
    }

    /// The colour of `p`'s own tab and menu-bar graph.
    pub fn provider_accent(&self, p: ProviderId) -> Srgb {
        pool_provider_accent(p, self.shared_pool)
    }

    /// Whether the user has the alert switched on for `p`, whether or not alerts
    /// are enabled at all.
    pub fn alert_chosen(&self, p: ProviderId) -> bool {
        match (self.shared_pool, p.is_in_shared_pool()) {
            // One pool, one alert: the combined tab carries it.
            (true, true) => p == ProviderId::GrokAll && self.pool_alert_on(),
            _ => self.alert_providers.contains(&p),
        }
    }

    /// The providers the usage alert can be switched on for. A shared pool has
    /// one choice, the combined Grok one, in place of its three members.
    pub fn alert_choices(&self) -> Vec<ProviderId> {
        if !self.shared_pool {
            return self.visible_usage_providers();
        }
        let has_pool = self
            .visible_usage_providers()
            .iter()
            .any(|p| p.is_in_shared_pool());
        self.tab_order()
            .into_iter()
            .filter(|p| match p {
                ProviderId::GrokAll => has_pool,
                p => !p.is_in_shared_pool() && self.is_provider_enabled(*p),
            })
            .collect()
    }

    /// Switches the alert for `p` on or off.
    #[must_use]
    pub fn with_provider_alert(self, p: ProviderId, on: bool) -> Self {
        if p == ProviderId::GrokAll {
            return Self {
                shared_pool_alert: Some(on),
                ..self
            };
        }
        let mut providers = self.alert_providers.clone();
        if on {
            providers.insert(p);
        } else {
            providers.remove(&p);
        }
        self.with_alert_providers(&providers)
    }

    /// Switches one tab on or off.
    ///
    /// # Errors
    ///
    /// [`InvalidEnabledProviders`] when no tab would be left, or for the
    /// combined Grok tab while the pool is not shared.
    pub fn with_provider_enabled(
        self,
        p: ProviderId,
        on: bool,
    ) -> Result<Self, InvalidEnabledProviders> {
        if !self.shared_pool && p == ProviderId::GrokAll {
            return Err(InvalidEnabledProviders);
        }
        let mut set = if self.shared_pool && p.is_in_shared_pool() {
            self.pool_tabs()
        } else {
            self.enabled_provider_ids.clone()
        };
        if on {
            set.insert(p);
        } else {
            set.remove(&p);
        }
        let next = if self.shared_pool && p.is_in_shared_pool() {
            Self {
                shared_pool_tabs: Some(set),
                ..self
            }
        } else {
            Self {
                enabled_provider_ids: set,
                ..self
            }
        };
        if next.visible_usage_providers().is_empty() {
            return Err(InvalidEnabledProviders);
        }
        Ok(next.with_selection_on_an_open_tab())
    }

    /// Records whether the account shares one pool, keeping the selection on a
    /// Grok tab when the one it was on is not there any more.
    #[must_use]
    pub fn with_shared_pool(self, shared_pool: bool) -> Self {
        let next = Self {
            shared_pool,
            ..self
        }
        .with_a_provider_tab();
        let selected = next.selected_provider;
        let replacement = if shared_pool {
            ProviderId::GrokAll
        } else {
            ProviderId::Grok
        };
        if selected.is_in_shared_pool()
            && !next.is_provider_enabled(selected)
            && next.is_provider_enabled(replacement)
        {
            return next.with_selected_provider(replacement);
        }
        next.with_selection_on_an_open_tab()
    }

    /// Turns on the current mode's Grok tab when no provider tab is on.
    fn with_a_provider_tab(self) -> Self {
        if !self.visible_usage_providers().is_empty() {
            return self;
        }
        if self.shared_pool {
            let mut tabs = self.pool_tabs();
            tabs.insert(ProviderId::GrokAll);
            Self {
                shared_pool_tabs: Some(tabs),
                ..self
            }
        } else {
            let mut tabs = self.enabled_provider_ids.clone();
            tabs.insert(ProviderId::Grok);
            Self {
                enabled_provider_ids: tabs,
                ..self
            }
        }
    }

    /// Falls back to Overview when the selected tab is off.
    pub(super) fn with_selection_on_an_open_tab(self) -> Self {
        let selected = self.selected_provider;
        if selected == ProviderId::Overview || self.is_provider_enabled(selected) {
            self
        } else {
            self.with_selected_provider(ProviderId::Overview)
        }
    }
}
