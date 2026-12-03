#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! logind and NetworkManager events driven through a fake system bus into the real wake gate.

use std::sync::{Arc, Mutex};

use tokenmon_platform::power::{
    NetworkLevel, PowerEvent, SystemEventSink, SystemEventSource, SystemWakeGate,
};
use tokenmon_platform_linux::power::{
    FakePowerBus, LinuxEventSource, NetworkFilter, decode_prepare_for_sleep,
    network_level_from_nm_state,
};

#[derive(Default)]
struct Recorder(Mutex<Vec<String>>);

impl Recorder {
    fn log(&self) -> Vec<String> {
        self.0.lock().expect("lock").clone()
    }
}

impl SystemEventSink for Recorder {
    fn system_will_sleep(&self) {
        self.0.lock().expect("lock").push("sleep".into());
    }
    fn system_did_wake(&self) {
        self.0.lock().expect("lock").push("wake".into());
    }
    fn path_changed(&self, satisfied: bool) {
        self.0
            .lock()
            .expect("lock")
            .push(format!("path:{satisfied}"));
    }
}

fn started(bus: &Arc<FakePowerBus>) -> Arc<Recorder> {
    let sink = Arc::new(Recorder::default());
    LinuxEventSource::new(Arc::clone(bus) as Arc<_>)
        .start(Arc::clone(&sink) as Arc<dyn SystemEventSink>);
    sink
}

/// `PrepareForSleep(true)` means about to sleep and `false` means woke up.
#[test]
fn prepare_for_sleep_decoding() {
    assert_eq!(decode_prepare_for_sleep(true), PowerEvent::WillSleep);
    assert_eq!(decode_prepare_for_sleep(false), PowerEvent::DidWake);
}

/// Every NetworkManager state maps to a level; only global connectivity is satisfied.
#[test]
fn nm_states_map_to_levels() {
    let table = [
        (0, NetworkLevel::Unknown),
        (10, NetworkLevel::None),
        (20, NetworkLevel::None),
        (30, NetworkLevel::None),
        (40, NetworkLevel::None),
        (50, NetworkLevel::LocalAccess),
        (60, NetworkLevel::LocalAccess),
        (70, NetworkLevel::InternetAccess),
        (99, NetworkLevel::Unknown),
    ];
    for (state, level) in table {
        assert_eq!(network_level_from_nm_state(state), level, "state {state}");
    }
    assert!(network_level_from_nm_state(70).is_satisfied());
    assert!(!network_level_from_nm_state(60).is_satisfied());
}

/// The filter forwards edges only: repeated or equivalent states and unknown ones are dropped.
#[test]
fn filter_forwards_only_reachability_edges() {
    let mut f = NetworkFilter::new();
    assert_eq!(f.accept(0), None);
    assert_eq!(f.accept(40), Some(false));
    assert_eq!(f.accept(20), None);
    assert_eq!(f.accept(50), None);
    assert_eq!(f.accept(70), Some(true));
    assert_eq!(f.accept(70), None);
    assert_eq!(f.accept(10), Some(false));
}

/// Sleep and wake signals reach the sink in order.
#[test]
fn sleep_and_wake_reach_the_sink() {
    let bus = Arc::new(FakePowerBus::new(70));
    let sink = started(&bus);
    bus.prepare_for_sleep(true);
    bus.prepare_for_sleep(false);
    assert_eq!(sink.log(), ["path:true", "sleep", "wake"]);
}

/// The initial NetworkManager state is forwarded at start, then only changes.
#[test]
fn initial_state_then_changes() {
    let bus = Arc::new(FakePowerBus::new(20));
    let sink = started(&bus);
    bus.nm_state(40);
    bus.nm_state(70);
    bus.nm_state(70);
    bus.nm_state(10);
    assert_eq!(sink.log(), ["path:false", "path:true", "path:false"]);
}

/// Without NetworkManager, sleep and wake still work and nothing network-related is sent.
#[test]
fn missing_network_manager_is_tolerated() {
    let bus = Arc::new(FakePowerBus::new(70).without_network_manager());
    let sink = Arc::new(Recorder::default());
    let report = LinuxEventSource::new(Arc::clone(&bus) as Arc<_>)
        .start_checked(&(Arc::clone(&sink) as Arc<dyn SystemEventSink>));
    assert!(report.sleep.is_ok());
    assert!(report.network.is_err());
    bus.prepare_for_sleep(true);
    assert_eq!(sink.log(), ["sleep"]);
}

/// Without logind, network events still flow and starting does not panic.
#[test]
fn missing_logind_is_tolerated() {
    let bus = Arc::new(FakePowerBus::new(70).without_logind());
    let sink = started(&bus);
    bus.nm_state(20);
    assert_eq!(sink.log(), ["path:true", "path:false"]);
}

/// Neither service present: starting succeeds quietly and delivers nothing.
#[test]
fn no_services_at_all_is_quiet() {
    let bus = Arc::new(
        FakePowerBus::new(70)
            .without_logind()
            .without_network_manager(),
    );
    let sink = started(&bus);
    bus.prepare_for_sleep(true);
    bus.nm_state(20);
    assert_eq!(sink.log().len(), 0);
}

/// Synthetic signals drive the real `SystemWakeGate`: sleep pauses, and the
/// network coming back after the wake resumes polling.
#[tokio::test(start_paused = true)]
async fn signals_drive_the_wake_gate() {
    use std::sync::atomic::{AtomicU32, Ordering};
    use tokenmon_core::polling::testing::ManualScheduler;
    use tokenmon_platform::power::GateCallbacks;

    let sleeps = Arc::new(AtomicU32::new(0));
    let readies = Arc::new(AtomicU32::new(0));
    let callbacks = GateCallbacks {
        on_sleep: {
            let s = Arc::clone(&sleeps);
            Arc::new(move || {
                s.fetch_add(1, Ordering::SeqCst);
            })
        },
        on_ready: {
            let r = Arc::clone(&readies);
            Arc::new(move || {
                r.fetch_add(1, Ordering::SeqCst);
            })
        },
    };
    let gate = Arc::new(SystemWakeGate::new(
        Arc::new(ManualScheduler::new()),
        tokio::runtime::Handle::current(),
        callbacks,
    ));
    let bus = Arc::new(FakePowerBus::new(70));
    LinuxEventSource::new(Arc::clone(&bus) as Arc<_>).start(gate as Arc<dyn SystemEventSink>);
    bus.prepare_for_sleep(true);
    bus.nm_state(20);
    bus.prepare_for_sleep(false);
    assert_eq!(sleeps.load(Ordering::SeqCst), 1);
    assert_eq!(readies.load(Ordering::SeqCst), 0);
    bus.nm_state(70);
    assert_eq!(readies.load(Ordering::SeqCst), 1);
}
