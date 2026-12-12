//! The receiver that checks nothing: it keeps the last value written under each key, and a reader
//! takes the value under the greatest key. See `docs/requirement.md` for its interface.
//! The worked example runs a second instance of it, `example-sink`, under another `LAB_NAME`.

use axum::{
    Json, Router,
    extract::{ConnectInfo, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use lease_lab::{
    config,
    hold::{self, Hold},
    http,
    logfile::JsonLog,
    metrics,
    peer::Writers,
    store::{Entry, Store},
};
use prometheus::{IntCounter, IntCounterVec, IntGauge, IntGaugeVec, Opts, Registry};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

const PAGE_DEFAULT: usize = 100;
const PAGE_MAX: usize = 1000;

#[derive(Clone)]
struct App {
    name: Arc<str>,
    store: Arc<Mutex<Store>>,
    log: Arc<JsonLog>,
    hold: Hold,
    writers: Arc<Writers>,
    writes: IntCounter,
    keys: IntGauge,
    reader_value: IntGauge,
    regressions: IntCounter,
    registry: Arc<Registry>,
}

#[derive(Deserialize)]
struct Write {
    key: i64,
    value: i64,
    token: i64,
    seq: i64,
}

#[derive(Deserialize)]
struct Page {
    from: Option<i64>,
    count: Option<usize>,
}

impl App {
    /// The state as a plain value. `GET /state` and an MCP tool both return it.
    fn snapshot(&self) -> Value {
        let store = self.store.lock().expect("store mutex poisoned");
        json!({
            "reader": store.reader(),
            "keys": store.keys(),
            "writes": store.writes(),
            "regressions": store.regressions(),
            "held_writers": self.hold.held(),
        })
    }

    /// One page of entries in key order. `GET /entries` and an MCP tool both return it.
    fn entries(&self, page: Page) -> Value {
        let store = self.store.lock().expect("store mutex poisoned");
        store
            .page(
                page.from.unwrap_or(i64::MIN),
                page.count.unwrap_or(PAGE_DEFAULT).min(PAGE_MAX),
            )
            .map(|(key, entry)| {
                json!({
                    "key": key,
                    "value": entry.value,
                    "token": entry.token,
                    "seq": entry.seq,
                    "writer": entry.writer,
                })
            })
            .collect()
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let name = config::env_or("LAB_NAME", "receiver-untagged");

    let registry = Arc::new(Registry::new());
    let writes = IntCounterVec::new(
        Opts::new(
            "receiver_writes_total",
            "Writes seen by a receiver, by result.",
        ),
        &["receiver", "result"],
    )?;
    let keys = IntGaugeVec::new(
        Opts::new("receiver_keys", "Keys a receiver holds."),
        &["receiver"],
    )?;
    let reader_value = IntGaugeVec::new(
        Opts::new(
            "receiver_reader_value",
            "The value under the greatest key, which is what a reader sees. 0 while the receiver holds nothing.",
        ),
        &["receiver"],
    )?;
    let regressions = IntCounterVec::new(
        Opts::new(
            "receiver_reader_regressions_total",
            "Writes after which a reader saw a smaller value than before.",
        ),
        &["receiver"],
    )?;
    registry.register(Box::new(writes.clone()))?;
    registry.register(Box::new(keys.clone()))?;
    registry.register(Box::new(reader_value.clone()))?;
    registry.register(Box::new(regressions.clone()))?;

    let log = Arc::new(JsonLog::open(&config::log_dir(), &format!("{name}.log"))?);
    log.write(&json!({ "event": "start", "receiver": name, "ts_ms": config::now_ms() }))?;

    let app = App {
        store: Arc::default(),
        log,
        hold: Hold::default(),
        writers: Arc::new(Writers::from_env("worker-a,worker-b")),
        writes: writes.with_label_values(&[&name, "accepted"]),
        keys: keys.with_label_values(&[&name]),
        reader_value: reader_value.with_label_values(&[&name]),
        regressions: regressions.with_label_values(&[&name]),
        registry,
        name: name.into(),
    };

    let router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/metrics", get(metrics_handler))
        .route("/state", get(state))
        .route("/entries", get(entries))
        .route("/write", post(write))
        .with_state(app.clone())
        .merge(hold::routes(app.hold.clone(), app.log.clone()));

    #[cfg(feature = "debug-mcp")]
    let router = {
        use lease_lab::mcp::{McpServer, Tool, no_arguments};
        let snapshot_of = app.clone();
        let entries_of = app.clone();
        router.merge(
            McpServer::new(app.name.to_string())
                .with_tool(Tool::new(
                    "what_does_a_reader_see",
                    "What a reader of this receiver sees: the greatest key and the value under it. Also the counts of keys and writes, the count of writes after which the reader saw a smaller value, and the writers whose writes the lab holds.",
                    no_arguments(),
                    move |_arguments| {
                        let app = snapshot_of.clone();
                        async move { Ok(app.snapshot()) }
                    },
                ))
                .with_tool(Tool::new(
                    "which_entries_does_the_receiver_hold",
                    "One page of the entries of this receiver in key order: key, value, and the token, sequence and writer of the last write under the key.",
                    json!({
                        "type": "object",
                        "properties": {
                            "from": { "type": "integer", "description": "The first key of the page. Default: the smallest key." },
                            "count": { "type": "integer", "minimum": 1, "maximum": PAGE_MAX, "description": "The size of the page. Default 100." },
                        },
                        "additionalProperties": false,
                    }),
                    move |arguments| {
                        let app = entries_of.clone();
                        async move {
                            let page = serde_json::from_value(arguments)
                                .map_err(|error| format!("bad arguments: {error}"))?;
                            Ok(app.entries(page))
                        }
                    },
                ))
                .router(),
        )
    };

    http::serve(config::addr("LAB_ADDR", "0.0.0.0:9202")?, router).await
}

async fn metrics_handler(State(app): State<App>) -> String {
    metrics::render(&app.registry)
}

async fn state(State(app): State<App>) -> Json<Value> {
    Json(app.snapshot())
}

async fn entries(State(app): State<App>, Query(page): Query<Page>) -> Json<Value> {
    Json(app.entries(page))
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

    let mut store = app.store.lock().expect("store mutex poisoned");
    let effect = store.effect(body.key, body.value);

    // The witness first: no write takes effect without its record.
    let record = json!({
        "event": "write",
        "receiver": &*app.name,
        "key": body.key,
        "value": body.value,
        "token": body.token,
        "seq": body.seq,
        "writer": writer,
        "peer": peer.ip(),
        "reader_before": effect.before,
        "reader_after": effect.after,
        "regressed": effect.regressed,
        "ts_ms": config::now_ms(),
    });
    if let Err(error) = app.log.write(&record) {
        tracing::error!(%error, "the witness could not be written");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "the witness could not be written" })),
        );
    }

    store.write(
        body.key,
        Entry {
            value: body.value,
            token: body.token,
            seq: body.seq,
            writer,
        },
    );
    app.writes.inc();
    app.keys.set(store.keys() as i64);
    app.reader_value.set(effect.after.value);
    if effect.regressed {
        app.regressions.inc();
    }
    (StatusCode::OK, Json(json!({ "accepted": true })))
}
