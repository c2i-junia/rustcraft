//! The duels this client sees, and their highlights (`docs/design/combat.md`, F1 to F3), read
//! from the blows of the players on each other the server tells of (`PlayerStruck`).
//!
//! Two players who exchange blows within `DUEL_REACH` of each other, nobody else trading blows
//! with either meanwhile, are in a duel once it lasted `DUEL_SECONDS`: its bars show at the top of
//! the screen to them and to those who watch near (`ui::hud::duel_bars`), with the chain of blows
//! each one landed in a row, and the spectator camera frames them from the side
//! (`camera::staging`). It fades `FADE_SECONDS` after the last exchange. A third player who trades
//! a blow with one of them starts both clocks again: a brawl is no duel.
//!
//! The notable moments of any fight near (`Highlights`) go to a small feed
//! (`ui::hud::highlights`): a perfect parry answered by a riposte, a guard broken, a wall splat,
//! a plunge, and a ring out, a player thrown off its ground by a blow.

use bevy::prelude::*;
use shared::messages::{PlayerId, PlayerStruck};
use shared::players::melee::StruckKind;
use shared::players::Player;

use crate::camera::staging::{SpectatorCamera, WatchMode};
use crate::mob::strikes::PlayerStruckSeen;

/// How far apart, at most, the two fighters of an exchange of a duel are, in blocks.
pub const DUEL_REACH: f32 = 8.0;
/// How long two players fight alone before it is a duel, in seconds.
pub const DUEL_SECONDS: f32 = 3.0;
/// How long a duel shows after its last exchange, in seconds.
pub const FADE_SECONDS: f32 = 4.0;
/// How long after a fighter's last blow the next one still adds to its chain, in seconds.
pub const CHAIN_SECONDS: f32 = 1.5;
/// How far from a duel or a highlight a player who is not in it sees it, in blocks.
pub const SEEN_REACH: f32 = 32.0;
/// How long after a perfect parry the riposte of the one who parried makes a highlight, in
/// seconds: the riposte window of a perfect parry (`fencing::STAGGER_MS` plus its riposte),
/// rounded up.
pub const PARRY_RIPOSTE_SECONDS: f32 = 1.5;
/// How far under where it was struck a player falls, within `THROWN_SECONDS` of the blow, to be
/// rung out, in blocks.
pub const RING_OUT_DROP: f32 = 4.0;
pub const THROWN_SECONDS: f32 = 4.0;
/// The shockwave of one plunge strikes everyone around it: one highlight for all of them.
const PLUNGE_SECONDS: f32 = 0.5;

/// Whether a blow of `kind` hurt its target: what a chain counts.
pub fn hurts(kind: StruckKind) -> bool {
    kind.is_blow()
        && !matches!(
            kind,
            StruckKind::Parried | StruckKind::PerfectParry | StruckKind::ShieldDown
        )
}

/// A duel: its two fighters (the lower id first), when it started and when they last exchanged
/// a blow, in seconds of the client's clock, and the blows each one landed in a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Duel {
    pub fighters: [PlayerId; 2],
    pub since: f32,
    pub last: f32,
    chains: [u32; 2],
    last_blows: [f32; 2],
}

impl Duel {
    fn new(fighters: [PlayerId; 2], now: f32) -> Self {
        Self {
            fighters,
            since: now,
            last: now,
            chains: [0; 2],
            last_blows: [f32::NEG_INFINITY; 2],
        }
    }

    /// Whether it is a duel now: fought alone long enough, and not faded.
    pub fn shown(&self, now: f32) -> bool {
        now - self.since >= DUEL_SECONDS && !self.faded(now)
    }

    fn faded(&self, now: f32) -> bool {
        now - self.last >= FADE_SECONDS
    }

    pub fn has(&self, player: PlayerId) -> bool {
        self.fighters.contains(&player)
    }

    /// The blows the fighter `side` (0 or 1) landed in a row, its last within `CHAIN_SECONDS`.
    pub fn chain(&self, side: usize, now: f32) -> u32 {
        if now - self.last_blows[side] <= CHAIN_SECONDS {
            self.chains[side]
        } else {
            0
        }
    }

