//! What the round shows and tells, as Hypixel's Bed Wars: the labels over the generators, the
//! forges and the keepers, the forge's iron and gold shared between the teammates on its pad,
//! the bed lost and broken, the deaths in their own words, the kill counts, the line pointing to
//! the nearest teammate, the end's titles and fanfares, and the sounds and lines played a few
//! ticks apart (`Cue`), which go on after the round's last tick.
//!
//! What leaves the mod is bounded (128 messages a tick, `docs/MODS.md`): the labels are set on
//! their own tick of each second (`LABEL_TICK`), the tracker on another (`TRACK_TICK`), the
//! forges' and the keepers' only when they change, and the end's lines one tick apart.

use common::presentation::{
    self, arrow, bob, forge_label, shares, top_killers, Cause, Counter, Death, Note, FINAL_TAG,
};
use common::{Resource, TeamScore, TEAMS, TICKS_PER_SECOND};
use rustcraft_minigame_kit::{Ctx, Host};
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::scenery::{self, Label};
use serde::{Deserialize, Serialize};

use crate::{arr, far, lang, vec3, BedWars};

/// The tick of each second the labels are set on, and the one the tracker is: away from the
/// tick of the upkeep (0), where the kit sends its bar and its panels.
const LABEL_TICK: u64 = 10;
const TRACK_TICK: u64 = 15;
/// How often the forge's pickups are shared, in ticks.
const SHARE_EVERY: u64 = 2;
/// How far an archer is looked for, when no enemy struck from near.
const BOW_REACH: f32 = 48.0;
/// How near an enemy struck with its hand rather than with a bow.
const MELEE_REACH: f32 = 4.5;
/// The labels of the generators of diamonds and of crystals.
const GENERATORS: [&str; 5] = ["gen.d0", "gen.d1", "gen.d2", "gen.d3", "gen.c"];

/// What the labels of the round show now, so that a label is set again only when it changed.
/// Not saved: after a reload of the mod (whose labels and marks the server took away), all are
/// set again.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shown {
    /// The level of each team's forge on its label.
    forges: Vec<Option<u8>>,
    /// Whether the keepers are named and marked.
    keepers: bool,
}

/// What a cue does when its tick comes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum Play {
    Sound {
        sound: String,
        volume: f32,
        pitch: f32,
    },
    Title {
        title: (String, Vec<String>),
        subtitle: (String, Vec<String>),
    },
    Tell {
        key: String,
        args: Vec<String>,
    },
}

/// A sound, a title or a line for `player` at the tick `at`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Cue {
    at: u64,
    player: PlayerId,
    play: Play,
}

fn owned(key: &str, args: &[&str]) -> (String, Vec<String>) {
    (
        key.to_string(),
        args.iter().map(|a| a.to_string()).collect(),
    )
}

fn text((key, args): &(String, Vec<String>)) -> LangText {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    lang(key, &args)
}

impl BedWars {
    /// Plays `notes` to `player` from the tick `from`.
    fn sequence(&mut self, player: PlayerId, from: u64, notes: &[Note]) {
        for note in notes {
            self.cues.push(Cue {
                at: from + note.delay,
                player,
                play: Play::Sound {
                    sound: note.sound.to_string(),
                    volume: note.volume,
                    pitch: note.pitch,
                },
            });
        }
    }

    fn cue(&mut self, at: u64, player: PlayerId, play: Play) {
        self.cues.push(Cue { at, player, play });
    }

    /// The start of the round told: each fighter's team and goal as a title on the next tick, the
    /// rules in the chat on the one after. The start's own tick is full already (the trip home,
    /// the kit's intro, bar, panel and shot of each player): sixteen players would go past the
    /// quota of a tick.
    pub(crate) fn greet(&mut self, ctx: &mut Ctx, now: u64) {
        let rules = match self.mode.duel() {
            true => "bedwars.chat.duel",
            false => "bedwars.chat.teams",
        };
        for index in 0..self.fighters.len() {
            let (player, team) = (self.fighters[index].player, self.fighters[index].team);
            let title = Play::Title {
                title: owned("bedwars.you", &[TEAMS[team].name]),
                subtitle: owned("bedwars.protect", &[]),
            };
            self.cue(now + 1, player, title);
        }
        for player in ctx.connected() {
            let tell = Play::Tell {
                key: rules.to_string(),
                args: Vec::new(),
            };
            self.cue(now + 2, player, tell);
        }
    }

