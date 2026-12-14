use std::time::{Duration, SystemTime, UNIX_EPOCH};

use wiremock::{
    Mock, ResponseTemplate,
    matchers::{method, path},
};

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
            .any(|line| line.contains(&hash) && line.contains("actix_web::middleware::logger")),
        "the actix access log must not write records"
    );
}

#[tokio::test]
async fn storage_spans_do_not_record_the_storage_client() {
    let app = spawn_app(None).await;
    let hash = unique_hash("storage-probe");

    reqwest::get(format!(
        "{}/v8/artifacts/{}?slug=mock-team",
        app.address, hash
    ))
    .await
    .expect("Failed to GET artifact");

    let lines = wait_for_log_line(&[END_MARKER, &hash], LOG_TIMEOUT).await;

    let put_hash = unique_hash("storage-put-probe");
    Mock::given(method("PUT"))
        .and(path(format!("/{}/mock-team/{}", app.bucket_name, put_hash)))
        .respond_with(ResponseTemplate::new(201))
        .mount(&app.storage_server)
        .await;
    let put = reqwest::Client::new()
        .put(format!(
            "{}/v8/artifacts/{}?slug=mock-team",
            app.address, put_hash
        ))
        .body("artifact")
        .send()
        .await
        .expect("Failed to PUT artifact");
    assert!(put.status().is_success());
    let put_lines = wait_for_log_line(&[END_MARKER, &put_hash], LOG_TIMEOUT).await;
    let put_storage: Vec<_> = put_lines
        .iter()
        .filter(|line| line.contains("PUT S3 FILE STREAM") && line.contains(&put_hash))
        .collect();
    assert!(!put_storage.is_empty(), "no PUT storage span record");
    for line in put_storage {
        assert!(
            !line.contains("bucket_name"),
            "storage client in span: {line}"
        );
    }

    let storage_lines: Vec<_> = lines
        .iter()
        .filter(|line| line.contains("S3 FILE") && line.contains(&hash))
        .collect();
    assert!(!storage_lines.is_empty(), "no storage span record");
    for line in storage_lines {
        assert!(
            !line.contains("bucket_name"),
            "storage client in span: {line}"
        );
    }
}

#[tokio::test]
async fn root_span_bounds_client_values() {
    let app = spawn_app(None).await;
    let hash = unique_hash("bound-probe");
    let long = |c: &str| c.repeat(1000);

    let response = reqwest::Client::new()
        .get(format!(
            "{}/v8/artifacts/{}?slug=mock-team&probe=QMARKER",
            app.address, hash
        ))
        .header("User-Agent", long("u"))
        .header("X-Forwarded-Host", long("h"))
        .header("X-Forwarded-For", long("f"))
        .send()
        .await
        .expect("Failed to GET artifact");
    assert_eq!(404, response.status().as_u16());

    let lines = wait_for_log_line(&[END_MARKER, &hash], LOG_TIMEOUT).await;

    let end_line = lines
        .iter()
        .find(|line| line.contains(END_MARKER) && line.contains(&hash))
        .expect("no END record for the request");
    assert!(end_line.contains(&format!("\"http.target\":\"/v8/artifacts/{hash}\"")));
    assert!(end_line.contains("\"http.route\":\"/v8/artifacts/{hash}\""));
    assert!(end_line.contains(&format!("\"http.user_agent\":\"{}\"", "u".repeat(256))));

    for line in lines.iter().filter(|line| line.contains(&hash)) {
        assert!(!line.contains("QMARKER"), "query string reached the log");
        for c in ["u", "h", "f"] {
            assert!(
                !line.contains(&c.repeat(257)),
                "unbounded value reached the log"
            );
        }
    }
}

#[tokio::test]
async fn health_check_writes_no_span() {
    let app = spawn_app(None).await;

    let health = reqwest::get(format!("{}/management/health", app.address))
        .await
        .expect("Failed to GET health check");
    assert_eq!(200, health.status().as_u16());

    // The later request ends after the probe, so its END record means the
    // probe records are already written.
    let hash = unique_hash("health-probe");
    reqwest::get(format!(
        "{}/v8/artifacts/{}?slug=mock-team",
        app.address, hash
    ))
    .await
    .expect("Failed to GET artifact");
    let lines = wait_for_log_line(&[END_MARKER, &hash], LOG_TIMEOUT).await;

    assert!(
        !lines.iter().any(|line| line.contains("HEALTH CHECK")),
        "the health check handler must not write a span"
    );
    assert!(
        !lines.iter().any(|line| line.contains("/management/health")),
        "the health check must not get a request span"
    );
}
