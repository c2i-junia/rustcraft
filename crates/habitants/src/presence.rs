//! When the habitants are online: how many the server wants ([`population_target`]), who is
//! online at a time ([`online_now`]), for how long ([`session_at`]), and the arrivals and the
//! departures, one at a time ([`next_change`]).
//!
//! Each persona has its sessions, drawn from its schedule day after day: 20 to 120 minutes, at
//! least 20 minutes apart, sometimes with an AFK pause. They are a pure function of the persona,
//! the day and a seed: the same habitants come back at the same hours, and two calls a minute
//! apart agree.

use crate::clock::DAY;
use crate::persona::{population, Persona};
use crate::rng::{self, Rng};

/// The step at which a session may start, in seconds.
pub const STEP: u64 = 600;
/// The shortest and the longest session, in seconds.
pub const SESSION_SECS: (u64, u64) = (20 * 60, 120 * 60);
/// The chance a session starts at a step of the weight 100 (one of 10 minutes).
const START_RATE: f32 = 0.14;

/// A session of a habitant on the server, unix times in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Session {
    /// When it comes.
    pub start: u64,
    /// When it leaves.
    pub end: u64,
    /// An AFK pause in it, if any: from, to.
    pub afk: Option<(u64, u64)>,
}

impl Session {
    /// Whether it is online at `unix_time`.
    pub fn contains(&self, unix_time: u64) -> bool {
        (self.start..self.end).contains(&unix_time)
    }

    /// Whether it is AFK at `unix_time`.
    pub fn is_afk(&self, unix_time: u64) -> bool {
        self.afk
            .is_some_and(|(from, to)| (from..to).contains(&unix_time))
    }
}

/// When the days of the sessions start, in seconds after midnight UTC: 04:00 UTC, 05:00 or
/// 06:00 in Paris, the quietest hour.
pub const DAY_START: u64 = 4 * 3600;

/// The day of the sessions (from [`DAY_START`] to the next) that holds `unix_time`.
pub fn day_of(unix_time: u64) -> u64 {
    unix_time.saturating_sub(DAY_START) / DAY
}

/// The sessions of `persona` that start on the day `day` ([`day_of`]), in order: none before
/// another ended and its gap of 20 to 90 minutes passed. The last may end on the next day.
pub fn sessions_of_day(persona: &Persona, day: u64, seed: u64) -> Vec<Session> {
    // Each day is drawn alone, then loses the sessions the last one of the day before, drawn
    // alone too, overlaps: a day's last session is never later than the one drawn alone, so
    // the next day never overlaps it, and a day depends on the one before only.
    let mut sessions = raw_day(persona, day, seed);
    if let Some(before) = day
        .checked_sub(1)
        .and_then(|d| raw_day(persona, d, seed).last().copied())
    {
        sessions.retain(|s| s.start >= before.end + 20 * 60);
    }
    sessions
}

/// The sessions starting on the day `day`, as if the day before left it free.
fn raw_day(persona: &Persona, day: u64, seed: u64) -> Vec<Session> {
    let mut rng = Rng::new(rng::mix(seed, &[u64::from(persona.id), day]));
    let habits = persona.habits();
    let day_start = day * DAY + DAY_START;
    let mut busy = day_start;
    let mut out = Vec::new();
    for step in 0..DAY / STEP {
        let t = day_start + step * STEP;
        // One draw a step; the rest of a session is drawn only when one starts.
        let roll = rng.f32();
        if t + STEP <= busy {
            continue;
        }
        let weight = f32::from(persona.schedule_weight(t));
        if roll >= START_RATE * weight / 100.0 {
            continue;
        }
        let start = busy.max(t) + rng.next_u64() % STEP;
        let length_roll = (rng.f32() + rng.f32()) / 2.0;
        let afk_roll = rng.f32();
        let afk_place = rng.f32();
        let afk_minutes = rng.range_u32(habits.afk_minutes.0, habits.afk_minutes.1);
        let gap = rng.range_u32(20, 90);
        let (low, high) = SESSION_SECS;
        let length = low + ((high - low) as f32 * length_roll) as u64;
        let end = start + length;
        let afk_secs = u64::from(afk_minutes) * 60;
        let room = length.saturating_sub(afk_secs + 10 * 60);
        let afk = (afk_roll < habits.afk_chance && room > 0).then(|| {
            let from = start + 5 * 60 + (room as f32 * afk_place) as u64;
            (from, from + afk_secs)
        });
        out.push(Session { start, end, afk });
        busy = end + u64::from(gap) * 60;
    }
    out
}

