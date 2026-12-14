use std::sync::{Arc, Mutex};
use std::{env, time::Duration};

use opentelemetry::metrics::ObservableGauge;
use opentelemetry::{KeyValue, trace::TracerProvider};
use opentelemetry_otlp::{
    ExporterBuildError, MetricExporter, Protocol, SpanExporter, WithExportConfig,
};
use opentelemetry_sdk::metrics::{SdkMeterProvider, periodic_reader_with_async_runtime};
use opentelemetry_sdk::trace::{RandomIdGenerator, Sampler, span_processor_with_async_runtime};
use opentelemetry_sdk::{Resource, runtime};
use opentelemetry_semantic_conventions::resource::{SERVICE_NAME, SERVICE_VERSION};
use sysinfo::{Pid, ProcessRefreshKind, System};
use tracing::{Subscriber, subscriber::set_global_default};
use tracing_bunyan_formatter::{BunyanFormattingLayer, JsonStorageLayer};
use tracing_log::LogTracer;
use tracing_opentelemetry::OpenTelemetryLayer;
use tracing_subscriber::{
    EnvFilter,
    fmt::{self, MakeWriter},
    layer::SubscriberExt,
};

/// Check if the OpenTelemetry SDK is disabled via the OTEL_SDK_DISABLED environment variable.
/// This follows the OpenTelemetry specification for disabling the SDK.
fn is_otel_disabled() -> bool {
    env::var("OTEL_SDK_DISABLED")
        .map(|v| v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// Resolve the service name reported to OpenTelemetry.
/// A non-blank OTEL_SERVICE_NAME environment variable takes precedence
/// over the given default.
pub fn otel_service_name(default: &str) -> Arc<str> {
    resolve_service_name(env::var("OTEL_SERVICE_NAME").ok(), default).into()
}

fn resolve_service_name(env_value: Option<String>, default: &str) -> String {
    env_value
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

/// Wire protocol for OTLP export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtlpProtocol {
    Grpc,
    HttpProtobuf,
    HttpJson,
}

/// Pick the OTLP protocol from the per-signal and generic values.
/// The second item is the rejected raw value, when the value is unknown.
fn select_protocol(signal: Option<&str>, generic: Option<&str>) -> (OtlpProtocol, Option<String>) {
    let value = [signal, generic]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|v| !v.is_empty());
    match value.map(str::to_ascii_lowercase).as_deref() {
        None | Some("grpc") => (OtlpProtocol::Grpc, None),
        Some("http/protobuf") => (OtlpProtocol::HttpProtobuf, None),
        Some("http/json") => (OtlpProtocol::HttpJson, None),
        Some(_) => (OtlpProtocol::Grpc, value.map(str::to_owned)),
    }
}

/// Read the protocol for one signal from the environment.
fn protocol_from_env(signal_var: &str) -> OtlpProtocol {
    let signal = env::var(signal_var).ok();
    let generic = env::var("OTEL_EXPORTER_OTLP_PROTOCOL").ok();
    let (protocol, rejected) = select_protocol(signal.as_deref(), generic.as_deref());
    if let Some(raw) = rejected {
        let raw: String = raw.chars().take(32).collect();
        tracing::warn!(%raw, variable = signal_var, "Unknown OTLP protocol, using grpc");
    }
    protocol
}

/// Build the span exporter for the protocol set in the environment.
pub fn build_span_exporter() -> Result<SpanExporter, ExporterBuildError> {
    let builder = SpanExporter::builder();
    match protocol_from_env("OTEL_EXPORTER_OTLP_TRACES_PROTOCOL") {
        OtlpProtocol::Grpc => builder.with_tonic().build(),
        OtlpProtocol::HttpProtobuf => builder
            .with_http()
            .with_protocol(Protocol::HttpBinary)
            .build(),
        OtlpProtocol::HttpJson => builder
            .with_http()
            .with_protocol(Protocol::HttpJson)
            .build(),
    }
}

/// Build the metric exporter for the protocol set in the environment.
pub fn build_metric_exporter() -> Result<MetricExporter, ExporterBuildError> {
    let builder = MetricExporter::builder();
    match protocol_from_env("OTEL_EXPORTER_OTLP_METRICS_PROTOCOL") {
        OtlpProtocol::Grpc => builder.with_tonic().build(),
        OtlpProtocol::HttpProtobuf => builder
            .with_http()
            .with_protocol(Protocol::HttpBinary)
            .build(),
        OtlpProtocol::HttpJson => builder
            .with_http()
            .with_protocol(Protocol::HttpJson)
            .build(),
    }
}

pub fn get_telemetry_subscriber<Sink>(
    name: &'static str,
    service_name: Arc<str>,
    version: &'static str,
    env_filter: String,
    sink: Sink,
) -> impl Subscriber + Send + Sync
where
    Sink: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    let env_filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(env_filter));
    let formatting_layer = BunyanFormattingLayer::new(name.into(), sink);

    // Only output logs to a file if the runtime has given an output path
    let maybe_file_layer = match env::var("LOGS_DIRECTORY") {
        Ok(logs_dir) => {
            let file_appender = tracing_appender::rolling::never(logs_dir, format!("{}.log", name));
            let file_layer = fmt::layer().with_writer(file_appender);
            Some(file_layer)
        }
        Err(_) => None,
    };

    let maybe_otel_layer = if is_otel_disabled() {
        None
    } else {
        let span_exporter = build_span_exporter().expect("Could not create tracer");

        let batch_processor = span_processor_with_async_runtime::BatchSpanProcessor::builder(
            span_exporter,
            runtime::Tokio,
        )
        .build();

        let metrics_exporter = build_metric_exporter().expect("could not create Metrics exporter");

        let periodic_reader = periodic_reader_with_async_runtime::PeriodicReader::builder(
            metrics_exporter,
            runtime::Tokio,
        )
        .with_interval(Duration::from_secs(2))
        .build();

        let tracer = opentelemetry_sdk::trace::SdkTracerProvider::builder()
            .with_span_processor(batch_processor)
            .with_sampler(Sampler::AlwaysOn)
            .with_id_generator(RandomIdGenerator::default())
            .with_max_events_per_span(64)
            .with_max_attributes_per_span(16)
            .with_resource(get_resource(&service_name, version))
            .build()
            .tracer(name);

        let meter_provider = SdkMeterProvider::builder()
            .with_reader(periodic_reader)
            .with_resource(get_resource(&service_name, version))
            .build();

        opentelemetry::global::set_meter_provider(meter_provider);

        Some(OpenTelemetryLayer::new(tracer))
    };

    tracing_subscriber::registry()
        .with(maybe_otel_layer)
        .with(env_filter)
        .with(JsonStorageLayer)
        .with(formatting_layer)
        .with(maybe_file_layer)
}

