use pretty_assertions::assert_eq;
use wiremock::{
    Mock, ResponseTemplate,
    matchers::{any, header, method, path},
};

use crate::helpers::{TestAppConfig, TurboArtifactFileMock, spawn_app};

#[tokio::test]
async fn upload_artifact_to_s3_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("PUT"))
    .respond_with(ResponseTemplate::new(201))
    .mount(&app.storage_server)
    .await;

    let response = client
        .put(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .header("Content-Type", "application/octet-stream")
        .body(file_mock.file_bytes.clone())
        .send()
        .await
        .expect("Failed to POST artifact to the cache server");

    let upload_req = &app.storage_server.received_requests().await.unwrap()[0];

    // Make sure the uploaded binary is exactly what has been uploaded to S3
    assert!(upload_req.body == file_mock.file_bytes);
    assert!(response.status() == 201);
}

/// When Turborepo is configured with `"signature": true` (turbo.json), the CLI
/// computes an HMAC-SHA256 of each artifact and sends it as the `x-artifact-tag`
/// header on PUT. The server must persist this value so it can be returned on GET,
/// allowing the client to verify artifact integrity. Without it, every download
/// fails signature verification and is treated as a cache miss.
/// See: https://turborepo.dev/api/remote-cache-spec (PUT /artifacts/{hash})
#[tokio::test]
async fn upload_artifact_forwards_artifact_tag_as_s3_metadata_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();
    let artifact_tag = "v=1:sha256:abc123";

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("PUT"))
    .and(header("x-amz-meta-x-artifact-tag", artifact_tag))
    .respond_with(ResponseTemplate::new(201))
    .mount(&app.storage_server)
    .await;

    let response = client
        .put(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .header("Content-Type", "application/octet-stream")
        .header("x-artifact-tag", artifact_tag)
        .body(file_mock.file_bytes.clone())
        .send()
        .await
        .expect("Failed to PUT artifact to the cache server");

    assert_eq!(response.status(), 201);
}

/// Turborepo sends the task run time on upload and reads it back on download to
/// report how much time the cache saved. Without it, every remote hit reports
/// zero. See: https://turborepo.dev/api/remote-cache-spec (PUT /artifacts/{hash})
#[tokio::test]
async fn upload_artifact_forwards_artifact_duration_as_s3_metadata_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("PUT"))
    .and(header("x-amz-meta-x-artifact-duration", "1234"))
    .respond_with(ResponseTemplate::new(201))
    .mount(&app.storage_server)
    .await;

    let response = client
        .put(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .header("Content-Type", "application/octet-stream")
        .header("x-artifact-duration", "1234")
        .body(file_mock.file_bytes.clone())
        .send()
        .await
        .expect("Failed to PUT artifact to the cache server");

    assert_eq!(response.status(), 201);
}

/// Turborepo fails the whole cache read on a duration it cannot parse, so the
/// server drops a bad value. The artifact is the payload, so the upload still
/// succeeds.
#[tokio::test]
async fn upload_artifact_drops_malformed_artifact_duration_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("PUT"))
    .respond_with(ResponseTemplate::new(201))
    .mount(&app.storage_server)
    .await;

    let response = client
        .put(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .header("Content-Type", "application/octet-stream")
        .header("x-artifact-duration", "not-a-number")
        .body(file_mock.file_bytes.clone())
        .send()
        .await
        .expect("Failed to PUT artifact to the cache server");

    assert_eq!(response.status(), 201);

    let upload_req = &app.storage_server.received_requests().await.unwrap()[0];
    assert!(
        !upload_req
            .headers
            .contains_key("x-amz-meta-x-artifact-duration")
    );
}

/// A repository with `"signature": true` sends both artifact headers on the
/// same upload, so they must not displace each other in the object metadata.
/// See: https://turborepo.dev/api/remote-cache-spec (PUT /artifacts/{hash})
#[tokio::test]
async fn upload_artifact_forwards_both_artifact_headers_as_s3_metadata_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();
    let artifact_tag = "v=1:sha256:abc123";

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("PUT"))
    .and(header("x-amz-meta-x-artifact-tag", artifact_tag))
    .and(header("x-amz-meta-x-artifact-duration", "1234"))
    .respond_with(ResponseTemplate::new(201))
    .mount(&app.storage_server)
    .await;

    let response = client
        .put(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .header("Content-Type", "application/octet-stream")
        .header("x-artifact-tag", artifact_tag)
        .header("x-artifact-duration", "1234")
        .body(file_mock.file_bytes.clone())
        .send()
        .await
        .expect("Failed to PUT artifact to the cache server");

    assert_eq!(response.status(), 201);
}