    /// A blow of `striker` on the other: a blow that hurt adds to its chain and ends the
    /// other's; a blow a guard stopped, and a throw teched, end its chain.
    fn blow(&mut self, striker: PlayerId, kind: StruckKind, now: f32) {
        let side = usize::from(self.fighters[1] == striker);
        if hurts(kind) {
            if now - self.last_blows[side] > CHAIN_SECONDS {
                self.chains[side] = 0;
            }
            self.chains[side] += 1;
            self.last_blows[side] = now;
            self.chains[1 - side] = 0;
        } else if matches!(
            kind,
            StruckKind::Parried
                | StruckKind::PerfectParry
                | StruckKind::ShieldDown
                | StruckKind::Tech
        ) {
            self.chains[side] = 0;
        }
    }
}

/// The fights this client sees, duels or not yet.
#[derive(Resource, Debug, Default)]
pub struct Duels {
    pub fights: Vec<Duel>,
}

impl Duels {
    /// A blow of a player on another `apart` blocks from it, at `now`. Too far apart, it is no
    /// exchange of a duel; the clock of every other fight of either fighter starts again, as
    /// they are no longer alone in it.
    pub fn exchange(&mut self, blow: &PlayerStruck, apart: f32, now: f32) {
        if blow.striker == blow.target || apart > DUEL_REACH {
            return;
        }
        let fighters = if blow.striker < blow.target {
            [blow.striker, blow.target]
        } else {
            [blow.target, blow.striker]
        };
        self.fights.retain(|fight| !fight.faded(now));
        for fight in &mut self.fights {
            let shares = fight.has(blow.striker) || fight.has(blow.target);
            if shares && fight.fighters != fighters {
                fight.since = now;
            }
        }
        let fight = match self.fights.iter_mut().find(|f| f.fighters == fighters) {
            Some(fight) => fight,
            None => {
                self.fights.push(Duel::new(fighters, now));
                self.fights.last_mut().expect("pushed")
            }
        };
        fight.last = now;
        fight.blow(blow.striker, blow.kind, now);
    }

    /// The duel of `player`, if it is in one now.
    pub fn of(&self, player: PlayerId, now: f32) -> Option<&Duel> {
        self.fights
            .iter()
            .find(|fight| fight.has(player) && fight.shown(now))
    }

    /// The duel a player sees: its own, else that of the player its camera follows, else the
    /// nearest whose fighters `at` gives within `SEEN_REACH` of `eye`.
    pub fn seen(
        &self,
        me: Option<PlayerId>,
        followed: Option<PlayerId>,
        eye: Vec3,
        at: impl Fn(PlayerId) -> Option<Vec3>,
        now: f32,
    ) -> Option<&Duel> {
        if let Some(duel) = me.and_then(|me| self.of(me, now)) {
            return Some(duel);
        }
        if let Some(duel) = followed.and_then(|followed| self.of(followed, now)) {
            return Some(duel);
        }
        self.fights
            .iter()
            .filter(|fight| fight.shown(now))
            .filter_map(|fight| {
                let [a, b] = fight.fighters.map(&at);
                let middle = (a? + b?) / 2.0;
                Some((fight, middle.distance(eye)))
            })
            .filter(|&(_, distance)| distance <= SEEN_REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(fight, _)| fight)
    }
}

/// What a highlight shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HighlightKind {
    /// `by` parried a blow of `on` perfectly, then struck its riposte.
    ParryRiposte,
    /// `by` broke the guard of `on`.
    GuardBroken,
    /// `by` threw `on` into a wall.
    Splat,
    /// `by` landed a plunge, `on` among those it struck.
    Plunge,
    /// `by` threw `on` off the ground it stood on.
    RingOut,
}

impl HighlightKind {
    /// The key of its word in the language files.
    pub fn key(self) -> &'static str {
        match self {
            Self::ParryRiposte => "highlight.parry_riposte",
            Self::GuardBroken => "highlight.guard_broken",
            Self::Splat => "highlight.splat",
            Self::Plunge => "highlight.plunge",
            Self::RingOut => "highlight.ring_out",
        }
    }
}

/// A notable moment of a fight: what, by whom, on whom, and where.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct Highlight {
    pub kind: HighlightKind,
    pub by: PlayerId,
    pub on: PlayerId,
    pub at: Vec3,
}

/// A blow that may throw its target off its ground: by whom, on whom, the height the target was
/// at and when.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Throw {
    by: PlayerId,
    on: PlayerId,
    y: f32,
    at: f32,
}

/// What the highlights wait for: the perfect parries not answered yet (who parried, whom, when),
/// the last plunges, and the blows whose throw may still ring out their target.
#[derive(Resource, Debug, Default)]
pub struct Highlights {
    parries: Vec<(PlayerId, PlayerId, f32)>,
    plunges: Vec<(PlayerId, f32)>,
    throws: Vec<Throw>,
}

