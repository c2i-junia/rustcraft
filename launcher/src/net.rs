//! The HTTP client every request of the launcher goes through.

use std::{sync::OnceLock, time::Duration};

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;

pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let config = ureq::Agent::config_builder()
            .user_agent(concat!("rustcraft-launcher/", env!("CARGO_PKG_VERSION")))
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(20)))
            // A stalled download fails instead of hanging; a slow one goes on
            .timeout_per_read(Some(Duration::from_secs(30)))
            .build();
        ureq::Agent::new_with_config(config)
    })
}

/// The text at `url`, or the file it names when it is not an HTTP address (tests, mirrors).
pub fn get_text(url: &str) -> Result<String> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Ok(std::fs::read_to_string(url.trim_start_matches("file://"))?);
    }
    Ok(agent()
        .get(url)
        .call()?
        .body_mut()
        .with_config()
        .limit(16 * 1024 * 1024)
        .read_to_string()?)
}

/// Whether `error` is the server's refusal of the credentials (401): a session it no longer
/// knows.
pub fn is_unauthorized(error: &Error) -> bool {
    matches!(
        error.downcast_ref::<ureq::Error>(),
        Some(ureq::Error::StatusCode(401))
    )
}

/// The text at `url`, asked with `Authorization: Bearer <token>`. A status of 4xx or 5xx is an
/// error ([`is_unauthorized`] tells a 401).
pub fn get_text_authorized(url: &str, token: &str) -> Result<String> {
    Ok(agent()
        .get(url)
        .header("Authorization", &format!("Bearer {token}"))
        .call()?
        .body_mut()
        .with_config()
        .limit(4 * 1024 * 1024)
        .read_to_string()?)
}