#[tokio::test]
async fn upload_artifact_returns_server_error_when_s3_fails_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("PUT"))
    .respond_with(ResponseTemplate::new(403).set_body_string("<Error>AccessDenied</Error>"))
    .mount(&app.storage_server)
    .await;

    let response = client
        .put(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .header("Content-Type", "application/octet-stream")
        .body(file_mock.file_bytes.clone())
        .send()
        .await
        .expect("Failed to PUT artifact to the cache server");

    assert_eq!(response.status(), 500);
}

/// The case from issue #615: nothing answers on the configured endpoint, so the
/// request never reaches a bucket.
#[tokio::test]
async fn upload_artifact_returns_server_error_when_s3_is_unreachable_test() {
    let app = spawn_app(Some(TestAppConfig {
        s3_endpoint: Some("http://127.0.0.1:1".to_owned()),
        ..Default::default()
    }))
    .await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();

    let response = client
        .put(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .header("Content-Type", "application/octet-stream")
        .body(file_mock.file_bytes.clone())
        .send()
        .await
        .expect("Failed to PUT artifact to the cache server");

    assert_eq!(response.status(), 500);
}

#[tokio::test]
async fn download_artifact_returns_server_error_when_s3_fails_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .respond_with(ResponseTemplate::new(500).set_body_string("<Error>InternalError</Error>"))
    .mount(&app.storage_server)
    .await;

    let response = client
        .get(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .send()
        .await
        .expect("Failed to GET artifact from the cache server");

    assert_eq!(response.status(), 500);
}

/// A cache miss must stay a 404 so Turborepo rebuilds instead of failing.
#[tokio::test]
async fn download_missing_artifact_returns_not_found_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .respond_with(ResponseTemplate::new(404))
    .mount(&app.storage_server)
    .await;

    let response = client
        .get(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .send()
        .await
        .expect("Failed to GET artifact from the cache server");

    assert_eq!(response.status(), 404);
}

#[tokio::test]
async fn download_artifact_from_s3_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("GET"))
    .respond_with(ResponseTemplate::new(200).set_body_bytes(file_mock.file_bytes.clone()))
    .mount(&app.storage_server)
    .await;

    // HEAD mock with no artifact-tag metadata
    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("HEAD"))
    .respond_with(ResponseTemplate::new(200))
    .mount(&app.storage_server)
    .await;

    let response = client
        .get(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .send()
        .await
        .expect("Failed to GET artifact from the cache server");

    assert!(response.status() == 200);
    assert!(response.text().await.unwrap().as_bytes() == file_mock.file_bytes);
}

#[tokio::test]
async fn download_keeps_streaming_bytes_when_metadata_lookup_fails() {
    let app = spawn_app(None).await;
    let file = TurboArtifactFileMock::new();
    let object_path = format!("/{}/{}/{}", app.bucket_name, file.team, file.file_hash);

    Mock::given(path(object_path.clone()))
        .and(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(file.file_bytes.clone()))
        .expect(1)
        .mount(&app.storage_server)
        .await;
    Mock::given(path(object_path))
        .and(method("HEAD"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&app.storage_server)
        .await;

    let response = reqwest::Client::new()
        .get(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file.file_hash, file.team
        ))
        .send()
        .await
        .expect("GET should complete");

    assert_eq!(response.status(), 200);
    assert!(response.headers().get("x-artifact-tag").is_none());
    assert!(response.headers().get("x-artifact-duration").is_none());
    assert_eq!(response.bytes().await.unwrap().as_ref(), file.file_bytes);
    assert!(
        app.storage_server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .any(|request| request.method.as_str() == "HEAD")
    );
}

