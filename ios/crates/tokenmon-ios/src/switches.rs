//! Which providers are on. The setting, its order and the rule that one stays on
//! are core's; the phone keeps only its own providers in it.

use std::collections::BTreeSet;

use tokenmon_core::ProviderId;
use tokenmon_core::settings::{AppSettings, Settings};

use crate::overview::Source;

/// One provider's switch in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ProviderSwitch {
    /// The provider.
    pub source: Source,
    /// Its page, card, resets, alerts and requests are on.
    pub on: bool,
    /// The only one on, which cannot be turned off.
    pub locked: bool,
}

/// The providers the phone has, in the order of the settings.
fn ordered(settings: &Settings) -> impl Iterator<Item = Source> {
    settings
        .ordered_usage_providers()
        .into_iter()
        .filter_map(Source::of)
}

fn chosen(settings: &Settings) -> BTreeSet<ProviderId> {
    ordered(settings)
        .map(Source::provider)
        .filter(|p| settings.is_provider_enabled(*p))
        .collect()
}

/// Every switch, in order.
pub(crate) fn switches(settings: &Settings) -> Vec<ProviderSwitch> {
    let chosen = chosen(settings);
    ordered(settings)
        .map(|source| {
            let on = chosen.contains(&source.provider());
            ProviderSwitch {
                source,
                on,
                locked: on && chosen.len() == 1,
            }
        })
        .collect()
}

/// Turns exactly these providers on. Core refuses an empty set, so one stays on.
pub(crate) fn choose(settings: &AppSettings, providers: &BTreeSet<ProviderId>) {
    if settings.set_enabled_providers(providers).is_err() {
        tracing::debug!("the last provider on stays on");
    }
}

/// Turns one provider on or off.
pub(crate) fn set(settings: &AppSettings, provider: ProviderId, on: bool) {
    let mut providers = chosen(&settings.snapshot());
    if on {
        providers.insert(provider);
    } else {
        providers.remove(&provider);
    }
    choose(settings, &providers);
}
