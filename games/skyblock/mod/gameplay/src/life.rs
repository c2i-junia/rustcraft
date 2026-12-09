//! The life of a round of Skyblock: the challenges of the islands, the sky's orders and the
//! events of the timeline (`common::challenges`, `common::timeline`).
//!
//! - A challenge is done once per team: a delivery at the merchant (`/buy <id>`, its offer in
//!   the first tab of the shop), a milestone by itself, looked at each second. Its points go to
//!   the island, its reward to the player who did it (to the team's first player for a
//!   milestone); the team hears it, sees it in a title, and is told when a tier opens.
//! - An order is posted to every island at its time of the timeline: the first team to deliver
//!   it at its own merchant takes its points and its reward, the second half the points; it
//!   closes after the second or when its time runs out.
//! - The Starfall drops stars on every island, the travelling merchant opens a tab of rare wares
//!   in every shop, the Fertile winds blow on every island as their second level.

use common::challenges::{self, Challenge, Done, Goal, Progress};
use common::timeline::{self, Event, Moment, LAST_ORDER, STARS, STAR_TICKS};
use common::{TEAMS, TICKS_PER_SECOND};
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{item, lang, vec3, Skyblock};

/// The order open: its slot in the round, its id, the second of the round it closes at, and
/// the teams that delivered it, the first first.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct OpenOrder {
    pub slot: u8,
    pub id: u8,
    pub closes: u64,
    pub takers: Vec<usize>,
}

impl OpenOrder {
    pub fn order(&self) -> &'static timeline::Order {
        timeline::order(self.id).expect("an order of the list")
    }
}

/// How far around an island's top its animals are counted.
const ANIMALS_RADIUS: f32 = 16.0;
/// How high over an island the stars start their fall.
const STAR_HEIGHT: f32 = 12.0;

impl Skyblock {
    /// The players of the team `t`.
    pub(crate) fn team_players(&self, t: usize) -> Vec<PlayerId> {
        self.islanders
            .iter()
            .filter(|f| f.team == t)
            .map(|f| f.player)
            .collect()
    }

    /// `text` in the chat of everyone connected.
    fn tell_everyone(ctx: &mut Ctx, text: &LangText) {
        for player in ctx.connected() {
            ctx.host.tell_lang(player, text);
        }
    }

    /// A title, its subtitle and a sound for everyone connected.
    fn announce(ctx: &mut Ctx, title: &LangText, sub: &LangText, sound: &str) {
        for player in ctx.connected() {
            ctx.host.show_title_lang(player, title, sub);
            ctx.host.play_sound_for(player, sound, 1.0, 1.0);
        }
    }

    /// The second of the round now, and whether this tick starts it.
    fn second(elapsed: u64) -> (u64, bool) {
        (
            elapsed / TICKS_PER_SECOND,
            elapsed.is_multiple_of(TICKS_PER_SECOND),
        )
    }

    /// Each tick of the round: the moments of the timeline that come, the order that closes, the
    /// stars that fall; once a second, the milestones.
    pub(crate) fn live(&mut self, ctx: &mut Ctx, elapsed: u64) {
        let (secs, new_second) = Self::second(elapsed);
        if new_second {
            while let Some(&moment) = self.timeline.get(self.fired) {
                if moment.at > secs {
                    break;
                }
                self.fired += 1;
                self.begin(ctx, moment);
            }
            self.events_end(ctx, secs);
            self.close_order(ctx, secs, false);
            self.milestones(ctx);
        }
        if self.is_on(Event::Starfall, secs) && elapsed.is_multiple_of(STAR_TICKS) {
            self.stars();
        }
    }

    /// Whether `event` is on at the second `secs`.
    pub(crate) fn is_on(&self, event: Event, secs: u64) -> bool {
        self.timeline.iter().any(|m| m.event == event && m.on(secs))
    }