/// Counterpart to `upload_artifact_forwards_artifact_tag_as_s3_metadata_test`.
/// On GET, the server must return the `x-artifact-tag` header that was stored
/// during upload so the Turborepo client can verify the artifact signature.
/// See: https://turborepo.dev/api/remote-cache-spec (GET /artifacts/{hash})
#[tokio::test]
async fn download_artifact_returns_artifact_tag_from_s3_metadata_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();
    let artifact_tag = "v=1:sha256:abc123";

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("GET"))
    .respond_with(ResponseTemplate::new(200).set_body_bytes(file_mock.file_bytes.clone()))
    .mount(&app.storage_server)
    .await;

    // HEAD response with x-amz-meta-x-artifact-tag
    // as the x-amz-meta* is prepended for user-defined metadata
    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("HEAD"))
    .respond_with(
        ResponseTemplate::new(200).insert_header("x-amz-meta-x-artifact-tag", artifact_tag),
    )
    .mount(&app.storage_server)
    .await;

    let response = client
        .get(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .send()
        .await
        .expect("Failed to GET artifact from the cache server");

    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers().get("x-artifact-tag").unwrap(),
        artifact_tag
    );
}

/// The Turborepo client reads `x-artifact-duration` off the download to report
/// the time the cache saved.
/// See: https://turborepo.dev/api/remote-cache-spec (GET /artifacts/{hash})
#[tokio::test]
async fn download_artifact_returns_artifact_duration_from_s3_metadata_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("GET"))
    .respond_with(ResponseTemplate::new(200).set_body_bytes(file_mock.file_bytes.clone()))
    .mount(&app.storage_server)
    .await;

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("HEAD"))
    .respond_with(
        ResponseTemplate::new(200).insert_header("x-amz-meta-x-artifact-duration", "1234"),
    )
    .mount(&app.storage_server)
    .await;

    let response = client
        .get(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .send()
        .await
        .expect("Failed to GET artifact from the cache server");

    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers().get("x-artifact-duration").unwrap(),
        "1234"
    );
}

/// Another writer may share the bucket, so the download path does not trust the
/// stored value. Turborepo fails the whole read on a duration it cannot parse.
#[tokio::test]
async fn download_artifact_omits_malformed_artifact_duration_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("GET"))
    .respond_with(ResponseTemplate::new(200).set_body_bytes(file_mock.file_bytes.clone()))
    .mount(&app.storage_server)
    .await;

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("HEAD"))
    .respond_with(
        ResponseTemplate::new(200).insert_header("x-amz-meta-x-artifact-duration", "not-a-number"),
    )
    .mount(&app.storage_server)
    .await;

    let response = client
        .get(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .send()
        .await
        .expect("Failed to GET artifact from the cache server");

    assert_eq!(response.status(), 200);
    assert!(response.headers().get("x-artifact-duration").is_none());
}

/// Counterpart to `upload_artifact_forwards_both_artifact_headers_as_s3_metadata_test`.
/// Both headers must come back on the same download.
/// See: https://turborepo.dev/api/remote-cache-spec (GET /artifacts/{hash})
#[tokio::test]
async fn download_artifact_returns_both_artifact_headers_from_s3_metadata_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();
    let artifact_tag = "v=1:sha256:abc123";

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("GET"))
    .respond_with(ResponseTemplate::new(200).set_body_bytes(file_mock.file_bytes.clone()))
    .mount(&app.storage_server)
    .await;

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("HEAD"))
    .respond_with(
        ResponseTemplate::new(200)
            .insert_header("x-amz-meta-x-artifact-tag", artifact_tag)
            .insert_header("x-amz-meta-x-artifact-duration", "1234"),
    )
    .mount(&app.storage_server)
    .await;

    let response = client
        .get(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .send()
        .await
        .expect("Failed to GET artifact from the cache server");

    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers().get("x-artifact-tag").unwrap(),
        artifact_tag
    );
    assert_eq!(
        response.headers().get("x-artifact-duration").unwrap(),
        "1234"
    );
}

#[tokio::test]
async fn list_team_artifacts_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();

    let response = client
        .post(format!("{}/v8/artifacts", app.address))
        .send()
        .await
        .unwrap_or_else(|_| panic!("Failed to request /v8/artifacts"));

    assert_eq!(response.status(), 200);
}

#[tokio::test]
async fn artifact_exists_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();

    mock_s3_head_req(&app, &file_mock, 200).await;

    let response = client
        .head(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .send()
        .await
        .expect("Failed to HEAD and check artifact from cache server");

    assert_eq!(response.status(), 200);
}

