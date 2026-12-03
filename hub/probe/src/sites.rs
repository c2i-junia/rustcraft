//! The project's sites, seen from the machine: each is asked every [`EVERY`], and the probe
//! serves the last answers.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::Serialize;

/// How often the sites are asked.
pub const EVERY: Duration = Duration::from_secs(60);
/// How long a site may take to answer.
const TIMEOUT: Duration = Duration::from_secs(10);

/// The sites asked by default.
pub const DEFAULT_SITES: [&str; 3] = [
    "https://rustcraft.dev",
    "https://wiki.rustcraft.dev",
    "https://hub.rustcraft.dev/healthz",
];

/// The last answer of a site.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Site {
    pub url: String,
    /// A 2xx or 3xx status.
    pub ok: bool,
    pub status: Option<u16>,
    /// How long it took to answer, in milliseconds.
    pub ms: Option<u64>,
    /// Why there was no answer.
    pub error: Option<String>,
    /// Unix seconds; 0 before the first check.
    pub checked_at: u64,
}

impl Site {
    fn unchecked(url: &str) -> Self {
        Self {
            url: url.to_owned(),
            ok: false,
            status: None,
            ms: None,
            error: None,
            checked_at: 0,
        }
    }
}

/// The sites and their last answers.
#[derive(Clone, Default)]
pub struct Sites {
    last: Arc<Mutex<Vec<Site>>>,
}

impl Sites {
    pub fn last(&self) -> Vec<Site> {
        self.last.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Asks the sites now, then every [`EVERY`].
    pub fn spawn(&self, urls: Vec<String>) {
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) =
            urls.iter().map(|url| Site::unchecked(url)).collect();
        let last = self.last.clone();
        tokio::spawn(async move {
            let client = reqwest::Client::builder()
                .user_agent(concat!("rustcraft-probe/", env!("CARGO_PKG_VERSION")))
                .timeout(TIMEOUT)
                .build()
                .expect("a client of default TLS builds");
            let mut ticks = tokio::time::interval(EVERY);
            loop {
                ticks.tick().await;
                // few sites: one after the other, each within its timeout
                let mut sites = Vec::with_capacity(urls.len());
                for url in &urls {
                    sites.push(check(&client, url).await);
                }
                *last.lock().unwrap_or_else(|e| e.into_inner()) = sites;
            }
        });
    }
}

async fn check(client: &reqwest::Client, url: &str) -> Site {
    let started = Instant::now();
    let answer = client.get(url).send().await;
    let ms = Some(started.elapsed().as_millis() as u64);
    let checked_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    match answer {
        Ok(response) => {
            let status = response.status();
            Site {
                url: url.to_owned(),
                ok: status.is_success() || status.is_redirection(),
                status: Some(status.as_u16()),
                ms,
                error: None,
                checked_at,
            }
        }
        Err(error) => Site {
            url: url.to_owned(),
            ok: false,
            status: None,
            ms: None,
            error: Some(if error.is_timeout() {
                "no answer in 10 s".to_owned()
            } else if error.is_connect() {
                "cannot connect".to_owned()
            } else {
                "the request failed".to_owned()
            }),
            checked_at,
        },
    }
}