/// Generate a resource with all the common markers for our traces and metrics
fn get_resource(service_name: &Arc<str>, version: &str) -> Resource {
    Resource::builder()
        .with_service_name(Arc::clone(service_name))
        .with_attribute(KeyValue::new(SERVICE_VERSION, version.to_owned()))
        .build()
}

/// Initialise the telemetry stack by setting up the global
/// default telemetry subscriber. The subscriber will handle log and tracing
/// events based on the pre-configured layers.
pub fn init_telemetry_subscriber(subscriber: impl Subscriber + Send + Sync) {
    LogTracer::init().expect("Could not set logger");
    set_global_default(subscriber).expect("Failed to set subscriber");
}

/// Holds the system metric gauge instances to keep them alive
/// for the duration of the application lifecycle
pub struct SystemMetrics {
    _cpu_gauge: ObservableGauge<f64>,
    _memory_gauge: ObservableGauge<u64>,
    _virtual_memory_gauge: ObservableGauge<u64>,
}

/// Standard tags for all gauge events.
fn gauge_tags(service_name: &Arc<str>, version: &'static str) -> [KeyValue; 2] {
    [
        KeyValue::new(SERVICE_NAME, Arc::clone(service_name)),
        KeyValue::new(SERVICE_VERSION, version),
    ]
}

/// Initialize system metrics (CPU, RAM) using OpenTelemetry gauges.
/// This should be called after the meter provider has been set globally.
pub fn init_system_metrics(
    name: &'static str,
    service_name: Arc<str>,
    version: &'static str,
) -> Option<SystemMetrics> {
    if is_otel_disabled() {
        return None;
    }

    let system = match System::new_all() {
        Ok(system) => Arc::new(Mutex::new(system)),
        Err(error) => {
            tracing::warn!(%error, "System metrics disabled: cannot read process information");
            return None;
        }
    };
    let meter = opentelemetry::global::meter(name);
    let current_pid = Pid::from_u32(std::process::id());

    // CPU Usage Gauge (percentage)
    let system_cpu = Arc::clone(&system);
    let service_name_cpu = Arc::clone(&service_name);
    let cpu_gauge = meter
        .f64_observable_gauge("system.cpu.utilization")
        .with_description("CPU utilization of the Decay process")
        .with_unit("%")
        .with_callback(move |observer| {
            let mut sys = system_cpu.lock().unwrap();
            sys.refresh_processes_specifics(
                sysinfo::ProcessesToUpdate::Some(&[current_pid]),
                false,
                ProcessRefreshKind::nothing().with_cpu(),
            );

            if let Some(process) = sys.process(current_pid) {
                let cpu_usage = process.cpu_usage();
                observer.observe(cpu_usage as f64, &gauge_tags(&service_name_cpu, version));
            }
        })
        .build();

    // Memory Usage Gauge (bytes)
    let system_mem = Arc::clone(&system);
    let service_name_mem = Arc::clone(&service_name);
    let memory_gauge = meter
        .u64_observable_gauge("system.memory.usage")
        .with_description("Memory usage of the Decay process in bytes")
        .with_unit("bytes")
        .with_callback(move |observer| {
            let mut sys = system_mem.lock().unwrap();
            sys.refresh_processes_specifics(
                sysinfo::ProcessesToUpdate::Some(&[current_pid]),
                false,
                ProcessRefreshKind::nothing().with_memory(),
            );

            if let Some(process) = sys.process(current_pid) {
                let memory_bytes = process.memory();
                observer.observe(memory_bytes, &gauge_tags(&service_name_mem, version));
            }
        })
        .build();

    // Virtual Memory Usage Gauge (bytes)
    let system_vmem = Arc::clone(&system);
    let service_name_vmem = Arc::clone(&service_name);
    let virtual_memory_gauge = meter
        .u64_observable_gauge("system.memory.virtual")
        .with_description("Virtual memory usage of the Decay process in bytes")
        .with_unit("bytes")
        .with_callback(move |observer| {
            let mut sys = system_vmem.lock().unwrap();
            sys.refresh_processes_specifics(
                sysinfo::ProcessesToUpdate::Some(&[current_pid]),
                false,
                ProcessRefreshKind::nothing().with_memory(),
            );

            if let Some(process) = sys.process(current_pid) {
                let virtual_memory_bytes = process.virtual_memory();
                observer.observe(
                    virtual_memory_bytes,
                    &gauge_tags(&service_name_vmem, version),
                );
            }
        })
        .build();

    Some(SystemMetrics {
        _cpu_gauge: cpu_gauge,
        _memory_gauge: memory_gauge,
        _virtual_memory_gauge: virtual_memory_gauge,
    })
}

