use opentelemetry::{
    KeyValue,
    metrics::{Counter, Meter},
};

use crate::storage::StorageError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheOperation {
    Get,
    Head,
    Put,
}

impl CacheOperation {
    fn as_str(self) -> &'static str {
        match self {
            Self::Get => "get",
            Self::Head => "head",
            Self::Put => "put",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheResult {
    Hit,
    Miss,
    Error,
    Stored,
}

impl CacheResult {
    fn as_str(self) -> &'static str {
        match self {
            Self::Hit => "hit",
            Self::Miss => "miss",
            Self::Error => "error",
            Self::Stored => "stored",
        }
    }

    /// Classifies the result of a read: found, absent, or failed.
    pub fn of_lookup<T>(result: &Result<T, StorageError>) -> Self {
        match result {
            Ok(_) => Self::Hit,
            Err(StorageError::NotFound) => Self::Miss,
            Err(
                StorageError::Throttled { .. }
                | StorageError::Rejected { .. }
                | StorageError::Unreachable(_)
                | StorageError::Failed(_)
                | StorageError::UploadBody(_),
            ) => Self::Error,
        }
    }

    /// Classifies the result of a write: stored or failed.
    pub fn of_store<T>(result: &Result<T, StorageError>) -> Self {
        match result {
            Ok(_) => Self::Stored,
            Err(_) => Self::Error,
        }
    }
}

/// Counts cache requests by operation and result.
pub struct CacheMetrics {
    requests: Counter<u64>,
}

impl CacheMetrics {
    pub fn new(meter: &Meter) -> Self {
        let requests = meter
            .u64_counter("decay.cache.requests")
            .with_unit("{request}")
            .with_description("Cache requests by operation and result")
            .build();
        Self { requests }
    }

    pub fn record(&self, op: CacheOperation, result: CacheResult) {
        self.requests.add(
            1,
            &[
                KeyValue::new("operation", op.as_str()),
                KeyValue::new("result", result.as_str()),
            ],
        );
    }
}

/// Reads the exported `decay.cache.requests` points by (operation, result).
#[cfg(test)]
pub(crate) fn exported_requests(
    exporter: &opentelemetry_sdk::metrics::InMemoryMetricExporter,
) -> std::collections::BTreeMap<(String, String), u64> {
    use opentelemetry_sdk::metrics::data::{AggregatedMetrics, MetricData};

    let finished = exporter.get_finished_metrics().expect("metrics exported");
    let mut points = std::collections::BTreeMap::new();
    for metric in finished
        .iter()
        .flat_map(|rm| rm.scope_metrics())
        .flat_map(|sm| sm.metrics())
        .filter(|m| m.name() == "decay.cache.requests")
    {
        let AggregatedMetrics::U64(MetricData::Sum(sum)) = metric.data() else {
            panic!("expected a u64 sum");
        };
        assert!(sum.is_monotonic());
        for point in sum.data_points() {
            let mut attrs: Vec<_> = point
                .attributes()
                .map(|kv| (kv.key.to_string(), kv.value.to_string()))
                .collect();
            attrs.sort();
            let keys: Vec<_> = attrs.iter().map(|(k, _)| k.as_str()).collect();
            assert_eq!(keys, ["operation", "result"]);
            points.insert((attrs[0].1.clone(), attrs[1].1.clone()), point.value());
        }
    }
    points
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, io};

    use opentelemetry::metrics::MeterProvider;
    use opentelemetry_sdk::metrics::{InMemoryMetricExporter, PeriodicReader, SdkMeterProvider};
    use s3::error::S3Error;

    use super::*;

    #[test]
    fn of_lookup_classifies_hit_miss_and_error() {
        assert_eq!(
            CacheResult::of_lookup(&Ok::<_, StorageError>(())),
            CacheResult::Hit
        );
        assert_eq!(
            CacheResult::of_lookup::<()>(&Err(StorageError::NotFound)),
            CacheResult::Miss
        );
        let unreachable = StorageError::Unreachable(S3Error::Io(io::Error::other("down")));
        assert_eq!(
            CacheResult::of_lookup::<()>(&Err(unreachable)),
            CacheResult::Error
        );
    }

    #[test]
    fn of_store_classifies_stored_and_error() {
        assert_eq!(
            CacheResult::of_store(&Ok::<_, StorageError>(())),
            CacheResult::Stored
        );
        assert_eq!(
            CacheResult::of_store::<()>(&Err(StorageError::NotFound)),
            CacheResult::Error
        );
    }

    #[test]
    fn records_one_point_per_outcome() {
        let exporter = InMemoryMetricExporter::default();
        let provider = SdkMeterProvider::builder()
            .with_reader(PeriodicReader::builder(exporter.clone()).build())
            .build();
        let metrics = CacheMetrics::new(&provider.meter("test"));

        metrics.record(CacheOperation::Get, CacheResult::Hit);
        metrics.record(CacheOperation::Get, CacheResult::Hit);
        metrics.record(CacheOperation::Get, CacheResult::Miss);
        metrics.record(CacheOperation::Head, CacheResult::Error);
        metrics.record(CacheOperation::Put, CacheResult::Stored);
        provider.force_flush().expect("flush should succeed");

        let points = exported_requests(&exporter);

        let expected: BTreeMap<_, _> = [
            (("get", "hit"), 2),
            (("get", "miss"), 1),
            (("head", "error"), 1),
            (("put", "stored"), 1),
        ]
        .into_iter()
        .map(|((a, b), v)| ((a.to_owned(), b.to_owned()), v))
        .collect();
        assert_eq!(points, expected);
    }
}
