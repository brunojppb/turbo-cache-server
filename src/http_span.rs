use std::borrow::Cow;

use actix_web::http::Version;
use actix_web::{Error, HttpMessage, body::MessageBody, dev::ServiceRequest, dev::ServiceResponse};
use tracing::{Span, field::Empty};
use tracing_actix_web::{DefaultRootSpanBuilder, RequestId, RootSpanBuilder};

use crate::routes::HEALTH_CHECK_PATH;

/// Longest client-supplied value, in chars, that a span field keeps.
const MAX_LOGGED_CHARS: usize = 256;

/// Cuts a client-supplied value to `MAX_LOGGED_CHARS` chars.
fn bounded(value: &str) -> Cow<'_, str> {
    match value.char_indices().nth(MAX_LOGGED_CHARS) {
        Some((end, _)) => Cow::Owned(value[..end].to_owned()),
        None => Cow::Borrowed(value),
    }
}

/// HTTP version as the `tracing-actix-web` default span records it.
fn http_flavor(version: Version) -> Cow<'static, str> {
    match version {
        Version::HTTP_09 => "0.9".into(),
        Version::HTTP_10 => "1.0".into(),
        Version::HTTP_11 => "1.1".into(),
        Version::HTTP_2 => "2.0".into(),
        Version::HTTP_3 => "3.0".into(),
        other => format!("{other:?}").into(),
    }
}

/// Root span builder for the HTTP layer: every request gets an "HTTP request"
/// root span (method, route, status code), so handler and storage spans nest
/// under it instead of the auth middleware span acting as the trace root.
///
/// The span has the fields of the `tracing-actix-web` default span. It is built
/// here because that span records the query string and unbounded header
/// values, and a span field cannot change before the formatter prints it.
///
/// Health checks are exempt: orchestrators probe them every few seconds
/// and their spans would drown out real traffic in the tracing backend.
/// `Span::none()` skips the root span entirely.
pub struct DecayRootSpanBuilder;

impl RootSpanBuilder for DecayRootSpanBuilder {
    fn on_request_start(request: &ServiceRequest) -> Span {
        if request.path() == HEALTH_CHECK_PATH {
            return Span::none();
        }

        let method = request.method().as_str();
        let route = request.match_pattern();
        let route = route.as_deref().unwrap_or("default");
        let user_agent = request
            .headers()
            .get("User-Agent")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        let request_id = request
            .extensions()
            .get::<RequestId>()
            .map(ToString::to_string)
            .unwrap_or_default();
        let connection_info = request.connection_info();

        tracing::info_span!(
            "HTTP request",
            http.method = %bounded(method),
            http.route = %bounded(route),
            http.flavor = %http_flavor(request.version()),
            http.scheme = %bounded(connection_info.scheme()),
            http.host = %bounded(connection_info.host()),
            http.client_ip = %bounded(connection_info.realip_remote_addr().unwrap_or("")),
            http.user_agent = %bounded(user_agent),
            http.target = %bounded(request.uri().path()),
            http.status_code = Empty,
            otel.name = %bounded(&format!("{method} {route}")),
            otel.kind = "server",
            otel.status_code = Empty,
            trace_id = Empty,
            request_id = %request_id,
            exception.message = Empty,
            exception.details = Empty,
        )
    }

    fn on_request_end<B: MessageBody>(span: Span, outcome: &Result<ServiceResponse<B>, Error>) {
        DefaultRootSpanBuilder::on_request_end(span, outcome);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_keeps_short_values() {
        assert!(matches!(bounded("curl/8"), Cow::Borrowed("curl/8")));
    }

    #[test]
    fn bounded_cuts_long_values_at_char_count() {
        let long = "é".repeat(300);
        let cut = bounded(&long);
        assert_eq!(MAX_LOGGED_CHARS, cut.chars().count());
    }
}