/// The session of the persona `id` at `unix_time`, if it is online then.
pub fn session_at(id: u32, unix_time: u64, seed: u64) -> Option<Session> {
    let persona = crate::persona::by_id(id)?;
    session_of(persona, unix_time, seed)
}

fn session_of(persona: &Persona, unix_time: u64, seed: u64) -> Option<Session> {
    let day = day_of(unix_time);
    let found = sessions_of_day(persona, day, seed)
        .into_iter()
        .find(|s| s.contains(unix_time));
    // A session of the day before reaches at most 2 hours and 10 minutes into this one.
    let early = unix_time < day * DAY + DAY_START + SESSION_SECS.1 + STEP;
    match found {
        None if early && day > 0 => sessions_of_day(persona, day - 1, seed)
            .into_iter()
            .find(|s| s.contains(unix_time)),
        found => found,
    }
}

/// Whether the persona `id` is AFK at `unix_time` (false when it is not online).
pub fn is_afk(id: u32, unix_time: u64, seed: u64) -> bool {
    session_at(id, unix_time, seed).is_some_and(|s| s.is_afk(unix_time))
}

/// How many habitants a server with `humans` people connected wants: 7 for one person, 3 for 15,
/// none from 25, falling softly in between; 6 with nobody, so the first to come finds a lobby
/// that lives (a server that sleeps when empty may want 0 instead).
pub fn population_target(humans: usize) -> usize {
    const TARGET: [usize; 25] = [
        6, 7, 7, 7, 6, 6, 6, 5, 5, 5, 4, 4, 4, 3, 3, 3, 3, 2, 2, 2, 2, 1, 1, 1, 1,
    ];
    TARGET.get(humans).copied().unwrap_or(0)
}

/// The habitants online at `unix_time`, at most `n`, none of `excluded` (online on another
/// server, or whose name an account took): those whose session holds `unix_time`, in an order
/// that holds while their sessions last, so the same ones stay from one call to the next.
pub fn online_now(unix_time: u64, excluded: &[u32], n: usize, seed: u64) -> Vec<u32> {
    if n == 0 {
        return Vec::new();
    }
    let mut online: Vec<(u64, u32)> = population()
        .iter()
        .filter(|p| !excluded.contains(&p.id))
        .filter_map(|p| {
            let session = session_of(p, unix_time, seed)?;
            Some((rng::mix(seed, &[u64::from(p.id), session.start]), p.id))
        })
        .collect();
    online.sort_unstable();
    online.into_iter().take(n).map(|(_, id)| id).collect()
}

/// A change of the habitants online: one comes, or one leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The persona comes online.
    Join(u32),
    /// The persona leaves.
    Leave(u32),
}

