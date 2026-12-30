//! The bridge between TokenMon's shared crates and the iPhone app.

uniffi::setup_scaffolding!();

/// The TokenMon version this library was built from.
#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}
