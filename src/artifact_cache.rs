use std::io;

use futures::Stream;
use tokio_util::bytes::Bytes;

use crate::{
    cache_metrics::{CacheMetrics, CacheOperation, CacheResult},
    domain::{ArtifactId, ArtifactMetadata},
    storage::{ArtifactStream, Storage, StorageError},
};

/// Coordinates the cache operations whose policy spans more than one S3 request.
pub struct ArtifactCache {
    storage: Storage,
    metrics: CacheMetrics,
}

impl ArtifactCache {
    pub fn new(storage: Storage, metrics: CacheMetrics) -> Self {
        Self { storage, metrics }
    }

    pub async fn put<S: Stream<Item = io::Result<Bytes>> + Unpin>(
        &self,
        id: &ArtifactId,
        body: S,
        metadata: &ArtifactMetadata,
    ) -> Result<(), StorageError> {
        let result = self.storage.put_file_stream(id, body, metadata).await;
        self.metrics
            .record(CacheOperation::Put, CacheResult::of_store(&result));
        result
    }

    pub async fn head(&self, id: &ArtifactId) -> Result<ArtifactMetadata, StorageError> {
        let result = self.storage.head_file(id).await;
        self.metrics
            .record(CacheOperation::Head, CacheResult::of_lookup(&result));
        result
    }

    pub async fn get(
        &self,
        id: &ArtifactId,
    ) -> Result<(ArtifactStream, ArtifactMetadata), StorageError> {
        let (body, metadata) = tokio::join!(self.storage.get_file(id), self.storage.head_file(id));
        let metadata = match metadata {
            Ok(metadata) => metadata,
            Err(error) => {
                tracing::warn!(error = %error, "HEAD request failed, omitting object metadata");
                ArtifactMetadata::default()
            }
        };
        self.metrics
            .record(CacheOperation::Get, CacheResult::of_lookup(&body));
        Ok((body?, metadata))
    }
}

#[cfg(test)]
mod tests {
    use opentelemetry::metrics::MeterProvider;
    use opentelemetry_sdk::metrics::{InMemoryMetricExporter, PeriodicReader, SdkMeterProvider};
    use secrecy::SecretString;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{method, path},
    };

    use super::*;
    use crate::{app_settings::AppSettings, cache_metrics::exported_requests};

    const OBJECT: &str = "/bucket/team/hash";

    struct Harness {
        cache: ArtifactCache,
        provider: SdkMeterProvider,
        exporter: InMemoryMetricExporter,
        id: ArtifactId,
    }

    impl Harness {
        async fn new(server: &MockServer) -> Self {
            let settings = AppSettings {
                host: "127.0.0.1".to_owned(),
                port: 0,
                s3_access_key: Some(SecretString::from("key")),
                s3_secret_key: Some(SecretString::from("secret")),
                s3_endpoint: Some(server.uri()),
                s3_use_path_style: true,
                s3_region: "us-east-1".to_owned(),
                s3_bucket_name: "bucket".to_owned(),
                s3_server_side_encryption: None,
                turbo_token: None,
            };
            let exporter = InMemoryMetricExporter::default();
            let provider = SdkMeterProvider::builder()
                .with_reader(PeriodicReader::builder(exporter.clone()).build())
                .build();
            let metrics = CacheMetrics::new(&provider.meter("test"));
            Self {
                cache: ArtifactCache::new(Storage::new(&settings), metrics),
                provider,
                exporter,
                id: ArtifactId::new("team".to_owned(), "hash".to_owned()).unwrap(),
            }
        }

        fn assert_one(&self, operation: &str, result: &str) {
            self.provider.force_flush().expect("flush should succeed");
            let expected = [((operation.to_owned(), result.to_owned()), 1)].into();
            assert_eq!(exported_requests(&self.exporter), expected);
        }
    }

    async fn mock(server: &MockServer, http_method: &str, status: u16) {
        Mock::given(path(OBJECT))
            .and(method(http_method))
            .respond_with(ResponseTemplate::new(status))
            .mount(server)
            .await;
    }

    #[tokio::test]
    async fn put_records_stored() {
        let server = MockServer::start().await;
        mock(&server, "PUT", 200).await;
        let h = Harness::new(&server).await;

        let result = h
            .cache
            .put(&h.id, &mut &b"data"[..], &ArtifactMetadata::default())
            .await;

        assert!(result.is_ok());
        h.assert_one("put", "stored");
    }

    #[tokio::test]
    async fn get_found_records_hit() {
        let server = MockServer::start().await;
        Mock::given(path(OBJECT))
            .and(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"data".to_vec()))
            .mount(&server)
            .await;
        mock(&server, "HEAD", 200).await;
        let h = Harness::new(&server).await;

        assert!(h.cache.get(&h.id).await.is_ok());
        h.assert_one("get", "hit");
    }

    #[tokio::test]
    async fn get_absent_records_miss() {
        let server = MockServer::start().await;
        mock(&server, "GET", 404).await;
        mock(&server, "HEAD", 404).await;
        let h = Harness::new(&server).await;

        assert!(h.cache.get(&h.id).await.is_err());
        h.assert_one("get", "miss");
    }

    #[tokio::test]
    async fn head_absent_records_miss() {
        let server = MockServer::start().await;
        mock(&server, "HEAD", 404).await;
        let h = Harness::new(&server).await;

        assert!(h.cache.head(&h.id).await.is_err());
        h.assert_one("head", "miss");
    }

    #[tokio::test]
    async fn head_failure_records_error() {
        let server = MockServer::start().await;
        mock(&server, "HEAD", 500).await;
        let h = Harness::new(&server).await;

        assert!(h.cache.head(&h.id).await.is_err());
        h.assert_one("head", "error");
    }
}
