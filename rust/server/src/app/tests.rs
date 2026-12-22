//! API-test mod rigtige filer i en midlertidig mappe (modellen fra `fixtures/`).

use std::fs;

use axum::body::{Body, to_bytes};
use chrono::{NaiveDate, TimeDelta};
use serde_json::Value;
use spotpris_core::prices::{Price, price_path, write_prices};
use spotpris_core::time::local_midnight_utc;
use tempfile::TempDir;
use tower::ServiceExt;

use super::*;

const MODEL: &str = include_str!("../../../../fixtures/model/model.json");

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).unwrap()
}

/// Timepriser fra 1. til og med 31. marts 2026 (hen over skiftet til sommertid).
fn prices() -> Vec<Price> {
    let mut hour = local_midnight_utc(date(2026, 3, 1));
    let mut prices = Vec::new();
    while hour < local_midnight_utc(date(2026, 4, 1)) {
        prices.push(Price {
            hour_utc: hour,
            price_eur: (prices.len() % 50) as f64,
        });
        hour += TimeDelta::hours(1);
    }
    prices
}

fn write_model(root: &Path, version: &str) {
    let folder = root.join("models").join(version);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("model.json"), MODEL).unwrap();
    let meta = json!({ "version": version, "train_end": "2026-03-10" });
    fs::write(folder.join("meta.json"), meta.to_string()).unwrap();
    let pointer = json!({ "version": version });
    fs::write(root.join("models/current.json"), pointer.to_string()).unwrap();
}

fn data_dir() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    write_model(dir.path(), "v1");
    write_prices(&price_path(dir.path(), "DK1"), &prices()).unwrap();
    dir
}

fn state(dir: &TempDir) -> Arc<State> {
    let state = Arc::new(State::new(dir.path()).unwrap());
    load(&state);
    state
}

/// Det, baggrundstråden gør, men med det samme, så testen ikke skal vente.
fn load(state: &State) {
    state.store.refresh_files();
    state.store.refresh_mae();
}

fn server(dir: &TempDir) -> Router {
    router(state(dir))
}

async fn call(app: &Router, method: &str, uri: &str) -> (u16, String) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

async fn get_json(app: &Router, uri: &str) -> (u16, Value) {
    let (status, body) = call(app, "GET", uri).await;
    (status, serde_json::from_str(&body).unwrap())
}

