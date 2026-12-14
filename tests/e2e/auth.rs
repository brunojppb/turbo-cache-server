use crate::helpers::{TestApp, TestAppConfig, spawn_app};
#[cfg(test)]
use pretty_assertions::assert_eq;
use reqwest::header::HeaderMap;
use reqwest::{Method, Response};
use wiremock::matchers::any;
use wiremock::{Mock, ResponseTemplate};

#[tokio::test]
async fn unauthorized_when_token_header_is_missing() {
    let test_app_config = TestAppConfig {
        turbo_token: Some(String::from("turbo-token")),
        ..Default::default()
    };
    let app = spawn_app(Some(test_app_config)).await;

    let response = check_endpoint("/v8/artifacts/status", &app, None).await;

    assert_eq!(response.status(), 401);
}

#[tokio::test]
async fn unauthorized_when_token_header_is_invalid() {
    let test_app_config = TestAppConfig {
        turbo_token: Some(String::from("turbo-token")),
        ..Default::default()
    };
    let app = spawn_app(Some(test_app_config)).await;

    let response = check_endpoint(
        "/v8/artifacts/status",
        &app,
        Some(String::from("invalid-token")),
    )
    .await;

    assert_eq!(response.status(), 401);
}

#[tokio::test]
async fn authorized_when_token_header_is_valid() {
    let test_app_config = TestAppConfig {
        turbo_token: Some(String::from("valid_token")),
        ..Default::default()
    };
    let app = spawn_app(Some(test_app_config)).await;

    let response = check_endpoint(
        "/v8/artifacts/status",
        &app,
        Some(String::from("valid_token")),
    )
    .await;

    assert_eq!(response.status(), 200);
}

#[tokio::test]
async fn authorized_when_the_bearer_scheme_is_lowercase() {
    let test_app_config = TestAppConfig {
        turbo_token: Some(String::from("valid_token")),
        ..Default::default()
    };
    let app = spawn_app(Some(test_app_config)).await;

    let response = check_endpoint_with_auth_header(
        "/v8/artifacts/status",
        &app,
        Some(String::from("bearer valid_token")),
    )
    .await;

    assert_eq!(response.status(), 200);
}

#[tokio::test]
async fn unauthorized_when_the_auth_scheme_is_not_bearer() {
    let test_app_config = TestAppConfig {
        turbo_token: Some(String::from("valid_token")),
        ..Default::default()
    };
    let app = spawn_app(Some(test_app_config)).await;

    let response = check_endpoint_with_auth_header(
        "/v8/artifacts/status",
        &app,
        Some(String::from("Basic valid_token")),
    )
    .await;

    assert_eq!(response.status(), 401);
}

#[tokio::test]
async fn unauthorized_when_the_token_is_sent_without_a_scheme() {
    let test_app_config = TestAppConfig {
        turbo_token: Some(String::from("valid_token")),
        ..Default::default()
    };
    let app = spawn_app(Some(test_app_config)).await;

    let response = check_endpoint_with_auth_header(
        "/v8/artifacts/status",
        &app,
        Some(String::from("valid_token")),
    )
    .await;

    assert_eq!(response.status(), 401);
}

#[tokio::test]
async fn rejects_every_artifact_route_with_a_bad_token() {
    let app = spawn_app(Some(TestAppConfig {
        turbo_token: Some(String::from("turbo-token")),
        ..Default::default()
    }))
    .await;
    Mock::given(any())
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&app.storage_server)
        .await;

    let routes = [
        (Method::PUT, "/v8/artifacts/abc123?slug=team", Some("body")),
        (Method::GET, "/v8/artifacts/abc123?slug=team", None),
        (Method::HEAD, "/v8/artifacts/abc123?slug=team", None),
        (Method::POST, "/v8/artifacts", Some("{}")),
        (Method::POST, "/v8/artifacts/events", Some("[]")),
        (Method::GET, "/v8/artifacts/status", None),
    ];
    for (method, path, body) in routes {
        for header in [Some(String::from("Bearer wrong")), None] {
            let response = send_request(method.clone(), path, &app, header.clone(), body).await;
            assert_eq!(response.status(), 401, "{method} {path} with {header:?}");
        }
    }

    app.storage_server.verify().await;
}

#[tokio::test]
async fn health_stays_open_when_a_token_is_set() {
    let app = spawn_app(Some(TestAppConfig {
        turbo_token: Some(String::from("turbo-token")),
        ..Default::default()
    }))
    .await;

    let response = check_endpoint("/management/health", &app, None).await;

    assert_eq!(response.status(), 200);
}

#[tokio::test]
async fn records_events_with_a_valid_token() {
    let app = spawn_app(Some(TestAppConfig {
        turbo_token: Some(String::from("turbo-token")),
        ..Default::default()
    }))
    .await;

    let response = send_request(
        Method::POST,
        "/v8/artifacts/events",
        &app,
        Some(String::from("Bearer turbo-token")),
        Some("[]"),
    )
    .await;

    assert_eq!(response.status(), 201);
}

#[tokio::test]
async fn authorized_when_no_token_is_configured_on_the_server() {
    let app = spawn_app(None).await;

    let response = check_endpoint("/v8/artifacts/status", &app, None).await;

    assert_eq!(response.status(), 200);
}

async fn check_endpoint(endpoint: &str, app: &TestApp, turbo_token: Option<String>) -> Response {
    let header_value = turbo_token.as_ref().map(|token| format!("Bearer {token}"));
    check_endpoint_with_auth_header(endpoint, app, header_value).await
}

async fn check_endpoint_with_auth_header(
    endpoint: &str,
    app: &TestApp,
    auth_header: Option<String>,
) -> Response {
    send_request(Method::GET, endpoint, app, auth_header, None).await
}

async fn send_request(
    method: Method,
    endpoint: &str,
    app: &TestApp,
    auth_header: Option<String>,
    body: Option<&'static str>,
) -> Response {
    let client = reqwest::Client::new();

    let maybe_headers = auth_header.map(|value| ("Authorization", value));

    let request = client.request(method, format!("{}{}", app.address, endpoint));
    let request = match body {
        Some(body) => request.body(body),
        None => request,
    };

    request
        .headers(
            maybe_headers
                .map(|(key, value)| {
                    let mut headers = HeaderMap::new();
                    headers.insert(key, value.parse().unwrap());
                    headers
                })
                .unwrap_or_default(),
        )
        .send()
        .await
        .unwrap_or_else(|_| panic!("Failed to request {}", endpoint))
}
