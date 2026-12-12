//! A fault of the lab: a receiver holds the writes of some writers until a release, as a network
//! that delays them. A held write is decided at the release, not when it arrived. This is the
//! write of a paused worker that arrives after its successor has written. A writer is the service
//! that `peer::Writers` names.

use crate::{config, logfile::JsonLog};
use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::Arc;
use tokio::sync::watch;

#[derive(Default)]
struct Holding {
    writers: BTreeSet<String>,
    /// The releases so far. A held write waits for the first release after its arrival, so a
    /// hold that follows a release at once cannot keep it.
    releases: u64,
}

#[derive(Clone)]
pub struct Hold {
    state: Arc<watch::Sender<Holding>>,
}

impl Default for Hold {
    fn default() -> Self {
        Self {
            state: Arc::new(watch::Sender::new(Holding::default())),
        }
    }
}

impl Hold {
    /// Holds the writes of one more writer. The writers held already stay held.
    pub fn hold(&self, writer: String) {
        self.state.send_modify(|holding| {
            holding.writers.insert(writer);
        });
    }

    /// Releases every held write, and holds no writer any more.
    pub fn release(&self) {
        self.state.send_modify(|holding| {
            holding.writers.clear();
            holding.releases += 1;
        });
    }

    pub fn held(&self) -> Vec<String> {
        self.state.borrow().writers.iter().cloned().collect()
    }

    /// Returns at once for a writer that is not held, and otherwise at the next release. A sender
    /// without a name is never held.
    pub async fn pass(&self, writer: Option<&str>) {
        let Some(writer) = writer else { return };
        let mut state = self.state.subscribe();
        let arrived = {
            let holding = state.borrow();
            if !holding.writers.contains(writer) {
                return;
            }
            holding.releases
        };
        let _ = state.wait_for(|holding| holding.releases > arrived).await;
    }
}

#[derive(Deserialize)]
struct HoldRequest {
    writer: String,
}

type FaultState = (Hold, Arc<JsonLog>);

/// `POST /fault/hold` with `{"writer": "..."}` and `POST /fault/release`. The receiver records
/// each in its log, so that a reader of the log knows which writes were delayed.
pub fn routes(hold: Hold, log: Arc<JsonLog>) -> Router {
    Router::new()
        .route("/fault/hold", post(hold_writes))
        .route("/fault/release", post(release_writes))
        .with_state((hold, log))
}

async fn hold_writes(
    State((hold, log)): State<FaultState>,
    Json(request): Json<HoldRequest>,
) -> StatusCode {
    let record = json!({ "event": "hold", "writer": request.writer, "ts_ms": config::now_ms() });
    if log.write(&record).is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR;
    }
    hold.hold(request.writer);
    StatusCode::NO_CONTENT
}

async fn release_writes(State((hold, log)): State<FaultState>) -> StatusCode {
    let record = json!({ "event": "release", "ts_ms": config::now_ms() });
    if log.write(&record).is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR;
    }
    hold.release();
    StatusCode::NO_CONTENT
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::task::{JoinHandle, yield_now};
    use tokio::time::timeout;

    const SHORT: Duration = Duration::from_millis(50);

    /// A write of `writer` that has arrived: the task has run up to its wait.
    async fn arrived(hold: &Hold, writer: &'static str) -> JoinHandle<()> {
        let hold = hold.clone();
        let write = tokio::spawn(async move { hold.pass(Some(writer)).await });
        yield_now().await;
        write
    }

    #[tokio::test]
    async fn a_held_writer_waits_until_the_release() {
        let hold = Hold::default();
        hold.hold("worker-a".to_string());
        let mut write = arrived(&hold, "worker-a").await;
        assert!(timeout(SHORT, &mut write).await.is_err());

        hold.release();
        assert!(timeout(SHORT, write).await.is_ok());
        assert!(hold.held().is_empty());
    }

    #[tokio::test]
    async fn another_writer_and_a_sender_without_a_name_pass_at_once() {
        let hold = Hold::default();
        hold.hold("worker-a".to_string());
        assert!(timeout(SHORT, hold.pass(Some("worker-b"))).await.is_ok());
        assert!(timeout(SHORT, hold.pass(None)).await.is_ok());
        assert_eq!(hold.held(), ["worker-a"]);
    }

    #[tokio::test]
    async fn a_second_hold_keeps_the_first_writer_held() {
        let hold = Hold::default();
        hold.hold("worker-a".to_string());
        let mut first = arrived(&hold, "worker-a").await;

        hold.hold("worker-b".to_string());
        let mut second = arrived(&hold, "worker-b").await;
        assert_eq!(hold.held(), ["worker-a", "worker-b"]);
        assert!(timeout(SHORT, &mut first).await.is_err());
        assert!(timeout(SHORT, &mut second).await.is_err());

        hold.release();
        assert!(timeout(SHORT, first).await.is_ok());
        assert!(timeout(SHORT, second).await.is_ok());
    }

    #[tokio::test]
    async fn a_hold_at_once_after_the_release_does_not_keep_the_released_write() {
        let hold = Hold::default();
        hold.hold("worker-a".to_string());
        let released = arrived(&hold, "worker-a").await;

        // No await between the two: the waiting write does not run in between.
        hold.release();
        hold.hold("worker-a".to_string());

        assert!(timeout(SHORT, released).await.is_ok());
        let mut later = arrived(&hold, "worker-a").await;
        assert!(timeout(SHORT, &mut later).await.is_err());
    }
}
