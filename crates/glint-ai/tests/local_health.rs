//! llama-server readiness against a fake `/health`.
mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::{Reply, serve};
use glint_ai::wait_healthy;

#[tokio::test]
async fn waits_through_503_then_accepts_200_under_the_prefix() {
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    let mock = serve(move |r| {
        if r.path != "/secret/health" {
            return Reply::status(404);
        }
        // llama-server answers 503 while the model loads.
        if h.fetch_add(1, Ordering::SeqCst) < 2 {
            Reply::status(503)
        } else {
            Reply::json(serde_json::json!({"status": "ok"}))
        }
    })
    .await;
    wait_healthy(&mock.root, "secret", Duration::from_secs(10))
        .await
        .unwrap();
    assert!(hits.load(Ordering::SeqCst) >= 3);
}

#[tokio::test]
async fn falls_back_to_the_bare_route_and_times_out_when_never_ready() {
    let ok = serve(|r| {
        if r.path == "/health" {
            Reply::json(serde_json::json!({"status": "ok"}))
        } else {
            Reply::status(404)
        }
    })
    .await;
    wait_healthy(&ok.root, "p", Duration::from_secs(5))
        .await
        .unwrap();
    let down = serve(|_| Reply::status(503)).await;
    assert!(
        wait_healthy(&down.root, "p", Duration::from_millis(600))
            .await
            .is_err()
    );
}