    /// The cues whose tick came, played: each tick, in and out of a round.
    pub(crate) fn play_cues(&mut self, host: &mut dyn Host, now: u64) {
        if self.cues.iter().all(|cue| cue.at > now) {
            return;
        }
        let (due, later): (Vec<Cue>, Vec<Cue>) = self.cues.drain(..).partition(|cue| cue.at <= now);
        self.cues = later;
        let connected = host.connected();
        for cue in due {
            if !connected.contains(&cue.player) {
                continue;
            }
            match &cue.play {
                Play::Sound {
                    sound,
                    volume,
                    pitch,
                } => host.play_sound_for(cue.player, sound, *volume, *pitch),
                Play::Title { title, subtitle } => {
                    host.show_title_lang(cue.player, &text(title), &text(subtitle))
                }
                Play::Tell { key, args } => {
                    host.tell_lang(cue.player, &text(&(key.clone(), args.clone())))
                }
            }
        }
    }

    /// A line of the action bar for the fighter `index`, which the tracker leaves a few
    /// seconds.
    pub(crate) fn bar(&mut self, host: &mut dyn Host, index: usize, now: u64, line: &LangText) {
        self.fighters[index].quiet_until = now + presentation::BAR_QUIET_TICKS;
        host.action_bar_lang(self.fighters[index].player, line);
    }

    /// [`BedWars::bar`] for `player`, a fighter or not.
    pub(crate) fn bar_for(&mut self, ctx: &mut Ctx, player: PlayerId, line: &LangText) {
        match self.index_of(player) {
            Some(index) => {
                let now = ctx.now();
                self.bar(ctx.host, index, now, line)
            }
            None => ctx.host.action_bar_lang(player, line),
        }
    }

    /// What the round shows on its own ticks: the shares of the forges, the labels, the
    /// tracker.
    pub(crate) fn present(&mut self, ctx: &mut Ctx, elapsed: u64) {
        let now = ctx.now();
        if elapsed.is_multiple_of(SHARE_EVERY) {
            self.share(ctx);
        }
        match elapsed % TICKS_PER_SECOND {
            LABEL_TICK => self.labels(elapsed),
            TRACK_TICK => self.track(ctx, now),
            _ => {}
        }
    }

    /// The forge's iron and gold picked up by a fighter on its pad: a copy to each teammate on
    /// it too (within `SHARE_REACH` of the pad), as Hypixel's.
    fn share(&mut self, ctx: &mut Ctx) {
        let resources = [Resource::Iron, Resource::Gold];
        for t in 0..self.sides.len() {
            let pad = self.base(t).forge();
            let mut on: Vec<usize> = Vec::new();
            for index in 0..self.fighters.len() {
                if self.fighters[index].team != t {
                    continue;
                }
                let near = self.fighting(ctx, index)
                    && Self::feet(ctx.host, self.fighters[index].player)
                        .is_some_and(|at| far(at, pad) <= presentation::SHARE_REACH);
                if near {
                    on.push(index);
                } else {
                    self.fighters[index].seen = None;
                }
            }
            if on.is_empty() {
                continue;
            }
            let counts: Vec<[u32; 2]> = on
                .iter()
                .map(|&i| {
                    let player = self.fighters[i].player;
                    resources.map(|r| ctx.host.count_item(player, item(r.item())))
                })
                .collect();
            let mut given = vec![[0u32; 2]; on.len()];
            for (k, resource) in resources.into_iter().enumerate() {
                let gains: Vec<u32> = on
                    .iter()
                    .zip(&counts)
                    .map(|(&i, count)| {
                        self.fighters[i]
                            .seen
                            .map_or(0, |seen| count[k].saturating_sub(seen[k]))
                    })
                    .collect();
                for (j, copies) in shares(&gains).into_iter().enumerate() {
                    if copies > 0 {
                        let player = self.fighters[on[j]].player;
                        ctx.host.give_item(player, item(resource.item()), copies);
                        given[j][k] = copies;
                    }
                }
            }
            for (j, &i) in on.iter().enumerate() {
                self.fighters[i].seen = Some([0, 1].map(|k| counts[j][k] + given[j][k]));
            }
        }
    }

    /// What the fighter `index` holds of iron and gold now, as the shares count it: after its
    /// resources changed otherwise (a loot), so that they are not shared.
    pub(crate) fn recount(&mut self, host: &dyn Host, index: usize) {
        if self.fighters[index].seen.is_some() {
            let player = self.fighters[index].player;
            self.fighters[index].seen = Some(
                [Resource::Iron, Resource::Gold].map(|r| host.count_item(player, item(r.item()))),
            );
        }
    }

