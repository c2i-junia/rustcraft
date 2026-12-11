//! The spells as the server makes them happen (`shared::players::spells`): a cast comes with an
//! input of its caster, which the simulation validated and paid for; the server tells the
//! clients near it (`SpellSeen`), and makes the spell happen in the world by the shared timeline
//! (`travel_ms`): a firebolt bursts when it gets there, a meteor three seconds later, a bulwark
//! rises layer after layer, the rime freezes in a wave. The clients show each moment as the
//! server tells it (`SpellImpact`).
//!
//! What a spell raises (`conjured`) lasts a while, then goes back to what it stood in for.

mod bodies;
mod conjured;
mod effects;

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_renet::RenetServer;
use rand::Rng;
use shared::messages::{PlayerId, ServerToClientMessage, SPELL_SEEN};
use shared::players::spells::{
    is_staff, travel_ms, Casting, Glyph, Impact, Ritual, Spell, SpellImpact, SpellSeen,
};
use shared::world::WorldRules;

use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;

pub(crate) use bodies::hurt_mob;
pub use conjured::without_conjured;

/// How long a tick lasts, in ms.
const TICK_MS: u64 = 1000 / shared::TICKS_PER_SECOND;
/// How long a wizard stands in a thunderstorm tracing, its staff raised, to learn the storm.
const STORM_LEARNING_MS: u32 = 4000;

/// The spells of the world: those cast and waiting to happen, what they raised, and what the
/// clients are to be told.
#[derive(Default)]
pub struct Spells {
    /// The casts of the inputs of the tick, which `spells_system` takes.
    pub cast: Vec<Casting>,
    /// The glyphs learned in the tick, which each learner is told of.
    pub learned: Vec<(PlayerId, Glyph)>,
    /// The ms of spells since the server started, counted by the tick.
    now_ms: u64,
    /// What is to happen, and when (`now_ms`).
    pending: Vec<(u64, effects::Effect)>,
    /// The blocks the spells raised (`conjured`).
    conjured: conjured::Conjured,
    /// The updrafts that lift the mobs in them: base, height, end.
    lifts: Vec<(Vec3, f32, u64)>,
    /// How long each wizard has traced under a thunderstorm.
    storm_watch: HashMap<PlayerId, u32>,
    /// What the clients near are to be told: the casts, the moments, the lightning.
    seen: Vec<SpellSeen>,
    impacts: Vec<SpellImpact>,
    strikes: Vec<IVec3>,
    /// The rituals of the sky cast in the tick, which `broadcast_spells_system` makes happen:
    /// they change the weather and the time of the world.
    skies: Vec<Ritual>,
}

impl Spells {
    fn after(&mut self, ms: u32, effect: effects::Effect) {
        self.pending.push((self.now_ms + ms as u64, effect));
    }

    fn impact(&mut self, impact: Impact, at: Vec3, power: f32, rng: &mut impl Rng) {
        self.impacts.push(SpellImpact {
            impact,
            at,
            power,
            seed: rng.gen(),
        });
    }

    /// What `cell` is saved as, if a spell raised the block in it: what it stands in for.
    pub fn saved_as(&self, cell: IVec3) -> Option<Option<shared::world::BlockData>> {
        self.conjured.saved_as(cell)
    }
}

/// Makes the spells of the tick happen: takes the casts of the inputs, tells the clients, and
/// lets each spell strike when its time comes; holds and frees the hexed mobs; lifts the mobs in
/// the updrafts; lets what the spells raised go when it is time; teaches the storm to those who
/// trace under one.
pub fn spells_system(mut world_map: ResMut<ServerWorldMap>, rules: Option<Res<WorldRules>>) {
    let rules = crate::world::rules::rules_of(rules.as_deref());
    tick(&mut world_map, &rules);
}

