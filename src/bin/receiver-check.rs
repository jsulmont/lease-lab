//! The receiver that checks the fencing token. See `docs/requirement.md` for its interface.

use axum::{
    Json, Router,
    extract::{ConnectInfo, State},
    http::StatusCode,
    routing::{get, post},
};
use lease_lab::{
    config, fence,
    hold::{self, Hold},
    http,
    logfile::JsonLog,
    metrics,
    peer::Writers,
};
use prometheus::{IntCounter, IntCounterVec, IntGauge, IntGaugeVec, Opts, Registry};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

const NAME: &str = "receiver-check";

#[derive(Clone)]
struct App {
    inner: Arc<Mutex<Inner>>,
    log: Arc<JsonLog>,
    hold: Hold,
    writers: Arc<Writers>,
    accepted: IntCounter,
    refused: IntCounter,
    last_token: IntGauge,
    last_seq: IntGauge,
    registry: Arc<Registry>,
}

#[derive(Default)]
struct Inner {
    last_accepted: Option<Accepted>,
    accepted: u64,
    refused: u64,
}

#[derive(Deserialize)]
struct Write {
    token: i64,
    seq: i64,
    value: i64,
}

#[derive(Serialize)]
struct Accepted {
    token: i64,
    seq: i64,
    value: i64,
    writer: Option<String>,
}

impl App {
    /// The state as a plain value. `GET /state` and the MCP tool both return it.
    fn snapshot(&self) -> Value {
        let inner = self.inner.lock().expect("state mutex poisoned");
        json!({
            "last_accepted": inner.last_accepted,
            "accepted": inner.accepted,
            "refused": inner.refused,
            "held_writers": self.hold.held(),
        })
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let registry = Arc::new(Registry::new());
    let writes = IntCounterVec::new(
        Opts::new(
            "receiver_writes_total",
            "Writes seen by a receiver, by result.",
        ),
        &["receiver", "result"],
    )?;
    let last_token = IntGaugeVec::new(
        Opts::new("receiver_last_token", "The last token a receiver accepted."),
        &["receiver"],
    )?;
    let last_seq = IntGaugeVec::new(
        Opts::new(
            "receiver_last_seq",
            "The last sequence a receiver accepted.",
        ),
        &["receiver"],
    )?;
    registry.register(Box::new(writes.clone()))?;
    registry.register(Box::new(last_token.clone()))?;
    registry.register(Box::new(last_seq.clone()))?;

    let log = Arc::new(JsonLog::open(&config::log_dir(), &format!("{NAME}.log"))?);
    log.write(&json!({ "event": "start", "receiver": NAME, "ts_ms": config::now_ms() }))?;

    let app = App {
        inner: Arc::default(),
        log,
        hold: Hold::default(),
        writers: Arc::new(Writers::from_env("worker-a,worker-b")),
        accepted: writes.with_label_values(&[NAME, "accepted"]),
        refused: writes.with_label_values(&[NAME, "refused"]),
        last_token: last_token.with_label_values(&[NAME]),
        last_seq: last_seq.with_label_values(&[NAME]),
        registry,
    };
    app.last_token.set(-1);
    app.last_seq.set(-1);

    let router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/metrics", get(metrics_handler))
        .route("/state", get(state))
        .route("/write", post(write))
        .with_state(app.clone())
        .merge(hold::routes(app.hold.clone(), app.log.clone()));

    #[cfg(feature = "debug-mcp")]
    let router = router.merge(
        lease_lab::mcp::McpServer::new(NAME)
            .with_tool(lease_lab::mcp::Tool::new(
                "which_token_did_the_receiver_last_accept",
                "The last write that receiver-check accepted: its token, sequence, value and writer. Also the counts of accepted and refused writes, and the writers whose writes the lab holds.",
                lease_lab::mcp::no_arguments(),
                move |_arguments| {
                    let app = app.clone();
                    async move { Ok(app.snapshot()) }
                },
            ))
            .router(),
    );

    http::serve(config::addr("LAB_ADDR", "0.0.0.0:9201")?, router).await
}

async fn metrics_handler(State(app): State<App>) -> String {
    metrics::render(&app.registry)
}

async fn state(State(app): State<App>) -> Json<Value> {
    Json(app.snapshot())
}

async fn write(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(body): Json<Write>,
) -> (StatusCode, Json<Value>) {
    // In a task of its own: a write that arrived is decided even when its sender has stopped
    // waiting for the answer, as it would be had the network delayed it.
    tokio::spawn(decide(app, peer, body))
        .await
        .expect("the write task does not panic")
}

async fn decide(app: App, peer: SocketAddr, body: Write) -> (StatusCode, Json<Value>) {
    let writer = app.writers.name(peer.ip()).await;
    app.hold.pass(writer.as_deref()).await;

    let mut inner = app.inner.lock().expect("state mutex poisoned");
    let (last_token, last_seq) = inner
        .last_accepted
        .as_ref()
        .map_or((-1, -1), |last| (last.token, last.seq));
    let accepted =
        fence::decide(last_token, last_seq, body.token, body.seq) == fence::Decision::Accept;

    // The witness first: no write takes effect without its record.
    let record = json!({
        "event": "write",
        "receiver": NAME,
        "token": body.token,
        "seq": body.seq,
        "value": body.value,
        "writer": writer,
        "peer": peer.ip(),
        "accepted": accepted,
        "ts_ms": config::now_ms(),
    });
    if let Err(error) = app.log.write(&record) {
        tracing::error!(%error, "the witness could not be written");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "the witness could not be written" })),
        );
    }

    if accepted {
        app.accepted.inc();
        app.last_token.set(body.token);
        app.last_seq.set(body.seq);
        inner.accepted += 1;
        inner.last_accepted = Some(Accepted {
            token: body.token,
            seq: body.seq,
            value: body.value,
            writer,
        });
        (StatusCode::OK, Json(json!({ "accepted": true })))
    } else {
        app.refused.inc();
        inner.refused += 1;
        (StatusCode::CONFLICT, Json(json!({ "accepted": false })))
    }
}
