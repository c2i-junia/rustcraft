//! The wares of Hypixel's Bed Wars added after the first ones (`common::items`): their right
//! clicks (the Dream Defender called, the bed bug thrown, the magic milk drunk, the compact tower
//! raised), the magic milk's spare of the traps, the Dragon Buff bought, and the quick buy each
//! player edits for the round, in the shop or with `/qb`. What the mobs do is in `mobs`, the
//! dragons in `dragons`; what the round remembers of all of it is [`Extras`].

use common::items::{
    self, Click, Flyer, Quick, BED_BUG, BUG_FLIGHT_TICKS, BUG_SPEED, COMPACT_TOWER,
    DEFENDERS_PER_TEAM, DEFENDER_HEIGHT, DEFENDER_KIND, DEFENDER_SECS, DREAM_DEFENDER, EDIT_CARD,
    MAGIC_MILK, MILK_TICKS, SLOT_CARDS,
};
use common::{Flight, Ware, QUICK, TEAMS, TICKS_PER_SECOND};
use rustcraft_minigame_kit::{Ctx, Host};
use rustcraft_modapi::client::ShopOffer;
use rustcraft_modapi::prelude::*;

use crate::{arr, kept, lang, vec3, BedWars, Tower, EYES, PLAYER_HEIGHT};

/// The mobs the round called, flying bugs, the magic milk drunk, the quick buys edited: kept
/// for the round, cleared before the next.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Extras {
    /// The Dream Defenders, the bed bugs and the dragons.
    pub creatures: Vec<Creature>,
    /// The bed bugs thrown, still flying.
    pub bugs: Vec<BugFlight>,
    /// Until when each player who drank a magic milk is spared by the enemy traps.
    pub milk: Vec<(PlayerId, u64)>,
    /// The quick buys changed, by player.
    pub quick: Vec<(PlayerId, Quick)>,
    /// The players editing theirs in the shop, each with the ware it picked to put in a slot.
    pub editing: Vec<(PlayerId, Option<Ware>)>,
    /// Whether the dragons of the sudden death came.
    pub dragons_came: bool,
    /// The number of the next label of a Dream Defender.
    pub labels: u32,
}

/// What a mob of the round is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Called {
    Defender,
    Bug,
    Dragon,
}

/// A mob of the round: its kind, its id, its team, its home (a defender's: the middle of its body
/// on its team's spawn), when it goes (0: never), what a dragon remembers of its flight, and the
/// id of a defender's label.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Creature {
    pub called: Called,
    pub mob: (u64, u64),
    pub team: usize,
    pub home: [f32; 3],
    pub until: u64,
    pub flyer: Flyer,
    pub label: Option<String>,
}

/// A bed bug flying, thrown by `owner` of `team`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct BugFlight {
    pub owner: PlayerId,
    pub team: usize,
    pub flight: Flight,
    pub ticks: u32,
}

/// The items whose right clicks `use_ware` takes.
pub(crate) const USED: [&str; 4] = [DREAM_DEFENDER, BED_BUG, MAGIC_MILK, COMPACT_TOWER];

impl Extras {
    /// Whether `player` drank a magic milk that still spares it the traps at `now`.
    pub fn immune_to_traps(&self, player: PlayerId, now: u64) -> bool {
        self.milk
            .iter()
            .any(|&(p, until)| p == player && now < until)
    }

    /// Whether `player` edits its quick buy, and the ware it picked.
    pub fn editing(&self, player: PlayerId) -> Option<Option<Ware>> {
        self.editing
            .iter()
            .find(|(p, _)| *p == player)
            .map(|&(_, ware)| ware)
    }

    /// The quick buy of `player`.
    pub fn quick(&self, player: PlayerId) -> Quick {
        self.quick
            .iter()
            .find(|(p, _)| *p == player)
            .map_or(QUICK, |&(_, quick)| quick)
    }

    /// Puts `ware` in the slot `slot` of the quick buy of `player`.
    pub fn set_quick(&mut self, player: PlayerId, slot: usize, ware: Ware) {
        let mut quick = self.quick(player);
        quick[slot] = ware;
        self.quick.retain(|(p, _)| *p != player);
        self.quick.push((player, quick));
    }

    /// `player` edits its quick buy no more.
    pub fn stop_editing(&mut self, player: PlayerId) {
        self.editing.retain(|(p, _)| *p != player);
    }
}

