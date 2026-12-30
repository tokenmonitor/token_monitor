//! A refresh asked for while another is running.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::{Phone, fetchers, sign_in, state_of};
use tokenmon_ios::Plan;
use tokio::sync::Notify;

/// A plan signed in again while its old session is still being fetched gets
/// its figures from the refresh asked for afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_during_a_refresh_is_fetched() {
    let (started, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let mut held = fetchers();
    let answer = Arc::clone(&held.claude);
    let calls = AtomicUsize::new(0);
    let (on_start, on_release) = (Arc::clone(&started), Arc::clone(&release));
    held.claude = Arc::new(move |cookie| {
        let first = calls.fetch_add(1, Ordering::SeqCst) == 0;
        let (on_start, on_release) = (Arc::clone(&on_start), Arc::clone(&on_release));
        let answer = Arc::clone(&answer);
        Box::pin(async move {
            if first {
                on_start.notify_one();
                on_release.notified().await;
            }
            answer(cookie).await
        })
    });
    let phone = Phone::new();
    let app = phone.open_with(held);
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    let earlier = tokio::spawn({
        let app = Arc::clone(&app);
        async move { app.refresh().await }
    });
    started.notified().await;
    app.sign_out(Plan::Claude);
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);

    let mut later = std::pin::pin!(app.refresh());
    // A refresh that does not wait its turn finishes here, without the figures.
    let early = tokio::time::timeout(Duration::from_millis(500), &mut later).await;
    release.notify_one();
    let dashboard = match early {
        Ok(dashboard) => dashboard,
        Err(_) => later.await,
    };
    assert_ne!(state_of(&dashboard.plans, Plan::Claude).limits, []);
    earlier.await.expect("the first refresh finishes");
}
