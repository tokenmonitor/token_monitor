#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! Freedesktop notifications: capability detection, call planning and the
//! click-to-activate path, over a fake bus.

use std::sync::{Arc, Mutex};

use tokenmon_core::ProviderId;
use tokenmon_core::alerts::{Notifier, ThresholdAlert};
use tokenmon_platform::notify::{ActivationHandler, ToastBackend, ToastContent, ToastNotifier};
use tokenmon_platform_linux::notify::{
    DEFAULT_ACTION, FakeBus, FreedesktopToastBackend, ServerCapabilities, build_notification,
};

fn content(body: &str) -> ToastContent {
    ToastContent {
        title: "TokenMon Alert".into(),
        body: body.into(),
        tag: "claude-80".into(),
        launch_arguments: "provider=claude".into(),
    }
}

fn alert() -> ThresholdAlert {
    ThresholdAlert {
        provider: ProviderId::Claude,
        used_percent: 85.0,
        threshold: 80.0,
    }
}

fn recorder() -> (ActivationHandler, Arc<Mutex<Vec<ProviderId>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    (
        Arc::new(move |p| sink.lock().expect("recorder lock").push(p)),
        seen,
    )
}

fn backend(caps: &[&str]) -> (Arc<FakeBus>, FreedesktopToastBackend) {
    let bus = Arc::new(FakeBus::with_capabilities(caps));
    (Arc::clone(&bus), FreedesktopToastBackend::new(bus))
}

/// `GetCapabilities` strings are parsed into body, body-markup and actions flags, ignoring others.
#[test]
fn capabilities_are_parsed_from_the_server_list() {
    let caps = ServerCapabilities::from_list(["body", "body-markup", "actions", "sound"]);
    assert!(caps.body && caps.body_markup && caps.actions);
    assert_eq!(
        ServerCapabilities::from_list(Vec::<String>::new()),
        ServerCapabilities::default()
    );
}

/// A markup-capable server gets an escaped body so alert text can never inject markup.
#[test]
fn markup_servers_get_an_escaped_body() {
    let caps = ServerCapabilities::from_list(["body", "body-markup"]);
    let n = build_notification(&content("<b>x</b> & y"), caps, 0);
    assert_eq!(n.body, "&lt;b&gt;x&lt;/b&gt; &amp; y");
}

/// A server without markup gets the body verbatim, and one without body support gets none.
#[test]
fn plain_and_bodyless_servers() {
    let plain = ServerCapabilities::from_list(["body"]);
    assert_eq!(
        build_notification(&content("a < b"), plain, 0).body,
        "a < b"
    );
    let none = ServerCapabilities::default();
    assert_eq!(build_notification(&content("a"), none, 0).body, "");
}

/// The default action is requested only when the server supports actions.
#[test]
fn default_action_only_with_actions_capability() {
    let with = build_notification(&content("a"), ServerCapabilities::from_list(["actions"]), 0);
    assert_eq!(
        with.actions.first().map(String::as_str),
        Some(DEFAULT_ACTION)
    );
    assert_eq!(with.actions.len(), 2);
    let without = build_notification(&content("a"), ServerCapabilities::default(), 0);
    assert_eq!(without.actions.len(), 0);
}

/// The planned call carries the app name, title, desktop entry and replacement id.
#[test]
fn notification_carries_identity_and_replacement_id() {
    let n = build_notification(&content("a"), ServerCapabilities::default(), 7);
    assert_eq!(n.app_name, "TokenMon");
    assert_eq!(n.summary, "TokenMon Alert");
    assert_eq!(n.desktop_entry, "tokenmon");
    assert_eq!(n.replaces_id, 7);
}

/// Clicking the notification (the `default` action) runs the handler with its provider.
#[test]
fn default_action_activates_the_provider() {
    let (bus, backend) = backend(&["body", "actions"]);
    let (handler, seen) = recorder();
    backend.show(&content("hi"), handler).expect("show");
    let (id, _) = bus.sent().remove(0);
    bus.invoke(id, DEFAULT_ACTION);
    assert_eq!(*seen.lock().expect("lock"), vec![ProviderId::Claude]);
}

/// Actions other than `default` do not activate anything.
#[test]
fn other_actions_are_ignored() {
    let (bus, backend) = backend(&["actions"]);
    let (handler, seen) = recorder();
    backend.show(&content("hi"), handler).expect("show");
    bus.invoke(1, "snooze");
    assert!(seen.lock().expect("lock").is_empty());
}

/// Unparsable launch arguments never activate a provider.
#[test]
fn bad_launch_arguments_do_not_activate() {
    let (bus, backend) = backend(&["actions"]);
    let (handler, seen) = recorder();
    let mut c = content("hi");
    c.launch_arguments = "garbage".into();
    backend.show(&c, handler).expect("show");
    bus.invoke(1, DEFAULT_ACTION);
    assert!(seen.lock().expect("lock").is_empty());
}

/// Capabilities are requested once however many toasts are shown.
#[test]
fn capabilities_are_cached() {
    let (bus, backend) = backend(&["body"]);
    let (handler, _) = recorder();
    for _ in 0..3 {
        backend
            .show(&content("hi"), Arc::clone(&handler))
            .expect("show");
    }
    assert_eq!(bus.capability_calls(), 1);
}

/// A repeated alert with the same tag replaces the earlier notification rather than stacking.
#[test]
fn same_tag_replaces_the_previous_notification() {
    let (bus, backend) = backend(&["body"]);
    let (handler, _) = recorder();
    backend
        .show(&content("one"), Arc::clone(&handler))
        .expect("first");
    backend
        .show(&content("two"), Arc::clone(&handler))
        .expect("second");
    let mut other = content("three");
    other.tag = "grok-90".into();
    backend.show(&other, handler).expect("third");
    let sent = bus.sent();
    assert_eq!(sent[0].1.replaces_id, 0);
    assert_eq!(sent[1].1.replaces_id, sent[0].0);
    assert_eq!(sent[2].1.replaces_id, 0);
}

/// Bus failures surface as a show error, so the notifier reports the delivery as failed and retries.
#[test]
fn bus_failure_is_a_show_error() {
    let (bus, backend) = backend(&["body"]);
    let (handler, _) = recorder();
    bus.set_fail(true);
    assert!(backend.show(&content("hi"), handler).is_err());
    let notifier = ToastNotifier::new(
        FreedesktopToastBackend::new(Arc::clone(&bus) as Arc<_>),
        recorder().0,
    );
    assert!(!notifier.try_deliver(&alert()));
    bus.set_fail(false);
    assert!(notifier.try_deliver(&alert()));
}

/// End to end through `ToastNotifier`: the alert text reaches the bus and a click activates its provider.
#[test]
fn alert_through_the_notifier_reaches_the_bus() {
    let bus = Arc::new(FakeBus::with_capabilities(&["body", "actions"]));
    let (handler, seen) = recorder();
    let notifier = ToastNotifier::new(
        FreedesktopToastBackend::new(Arc::clone(&bus) as Arc<_>),
        handler,
    );
    assert!(notifier.try_deliver(&alert()));
    let (id, n) = bus.sent().remove(0);
    assert_eq!(n.summary, alert().localized_title());
    bus.invoke(id, DEFAULT_ACTION);
    assert_eq!(*seen.lock().expect("lock"), vec![ProviderId::Claude]);
}