impl BedWars {
    /// A right click holding a Dream Defender, a bed bug, a magic milk or a compact tower, by
    /// `player` alive in the round (`alive`) at `now`; false for another item.
    pub(crate) fn use_ware(
        &mut self,
        host: &mut dyn Host,
        alive: bool,
        player: PlayerId,
        used: ItemId,
        now: u64,
    ) -> bool {
        let Some(name) = USED.into_iter().find(|&name| item(name) == used) else {
            return false;
        };
        if !self.playing() || !alive {
            return true;
        }
        let Some(index) = self
            .index_of(player)
            .filter(|&i| self.fighters[i].back_at.is_none())
        else {
            return true;
        };
        let (Some(body), Some(look)) = (host.position(player), host.look(player)) else {
            return true;
        };
        let body = arr(body);
        let look = arr(look);
        let feet = [body[0], body[1] - PLAYER_HEIGHT / 2.0, body[2]];
        let eyes = [body[0], body[1] + EYES, body[2]];
        let team = self.fighters[index].team;
        match name {
            DREAM_DEFENDER => {
                let base = self.base(team);
                if !base.near(feet) {
                    self.bar(host, index, now, &lang("bedwars.defender.not_home", &[]));
                    host.play_sound_for(player, "ui/refused", 1.0, 1.0);
                    return true;
                }
                let called = self
                    .extras
                    .creatures
                    .iter()
                    .filter(|c| c.called == Called::Defender && c.team == team)
                    .count();
                if called >= DEFENDERS_PER_TEAM {
                    self.bar(host, index, now, &lang("bedwars.defender.enough", &[]));
                    host.play_sound_for(player, "ui/refused", 1.0, 1.0);
                    return true;
                }
                let Some(id) = host.spawn_mob(mob(DEFENDER_KIND), vec3(feet)) else {
                    return true;
                };
                players::take_item(player, used, 1);
                let label = format!("bw.defender.{}", self.extras.labels);
                self.extras.labels += 1;
                self.extras.creatures.push(Creature {
                    called: Called::Defender,
                    mob: kept(id),
                    team,
                    home: items::body(base.spawn(), DEFENDER_HEIGHT),
                    until: now + DEFENDER_SECS * TICKS_PER_SECOND,
                    flyer: Flyer::default(),
                    label: Some(label),
                });
                host.set_cooldown(player, used, common::USE_COOLDOWN);
                rustcraft_modapi::client::play_sound(
                    "mob/iron_castellan/approach",
                    vec3(feet),
                    1.0,
                );
                let told = lang(
                    "bedwars.chat.defender",
                    &[&host_name(host, player), TEAMS[team].name],
                );
                for f in self.fighters.iter().filter(|f| f.team == team) {
                    host.tell_lang(f.player, &told);
                }
            }
            BED_BUG => {
                players::take_item(player, used, 1);
                let at = [0, 1, 2].map(|i| eyes[i] + look[i] * 0.6);
                self.extras.bugs.push(BugFlight {
                    owner: player,
                    team,
                    flight: Flight {
                        at,
                        velocity: look.map(|v| v * BUG_SPEED),
                    },
                    ticks: 0,
                });
                host.set_cooldown(player, used, common::USE_COOLDOWN / 2);
                rustcraft_modapi::client::play_sound("bow/loose", vec3(eyes), 0.8);
            }
            MAGIC_MILK => {
                players::take_item(player, used, 1);
                self.extras.milk.retain(|&(p, _)| p != player);
                self.extras.milk.push((player, now + MILK_TICKS));
                host.set_cooldown(player, used, common::USE_COOLDOWN);
                host.play_sound_for(player, "player/eat2", 1.0, 0.8);
                self.bar(host, index, now, &lang("bedwars.milk.drunk", &[]));
            }
            _ => {
                players::take_item(player, used, 1);
                let (cells, ladders) = items::compact_tower_cells(feet, [look[0], look[2]]);
                self.towers.push(Tower {
                    team,
                    owner: player,
                    cells,
                    ladders,
                    ladder_way: items::compact_tower_back([look[0], look[2]]),
                });
                host.set_cooldown(player, used, common::USE_COOLDOWN);
                rustcraft_modapi::client::play_sound("player/rising_column", vec3(eyes), 1.0);
            }
        }
        true
    }

    /// The bed bugs flying: each lands where it meets a block (a bug comes out there), or is
    /// lost under the islands or after its time.
    pub(crate) fn fly_bugs(&mut self, host: &mut dyn Host, now: u64) {
        let mut k = 0;
        while k < self.extras.bugs.len() {
            let bug = &mut self.extras.bugs[k];
            bug.ticks += 1;
            let landing = bug.flight.step(items::BUG_GRAVITY, |cell| {
                world::get_block(crate::pos(cell)) != AIR
            });
            match landing {
                common::Landing::Flying if bug.ticks < BUG_FLIGHT_TICKS => k += 1,
                common::Landing::Hit { at, .. } => {
                    let BugFlight { team, .. } = self.extras.bugs.remove(k);
                    self.hatch_bug(host, team, at, now);
                }
                _ => {
                    self.extras.bugs.remove(k);
                }
            }
        }
    }