impl Highlights {
    /// A blow told by the server, its target `y` high: the highlight it makes, if any.
    pub fn blow(&mut self, blow: &PlayerStruck, y: f32, now: f32) -> Option<Highlight> {
        self.parries
            .retain(|&(.., at)| now - at <= PARRY_RIPOSTE_SECONDS);
        self.plunges.retain(|&(_, at)| now - at <= PLUNGE_SECONDS);
        self.throws.retain(|throw| now - throw.at <= THROWN_SECONDS);
        let highlight = |kind| {
            Some(Highlight {
                kind,
                by: blow.striker,
                on: blow.target,
                at: blow.at,
            })
        };
        if blow.kind == StruckKind::Kill {
            self.throws.retain(|throw| throw.on != blow.target);
        } else if hurts(blow.kind) || blow.kind == StruckKind::Splat {
            self.throws.retain(|throw| throw.on != blow.target);
            self.throws.push(Throw {
                by: blow.striker,
                on: blow.target,
                y,
                at: now,
            });
        }
        match blow.kind {
            StruckKind::PerfectParry => {
                self.parries.push((blow.target, blow.striker, now));
                None
            }
            StruckKind::Riposte => {
                let answered = self
                    .parries
                    .iter()
                    .position(|&(parrier, foe, _)| parrier == blow.striker && foe == blow.target)?;
                self.parries.remove(answered);
                highlight(HighlightKind::ParryRiposte)
            }
            StruckKind::GuardBroken => highlight(HighlightKind::GuardBroken),
            StruckKind::Splat => highlight(HighlightKind::Splat),
            StruckKind::Plunge => {
                if self.plunges.iter().any(|&(by, _)| by == blow.striker) {
                    return None;
                }
                self.plunges.push((blow.striker, now));
                highlight(HighlightKind::Plunge)
            }
            _ => None,
        }
    }

    /// Where the player `on` is now (the middle of its body): its ring out, if a blow threw it
    /// `RING_OUT_DROP` under where it was struck.
    pub fn fall(&mut self, on: PlayerId, at: Vec3, now: f32) -> Option<Highlight> {
        let index = self.throws.iter().position(|throw| {
            throw.on == on && now - throw.at <= THROWN_SECONDS && at.y < throw.y - RING_OUT_DROP
        })?;
        let throw = self.throws.remove(index);
        Some(Highlight {
            kind: HighlightKind::RingOut,
            by: throw.by,
            on,
            at,
        })
    }

    /// Whether a player may yet be rung out.
    fn watches(&self, on: PlayerId) -> bool {
        self.throws.iter().any(|throw| throw.on == on)
    }
}

/// Forgets the fights of an earlier session.
pub fn forget_duels(mut duels: ResMut<Duels>, mut highlights: ResMut<Highlights>) {
    *duels = Duels::default();
    *highlights = Highlights::default();
}

/// Reads the blows of the players on each other into the fights and their highlights, and
/// watches the players thrown for a ring out.
pub fn see_duels(
    time: Res<Time>,
    mut struck: MessageReader<PlayerStruckSeen>,
    players: Query<(&Player, &Transform)>,
    mut duels: ResMut<Duels>,
    mut highlights: ResMut<Highlights>,
    mut seen: MessageWriter<Highlight>,
) {
    let now = time.elapsed_secs();
    let at = |id: PlayerId| {
        players
            .iter()
            .find(|(player, _)| player.id == id)
            .map(|(_, transform)| transform.translation)
    };
    for PlayerStruckSeen(blow) in struck.read() {
        if let (Some(striker), Some(target)) = (at(blow.striker), at(blow.target)) {
            duels.exchange(blow, striker.distance(target), now);
        }
        let y = at(blow.target).map_or(blow.at.y, |target| target.y);
        if let Some(highlight) = highlights.blow(blow, y, now) {
            seen.write(highlight);
        }
    }
    for (player, transform) in &players {
        if !highlights.watches(player.id) {
            continue;
        }
        if let Some(highlight) = highlights.fall(player.id, transform.translation, now) {
            seen.write(highlight);
        }
    }
}