    /// Over each generator of diamonds and of crystals, its tier and the seconds to its next
    /// drop, bobbing as a block turning; over each forge, its level and what it drops; over each
    /// keeper, his name and the click that opens his shop.
    fn labels(&mut self, elapsed: u64) {
        let secs = elapsed / TICKS_PER_SECOND;
        let (diamond_tier, crystal_tier) = common::tiers(secs);
        let gens = [
            (
                "bedwars.label.diamond",
                [0x7FE8FF, 0xB8F4FF],
                diamond_tier,
                common::DIAMOND_TICKS[diamond_tier],
            ),
            (
                "bedwars.label.crystal",
                [0x7BFF9E, 0xC2FFD2],
                crystal_tier,
                common::CRYSTAL_TICKS[crystal_tier],
            ),
        ];
        let drops = self.map().diamond_drops();
        for (k, id) in GENERATORS.iter().enumerate() {
            let (title, colours, tier, every) = gens[usize::from(k == 4)];
            let at = if k == 4 {
                self.map().crystal_drop()
            } else {
                drops[k]
            };
            let left = (every - elapsed % every)
                .div_ceil(TICKS_PER_SECOND)
                .to_string();
            let label = Label {
                pos: vec3([at[0], at[1] + bob(secs), at[2]]),
                text: lang(title, &[common::roman(tier as u32 + 1)]),
                color: colours[(secs % 2) as usize],
                size: 0.45,
                max_distance: 48.0,
                subtitle: Some(lang("bedwars.label.next", &[&left])),
            };
            scenery::set_label(id, Some(&label));
        }
        self.shown.forges.resize(self.sides.len(), None);
        for t in 0..self.sides.len() {
            let level = self.sides[t].upgrades.forge;
            if self.shown.forges[t] == Some(level) {
                continue;
            }
            self.shown.forges[t] = Some(level);
            let (title, tier, drops) = forge_label(level);
            let at = self.base(t).forge();
            let label = Label {
                pos: vec3([at[0], at[1] + 2.3, at[2]]),
                text: lang(title, &[tier]),
                color: TEAMS[t].colour,
                size: 0.35,
                max_distance: 24.0,
                subtitle: Some(lang(drops, &[])),
            };
            scenery::set_label(&format!("forge{t}"), Some(&label));
        }
        if !self.shown.keepers {
            self.shown.keepers = true;
            for t in 0..self.sides.len() {
                for counter in Counter::ALL {
                    self.name_keeper(t, counter);
                }
            }
        }
    }

    /// Whether the keepers were named: a keeper who comes back is named at once, else with
    /// the others.
    pub(crate) fn shown_keepers(&self) -> bool {
        self.shown.keepers
    }

    /// The name over the keeper `counter` of base `t` and the mark on him.
    pub(crate) fn name_keeper(&self, t: usize, counter: Counter) {
        let base = self.base(t);
        let (feet, id) = match counter {
            Counter::Items => (base.shop_feet(), format!("npc.i{t}")),
            Counter::Upgrades => (base.upgrades_feet(), format!("npc.u{t}")),
        };
        let label = Label {
            // over the roof of his stall
            pos: vec3([feet[0], feet[1] + 4.1, feet[2]]),
            text: lang(counter.name(), &[]),
            color: counter.colour(),
            size: 0.4,
            max_distance: 32.0,
            subtitle: Some(lang("bedwars.npc.hint", &[])),
        };
        scenery::set_label(&id, Some(&label));
        if let Some(mob) = self.keeper(t, counter) {
            scenery::set_mob_interactable(
                crate::mob_id(mob),
                Some(&lang(counter.prompt(), &[])),
                counter.colour(),
            );
        }
    }

    /// Takes the labels of the round away.
    pub(crate) fn unlabel(&mut self) {
        for id in GENERATORS {
            scenery::set_label(id, None);
        }
        let teams = self.sides.len().max(self.shown.forges.len());
        for t in 0..teams {
            for id in [
                format!("forge{t}"),
                format!("npc.i{t}"),
                format!("npc.u{t}"),
            ] {
                scenery::set_label(&id, None);
            }
        }
        self.shown = Shown::default();
    }