    /// `/buy` of an id of the quick buy's cards, or of a ware while `index` edits its quick buy:
    /// the editing goes on (a ware picked, put in a slot, the editing started or ended), and the
    /// shop shows it. None for a purchase.
    pub(crate) fn quick_click(
        &mut self,
        ctx: &mut Ctx,
        index: usize,
        id: Option<u32>,
    ) -> Option<Result<String, String>> {
        let player = self.fighters[index].player;
        let click = id.and_then(Click::of)?;
        let editing = self.extras.editing(player);
        match (click, editing) {
            (Click::Edit, None) => self.extras.editing.push((player, None)),
            (Click::Edit, Some(_)) => self.extras.stop_editing(player),
            (Click::Slot(slot), Some(Some(ware))) => {
                self.extras.set_quick(player, slot, ware);
                self.extras.stop_editing(player);
                self.extras.editing.push((player, None));
            }
            (Click::Slot(_), _) => {
                self.bar_for(ctx, player, &lang("bedwars.quick.pick_first", &[]));
            }
            (Click::Ware(ware), Some(_)) if items::quickable(ware) => {
                self.extras.stop_editing(player);
                self.extras.editing.push((player, Some(ware)));
                self.bar_for(ctx, player, &lang("bedwars.quick.picked", &[]));
            }
            (Click::Ware(_), Some(_)) => {
                self.bar_for(ctx, player, &lang("bedwars.quick.not_quick", &[]));
            }
            (Click::Ware(_), None) => return None,
        }
        ctx.host.play_sound_for(player, "ui/click", 0.8, 1.2);
        let shop = self.shop(index, false, common::presentation::Counter::Items);
        ctx.host.set_shop(player, Some(&shop));
        Some(Ok(String::new()))
    }

    /// The offers of the quick buy of the fighter `index`, each made by `offer`: its wares and the
    /// card that starts its editing, or while it edits, a card for each slot and the one that
    /// ends it.
    pub(crate) fn quick_offers(
        &self,
        index: usize,
        offer: impl Fn(Ware) -> ShopOffer,
    ) -> Vec<ShopOffer> {
        let player = self.fighters[index].player;
        let editing = self.extras.editing(player);
        let mut offers: Vec<ShopOffer> = self
            .extras
            .quick(player)
            .into_iter()
            .enumerate()
            .map(|(slot, ware)| match editing {
                None => offer(ware),
                Some(picked) => {
                    let number = (slot + 1).to_string();
                    let note = if picked.is_some() {
                        "bedwars.note.slot_put"
                    } else {
                        "bedwars.note.slot"
                    };
                    ShopOffer {
                        id: SLOT_CARDS + slot as u32,
                        note: lang(note, &[&number]),
                        enabled: true,
                        ..offer(ware)
                    }
                }
            })
            .collect();
        let (name, note) = match editing {
            None => ("bedwars.quick.edit", "bedwars.note.edit"),
            Some(_) => ("bedwars.quick.done", "bedwars.note.editing"),
        };
        offers.push(ShopOffer {
            id: EDIT_CARD,
            goods: item("book"),
            goods_count: 1,
            name: lang(name, &[]),
            cost: item("iron_ingot"),
            cost_count: 0,
            note: lang(note, &[]),
            enabled: true,
            enchanted: false,
        });
        offers
    }

    /// `/qb`: the quick buy of `player` (none), a slot of it set (`<slot> <ware>`), or put back
    /// as it was (`reset`).
    pub(crate) fn quick_command(
        &mut self,
        player: PlayerId,
        args: &[String],
    ) -> Result<String, String> {
        let line = rustcraft_modapi::client::lang_line;
        match args {
            [] => {
                let wares: Vec<String> = self
                    .extras
                    .quick(player)
                    .iter()
                    .enumerate()
                    .map(|(k, ware)| format!("{} {}", k + 1, &ware.key()["bedwars.ware.".len()..]))
                    .collect();
                Ok(line("bedwars.quick.list", &[&wares.join(", ")]))
            }
            [reset] if reset == "reset" => {
                self.extras.quick.retain(|(p, _)| *p != player);
                Ok(line("bedwars.quick.reset", &[]))
            }
            [slot, ware] => {
                let slot = slot
                    .parse::<usize>()
                    .ok()
                    .filter(|s| (1..=QUICK.len()).contains(s))
                    .ok_or_else(|| line("bedwars.quick.usage", &[]))?;
                let ware = items::parse_ware(ware)
                    .filter(|&w| items::quickable(w))
                    .ok_or_else(|| line("bedwars.quick.no_ware", &[ware]))?;
                self.extras.set_quick(player, slot - 1, ware);
                Ok(line("bedwars.quick.set", &[&slot.to_string(), ware.key()]))
            }
            _ => Err(line("bedwars.quick.usage", &[])),
        }
    }
}

fn host_name(host: &dyn Host, player: PlayerId) -> String {
    host.name(player).unwrap_or_default()
}
