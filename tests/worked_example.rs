mod support;

use serde_json::{Value, json};

async fn tick(client: &reqwest::Client, counter: &str) -> i64 {
    let tick: Value = client
        .post(format!("{counter}/tick"))
        .send()
        .await
        .expect("POST /tick")
        .error_for_status()
        .expect("the tick is applied")
        .json()
        .await
        .expect("the tick response is JSON");
    tick["value"].as_i64().expect("the tick returns a value")
}

/// The worked example asserts one fact through three routes: the metric of the counter, its MCP
/// tool, and the witness. The witness is the log of `example-sink`, another process, which
/// records what the counter reported to it. The counter wrote neither the file nor the line.
#[tokio::test]
#[ignore = "requires the lab: scripts/lab.sh up, then scripts/lab.sh test"]
async fn a_tick_shows_in_the_metric_the_tool_and_the_witness() {
    let counter = support::url("example-counter", 9100);
    let client = reqwest::Client::new();

    // Two ticks: after the first, the sink holds the value that the second must replace.
    let first = tick(&client, &counter).await;
    let value = tick(&client, &counter).await;
    assert_eq!(value, first + 1, "a tick adds one");

    let metric = support::metric(&client, &counter, "example_counter_value", &[]).await;
    assert_eq!(metric, value as f64, "the metric disagrees with the tick");

    let tool = support::call_tool(&client, &counter, "what_is_the_counter_value", json!({})).await;
    assert_eq!(tool["value"], value, "the MCP tool disagrees with the tick");

    let witness = support::witness("example-sink");
    let last = witness
        .iter()
        .rfind(|event| event["event"] == "write")
        .expect("the sink recorded a write");
    assert_eq!(last["value"], value, "the witness disagrees with the tick");
    assert_eq!(
        last["writer"], "example-counter",
        "the sink names the sender from the address of the connection"
    );
    assert_eq!(
        last["reader_before"]["value"], first,
        "the sink held the value of the tick before"
    );
    assert_eq!(
        last["reader_after"]["value"], value,
        "a reader of the sink sees the new value"
    );
    assert_eq!(last["regressed"], false);
}