/// The next change from the habitants `current` (online now) toward `target` (from
/// [`online_now`]), if it is time: one at a time, 45 to 150 s after the last one
/// (`last_change`), so they never come or leave all together. A habitant whose session ended
/// leaves first; leaving goes before coming while there are too many. The caller lets a habitant
/// in a game finish it before it leaves.
pub fn next_change(
    current: &[u32],
    target: &[u32],
    last_change: u64,
    now: u64,
    seed: u64,
) -> Option<Change> {
    let gap = 45 + rng::mix(seed, &[last_change, 0x0047_4150]) % 106;
    if now < last_change + gap {
        return None;
    }
    let mut leaving: Vec<u32> = current
        .iter()
        .copied()
        .filter(|id| !target.contains(id))
        .collect();
    leaving.sort_by_key(|id| (session_at(*id, now, seed).is_some(), *id));
    let coming = target.iter().copied().find(|id| !current.contains(id));
    let leave = leaving.first().copied().map(Change::Leave);
    let join = coming.map(Change::Join);
    if current.len() >= target.len() {
        leave.or(join)
    } else {
        join.or(leave)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{EPOCH, WEEK};

    const SEED: u64 = 99;

    #[test]
    fn the_target_falls_with_the_humans() {
        assert!((5..=8).contains(&population_target(1)));
        assert!((2..=3).contains(&population_target(15)));
        assert_eq!(population_target(25), 0);
        assert_eq!(population_target(400), 0);
        for humans in 1..40 {
            let (now, next) = (population_target(humans), population_target(humans + 1));
            assert!(next <= now && now - next <= 1, "{humans}");
        }
    }

    #[test]
    fn sessions_last_20_to_120_minutes_and_do_not_overlap() {
        for persona in &population()[..60] {
            let mut last_end = 0;
            for day in day_of(EPOCH)..day_of(EPOCH) + 14 {
                for s in sessions_of_day(persona, day, SEED) {
                    let length = s.end - s.start;
                    assert!((SESSION_SECS.0..=SESSION_SECS.1).contains(&length));
                    assert!(s.start >= last_end, "{} overlaps", persona.name);
                    if let Some((from, to)) = s.afk {
                        assert!(s.start < from && to < s.end);
                    }
                    last_end = s.end;
                }
            }
        }
    }

    #[test]
    fn enough_are_online_at_every_hour_and_they_stay() {
        let mut previous: Vec<u32> = Vec::new();
        let mut kept = 0;
        let mut compared = 0;
        let mut t = EPOCH;
        while t < EPOCH + 2 * WEEK {
            let online = online_now(t, &[], 8, SEED);
            assert_eq!(online.len(), 8, "only {} at {t}", online.len());
            if !previous.is_empty() {
                kept += online.iter().filter(|id| previous.contains(id)).count();
                compared += 8;
            }
            previous = online;
            t += 2 * STEP;
        }
        // From one 20-minute step to the next, most stay.
        assert!(kept * 100 / compared >= 60, "{kept}/{compared}");
    }

    #[test]
    fn the_same_faces_come_back_at_their_hours() {
        // Over a week, a quiet one is online more at night than in the morning.
        let quiet = population()
            .iter()
            .filter(|p| p.archetype == crate::Archetype::Quiet)
            .collect::<Vec<_>>();
        let (mut night, mut morning) = (0, 0);
        for p in &quiet {
            for day in 0..7 {
                let base = EPOCH + day * DAY;
                // 23:30 and 09:30 in Paris (UTC+1 in December).
                night += usize::from(session_of(p, base + 22 * 3600 + 1800, SEED).is_some());
                morning += usize::from(session_of(p, base + 8 * 3600 + 1800, SEED).is_some());
            }
        }
        assert!(night > morning * 2, "{night} {morning}");
    }

    #[test]
    fn excluded_ones_never_come() {
        let all = online_now(EPOCH + 20 * 3600, &[], 8, SEED);
        let without = online_now(EPOCH + 20 * 3600, &all[..2], 8, SEED);
        assert!(!without.contains(&all[0]) && !without.contains(&all[1]));
        assert_eq!(&without[..6], &all[2..]);
    }

    #[test]
    fn changes_come_one_at_a_time() {
        let now = EPOCH + 20 * 3600;
        let target = online_now(now, &[], 5, SEED);
        assert_eq!(next_change(&[], &target, now, now + 10, SEED), None);
        assert_eq!(
            next_change(&[], &target, now, now + 200, SEED),
            Some(Change::Join(target[0]))
        );
        let current = [target[0], target[1], 9999];
        assert_eq!(
            next_change(&current, &target[..2], now, now + 200, SEED),
            Some(Change::Leave(9999))
        );
        assert_eq!(next_change(&target, &target, now, now + 200, SEED), None);
    }
}
