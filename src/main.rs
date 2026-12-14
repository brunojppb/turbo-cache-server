use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use decay::{
    app_settings::get_settings,
    telemetry::{
        get_telemetry_subscriber, init_system_metrics, init_telemetry_subscriber,
        otel_service_name, warn_unknown_otlp_protocols,
    },
};

const PKG_NAME: &str = env!("CARGO_PKG_NAME");
const PKG_VERSION: &str = env!("CARGO_PKG_VERSION");

#[tokio::main]
async fn main() -> Result<(), std::io::Error> {
    dotenvy::dotenv().ok();

    let service_name = otel_service_name(PKG_NAME);

    // Initialise our logger and telemetry stack
    // for entire lifecycle of our web server
    let (subscriber, providers) = get_telemetry_subscriber(
        PKG_NAME,
        Arc::clone(&service_name),
        PKG_VERSION,
        "info".into(),
        std::io::stdout,
    );
    init_telemetry_subscriber(subscriber);
    warn_unknown_otlp_protocols();

    // Initialize system metrics collection (CPU, RAM)
    // This must be called after the meter provider is set globally
    // The returned SystemMetrics struct must be kept alive for the application lifetime
    let _system_metrics = init_system_metrics(PKG_NAME, service_name, PKG_VERSION);

    let app_settings = match get_settings() {
        Ok(settings) => settings,
        Err(e) => {
            eprintln!("Invalid configuration: {e}");
            std::process::exit(1);
        }
    };

    let address = format!("{}:{}", app_settings.host, app_settings.port);
    let listener = TcpListener::bind(address)?;

    let result = decay::startup::run(listener, app_settings)?.await;

    if let Some(providers) = providers {
        providers.shutdown(Duration::from_secs(5)).await;
    }
    result
}
