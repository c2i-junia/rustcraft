//! The pages of the browser game (README.md, "The browser game"): their origins may call the
//! game's routes from another site (CORS, [`cors`]) and open the gateway (`crate::gateway`).
//! Never the web admin's routes: its cookie stays readable by its own pages only.

use std::{sync::Arc, time::Duration};

use axum::http::{header, HeaderName, Method};
use rustcraft_protocol::{api::GAME_HEADER, telemetry::TELEMETRY_HEADER};
use tower_http::cors::{AllowOrigin, CorsLayer};

/// The default of `--web-origins`: the site that serves the game at `/play/`.
pub const DEFAULT_ORIGINS: &str = "https://rustcraft.dev";

/// How long a browser keeps the answer of a preflight: 2 hours, the most Chrome keeps it.
pub const PREFLIGHT_MAX_AGE: Duration = Duration::from_secs(2 * 60 * 60);

/// The origins of the pages of the browser game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebOrigins(Vec<Pattern>);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Pattern {
    /// `https://rustcraft.dev`, as a browser sends it, lowercase.
    Exact(String),
    /// From `http://127.0.0.1:*`: `http://127.0.0.1` on any port, or none.
    AnyPort(String),
}

impl Default for WebOrigins {
    fn default() -> Self {
        Self(vec![Pattern::Exact(DEFAULT_ORIGINS.to_owned())])
    }
}

impl WebOrigins {
    /// Origins as a browser sends them, `scheme://host[:port]`, or `scheme://host:*` for any port
    /// of a host (a local test). Empty ones are left out; anything else is refused.
    pub fn parse<S: AsRef<str>>(origins: impl IntoIterator<Item = S>) -> anyhow::Result<Self> {
        let mut patterns = Vec::new();
        for origin in origins {
            let origin = origin
                .as_ref()
                .trim()
                .trim_end_matches('/')
                .to_ascii_lowercase();
            if origin.is_empty() {
                continue;
            }
            let (base, any_port) = match origin.strip_suffix(":*") {
                Some(base) => (base, true),
                None => (origin.as_str(), false),
            };
            let host = base
                .strip_prefix("https://")
                .or_else(|| base.strip_prefix("http://"));
            if !host.is_some_and(|host| {
                !host.is_empty() && !host.contains(['/', '?', '#', '@', '*', ' '])
            }) {
                anyhow::bail!(
                    "{origin} is not an origin such as https://rustcraft.dev or http://127.0.0.1:*"
                );
            }
            patterns.push(match any_port {
                true => Pattern::AnyPort(base.to_owned()),
                false => Pattern::Exact(origin),
            });
        }
        Ok(Self(patterns))
    }

    /// Whether a page of `origin` (an `Origin` header) is one of the game's.
    pub fn allows(&self, origin: &[u8]) -> bool {
        self.0.iter().any(|pattern| match pattern {
            Pattern::Exact(exact) => origin.eq_ignore_ascii_case(exact.as_bytes()),
            Pattern::AnyPort(base) => {
                let base = base.as_bytes();
                origin.len() >= base.len()
                    && origin[..base.len()].eq_ignore_ascii_case(base)
                    && match &origin[base.len()..] {
                        [] => true,
                        [b':', port @ ..] => {
                            (1..=5).contains(&port.len()) && port.iter().all(u8::is_ascii_digit)
                        }
                        _ => false,
                    }
            }
        })
    }
}

/// The CORS of the game's routes: the pages of `origins` may call them with the headers the game
/// sends (its session, its version, the telemetry's installation, a gzip body) and read
/// `Retry-After`. No credentials: the routes take the session from `Authorization`, never from a
/// cookie.
pub fn cors(origins: Arc<WebOrigins>) -> CorsLayer {
    CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(move |origin, _| {
            origins.allows(origin.as_bytes())
        }))
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::CONTENT_ENCODING,
            HeaderName::from_static(GAME_HEADER),
            HeaderName::from_static(TELEMETRY_HEADER),
        ])
        .expose_headers([header::RETRY_AFTER])
        .max_age(PREFLIGHT_MAX_AGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_origin_is_allowed_as_given_and_a_port_wildcard_takes_any_port() {
        let origins =
            WebOrigins::parse(["https://rustcraft.dev/", " http://127.0.0.1:* ", ""]).unwrap();
        assert!(origins.allows(b"https://rustcraft.dev"));
        assert!(origins.allows(b"HTTPS://Rustcraft.dev"));
        assert!(!origins.allows(b"http://rustcraft.dev"), "another scheme");
        assert!(
            !origins.allows(b"https://rustcraft.dev:8443"),
            "another port"
        );
        assert!(!origins.allows(b"https://rustcraft.dev.evil.example"));
        assert!(!origins.allows(b"https://evil.example"));
        assert!(origins.allows(b"http://127.0.0.1:8000"));
        assert!(origins.allows(b"http://127.0.0.1"));
        assert!(!origins.allows(b"http://127.0.0.1:"));
        assert!(!origins.allows(b"http://127.0.0.1:80x"));
        assert!(!origins.allows(b"http://127.0.0.10:8000"), "another host");
        assert!(!origins.allows(b"https://127.0.0.1:8000"), "another scheme");
        assert!(!origins.allows(b"null"));
    }

    #[test]
    fn what_is_not_an_origin_is_refused() {
        for wrong in [
            "rustcraft.dev",
            "https://",
            "https://rustcraft.dev/play",
            "*",
            "https://*.rustcraft.dev",
            "ftp://rustcraft.dev",
        ] {
            assert!(WebOrigins::parse([wrong]).is_err(), "{wrong}");
        }
        assert_eq!(
            WebOrigins::parse([DEFAULT_ORIGINS]).unwrap(),
            WebOrigins::default()
        );
        assert!(!WebOrigins::parse([""]).unwrap().allows(b""));
    }
}