    /// A moment of the timeline comes.
    fn begin(&mut self, ctx: &mut Ctx, moment: Moment) {
        match moment.event {
            Event::Order(slot) => {
                // the one before closes, if still open
                self.close_order(ctx, moment.at, true);
                let id = self.orders[slot as usize];
                let open = OpenOrder {
                    slot,
                    id,
                    closes: moment.end(),
                    takers: Vec::new(),
                };
                let order = open.order();
                let points = timeline::order_points(slot).to_string();
                let title = match slot {
                    LAST_ORDER => "skyblock.title.last_order",
                    _ => "skyblock.title.order",
                };
                Self::announce(
                    ctx,
                    &lang(title, &[]),
                    &lang(&order.key(), &[]),
                    "ui/boss_bar",
                );
                Self::tell_everyone(ctx, &lang("skyblock.chat.order", &[&order.key(), &points]));
                self.order = Some(open);
            }
            Event::Starfall => Self::announce(
                ctx,
                &lang("skyblock.title.starfall", &[]),
                &lang("skyblock.title.starfall.sub", &[]),
                "player/orb1",
            ),
            Event::Merchant => {
                self.traveller = true;
                Self::announce(
                    ctx,
                    &lang("skyblock.title.merchant", &[]),
                    &lang("skyblock.title.merchant.sub", &[]),
                    "ui/trade_open",
                );
            }
            Event::Winds => Self::announce(
                ctx,
                &lang("skyblock.title.winds", &[]),
                &lang("skyblock.title.winds.sub", &[]),
                "player/gust_bellows",
            ),
        }
        self.refresh_shops(ctx);
    }

    /// The events that end at the second `secs`: told in the chat.
    fn events_end(&mut self, ctx: &mut Ctx, secs: u64) {
        let ended: Vec<Event> = self
            .timeline
            .iter()
            .filter(|m| !matches!(m.event, Event::Order(_)) && m.end() == secs)
            .map(|m| m.event)
            .collect();
        for event in ended {
            let key = match event {
                Event::Starfall => "skyblock.chat.starfall_over",
                Event::Merchant => {
                    self.traveller = false;
                    self.refresh_shops(ctx);
                    "skyblock.chat.merchant_gone"
                }
                _ => "skyblock.chat.winds_over",
            };
            Self::tell_everyone(ctx, &lang(key, &[]));
        }
    }

    /// The order closes when its time ran out at the second `secs`, or `now`; the chat is told
    /// when nobody, or only one, took it.
    fn close_order(&mut self, ctx: &mut Ctx, secs: u64, now: bool) {
        let Some(open) = &self.order else {
            return;
        };
        if !now && secs < open.closes {
            return;
        }
        if open.takers.len() < 2.min(self.sides.len()) {
            let key = open.order().key();
            Self::tell_everyone(ctx, &lang("skyblock.chat.order_over", &[&key]));
        }
        self.order = None;
        self.refresh_shops(ctx);
    }

    /// The order delivered by the islander `index` at its merchant: its points to the island,
    /// the first its reward too; told to everyone.
    pub(crate) fn deliver_order(&mut self, ctx: &mut Ctx, index: usize, id: u8) -> bool {
        let team = self.islanders[index].team;
        let player = self.islanders[index].player;
        let Some(open) = self.order.as_mut().filter(|o| o.id == id) else {
            return false;
        };
        if open.takers.contains(&team) {
            return false;
        }
        let order = open.order();
        let held = item(order.item);
        if players::count_item(player, held) < order.count {
            return false;
        }
        players::take_item(player, held, order.count);
        open.takers.push(team);
        let first = open.takers.len() == 1;
        let full = timeline::order_points(open.slot);
        let points = if first { full } else { full / 2 };
        let side = &mut self.sides[team];
        side.points += points;
        side.orders += 1;
        if first {
            let (reward, count) = order.reward;
            ctx.host.give_item(player, item(reward), count);
        }
        let key = if first {
            "skyblock.chat.order_first"
        } else {
            "skyblock.chat.order_second"
        };
        let told = lang(key, &[TEAMS[team].name, &order.key(), &points.to_string()]);
        Self::tell_everyone(ctx, &told);
        let title = lang("skyblock.title.order_taken", &[&points.to_string()]);
        for p in self.team_players(team) {
            ctx.host
                .show_title_lang(p, &title, &lang(&order.key(), &[]));
            ctx.host.play_sound_for(p, "ui/victory", 1.0, 1.0);
        }
        let done = self
            .order
            .as_ref()
            .is_some_and(|o| o.takers.len() >= 2.min(self.sides.len()));
        if done {
            self.order = None;
        }
        self.refresh_shops(ctx);
        true
    }

    /// The challenge `c` delivered by the islander `index`: refused when its tier is closed, it
    /// was done, or the items are not there.
    pub(crate) fn deliver_challenge(&mut self, ctx: &mut Ctx, index: usize, c: &Challenge) -> bool {
        let team = self.islanders[index].team;
        let player = self.islanders[index].player;
        let done = self.sides[team].done;
        let Goal::Deliver(name, count) = c.goal else {
            return false;
        };
        if !done.is_open(c.tier) || done.has(c) {
            return false;
        }
        let held = item(name);
        if players::count_item(player, held) < count {
            return false;
        }
        players::take_item(player, held, count);
        self.complete(ctx, team, c, Some(index));
        true
    }