#[cfg(test)]
mod tests {
    use super::{OtlpProtocol, resolve_service_name, select_protocol};
    use opentelemetry_otlp::{MetricExporter, Protocol, SpanExporter, WithExportConfig};

    #[test]
    fn protocol_defaults_to_grpc() {
        assert_eq!(select_protocol(None, None), (OtlpProtocol::Grpc, None));
    }

    #[test]
    fn protocol_reads_generic_value() {
        assert_eq!(
            select_protocol(None, Some("http/protobuf")).0,
            OtlpProtocol::HttpProtobuf
        );
        assert_eq!(
            select_protocol(None, Some("http/json")).0,
            OtlpProtocol::HttpJson
        );
        assert_eq!(select_protocol(None, Some("grpc")).0, OtlpProtocol::Grpc);
    }

    #[test]
    fn protocol_signal_value_wins() {
        assert_eq!(
            select_protocol(Some("grpc"), Some("http/protobuf")).0,
            OtlpProtocol::Grpc
        );
    }

    #[test]
    fn protocol_ignores_case_and_blank() {
        assert_eq!(
            select_protocol(None, Some("HTTP/PROTOBUF")).0,
            OtlpProtocol::HttpProtobuf
        );
        assert_eq!(
            select_protocol(None, Some("  ")),
            (OtlpProtocol::Grpc, None)
        );
        assert_eq!(select_protocol(None, Some("")), (OtlpProtocol::Grpc, None));
    }

    #[test]
    fn protocol_reports_unknown_value() {
        assert_eq!(
            select_protocol(None, Some("thrift")),
            (OtlpProtocol::Grpc, Some("thrift".to_owned()))
        );
    }

    #[tokio::test]
    async fn builds_exporters_for_https_endpoints() {
        assert!(
            SpanExporter::builder()
                .with_tonic()
                .with_endpoint("https://localhost:4317")
                .build()
                .is_ok()
        );
        assert!(
            MetricExporter::builder()
                .with_tonic()
                .with_endpoint("https://localhost:4317")
                .build()
                .is_ok()
        );
        assert!(
            SpanExporter::builder()
                .with_http()
                .with_protocol(Protocol::HttpBinary)
                .with_endpoint("https://localhost:4318/v1/traces")
                .build()
                .is_ok()
        );
        assert!(
            MetricExporter::builder()
                .with_http()
                .with_protocol(Protocol::HttpBinary)
                .with_endpoint("https://localhost:4318/v1/metrics")
                .build()
                .is_ok()
        );
    }

    #[test]
    fn uses_env_value_when_set() {
        assert_eq!(
            resolve_service_name(Some("my-cache".to_owned()), "decay"),
            "my-cache"
        );
    }

    #[test]
    fn trims_surrounding_whitespace() {
        assert_eq!(
            resolve_service_name(Some("  my-cache  ".to_owned()), "decay"),
            "my-cache"
        );
    }

    #[test]
    fn falls_back_to_default_when_unset() {
        assert_eq!(resolve_service_name(None, "decay"), "decay");
    }

    #[test]
    fn falls_back_to_default_when_blank() {
        assert_eq!(resolve_service_name(Some("".to_owned()), "decay"), "decay");
        assert_eq!(
            resolve_service_name(Some("   ".to_owned()), "decay"),
            "decay"
        );
    }
}
