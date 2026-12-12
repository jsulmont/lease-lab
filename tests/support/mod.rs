//! Helpers for the integration tests: one per route. A test asserts the same fact through the
//! metric of the process, through its MCP tool, and through a witness. `fault` injects a fault
//! of the lab.
#![allow(dead_code)]

use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// The address of a process of the lab: its service name inside the lab network, where
/// `scripts/lab.sh test` runs the tests and sets `LAB_IN_NETWORK`, and `127.0.0.1` on the host.
pub fn url(service: &str, port: u16) -> String {
    if std::env::var_os("LAB_IN_NETWORK").is_some() {
        format!("http://{service}:{port}")
    } else {
        format!("http://127.0.0.1:{port}")
    }
}

/// The value of the series `name` that carries every given label, in the Prometheus text format.
pub fn parse_metric(text: &str, name: &str, labels: &[(&str, &str)]) -> Option<f64> {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .find_map(|line| {
            let (series, value) = line.rsplit_once(' ')?;
            let (metric, rest) = series.split_once('{').unwrap_or((series, ""));
            let carries = |(label, wanted): &(&str, &str)| {
                let pair = format!("{label}=\"{wanted}\"");
                rest.starts_with(&pair) || rest.contains(&format!(",{pair}"))
            };
            if metric == name && labels.iter().all(carries) {
                value.parse().ok()
            } else {
                None
            }
        })
}

/// Route 1: the metric, read from `/metrics` of the process itself.
pub async fn metric(
    client: &reqwest::Client,
    base: &str,
    name: &str,
    labels: &[(&str, &str)],
) -> f64 {
    let text = client
        .get(format!("{base}/metrics"))
        .send()
        .await
        .expect("GET /metrics")
        .text()
        .await
        .expect("read /metrics");
    parse_metric(&text, name, labels)
        .unwrap_or_else(|| panic!("no series {name} with {labels:?} in:\n{text}"))
}

/// Route 2: the read path, through the MCP tool. Returns the JSON answer of the tool.
/// It speaks to the binding of `src/mcp.rs`, which keeps no session.
pub async fn call_tool(
    client: &reqwest::Client,
    base: &str,
    tool: &str,
    arguments: Value,
) -> Value {
    let response: Value = client
        .post(format!("{base}/mcp"))
        .header("accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": tool, "arguments": arguments },
        }))
        .send()
        .await
        .expect("POST /mcp")
        .json()
        .await
        .expect("the MCP response is JSON");
    assert!(response.get("error").is_none(), "MCP error: {response}");
    let result = &response["result"];
    let text = result["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("the tool {tool} returned no text: {response}"));
    assert_eq!(result["isError"], false, "the tool {tool} failed: {text}");
    serde_json::from_str(text)
        .unwrap_or_else(|_| panic!("the tool {tool} returned no JSON: {text}"))
}

pub fn witness_path(service: &str) -> PathBuf {
    let dir = std::env::var("LAB_LOG_DIR").unwrap_or_else(|_| "var/log".to_string());
    PathBuf::from(dir).join(format!("{service}.log"))
}

/// Route 3: the witness. The events that a given process recorded in its current run, which are
/// those after its last `start` event. The test reads the file itself.
pub fn witness(service: &str) -> Vec<Value> {
    let path = witness_path(service);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    // The process appends while the test reads: a last line without its newline is not written
    // yet. A complete line that is no JSON is a defect of the witness, and fails the test.
    let (complete, _unfinished) = text.rsplit_once('\n').unwrap_or(("", &text));
    let events: Vec<Value> = complete
        .lines()
        .map(|line| {
            serde_json::from_str(line).unwrap_or_else(|_| {
                panic!("{} holds a line that is no JSON: {line}", path.display())
            })
        })
        .collect();
    let run = events
        .iter()
        .rposition(|event| event["event"] == "start")
        .map_or(0, |start| start + 1);
    events[run..].to_vec()
}

/// A fault of the lab, with the arguments of `scripts/lab.sh fault`: `fault("pause",
/// Some("worker-a"))`, `fault("release", None)`. It returns when the script has injected the fault
/// and marked it on the dashboards, and it panics when the script refused. A pause, a resume or a
/// kill of a process that is stopped already changes nothing, and the script does not refuse it.
///
/// `scripts/lab.sh test` runs the tests in a container that has no Docker. There the helper leaves
/// a request in `var/fault/`, which the script serves on the host while the tests run. On the
/// host the helper runs the script itself.
pub async fn fault(action: &str, target: Option<&str>) {
    let words: Vec<String> = std::iter::once(action)
        .chain(target)
        .map(str::to_string)
        .collect();
    let line = words.join(" ");

    if std::env::var_os("LAB_IN_NETWORK").is_none() {
        let output = tokio::task::spawn_blocking(move || {
            std::process::Command::new("scripts/lab.sh")
                .arg("fault")
                .args(&words)
                .output()
        })
        .await
        .expect("the fault task does not panic")
        .expect("run scripts/lab.sh");
        assert!(
            output.status.success(),
            "scripts/lab.sh fault {line} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    static REQUESTS: AtomicU32 = AtomicU32::new(0);
    let dir = PathBuf::from("var/fault");
    let id = format!(
        "{}-{}",
        std::process::id(),
        REQUESTS.fetch_add(1, Ordering::Relaxed)
    );
    // Under another name first: the script must not read half a request.
    let draft = dir.join(format!("{id}.draft"));
    std::fs::write(&draft, &line)
        .and_then(|()| std::fs::rename(&draft, dir.join(format!("{id}.request"))))
        .unwrap_or_else(|error| {
            panic!("ask for the fault {line}: {error}; scripts/lab.sh test serves var/fault/")
        });

    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        for (kind, injected) in [("ok", true), ("failed", false)] {
            let answer = dir.join(format!("{id}.{kind}"));
            if let Ok(output) = std::fs::read_to_string(&answer) {
                let _ = std::fs::remove_file(&answer);
                assert!(injected, "scripts/lab.sh fault {line} failed: {output}");
                return;
            }
        }
        assert!(
            Instant::now() < deadline,
            "no answer to the fault {line}: scripts/lab.sh test serves var/fault/"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The value of the record `seq` of the load source. `src/bin/load.rs` holds the same function,
/// and `tests/given_processes.rs` compares the two.
pub fn record_value(seq: i64) -> i64 {
    seq * 37 % 101 + 1
}

/// The running total after the record `seq`: the sum of the values of the records 1 to `seq`.
pub fn total(seq: i64) -> i64 {
    (1..=seq).map(record_value).sum()
}
