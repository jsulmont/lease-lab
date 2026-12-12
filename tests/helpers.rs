mod support;

use serde_json::Value;
use std::time::Duration;

const TEXT: &str = "\
# HELP receiver_writes_total Writes seen by a receiver, by result.
# TYPE receiver_writes_total counter
receiver_writes_total{receiver=\"receiver-check\",result=\"accepted\"} 12
receiver_writes_total{receiver=\"receiver-check\",result=\"refused\"} 3
load_head 40
";

#[test]
fn a_series_is_selected_by_its_labels() {
    let refused = [("receiver", "receiver-check"), ("result", "refused")];
    assert_eq!(
        support::parse_metric(TEXT, "receiver_writes_total", &refused),
        Some(3.0)
    );
    assert_eq!(support::parse_metric(TEXT, "load_head", &[]), Some(40.0));
}

#[test]
fn a_series_that_is_absent_gives_none() {
    let other = [("receiver", "check")];
    assert_eq!(
        support::parse_metric(TEXT, "receiver_writes_total", &other),
        None
    );
    assert_eq!(support::parse_metric(TEXT, "load", &[]), None);
}

#[test]
fn a_total_is_the_sum_of_the_values_so_far() {
    assert_eq!(support::total(0), 0);
    assert_eq!(support::record_value(1), 38);
    assert_eq!(support::total(3), 38 + 75 + 11);
    // The example write of `docs/requirement.md`: sequence 41 with the value 2103.
    assert_eq!(support::total(41), 2103);
}

/// The texts of the fault marks in Grafana whose id is greater than `after`, and the greatest id.
async fn fault_marks(client: &reqwest::Client, after: i64) -> (Vec<String>, i64) {
    let grafana = support::url("grafana", 3000);
    let marks: Value = client
        .get(format!("{grafana}/api/annotations?tags=fault&limit=20"))
        .basic_auth("admin", Some("admin"))
        .send()
        .await
        .expect("GET /api/annotations")
        .json()
        .await
        .expect("the annotations are JSON");
    let marks = marks.as_array().expect("a list of annotations");
    let id = |mark: &Value| mark["id"].as_i64().expect("an annotation has an id");
    let texts = marks
        .iter()
        .filter(|mark| id(mark) > after)
        .map(|mark| mark["text"].as_str().unwrap_or_default().to_string())
        .collect();
    (texts, marks.iter().map(id).max().unwrap_or(0))
}

/// `support::fault` reaches `scripts/lab.sh fault`: a paused process does not answer, a resumed
/// one does, and the script marked both on the dashboards. The process is the counter of the
/// worked example, which is no part of the exercise and which no other test of this file uses.
#[tokio::test]
#[ignore = "requires the lab: scripts/lab.sh up, then scripts/lab.sh test"]
async fn a_fault_that_a_test_asks_for_reaches_the_lab() {
    let counter = support::url("example-counter", 9100);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(500))
        .build()
        .expect("build the client");
    let health = || client.get(format!("{counter}/health")).send();
    let (_, before) = fault_marks(&client, i64::MAX).await;

    support::fault("pause", Some("example-counter")).await;
    let paused = health().await;
    support::fault("resume", Some("example-counter")).await;

    assert!(paused.is_err(), "the paused counter answered");
    health().await.expect("the resumed counter answers");

    let (marks, _) = fault_marks(&client, before).await;
    for mark in ["pause example-counter", "resume example-counter"] {
        assert!(
            marks.iter().any(|text| text == mark),
            "no mark {mark:?} on the dashboards, only {marks:?}"
        );
    }
}
