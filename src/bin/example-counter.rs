//! The worked example: a counter that increments when asked, and reports each value to another
//! process, `example-sink`. See `docs/worked-example.md`.

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use lease_lab::{config, http, metrics};
use prometheus::{IntGauge, Opts, Registry};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

#[derive(Clone)]
struct App {
    counter: Arc<Mutex<Counter>>,
    client: reqwest::Client,
    sink: Arc<str>,
    value: IntGauge,
    registry: Arc<Registry>,
}

#[derive(Clone, Copy)]
struct Counter {
    value: i64,
    updated_ms: u64,
}

impl App {
    /// The state as a plain value. `GET /state` and the MCP tool both return it.
    async fn snapshot(&self) -> Value {
        let counter = *self.counter.lock().await;
        json!({ "value": counter.value, "updated_ts_ms": counter.updated_ms })
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let registry = Arc::new(Registry::new());
    let value = IntGauge::with_opts(Opts::new(
        "example_counter_value",
        "The counter's current value.",
    ))?;
    registry.register(Box::new(value.clone()))?;

    let app = App {
        counter: Arc::new(Mutex::new(Counter {
            value: 0,
            updated_ms: config::now_ms(),
        })),
        // A sink that does not answer must not hold the lock for ever.
        client: reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()?,
        sink: config::env_or("LAB_SINK_URL", "http://127.0.0.1:9101").into(),
        value,
        registry,
    };

    let router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/metrics", get(metrics_handler))
        .route("/state", get(state))
        .route("/tick", post(tick))
        .with_state(app.clone());

    #[cfg(feature = "debug-mcp")]
    let router = router.merge(
        lease_lab::mcp::McpServer::new("example-counter")
            .with_tool(lease_lab::mcp::Tool::new(
                "what_is_the_counter_value",
                "The counter's current value and the time it last changed.",
                lease_lab::mcp::no_arguments(),
                move |_arguments| {
                    let app = app.clone();
                    async move { Ok(app.snapshot().await) }
                },
            ))
            .router(),
    );

    http::serve(config::addr("LAB_ADDR", "0.0.0.0:9100")?, router).await
}

async fn metrics_handler(State(app): State<App>) -> String {
    metrics::render(&app.registry)
}

async fn state(State(app): State<App>) -> Json<Value> {
    Json(app.snapshot().await)
}

async fn tick(State(app): State<App>) -> (StatusCode, Json<Value>) {
    // The rule that `model/Counter` checks: the lock is held from the increment to the report,
    // so two ticks cannot report in the other order. `Fault-no-lock.cfg` removes the rule.
    let mut counter = app.counter.lock().await;
    let next = counter.value + 1;

    let report = app
        .client
        .post(format!("{}/write", app.sink))
        .json(&json!({ "key": 0, "value": next, "token": 0, "seq": next }))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status);
    if let Err(error) = report {
        tracing::warn!(%error, "the sink did not take the report");
        return (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": "the sink did not take the report" })),
        );
    }

    counter.value = next;
    counter.updated_ms = config::now_ms();
    app.value.set(next);
    (
        StatusCode::OK,
        Json(json!({ "value": next, "updated_ts_ms": counter.updated_ms })),
    )
}
