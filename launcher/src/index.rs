//! The index of the builds the CI published: `index.json` in the release `nightly-builds`,
//! written by `tools/dev/launcher_index.py`.

use std::{cmp::Ordering, collections::BTreeMap, path::Path};

use serde::{Deserialize, Serialize};

use crate::net;

pub const INDEX_URL: &str =
    "https://github.com/rustcraft-dev/rustcraft/releases/download/nightly-builds/index.json";

/// Reads the index from another address or a file instead: a mirror, or a test.
pub const INDEX_VARIABLE: &str = "RUSTCRAFT_LAUNCHER_INDEX";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Index {
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub generated_at: String,
    #[serde(default)]
    pub repository: String,
    #[serde(default)]
    pub launcher: Option<LauncherEntry>,
    #[serde(default)]
    pub versions: Vec<Build>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct File {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LauncherEntry {
    pub version: String,
    #[serde(default)]
    pub files: BTreeMap<String, File>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Stable,
    Nightly,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Protocol {
    pub id: u64,
    /// `0x` and 16 hexadecimal digits, as `cargo xtask protocol --print` writes it.
    pub hash: String,
}

impl Protocol {
    pub fn hash_value(&self) -> Option<u64> {
        u64::from_str_radix(self.hash.trim_start_matches("0x"), 16).ok()
    }
}

/// One version of the game the CI built.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Build {
    pub version: String,
    pub channel: Channel,
    #[serde(default)]
    pub commit: String,
    #[serde(default)]
    pub built_at: String,
    #[serde(default)]
    pub protocol: Option<Protocol>,
    #[serde(default)]
    pub world_format: Option<u32>,
    #[serde(default)]
    pub notes_url: Option<String>,
    #[serde(default)]
    pub page_url: Option<String>,
    #[serde(default)]
    pub files: BTreeMap<String, File>,
}

impl Build {
    pub fn file(&self) -> Option<&File> {
        self.files.get(crate::paths::platform_key())
    }
    /// `20261211` of `0.27.0-nightly.20261211`, as `2026-12-11`; else the day it was built.
    pub fn day(&self) -> String {
        if let Some(stamp) = self.version.rsplit('.').next().filter(|s| s.len() == 8) {
            if stamp.bytes().all(|b| b.is_ascii_digit()) {
                return format!("{}-{}-{}", &stamp[..4], &stamp[4..6], &stamp[6..]);
            }
        }
        self.built_at.chars().take(10).collect()
    }
    pub fn short_commit(&self) -> &str {
        &self.commit[..self.commit.len().min(7)]
    }
}

impl Index {
    pub fn parse(text: &str) -> Result<Self, serde_json::Error> {
        let mut index: Index = serde_json::from_str(text)?;
        index
            .versions
            .sort_by(|a, b| compare_versions(&b.version, &a.version));
        Ok(index)
    }

    /// The newest build of `channel` this platform can run.
    pub fn latest(&self, channel: Channel) -> Option<&Build> {
        self.versions
            .iter()
            .find(|b| b.channel == channel && b.file().is_some())
    }

    pub fn find(&self, version: &str) -> Option<&Build> {
        self.versions.iter().find(|b| b.version == version)
    }

    /// The newest build whose protocol hash is `hash`: the one that can join a server of it.
    pub fn speaking(&self, hash: u64) -> Option<&Build> {
        self.versions.iter().find(|b| {
            b.file().is_some() && b.protocol.as_ref().and_then(Protocol::hash_value) == Some(hash)
        })
    }
}

/// Fetches the index, and keeps a copy in `cache` to start without the network. Without it, the
/// copy is returned with `offline` set.
pub fn fetch(cache: &Path) -> Result<(Index, bool), net::Error> {
    let url = std::env::var(INDEX_VARIABLE).unwrap_or_else(|_| INDEX_URL.to_string());
    fetch_from(&url, cache)
}

fn fetch_from(url: &str, cache: &Path) -> Result<(Index, bool), net::Error> {
    let copy = cache.join("index.json");
    match net::get_text(url).and_then(|text| Ok((Index::parse(&text)?, text))) {
        Ok((index, text)) => {
            let _ = std::fs::create_dir_all(cache);
            let _ = std::fs::write(&copy, text);
            Ok((index, false))
        }
        Err(error) => match std::fs::read_to_string(&copy) {
            Ok(text) => Ok((Index::parse(&text)?, true)),
            Err(_) => Err(error),
        },
    }
}

/// Orders versions as semantic versions: `0.27.0-nightly.20261211` comes before `0.27.0`,
/// after `0.26.0`, and nightlies order by their day. A leading `v` is ignored.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    fn split(version: &str) -> (Vec<u64>, Option<&str>) {
        let version = version.trim_start_matches('v');
        let (core, pre) = match version.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (version, None),
        };
        let mut numbers: Vec<u64> = core.split('.').map(|n| n.parse().unwrap_or(0)).collect();
        numbers.resize(3, 0);
        (numbers, pre)
    }
    fn compare_pre(a: &str, b: &str) -> Ordering {
        for (x, y) in a.split('.').zip(b.split('.')) {
            let order = match (x.parse::<u64>(), y.parse::<u64>()) {
                (Ok(x), Ok(y)) => x.cmp(&y),
                (Ok(_), Err(_)) => Ordering::Less,
                (Err(_), Ok(_)) => Ordering::Greater,
                (Err(_), Err(_)) => x.cmp(y),
            };
            if order != Ordering::Equal {
                return order;
            }
        }
        a.split('.').count().cmp(&b.split('.').count())
    }
    let (core_a, pre_a) = split(a);
    let (core_b, pre_b) = split(b);
    core_a.cmp(&core_b).then_with(|| match (pre_a, pre_b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => compare_pre(a, b),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An index with a stable and two nightlies, for this platform, at `base`.
    pub fn sample(base: &str) -> String {
        let key = crate::paths::platform_key();
        let file =
            |name: &str| format!(r#"{{"{key}":{{"url":"{base}/{name}","size":3,"sha256":"00"}}}}"#);
        format!(
            r#"{{"schema":1,"generated_at":"2026-12-11T18:00:00Z","repository":"rustcraft-dev/rustcraft",
            "launcher":{{"version":"0.2.0","files":{}}},
            "versions":[
              {{"version":"0.27.0-nightly.20261210","channel":"nightly","commit":"aaaaaaaaaa","built_at":"2026-12-10T03:40:00Z","protocol":{{"id":165,"hash":"0x00000000000000aa"}},"world_format":9,"files":{}}},
              {{"version":"0.26.0","channel":"stable","commit":"cccccccccc","built_at":"2026-11-01T10:00:00Z","protocol":{{"id":120,"hash":"0x00000000000000cc"}},"world_format":8,"files":{}}},
              {{"version":"0.27.0-nightly.20261211","channel":"nightly","commit":"bbbbbbbbbb","built_at":"2026-12-11T17:56:00Z","protocol":{{"id":166,"hash":"0x1b9bec6e9ab5d655"}},"world_format":9,"files":{},"future_field":true}}
            ]}}"#,
            file("launcher"),
            file("n10"),
            file("s26"),
            file("n11"),
        )
    }

    #[test]
    fn nightlies_come_before_their_release_and_after_the_last() {
        let mut versions = vec![
            "0.27.0",
            "0.27.0-nightly.20261211",
            "v0.26",
            "0.27.0-nightly.20261209",
        ];
        versions.sort_by(|a, b| compare_versions(a, b));
        assert_eq!(
            versions,
            [
                "v0.26",
                "0.27.0-nightly.20261209",
                "0.27.0-nightly.20261211",
                "0.27.0"
            ]
        );
    }

    #[test]
    fn the_index_gives_the_newest_of_each_channel_and_ignores_unknown_fields() {
        let index = Index::parse(&sample("http://x")).unwrap();
        assert_eq!(
            index.latest(Channel::Nightly).unwrap().version,
            "0.27.0-nightly.20261211"
        );
        assert_eq!(index.latest(Channel::Stable).unwrap().version, "0.26.0");
        assert_eq!(index.versions[0].day(), "2026-12-11");
    }

    #[test]
    fn a_server_is_matched_to_the_build_of_its_protocol() {
        let index = Index::parse(&sample("http://x")).unwrap();
        assert_eq!(
            index.speaking(0x1b9bec6e9ab5d655).unwrap().version,
            "0.27.0-nightly.20261211"
        );
        assert_eq!(index.speaking(0xcc).unwrap().channel, Channel::Stable);
        assert!(index.speaking(0xdead).is_none());
    }

    #[test]
    fn without_the_network_the_last_copy_is_used() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.json"), sample("http://x")).unwrap();
        let missing = dir.path().join("missing.json");
        let (index, offline) = fetch_from(missing.to_str().unwrap(), dir.path()).unwrap();
        assert!(offline);
        assert_eq!(index.versions.len(), 3);
    }
}
