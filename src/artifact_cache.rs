use tokio::io::AsyncRead;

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

    pub async fn put<R: AsyncRead + Unpin>(
        &self,
        id: &ArtifactId,
        reader: &mut R,
        metadata: &ArtifactMetadata,
    ) -> Result<(), StorageError> {
        let result = self.storage.put_file_stream(id, reader, metadata).await;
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
