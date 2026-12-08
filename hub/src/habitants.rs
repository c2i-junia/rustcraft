//! The habitants of the official network (`docs/HABITANTS.md`, `crates/habitants`): players of
//! the network's servers that have no account. The hub keeps their names from the accounts
//! (`accounts`), answers a friend request to one as one to a player that never answers
//! (`friends`), and holds which habitants each server says it runs ([`Habitants`]), for the
//! policy it gives the servers (`network::habitants`) and for the web admin.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use rustcraft_habitants::{population, Persona};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

/// How long the habitants a server reported are kept without a new report: the servers report
/// every 30 seconds (`server/src/mods/network.rs`).
pub const REPORT_TTL: Duration = Duration::from_secs(90);

/// The account id a habitant shows where a player shows its account's: in a friend request it
/// was sent. Drawn from the hub's secret, so that it looks as any other and cannot be told from
/// the persona's id alone.
pub fn account_of(secret: &[u8], persona: u32) -> Uuid {
    let mut hash = Sha256::new();
    hash.update(b"rustcraft habitant account\0");
    hash.update(secret);
    hash.update(persona.to_le_bytes());
    let digest = hash.finalize();
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest[..16]);
    uuid::Builder::from_random_bytes(bytes).into_uuid()
}

/// The persona whose [`account_of`] is `account`, if any.
pub fn persona_of(secret: &[u8], account: Uuid) -> Option<&'static Persona> {
    population()
        .iter()
        .find(|persona| account_of(secret, persona.id) == account)
}

/// A habitant a server runs, as it reported it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    pub persona: u32,
    /// When a server first reported it, of the reports without a gap since.
    pub since: OffsetDateTime,
}

/// What one server reported last.
#[derive(Debug)]
struct Report {
    habitants: Vec<Running>,
    at: Instant,
}

/// Which habitants each server of the network runs, by realm, as they reported it: in memory,
/// a report forgotten after [`REPORT_TTL`] (a server that stopped reports no more).
#[derive(Debug, Default)]
pub struct Habitants {
    reports: Mutex<HashMap<Uuid, Report>>,
}

impl Habitants {
    fn reports(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, Report>> {
        self.reports
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Keeps `personas` as those the realm `realm` runs now, the unknown ids and the repeated
    /// ones left out. A habitant it ran already keeps its `since`.
    pub fn report(&self, realm: Uuid, personas: &[u32], now: Instant, at: OffsetDateTime) {
        let mut reports = self.reports();
        reports.retain(|_, report| now.duration_since(report.at) < REPORT_TTL);
        let before = reports.remove(&realm).map(|report| report.habitants);
        let mut habitants: Vec<Running> = Vec::with_capacity(personas.len());
        for &persona in personas {
            if rustcraft_habitants::by_id(persona).is_none()
                || habitants.iter().any(|running| running.persona == persona)
            {
                continue;
            }
            let since = before
                .iter()
                .flatten()
                .find(|running| running.persona == persona)
                .map_or(at, |running| running.since);
            habitants.push(Running { persona, since });
        }
        if !habitants.is_empty() {
            reports.insert(realm, Report { habitants, at: now });
        }
    }

    /// Forgets the habitants of `realm`, which stopped.
    pub fn forget(&self, realm: Uuid) {
        self.reports().remove(&realm);
    }

    /// The habitants each realm runs now, by realm.
    pub fn running(&self, now: Instant) -> HashMap<Uuid, Vec<Running>> {
        self.reports()
            .iter()
            .filter(|(_, report)| now.duration_since(report.at) < REPORT_TTL)
            .map(|(realm, report)| (*realm, report.habitants.clone()))
            .collect()
    }

    /// The personas run by another realm than `realm`, now.
    pub fn elsewhere(&self, realm: Uuid, now: Instant) -> Vec<u32> {
        let mut ids: Vec<u32> = self
            .running(now)
            .into_iter()
            .filter(|(other, _)| *other != realm)
            .flat_map(|(_, habitants)| habitants.into_iter().map(|running| running.persona))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// How many habitants each realm runs now.
    pub fn counts(&self, now: Instant) -> HashMap<Uuid, u32> {
        self.running(now)
            .into_iter()
            .map(|(realm, habitants)| (realm, u32::try_from(habitants.len()).unwrap_or(u32::MAX)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_habitant_account_is_stable_and_looks_as_any_other() {
        let id = population()[0].id;
        let account = account_of(b"secret", id);
        assert_eq!(account, account_of(b"secret", id));
        assert_ne!(account, account_of(b"other secret", id));
        assert_eq!(account.get_version_num(), 4);
        assert_eq!(persona_of(b"secret", account).map(|p| p.id), Some(id));
        assert!(persona_of(b"other secret", account).is_none());
        assert!(persona_of(b"secret", Uuid::new_v4()).is_none());
    }

    #[test]
    fn reports_keep_their_since_and_expire() {
        let habitants = Habitants::default();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let t0 = Instant::now();
        let at0 = OffsetDateTime::UNIX_EPOCH;
        let at1 = at0 + time::Duration::minutes(1);
        habitants.report(a, &[0, 1, 1, 99_999], t0, at0);
        habitants.report(b, &[2], t0, at0);
        habitants.report(a, &[1, 3], t0 + Duration::from_secs(30), at1);
        let running = habitants.running(t0 + Duration::from_secs(30));
        assert_eq!(
            running[&a],
            [
                Running {
                    persona: 1,
                    since: at0
                },
                Running {
                    persona: 3,
                    since: at1
                }
            ]
        );
        assert_eq!(habitants.elsewhere(b, t0), [1, 3]);
        assert_eq!(habitants.elsewhere(a, t0), [2]);
        assert_eq!(habitants.counts(t0)[&a], 2);
        // b reported nothing for longer than the ttl
        let late = t0 + REPORT_TTL + Duration::from_secs(1);
        assert!(!habitants.running(late).contains_key(&b));
        assert!(habitants.running(late).contains_key(&a));
        habitants.forget(a);
        assert_eq!(habitants.running(t0).keys().collect::<Vec<_>>(), [&b]);
        // a report of none forgets the realm
        habitants.report(b, &[], t0, at0);
        assert!(habitants.running(t0).is_empty());
    }
}