    /// The nearest teammate in play, its distance and the way to it, in the action bar of each
    /// fighter who has one, unless another line shows there.
    fn track(&mut self, ctx: &mut Ctx, now: u64) {
        let at: Vec<Option<[f32; 3]>> = (0..self.fighters.len())
            .map(|i| {
                self.fighting(ctx, i)
                    .then(|| Self::feet(ctx.host, self.fighters[i].player))
                    .flatten()
            })
            .collect();
        for index in 0..self.fighters.len() {
            let Some(from) = at[index] else {
                continue;
            };
            if self.fighters[index].quiet_until > now {
                continue;
            }
            let team = self.fighters[index].team;
            let mate = (0..self.fighters.len())
                .filter(|&j| j != index && self.fighters[j].team == team)
                .filter_map(|j| at[j].map(|to| (j, to, far(from, to))))
                .min_by(|a, b| a.2.total_cmp(&b.2));
            let Some((j, to, distance)) = mate else {
                continue;
            };
            let player = self.fighters[index].player;
            let look = ctx.host.look(player).map(arr).unwrap_or([0.0, 0.0, -1.0]);
            let line = lang(
                "bedwars.track",
                &[
                    &ctx.name(self.fighters[j].player),
                    &(distance.round() as u32).to_string(),
                    arrow(look, from, to),
                ],
            );
            ctx.host.action_bar_lang(player, &line);
        }
    }

