use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::helpers::{spawn_app, wait_for_log_line};

const END_MARKER: &str = "[HTTP REQUEST - END]";
const LOG_TIMEOUT: Duration = Duration::from_secs(5);

fn unique_hash(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("{prefix}-{nanos}")
}

#[tokio::test]
async fn logs_one_request_record_per_request() {
    let app = spawn_app(None).await;
    let hash = unique_hash("log-probe");

    let response = reqwest::get(format!(
        "{}/v8/artifacts/{}?slug=mock-team",
        app.address, hash
    ))
    .await
    .expect("Failed to GET artifact");
    assert_eq!(404, response.status().as_u16());

    let lines = wait_for_log_line(&[END_MARKER, &hash], LOG_TIMEOUT).await;

    let end_lines: Vec<_> = lines
        .iter()
        .filter(|line| line.contains(END_MARKER) && line.contains(&hash))
        .collect();
    assert_eq!(1, end_lines.len(), "expected one END record: {end_lines:?}");
    assert!(end_lines[0].contains("\"http.status_code\":404"));

    assert!(
        !lines
            .iter()
            .any(|line| line.contains("actix_web::middleware::logger")),
        "the actix access log must not write records"
    );
}
