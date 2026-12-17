//! TokenMon provider: Google Gemini, read from the Antigravity CLI.
//!
//! Gemini has no usage page or API a signed-in desktop app can call, but the
//! Antigravity CLI (`agy`) prints the account's quota with `agy usage --json`:
//! per model group, a 5-hour and a weekly window, each with the fraction left
//! and its reset time. TokenMon runs that command on the poll interval
//! ([`AgyRunner`]), parses the output ([`parse_usage`]) and publishes a
//! [`GeminiSnapshot`] ([`GeminiUsagePoller`]). `agy` keeps its own Google login,
//! so TokenMon never sees a credential and has no sign-in window; the panel
//! only says what is missing when `agy` is not installed or signed out.

pub mod access;
pub mod bars;
pub mod poller;
pub mod runner;
pub mod usage;

pub use access::GeminiAccess;
pub use bars::{GeminiBars, GroupBars};
pub use poller::{GeminiPollerConfig, GeminiUsagePoller};
pub use runner::{AgyRunner, RunError, UsageSource, agy_candidates, locate_agy};
pub use usage::{GeminiSnapshot, ParseError, QuotaBucket, QuotaGroup, WindowKind, parse_usage};
