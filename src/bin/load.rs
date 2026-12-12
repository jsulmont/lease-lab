//! The load source: records in order, each with a sequence and a value. See
//! `docs/requirement.md` for its interface.

use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use lease_lab::{config, http, metrics};
use prometheus::{IntCounter, IntGauge, Opts, Registry};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Instant;

const COUNT_DEFAULT: i64 = 100;
const COUNT_MAX: i64 = 1000;

#[derive(Clone)]
struct App {
    start: Instant,
    started_ms: u64,
    rate: u64,
    requests: IntCounter,
    head: IntGauge,
    registry: Arc<Registry>,
}

#[derive(Deserialize)]
struct Params {
    from: Option<i64>,
    count: Option<i64>,
}

/// The value of a record never changes. `tests/support/mod.rs` holds the same function, and
/// `tests/given_processes.rs` compares the two.
fn value(seq: i64) -> i64 {
    seq * 37 % 101 + 1
}

impl App {
    /// The sequence of the newest record on offer; 0 before the first.
    fn head(&self) -> i64 {
        let elapsed_ms = self.start.elapsed().as_millis() as u64;
        (elapsed_ms * self.rate / 1000) as i64
    }

    /// The state as a plain value. `GET /state` and the MCP tool both return it.
    fn snapshot(&self) -> Value {
        json!({
            "head": self.head(),
            "records_per_second": self.rate,
            "started_ts_ms": self.started_ms,
        })
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let rate: u64 = config::env_or("LAB_LOAD_RATE", "5").parse()?;

    let registry = Arc::new(Registry::new());
    let requests = IntCounter::with_opts(Opts::new(
        "load_requests_total",
        "Requests for records served by the load source.",
    ))?;
    let head = IntGauge::with_opts(Opts::new(
        "load_head",
        "The sequence of the newest record the load source offers.",
    ))?;
    registry.register(Box::new(requests.clone()))?;
    registry.register(Box::new(head.clone()))?;

    let app = App {
        start: Instant::now(),
        started_ms: config::now_ms(),
        rate,
        requests,
        head,
        registry,
    };
    tracing::info!(rate, "load source started");

    let router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/metrics", get(metrics_handler))
        .route("/state", get(state))
        .route("/records", get(records))
        .with_state(app.clone());

    #[cfg(feature = "debug-mcp")]
    let router = router.merge(
        lease_lab::mcp::McpServer::new("load")
            .with_tool(lease_lab::mcp::Tool::new(
                "what_is_the_load_source_offering",
                "The sequence of the newest record the load source offers, its rate in records per second, and the time it started.",
                lease_lab::mcp::no_arguments(),
                move |_arguments| {
                    let app = app.clone();
                    async move { Ok(app.snapshot()) }
                },
            ))
            .router(),
    );

    http::serve(config::addr("LAB_ADDR", "0.0.0.0:9203")?, router).await
}

async fn metrics_handler(State(app): State<App>) -> String {
    app.head.set(app.head());
    metrics::render(&app.registry)
}

async fn state(State(app): State<App>) -> Json<Value> {
    Json(app.snapshot())
}

async fn records(State(app): State<App>, Query(params): Query<Params>) -> Json<Vec<Value>> {
    let from = params.from.unwrap_or(1).max(1);
    let count = params.count.unwrap_or(COUNT_DEFAULT).clamp(1, COUNT_MAX);
    let head = app.head();
    app.head.set(head);
    app.requests.inc();

    let end = from.saturating_add(count - 1).min(head);
    Json(
        (from..=end)
            .map(|seq| json!({ "seq": seq, "value": value(seq) }))
            .collect(),
    )
}