    /// The striker of a blow the fighter `index`, at `at`, took: the nearest enemy in reach of
    /// a hand, else an enemy holding a bow within a bow's reach (the nearest), else the nearest
    /// enemy within `HIT_REACH`.
    pub(crate) fn striker(&self, ctx: &Ctx, index: usize, at: [f32; 3]) -> Option<(usize, Cause)> {
        let team = self.fighters[index].team;
        let foes: Vec<(usize, f32)> = (0..self.fighters.len())
            .filter(|&i| self.fighters[i].team != team && self.fighting(ctx, i))
            .filter_map(|i| {
                let p = ctx.host.position(self.fighters[i].player).map(arr)?;
                Some((i, far(p, at)))
            })
            .collect();
        let nearest = |reach: f32, bow: bool| {
            foes.iter()
                .filter(|&&(i, d)| {
                    d <= reach
                        && (!bow || players::held(self.fighters[i].player) == Some(item("bow")))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|&(i, _)| i)
        };
        if let Some(i) = nearest(MELEE_REACH, false) {
            return Some((i, Cause::Melee));
        }
        if let Some(i) = nearest(BOW_REACH, true) {
            return Some((i, Cause::Bow));
        }
        nearest(crate::HIT_REACH, false).map(|i| (i, Cause::Melee))
    }

    /// The bed of team `t` was broken by the fighter `by` (none at the hour the beds go): its
    /// team sees BED DESTROYED and hears it, its breaker a fanfare, everyone reads it.
    pub(crate) fn bed_feedback(&mut self, ctx: &mut Ctx, t: usize, by: Option<usize>) {
        let team = TEAMS[t].name;
        client::play_sound(
            "weather/thunder_near1",
            vec3(self.base(t).bed_centre()),
            1.0,
        );
        let Some(i) = by else {
            // the hour of the beds: its own title and thunder tell it to all
            return;
        };
        let now = ctx.now();
        let breaker_player = self.fighters[i].player;
        let breaker = ctx.name(breaker_player);
        let told = lang("bedwars.chat.bed", &[team, &breaker]);
        for player in ctx.connected() {
            if self.team_of(player) == Some(t) {
                ctx.host.show_title_lang(
                    player,
                    &lang("bedwars.bed.yours", &[]),
                    &lang("bedwars.bed.yours.by", &[&breaker]),
                );
                self.sequence(player, now, &presentation::BED_LOST);
            } else if player != breaker_player {
                ctx.host
                    .play_sound_for(player, "weather/thunder_far1", 0.6, 1.0);
            }
            ctx.host.tell_lang(player, &told);
        }
        ctx.host.show_title_lang(
            breaker_player,
            &lang("", &[]),
            &lang("bedwars.bed.broke", &[team]),
        );
        self.sequence(breaker_player, now, &presentation::BED_BROKEN);
    }

    /// The line of a death in everyone's chat, in one of the wordings of its cause, its tail
    /// a FINAL KILL when it was the last; the killer's kills counted in its action bar.
    pub(crate) fn death_feedback(
        &mut self,
        ctx: &mut Ctx,
        index: usize,
        killer: Option<usize>,
        fell: bool,
        last: bool,
    ) {
        let now = ctx.now();
        let player = self.fighters[index].player;
        let cause = killer.map(|_| self.fighters[index].cause);
        let death = Death::of(cause, fell);
        let seed = now ^ player.rotate_left(17);
        let victim = ctx.name(player);
        let by = killer
            .map(|k| ctx.name(self.fighters[k].player))
            .unwrap_or_default();
        let tail = if last { FINAL_TAG } else { "" };
        let told = lang(&death.key(seed), &[&victim, &by, tail]);
        for viewer in ctx.connected() {
            ctx.host.tell_lang(viewer, &told);
        }
        if let Some(k) = killer {
            let f = &self.fighters[k];
            let line = if last {
                lang("bedwars.final_count", &[&f.finals.to_string()])
            } else {
                lang("bedwars.kill_count", &[&f.kills.to_string()])
            };
            self.bar(ctx.host, k, now, &line);
        }
    }

    /// A team is out: everyone reads it, and hears it.
    pub(crate) fn team_out(&mut self, ctx: &mut Ctx, t: usize) {
        let out = lang("bedwars.chat.team_out", &[TEAMS[t].name]);
        for player in ctx.connected() {
            ctx.host.tell_lang(player, &out);
            ctx.host.play_sound_for(player, "ui/boss_bar", 0.7, 0.6);
        }
    }

    /// The round is over: VICTORY to the winners and its fanfare and fireworks, GAME OVER to
    /// the others, then the summary of the round in the chat, a line a tick so that the
    /// messages of a tick stay in their bounds.
    pub(crate) fn celebrate(&mut self, ctx: &mut Ctx) {
        if self.sides.is_empty() {
            return;
        }
        let scores: Vec<TeamScore> = (0..self.sides.len())
            .map(|t| TeamScore {
                standing: self.standing(ctx, t) > 0,
                out_order: self.sides[t].out_order,
                bed: self.sides[t].bed,
                finals: self
                    .fighters
                    .iter()
                    .filter(|f| f.team == t)
                    .map(|f| f.finals)
                    .sum(),
            })
            .collect();
        let places = common::placements(&scores);
        let firsts: Vec<usize> = (0..places.len()).filter(|&t| places[t] == 1).collect();
        let winner = (firsts.len() == 1).then(|| firsts[0]);
        let first = TEAMS[firsts.first().copied().unwrap_or(0)].name;
        // a tick after the round's last, with the kit's results
        let start = ctx.now() + 2;
        let fighters: Vec<(PlayerId, usize)> =
            self.fighters.iter().map(|f| (f.player, f.team)).collect();
        let watchers = ctx.connected();
        for &player in &watchers {
            let team = fighters.iter().find(|f| f.0 == player).map(|f| f.1);
            let won = winner.is_some() && team == winner;
            let (title, subtitle) = match (won, winner) {
                (true, _) => ("bedwars.end.victory", "bedwars.end.victory.sub"),
                (false, Some(_)) => ("bedwars.end.over", "bedwars.end.over.sub"),
                (false, None) => ("bedwars.end.over", "bedwars.end.draw.sub"),
            };
            self.cue(
                start,
                player,
                Play::Title {
                    title: owned(title, &[]),
                    subtitle: owned(subtitle, &[first]),
                },
            );
            if won {
                self.sequence(player, start, &presentation::VICTORY);
            } else {
                self.sequence(player, start, &presentation::DEFEAT);
            }
        }
        // the summary: the winners, the three best killers
        let mut lines = vec![owned("bedwars.end.rule", &[])];
        if let Some(w) = winner {
            let names: Vec<String> = self
                .fighters
                .iter()
                .filter(|f| f.team == w)
                .map(|f| ctx.name(f.player))
                .collect();
            lines.push(owned(
                "bedwars.end.winner",
                &[TEAMS[w].name, &names.join(", ")],
            ));
        }
        let kills: Vec<(u32, u32)> = self.fighters.iter().map(|f| (f.kills, f.finals)).collect();
        for (rank, i) in top_killers(&kills).into_iter().enumerate() {
            let f = &self.fighters[i];
            let count = (f.kills + f.finals).to_string();
            let key = format!("bedwars.end.killer{}", rank + 1);
            lines.push(owned(&key, &[&ctx.name(f.player), &count]));
        }
        lines.push(owned("bedwars.end.rule", &[]));
        for (k, (key, args)) in lines.into_iter().enumerate() {
            for &player in &watchers {
                self.cue(
                    start + 3 + k as u64,
                    player,
                    Play::Tell {
                        key: key.clone(),
                        args: args.clone(),
                    },
                );
            }
        }
    }
}