/// One tick of `spells_system`.
pub fn tick(map: &mut ServerWorldMap, rules: &WorldRules) {
    let mut rng = rand::thread_rng();
    map.spells.now_ms += TICK_MS;
    let casts = std::mem::take(&mut map.spells.cast);
    for casting in casts {
        begin(map, casting, &mut rng);
    }
    let now = map.spells.now_ms;
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut map.spells.pending)
        .into_iter()
        .partition(|(at, _)| *at <= now);
    map.spells.pending = later;
    for (_, effect) in due {
        effects::strike(map, rules, effect, &mut rng);
    }
    bodies::tick_hexes(map, &mut rng);
    lift_mobs(map);
    conjured::expire(map, &mut rng);
    learn_storms(map, &mut rng);
}

/// A spell cast: the clients are told, and what it does is set for its time.
fn begin(map: &mut ServerWorldMap, casting: Casting, rng: &mut impl Rng) {
    // a bolt stops at the first creature in its way
    let flies = matches!(
        (casting.spell, casting.grand),
        (Spell::Spark, _)
            | (Spell::Glyph(Glyph::Fire), false)
            | (Spell::Glyph(Glyph::Frost | Glyph::Bloom), _)
    );
    let to = if flies {
        bodies::first_in_the_way(map, casting.caster, casting.from, casting.target)
            .unwrap_or(casting.target)
    } else {
        casting.target
    };
    let seed = rng.gen();
    map.spells.seen.push(SpellSeen {
        caster: casting.caster,
        spell: casting.spell,
        grand: casting.grand,
        power: casting.power,
        from: casting.from,
        to,
        seed,
        ritual: casting.ritual,
    });
    if let Some((ritual, _)) = casting.ritual {
        perform(map, casting, ritual);
        return;
    }
    let ms = travel_ms(casting.spell, casting.grand, casting.from.distance(to));
    effects::schedule(map, casting, to, ms, rng);
}

/// How long after its cast the ritual of the shadow step takes its caster home, in ms: the
/// circle flares first.
const HOME_MS: u32 = 1500;

/// A ritual cast in a circle of rune stones: the beacon rises (its column raised with the cast,
/// `simulate_spells`), the caster goes home, the sky changes (`broadcast_spells_system`).
fn perform(map: &mut ServerWorldMap, casting: Casting, ritual: Ritual) {
    match ritual {
        Ritual::Beacon => {
            if let Some(column) = casting.raised {
                let end = map.spells.now_ms + column.left_ms as u64;
                map.spells.lifts.push((column.base, column.height, end));
            }
        }
        Ritual::Home => map.spells.after(
            HOME_MS,
            effects::Effect::Home {
                caster: casting.caster,
            },
        ),
        Ritual::StormCall | Ritual::Dawn => map.spells.skies.push(ritual),
    }
}

/// The mobs in an updraft rise, as the players do (`ether::levitate`).
fn lift_mobs(map: &mut ServerWorldMap) {
    let now = map.spells.now_ms;
    map.spells.lifts.retain(|(_, _, end)| *end > now);
    if map.spells.lifts.is_empty() {
        return;
    }
    let lifts = map.spells.lifts.clone();
    for (id, mob) in map.mobs.iter_mut() {
        if mob.kind.is_projectile() || mob.kind.is_boss() || mob.pinned {
            continue;
        }
        let feet = mob.position - Vec3::Y * (mob.height / 2.0);
        let lifted = lifts.iter().any(|(base, height, _)| {
            let across = (feet.x - base.x).powi(2) + (feet.z - base.z).powi(2);
            let up = feet.y - base.y;
            across <= 2.2 * 2.2 && up > -0.5 && up < *height
        });
        if lifted {
            mob.velocity.y = mob.velocity.y.max(7.0);
            mob.on_ground = false;
            map.changed_mobs.insert(*id);
        }
    }
}