/// The Turborepo client reads the artifact headers off the exists check as well
/// as the download. See: https://turborepo.dev/api/remote-cache-spec
/// (HEAD /artifacts/{hash})
#[tokio::test]
async fn artifact_exists_returns_artifact_metadata_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();
    let artifact_tag = "v=1:sha256:abc123";

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("HEAD"))
    .respond_with(
        ResponseTemplate::new(200)
            .insert_header("x-amz-meta-x-artifact-tag", artifact_tag)
            .insert_header("x-amz-meta-x-artifact-duration", "1234"),
    )
    .mount(&app.storage_server)
    .await;

    let response = client
        .head(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .send()
        .await
        .expect("Failed to HEAD and check artifact from cache server");

    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers().get("x-artifact-duration").unwrap(),
        "1234"
    );
    assert_eq!(
        response.headers().get("x-artifact-tag").unwrap(),
        artifact_tag
    );
}

#[tokio::test]
async fn artifact_does_not_exist_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();

    mock_s3_head_req(&app, &file_mock, 404).await;

    let response = client
        .head(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .send()
        .await
        .expect("Failed to HEAD and check artifact from cache server");

    assert_eq!(response.status(), 404);
}

#[tokio::test]
async fn artifact_check_returns_server_error_when_s3_fails_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();

    mock_s3_head_req(&app, &file_mock, 500).await;

    let response = client
        .head(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .send()
        .await
        .expect("Failed to HEAD and check artifact from cache server");

    assert_eq!(response.status(), 500);
}

#[tokio::test]
async fn artifact_check_returns_service_unavailable_when_s3_throttles_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();

    mock_s3_head_req(&app, &file_mock, 503).await;

    let response = client
        .head(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .send()
        .await
        .expect("Failed to HEAD and check artifact from cache server");

    assert_eq!(response.status(), 503);
}

#[tokio::test]
async fn download_artifact_returns_service_unavailable_when_s3_slows_down_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();
    let file_mock = TurboArtifactFileMock::new();

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .respond_with(
        ResponseTemplate::new(503).set_body_string("<Error><Code>SlowDown</Code></Error>"),
    )
    .mount(&app.storage_server)
    .await;

    let response = client
        .get(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .send()
        .await
        .expect("Failed to GET artifact from the cache server");

    assert_eq!(response.status(), 503);
}

/// A head request must be performed to the S3 bucket
/// to check whether the artifact exists
async fn mock_s3_head_req(
    app: &crate::helpers::TestApp,
    file_mock: &crate::helpers::TurboArtifactFileMock,
    response_code: u16,
) {
    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("HEAD"))
    .respond_with(ResponseTemplate::new(response_code))
    .mount(&app.storage_server)
    .await;
}

#[tokio::test]
async fn artifacts_status_test() {
    let app = spawn_app(None).await;

    let client = reqwest::Client::new();

    let response = client
        .get(format!("{}/v8/artifacts/status", app.address))
        .send()
        .await
        .unwrap_or_else(|_| panic!("Failed to request /v8/artifacts/status"));

    assert!(response.status().is_success());

    let response_text = response.text().await.unwrap();
    assert!(response_text.contains("\"status\""));
    assert!(response_text.contains("\"enabled\""));
}

/// A team value that changes the S3 path could leave the configured bucket:
/// with path-style requests, `slug=../other` reaches the bucket `other`.
#[tokio::test]
async fn rejects_a_team_that_would_leave_its_namespace() {
    let app = spawn_app(None).await;
    let client = reqwest::Client::new();

    Mock::given(wiremock::matchers::any())
        .respond_with(ResponseTemplate::new(200))
        .mount(&app.storage_server)
        .await;

    for slug in [
        "..%2Fother-bucket",
        "..",
        ".",
        "a%2Fb",
        "a%5Cb",
        "..%5Cother",
    ] {
        let url = format!("{}/v8/artifacts/abc123?slug={slug}", app.address);

        let put = client.put(&url).body("bytes").send().await.unwrap();
        let get = client.get(&url).send().await.unwrap();
        let head = client.head(&url).send().await.unwrap();

        assert_eq!(put.status(), 400, "PUT with slug={slug}");
        assert_eq!(get.status(), 404, "GET with slug={slug}");
        assert_eq!(head.status(), 404, "HEAD with slug={slug}");
    }

    let requests = app.storage_server.received_requests().await.unwrap();
    assert!(requests.is_empty(), "S3 received {requests:?}");
}

