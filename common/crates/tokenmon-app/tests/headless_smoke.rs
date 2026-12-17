//! The `--smoke` run builds the real app over throwaway fakes and passes.
use tokenmon_app::smoke::run_headless;

#[test]
fn test_headless_smoke_run_passes() {
    assert!(run_headless("0.0.0-test"));
}
