use actix_web::{App, HttpServer, dev::Server, middleware::from_fn, web};
use std::net::TcpListener;

use tracing_actix_web::TracingLogger;

use crate::{
    app_settings::AppSettings,
    artifact_cache::ArtifactCache,
    auth::turbo_token::validate_turbo_token,
    cache_metrics::CacheMetrics,
    http_span::DecayRootSpanBuilder,
    routes::{
        HEALTH_CHECK_PATH, artifacts_status, get_file, head_check_file, health_check, post_events,
        post_list_team_artifacts, put_file,
    },
    storage::Storage,
};

pub fn run(listener: TcpListener, app_settings: AppSettings) -> Result<Server, std::io::Error> {
    let metrics = CacheMetrics::new(&opentelemetry::global::meter(env!("CARGO_PKG_NAME")));
    let cache = web::Data::new(ArtifactCache::new(Storage::new(&app_settings), metrics));
    let port = listener
        .local_addr()
        .expect("TCPListener should be valid")
        .port();
    let app_settings = web::Data::new(app_settings);
    let server = HttpServer::new(move || {
        let artifacts_scope = web::scope("/v8/artifacts")
            .route("", web::post().to(post_list_team_artifacts))
            .route("/status", web::get().to(artifacts_status))
            .route("/events", web::post().to(post_events))
            .route("/{hash}", web::put().to(put_file))
            .route("/{hash}", web::get().to(get_file))
            .route("/{hash}", web::head().to(head_check_file))
            .wrap(from_fn(validate_turbo_token));

        App::new()
            // The "HTTP request" root span wraps the whole request, so handler
            // and storage spans nest under it.
            .wrap(TracingLogger::<DecayRootSpanBuilder>::new())
            .route(HEALTH_CHECK_PATH, web::get().to(health_check))
            .service(artifacts_scope)
            .app_data(app_settings.clone())
            .app_data(cache.clone())
    })
    .listen(listener)?
    .run();

    tracing::info!(port = port, "Decay server started");

    Ok(server)
}