    /// The challenge `c` done by the team `t` (by its islander `by`, for a delivery): its points,
    /// its reward, the team told, and the tier it opens.
    fn complete(&mut self, ctx: &mut Ctx, t: usize, c: &Challenge, by: Option<usize>) {
        let before = self.sides[t].done.open_tiers();
        let side = &mut self.sides[t];
        side.done.add(c);
        side.points += c.points();
        let after = side.done.open_tiers();
        let players = self.team_players(t);
        let receiver = by
            .map(|i| self.islanders[i].player)
            .or_else(|| players.iter().copied().find(|&p| ctx.is_alive(p)));
        if let Some(player) = receiver {
            let (reward, count) = c.reward;
            ctx.host.give_item(player, item(reward), count);
        }
        let points = c.points().to_string();
        let told = lang("skyblock.chat.challenge", &[&c.key(), &points]);
        let title = lang("skyblock.title.challenge", &[]);
        let sub = lang(&c.key(), &[]);
        for &p in &players {
            ctx.host.tell_lang(p, &told);
            ctx.host.show_title_lang(p, &title, &sub);
            ctx.host.play_sound_for(p, "ui/achievement", 1.0, 1.0);
        }
        if after > before {
            let tier = challenges::Tier::ALL[after - 1];
            let opened = lang("skyblock.chat.tier_open", &[tier.key()]);
            for &p in &players {
                ctx.host.tell_lang(p, &opened);
            }
        }
        if c.tier == challenges::Tier::Master {
            let told = lang("skyblock.chat.master", &[TEAMS[t].name, &c.key()]);
            Self::tell_everyone(ctx, &told);
        }
        self.refresh_shops(ctx);
    }

    /// The milestones each island reached, in the tiers open to it: done, until none is left.
    fn milestones(&mut self, ctx: &mut Ctx) {
        let kinds = [mob("cow"), mob("chicken"), mob("sheep")];
        for t in 0..self.sides.len() {
            let top = vec3(common::island_of(t).top());
            self.sides[t].animals = kinds
                .iter()
                .map(|&kind| rustcraft_modapi::mobs::count(kind, top, ANIMALS_RADIUS))
                .sum();
            loop {
                let side = &self.sides[t];
                let progress = Progress {
                    level: common::level(side.points).0,
                    forge: side.upgrades.forge,
                    expansion: side.upgrades.expansion,
                    animals: side.animals,
                    placed: &side.placed_goals,
                };
                let done: Done = side.done;
                let reached = challenges::CHALLENGES
                    .iter()
                    .find(|c| done.is_open(c.tier) && !done.has(c) && c.goal.reached(&progress));
                match reached {
                    Some(c) => self.complete(ctx, t, c, None),
                    None => break,
                }
            }
        }
    }

    /// A star falls on each island: an item of `common::timeline::STARS` dropped over a cell of
    /// its top.
    fn stars(&mut self) {
        for t in 0..self.sides.len() {
            let island = common::island_of(t);
            let (a, b) = loop {
                let a = self.draw.below(11) as i32 - 5;
                let b = self.draw.below(11) as i32 - 5;
                let [x, z] = island.at(a, b);
                if island.holds(x, z) {
                    break (x, z);
                }
            };
            let (name, count, _) = STARS[timeline::star(self.draw.below(1000))];
            let at = [a as f32 + 0.5, common::FEET_Y + STAR_HEIGHT, b as f32 + 0.5];
            world::drop_item(item(name), count, vec3(at));
        }
    }

    /// The shop of every islander as it is now, sent to those whose screen is open.
    pub(crate) fn refresh_shops(&self, ctx: &mut Ctx) {
        for index in 0..self.islanders.len() {
            let player = self.islanders[index].player;
            if ctx.is_bot(player) {
                continue;
            }
            let shop = self.shop(index, false);
            ctx.host.set_shop(player, Some(&shop));
        }
    }

    /// The order open, as the side panel and the bar show it: the key of its name, its seconds
    /// left, the name of the team that took it first; none when none is.
    pub(crate) fn order_shown(&self, secs: u64) -> Option<(String, u64, Option<&'static str>)> {
        let open = self.order.as_ref()?;
        let first = open.takers.first().map(|&t| TEAMS[t].name);
        Some((open.order().key(), open.closes.saturating_sub(secs), first))
    }

    /// The challenges the team `t` did, for its stats.
    pub(crate) fn challenges_done(&self, t: usize) -> u32 {
        self.sides[t].done.count()
    }
}