/// A wizard who traces, its staff raised, under a thunderstorm for `STORM_LEARNING_MS` learns
/// the storm, struck by a lightning that spares it.
fn learn_storms(map: &mut ServerWorldMap, rng: &mut impl Rng) {
    let mut learned = Vec::new();
    for player in map.players.values_mut() {
        let raised = player.in_storm
            && player.spellbook.tracing
            && !player.spellbook.known.contains(Glyph::Storm)
            && player
                .inventory
                .in_hand(player.hotbar_slot)
                .is_some_and(|held| is_staff(held.item));
        let watch = map.spells.storm_watch.entry(player.id).or_default();
        if !raised {
            *watch = 0;
            continue;
        }
        *watch += TICK_MS as u32;
        if *watch >= STORM_LEARNING_MS {
            *watch = 0;
            player.spellbook.known.insert(Glyph::Storm);
            learned.push((player.id, player.position));
        }
    }
    for (id, at) in learned {
        map.spells.learned.push((id, Glyph::Storm));
        map.spells.strikes.push(at.floor().as_ivec3() - IVec3::Y);
        map.spells
            .impact(Impact::Lightning { greatest: false }, at, 1.0, rng);
    }
    let players = &map.players;
    map.spells
        .storm_watch
        .retain(|id, _| players.contains_key(id));
}

/// Tells the clients near each spell of it, and each learner of its glyph; makes the rituals of
/// the sky happen, and tells every player of the weather and the time they set.
pub fn broadcast_spells_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
    (weather, time, lobby): (
        Option<ResMut<crate::world::weather::ServerWeather>>,
        Option<ResMut<crate::init::ServerTime>>,
        Option<Res<crate::init::ServerLobby>>,
    ),
) {
    let map = &mut *world_map;
    let skies = std::mem::take(&mut map.spells.skies);
    if let (false, Some(mut weather), Some(mut time), Some(lobby)) =
        (skies.is_empty(), weather, time, lobby)
    {
        let mut rng = rand::thread_rng();
        for ritual in skies {
            let (kind, day) = match ritual {
                Ritual::StormCall => (shared::world::WeatherKind::Thunder, false),
                _ => (shared::world::WeatherKind::Clear, true),
            };
            weather.set(kind, &mut rng);
            crate::world::weather::send_to_players(
                &mut server,
                &lobby,
                ServerToClientMessage::WeatherSet(kind),
            );
            if day {
                time.0 = crate::network::commands::next_tick_at(
                    time.0,
                    crate::network::commands::TimeOfDay::Day,
                );
                if map.day_frozen_at.is_some() {
                    map.day_frozen_at = Some(time.0);
                }
                crate::world::weather::send_to_players(
                    &mut server,
                    &lobby,
                    ServerToClientMessage::TimeSet(time.0),
                );
            }
        }
    }
    let spells = &mut map.spells;
    if spells.seen.is_empty()
        && spells.impacts.is_empty()
        && spells.strikes.is_empty()
        && spells.learned.is_empty()
    {
        return;
    }
    let near = |at: Vec3| {
        map.players
            .values()
            .filter(move |player| player.position.distance(at) <= SPELL_SEEN)
            .map(|player| player.id)
    };
    for seen in spells.seen.drain(..) {
        let message = ServerToClientMessage::SpellCast(seen);
        for id in near(seen.from) {
            server.send_game_message(id, message.clone());
        }
    }
    for impact in spells.impacts.drain(..) {
        let message = ServerToClientMessage::SpellImpact(impact);
        for id in near(impact.at) {
            server.send_game_message(id, message.clone());
        }
    }
    let mut rng = rand::thread_rng();
    for at in spells.strikes.drain(..) {
        let message = ServerToClientMessage::LightningStrike {
            at,
            seed: rng.gen(),
        };
        for id in near(at.as_vec3()) {
            server.send_game_message(id, message.clone());
        }
    }
    for (id, glyph) in spells.learned.drain(..) {
        server.send_game_message(id, ServerToClientMessage::GlyphLearned(glyph));
    }
}

#[cfg(test)]
mod tests;