/// The player its spectator camera follows, if any.
pub fn followed(camera: Option<&SpectatorCamera>) -> Option<PlayerId> {
    camera.and_then(|camera| match camera.mode {
        WatchMode::Follow(id) => Some(id),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blow(striker: PlayerId, target: PlayerId, kind: StruckKind) -> PlayerStruck {
        PlayerStruck {
            striker,
            target,
            kind,
            at: Vec3::new(0.0, 65.0, 0.0),
        }
    }

    /// Alice (1) and Bob (2) trade a blow each half second from `from` for `seconds`.
    fn trade(duels: &mut Duels, from: f32, seconds: f32) {
        let mut t = from;
        while t <= from + seconds {
            duels.exchange(&blow(1, 2, StruckKind::Plain), 3.0, t);
            duels.exchange(&blow(2, 1, StruckKind::Plain), 3.0, t + 0.25);
            t += 0.5;
        }
    }

    #[test]
    fn two_players_fighting_alone_for_three_seconds_are_a_duel_until_four_seconds_of_peace() {
        let mut duels = Duels::default();
        duels.exchange(&blow(1, 2, StruckKind::Plain), 3.0, 10.0);
        assert!(duels.of(1, 10.0).is_none());
        trade(&mut duels, 10.5, 2.0);
        assert!(duels.of(1, 12.9).is_none(), "not three seconds yet");
        let duel = duels.of(2, 13.0).expect("a duel");
        assert_eq!(duel.fighters, [1, 2]);
        // The last exchange at 12.75: it shows until 16.75
        assert!(duels.of(1, 16.7).is_some());
        assert!(duels.of(1, 16.8).is_none());
        // A new fight starts from nothing
        duels.exchange(&blow(1, 2, StruckKind::Plain), 3.0, 20.0);
        assert!(duels.of(1, 21.0).is_none());
    }

    #[test]
    fn blows_from_afar_are_no_duel_and_a_third_player_makes_a_brawl() {
        let mut duels = Duels::default();
        for i in 0..10 {
            duels.exchange(&blow(1, 2, StruckKind::Plain), 12.0, i as f32 * 0.5);
        }
        assert!(duels.fights.is_empty(), "too far apart");
        trade(&mut duels, 0.0, 2.0);
        // Carol (3) hits Bob in the middle of it: both clocks start again
        duels.exchange(&blow(3, 2, StruckKind::Plain), 2.0, 2.5);
        trade(&mut duels, 3.0, 2.0);
        assert!(duels.of(1, 5.0).is_none());
        assert!(duels.of(3, 5.0).is_none());
        // Once Carol keeps out of it, three seconds of Alice and Bob alone make it a duel
        assert!(duels.of(1, 5.5).is_some());
    }

    #[test]
    fn a_chain_counts_the_blows_landed_in_a_row_and_ends_at_the_others_or_a_guard() {
        let mut duels = Duels::default();
        let at = |duels: &mut Duels, striker, kind, t| {
            let target = 3 - striker;
            duels.exchange(&blow(striker, target, kind), 2.0, t);
        };
        at(&mut duels, 1, StruckKind::Plain, 0.0);
        at(&mut duels, 1, StruckKind::Plain, 0.6);
        at(&mut duels, 1, StruckKind::Finisher, 1.2);
        let duel = duels.fights[0];
        assert_eq!((duel.chain(0, 1.3), duel.chain(1, 1.3)), (3, 0));
        // It fades with time
        assert_eq!(duel.chain(0, 2.8), 0);
        // Bob lands one: Alice's ends
        at(&mut duels, 2, StruckKind::Riposte, 1.5);
        let duel = duels.fights[0];
        assert_eq!((duel.chain(0, 1.6), duel.chain(1, 1.6)), (0, 1));
        // A blow of Bob stopped by the guard ends his
        at(&mut duels, 2, StruckKind::Parried, 2.0);
        assert_eq!(duels.fights[0].chain(1, 2.1), 0);
        // A splat neither adds nor ends
        at(&mut duels, 1, StruckKind::Plain, 2.2);
        at(&mut duels, 1, StruckKind::Splat, 2.4);
        assert_eq!(duels.fights[0].chain(0, 2.5), 1);
        // A blow after a pause starts a new chain
        at(&mut duels, 1, StruckKind::Plain, 4.5);
        assert_eq!(duels.fights[0].chain(0, 4.5), 1);
    }

    #[test]
    fn a_player_sees_its_duel_else_the_one_it_follows_else_the_nearest() {
        let mut duels = Duels::default();
        trade(&mut duels, 0.0, 3.0);
        for t in [0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0] {
            duels.exchange(&blow(5, 6, StruckKind::Plain), 2.0, t);
        }
        let place = |id: PlayerId| {
            Some(match id {
                1 | 2 => Vec3::new(0.0, 65.0, 0.0),
                _ => Vec3::new(20.0, 65.0, 0.0),
            })
        };
        let seen = |me, followed, eye| {
            duels
                .seen(me, followed, eye, place, 3.2)
                .map(|duel| duel.fighters)
        };
        assert_eq!(seen(Some(6), None, Vec3::ZERO), Some([5, 6]));
        assert_eq!(seen(Some(9), Some(2), Vec3::ZERO), Some([1, 2]));
        assert_eq!(
            seen(Some(9), None, Vec3::new(18.0, 65.0, 0.0)),
            Some([5, 6])
        );
        assert_eq!(seen(Some(9), None, Vec3::new(2.0, 65.0, 0.0)), Some([1, 2]));
        assert_eq!(seen(Some(9), None, Vec3::new(200.0, 65.0, 0.0)), None);
    }

    #[test]
    fn a_perfect_parry_answered_by_a_riposte_is_a_highlight_once() {
        let mut highlights = Highlights::default();
        // Bob (2) parries Alice (1) perfectly
        assert_eq!(
            highlights.blow(&blow(1, 2, StruckKind::PerfectParry), 65.0, 0.0),
            None
        );
        let riposte = highlights.blow(&blow(2, 1, StruckKind::Riposte), 65.0, 0.8);
        assert_eq!(
            riposte.map(|h| (h.kind, h.by, h.on)),
            Some((HighlightKind::ParryRiposte, 2, 1))
        );
        // A second riposte in the window is no new highlight
        assert_eq!(
            highlights.blow(&blow(2, 1, StruckKind::Riposte), 65.0, 1.0),
            None
        );
        // Too late after the parry
        highlights.blow(&blow(1, 2, StruckKind::PerfectParry), 65.0, 5.0);
        assert_eq!(
            highlights.blow(&blow(2, 1, StruckKind::Riposte), 65.0, 6.6),
            None
        );
    }

    #[test]
    fn a_broken_guard_a_splat_and_one_plunge_for_all_it_strikes_are_highlights() {
        let mut highlights = Highlights::default();
        let kind = |h: Option<Highlight>| h.map(|h| h.kind);
        assert_eq!(
            kind(highlights.blow(&blow(1, 2, StruckKind::GuardBroken), 65.0, 0.0)),
            Some(HighlightKind::GuardBroken)
        );
        assert_eq!(
            kind(highlights.blow(&blow(1, 2, StruckKind::Splat), 65.0, 0.5)),
            Some(HighlightKind::Splat)
        );
        assert_eq!(
            kind(highlights.blow(&blow(1, 2, StruckKind::Plunge), 65.0, 1.0)),
            Some(HighlightKind::Plunge)
        );
        assert_eq!(
            highlights.blow(&blow(1, 3, StruckKind::Plunge), 65.0, 1.05),
            None
        );
        assert_eq!(
            highlights.blow(&blow(1, 2, StruckKind::Plain), 65.0, 1.2),
            None
        );
    }

    #[test]
    fn a_player_thrown_off_its_ground_by_a_blow_is_rung_out() {
        let mut highlights = Highlights::default();
        highlights.blow(&blow(1, 2, StruckKind::Finisher), 65.0, 0.0);
        let fall = |h: &mut Highlights, y, t| h.fall(2, Vec3::new(0.0, y, 0.0), t);
        assert_eq!(fall(&mut highlights, 66.0, 0.3), None, "thrown up");
        assert_eq!(fall(&mut highlights, 62.0, 0.8), None, "not far enough");
        let out = fall(&mut highlights, 60.5, 1.2).expect("rung out");
        assert_eq!((out.kind, out.by, out.on), (HighlightKind::RingOut, 1, 2));
        assert_eq!(fall(&mut highlights, 50.0, 1.5), None, "once");
        // Too long after the blow, or killed by it, is no ring out
        highlights.blow(&blow(1, 2, StruckKind::Plain), 65.0, 10.0);
        assert_eq!(fall(&mut highlights, 50.0, 14.5), None);
        highlights.blow(&blow(1, 2, StruckKind::Plain), 65.0, 20.0);
        highlights.blow(&blow(1, 2, StruckKind::Kill), 65.0, 20.5);
        assert_eq!(fall(&mut highlights, 50.0, 21.0), None);
        // A blow stopped by a guard throws no one off
        highlights.blow(&blow(1, 2, StruckKind::Parried), 65.0, 30.0);
        assert_eq!(fall(&mut highlights, 50.0, 30.5), None);
    }
}