async fn assert_invalid_id_never_reaches_storage(team: &str, hash: &str) {
    let app = spawn_app(None).await;
    let client = reqwest::Client::new();
    let url = format!("{}/v8/artifacts/{}?slug={}", app.address, hash, team);

    Mock::given(any())
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&app.storage_server)
        .await;

    let put = client
        .put(&url)
        .header("Content-Type", "application/octet-stream")
        .body("bytes")
        .send()
        .await
        .expect("Failed to PUT artifact");
    assert_eq!(put.status(), 400);

    let get = client
        .get(&url)
        .send()
        .await
        .expect("Failed to GET artifact");
    assert_eq!(get.status(), 404);

    let head = client
        .head(&url)
        .send()
        .await
        .expect("Failed to HEAD artifact");
    assert_eq!(head.status(), 404);

    app.storage_server.verify().await;
}

#[tokio::test]
async fn rejects_an_invalid_team_before_storage() {
    assert_invalid_id_never_reaches_storage("bad%20team", "abc123").await;
}

#[tokio::test]
async fn rejects_an_overlong_hash_before_storage() {
    assert_invalid_id_never_reaches_storage("my-team", &"a".repeat(129)).await;
}

#[tokio::test]
async fn rejects_a_tag_longer_than_600_bytes() {
    let app = spawn_app(None).await;
    let file_mock = TurboArtifactFileMock::new();

    Mock::given(any())
        .respond_with(ResponseTemplate::new(201))
        .expect(0)
        .mount(&app.storage_server)
        .await;

    let response = reqwest::Client::new()
        .put(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .header("x-artifact-tag", "a".repeat(601))
        .body(file_mock.file_bytes.clone())
        .send()
        .await
        .expect("Failed to PUT artifact");

    assert_eq!(response.status(), 400);
    app.storage_server.verify().await;
}

#[tokio::test]
async fn accepts_a_tag_of_600_bytes() {
    let app = spawn_app(None).await;
    let file_mock = TurboArtifactFileMock::new();
    let tag = "a".repeat(600);

    Mock::given(path(format!(
        "/{}/{}/{}",
        app.bucket_name, file_mock.team, file_mock.file_hash
    )))
    .and(method("PUT"))
    .and(header("x-amz-meta-x-artifact-tag", tag.as_str()))
    .respond_with(ResponseTemplate::new(201))
    .expect(1)
    .mount(&app.storage_server)
    .await;

    let response = reqwest::Client::new()
        .put(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .header("x-artifact-tag", tag.as_str())
        .body(file_mock.file_bytes.clone())
        .send()
        .await
        .expect("Failed to PUT artifact");

    assert_eq!(response.status(), 201);
    app.storage_server.verify().await;
}

#[tokio::test]
async fn uses_team_id_when_slug_is_empty() {
    let app = spawn_app(None).await;

    Mock::given(path(format!("/{}/team_x/abc123", app.bucket_name)))
        .and(method("PUT"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&app.storage_server)
        .await;

    let response = reqwest::Client::new()
        .put(format!(
            "{}/v8/artifacts/abc123?slug=&teamId=team_x",
            app.address
        ))
        .body("bytes")
        .send()
        .await
        .expect("Failed to PUT artifact");

    assert_eq!(response.status(), 201);
    app.storage_server.verify().await;
}

#[tokio::test]
async fn rejects_a_non_utf8_tag_longer_than_600_bytes() {
    let app = spawn_app(None).await;
    let file_mock = TurboArtifactFileMock::new();

    Mock::given(any())
        .respond_with(ResponseTemplate::new(201))
        .expect(0)
        .mount(&app.storage_server)
        .await;

    let tag = reqwest::header::HeaderValue::from_bytes(&[0xFF; 601]).unwrap();
    let response = reqwest::Client::new()
        .put(format!(
            "{}/v8/artifacts/{}?slug={}",
            app.address, file_mock.file_hash, file_mock.team
        ))
        .header("x-artifact-tag", tag)
        .body(file_mock.file_bytes.clone())
        .send()
        .await
        .expect("Failed to PUT artifact");

    assert_eq!(response.status(), 400);
    app.storage_server.verify().await;
}
