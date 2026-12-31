//! The bridge between TokenMon's shared crates and the iPhone app.
//!
//! Rust owns the sign-in rules, the requests, the parsing and the three-strike
//! rule; Swift draws, drives `WKWebView` and keeps the secrets in the Keychain.
//!
//! * [`TokenMon`]: the signed-in plans, their usage and sign-out.
//! * [`SignIn`]: one sign-in window's state machine.
//! * [`DailyChart`]: the daily budget, from the desktop's view model.
//! * [`Overview`]: the All page, from the desktop's view models.
//! * [`Alert`]: a threshold crossing, by the desktop's rule.
//! * [`OpenRouterPage`]: credits and models behind an API key.
//! * [`SecretStorage`]: the Keychain, implemented in Swift.
//! * [`snapshot`]: the usage figures the widget reads.

mod alerts;
mod chart;
pub mod grok_days;
mod openrouter;
mod overview;
mod plan;
pub mod reading_log;
mod readings;
mod secrets;
mod sign_in;
pub mod snapshot;
mod switches;
mod tracker;

pub use alerts::{Alert, AlertSettings};
pub use chart::{Column, DailyChart, Poured, Tone};
pub use openrouter::{KeyError, KeyStat, ModelLine, OpenRouterPage};
pub use overview::{Card, Hour, Legend, Overview, Reset, Rgba, Segment, Source};
pub use plan::{BarPart, Breakdown, Limit, Plan, PlanState, ResetsPill, Share};
pub use secrets::{SecretStorage, StorageError};
pub use sign_in::{
    Cookie, NavigationDecision, SignIn, SignInEffect, SignInEvent, SignInTimer, SignInView,
};
pub use switches::ProviderSwitch;
pub use tracker::{Dashboard, Fetchers, SetupError, TokenMon};

uniffi::setup_scaffolding!();