#[tokio::test]
async fn predict_follows_the_contract() {
    let dir = data_dir();
    let app = server(&dir);

    let (status, body) = call(&app, "GET", "/predict?date=2026-03-15").await;

    assert_eq!(status, 200);
    let start =
        r#"{"area":"DK1","date":"2026-03-15","model_version":"v1","in_sample":false,"hours":["#;
    assert!(body.starts_with(start), "{body}");
    assert!(body.contains(r#"{"hour_utc":"2026-03-14T23:00:00Z","hour_dk":0,"price_eur":"#));
}

#[tokio::test]
async fn clock_change_and_missing_baseline() {
    let dir = data_dir();
    let app = server(&dir);

    let (_, short_day) = get_json(&app, "/predict?date=2026-03-29").await;
    let (_, day_after) = get_json(&app, "/predict?date=2026-03-30").await;

    assert_eq!(short_day["hours"].as_array().unwrap().len(), 23);
    let hours = day_after["hours"].as_array().unwrap();
    let without: Vec<&Value> = hours
        .iter()
        .filter(|h| h["baseline_eur"].is_null())
        .map(|h| &h["hour_dk"])
        .collect();
    assert_eq!(without, [2]);
}

#[tokio::test]
async fn in_sample_up_to_and_including_train_end() {
    let dir = data_dir();
    let app = server(&dir);

    assert_eq!(
        get_json(&app, "/predict?date=2026-03-10").await.1["in_sample"],
        true
    );
    assert_eq!(
        get_json(&app, "/predict?date=2026-03-11").await.1["in_sample"],
        false
    );
}

#[tokio::test]
async fn errors_have_the_contract_format() {
    let dir = data_dir();
    let app = server(&dir);
    let cases = [
        (
            "GET",
            "/predict?date=2026-3-1",
            400,
            "date skal være en dato på formen YYYY-MM-DD",
        ),
        (
            "GET",
            "/predict?date=",
            400,
            "date skal være en dato på formen YYYY-MM-DD",
        ),
        (
            "GET",
            "/predict?date=2027-01-01",
            404,
            "mangler priser for 2026-12-31",
        ),
        ("GET", "/findes-ikke", 404, "Not Found"),
        ("GET", "/predict/", 404, "Not Found"),
        ("POST", "/predict", 405, "Method Not Allowed"),
    ];
    for (method, uri, expected, message) in cases {
        let (status, body) = call(&app, method, uri).await;
        assert_eq!(status, expected, "{method} {uri}");
        assert_eq!(body, json!({ "error": message }).to_string());
    }
    assert_eq!(call(&app, "HEAD", "/health").await.0, 405);
}

#[tokio::test]
async fn without_data_the_server_is_alive_but_not_ready() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(&dir);
    let app = router(state.clone());

    assert_eq!(call(&app, "GET", "/health").await.0, 200);
    assert_eq!(call(&app, "GET", "/ready").await.0, 503);
    assert_eq!(call(&app, "GET", "/predict?date=2026-03-15").await.0, 503);
    let (status, text) = call(&app, "GET", "/metrics").await;
    assert_eq!(status, 200);
    assert!(!text.contains("latest_price_timestamp_seconds"));

    // Med en model, men stadig uden priser.
    write_model(dir.path(), "v1");
    load(&state);
    let (status, body) = get_json(&app, "/predict?date=2026-03-15").await;
    assert_eq!(
        (status, &body["error"]),
        (404, &json!("der er ingen priser"))
    );
}

#[tokio::test]
async fn new_files_are_picked_up_and_bad_ones_ignored() {
    let dir = data_dir();
    let state = state(&dir);
    let app = router(state.clone());
    let version =
        async || get_json(&app, "/predict?date=2026-03-15").await.1["model_version"].clone();
    assert_eq!(version().await, "v1");

    write_model(dir.path(), "v2");
    load(&state);
    assert_eq!(version().await, "v2");

    fs::write(dir.path().join("models/current.json"), "{halv").unwrap();
    fs::write(price_path(dir.path(), "DK1"), "ikke parquet").unwrap();
    load(&state);
    assert_eq!(version().await, "v2");

    fs::remove_file(dir.path().join("models/current.json")).unwrap();
    fs::remove_file(price_path(dir.path(), "DK1")).unwrap();
    load(&state);
    assert_eq!(version().await, "v2");
    assert_eq!(call(&app, "GET", "/ready").await.0, 200);
}

#[tokio::test]
async fn metrics_have_the_same_names_as_python() {
    let dir = data_dir();
    let folder = dir.path().join("evaluations/DK1");
    fs::create_dir_all(&folder).unwrap();
    // Samme tal som Python-testen: (dato, MAE, timer).
    let evaluations = [
        ("2025-10-31", 10.0, 24),
        ("2025-10-25", 20.0, 72),  // sidste dag i 7d-vinduet
        ("2025-10-24", 50.0, 96),  // kun i 30d
        ("2025-10-01", 999.0, 24), // uden for begge
    ];
    for (day, mae, hours) in evaluations {
        let content = json!({ "mae_model": mae, "mae_baseline": 2.0 * mae, "hours": hours });
        fs::write(folder.join(format!("{day}.json")), content.to_string()).unwrap();
    }
    let app = server(&dir);
    for i in 0..20 {
        call(&app, "GET", &format!("/scanner/{i}")).await;
    }

    let (_, text) = call(&app, "GET", "/metrics").await;

    for line in [
        r#"http_requests_total{route="other",status="404"} 20"#,
        r#"http_request_duration_seconds_count{route="other"} 20"#,
        r#"model_mae_eur{window="7d"} 17.5"#,
        r#"baseline_mae_eur{window="7d"} 35"#,
        r#"model_mae_eur{window="30d"} 33.75"#,
        "latest_price_timestamp_seconds 1774990800",
    ] {
        assert!(text.lines().any(|l| l == line), "mangler {line} i\n{text}");
    }
    assert!(!text.contains("scanner"));
}

/// En navngivet pipe uden en skriver får læsningen til at hænge, som et dødt netværksdrev.
#[tokio::test]
async fn a_hanging_store_does_not_hang_the_calls() {
    let dir = data_dir();
    let prices = price_path(dir.path(), "DK1");
    fs::remove_file(&prices).unwrap();
    let made = std::process::Command::new("mkfifo").arg(&prices).status();
    assert!(made.unwrap().success());

    let state = Arc::new(State::new(dir.path()).unwrap());
    state.watch_files(Duration::from_millis(200)).unwrap();
    let app = router(state);

    assert_eq!(call(&app, "GET", "/health").await.0, 200);
    assert_eq!(call(&app, "GET", "/ready").await.0, 503);
    assert_eq!(call(&app, "GET", "/metrics").await.0, 200);
}
