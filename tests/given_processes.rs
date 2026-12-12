//! Tests of the given processes. They read only: a write to a receiver would enter the witness
//! of the exercise.

mod support;

use serde_json::{Value, json};

async fn get(url: String) -> Value {
    reqwest::get(&url)
        .await
        .unwrap_or_else(|error| panic!("GET {url}: {error}"))
        .json()
        .await
        .unwrap_or_else(|error| panic!("GET {url} returned no JSON: {error}"))
}

#[tokio::test]
#[ignore = "requires the lab: scripts/lab.sh up, then scripts/lab.sh test"]
async fn the_load_source_offers_the_values_the_helper_expects() {
    let load = support::url("load", 9203);
    let records = get(format!("{load}/records?from=1&count=20")).await;
    let records = records.as_array().expect("a list of records");
    assert!(!records.is_empty(), "the load source offers no record yet");
    for (index, record) in records.iter().enumerate() {
        let seq = index as i64 + 1;
        assert_eq!(record["seq"], seq);
        assert_eq!(record["value"], support::record_value(seq));
    }
}

/// The tool binds the plain value that `GET /state` serves, so the two answers are equal. The
/// state of a running lab moves: the test reads the state before and after the tool, and compares
/// when the two reads agree.
#[tokio::test]
#[ignore = "requires the lab: scripts/lab.sh up, then scripts/lab.sh test"]
async fn the_tool_of_a_given_process_returns_its_state() {
    let client = reqwest::Client::new();
    for (service, port, tool) in [
        (
            "receiver-check",
            9201,
            "which_token_did_the_receiver_last_accept",
        ),
        ("receiver-untagged", 9202, "what_does_a_reader_see"),
        ("load", 9203, "what_is_the_load_source_offering"),
    ] {
        let base = support::url(service, port);
        let mut compared = false;
        for _ in 0..50 {
            let before = get(format!("{base}/state")).await;
            let answer = support::call_tool(&client, &base, tool, json!({})).await;
            let after = get(format!("{base}/state")).await;
            if before == after {
                assert_eq!(
                    answer, before,
                    "{service}: the tool and GET /state disagree"
                );
                compared = true;
                break;
            }
        }
        assert!(
            compared,
            "{service}: the state changed during each of 50 reads"
        );
    }
}
