//! Bombercraft's gameplay (Sapeurs in French), as the pack's `gameplay.wasm`: a round of the
//! kit of the mini-games (`docs/MINIGAMES.md`) in a maze of crates and pillars
//! (`common::Arena`), laid again at the start of each round.
//!
//! Each sapper holds its bombs as TNT in its hotbar: a right click drops one at its feet, a
//! primed TNT that blinks and hisses for `common::FUSE_TICKS`, then blows up in a cross
//! (`common::detonate`): the flames burn a moment on each cell they reach, kill whoever stands
//! there (a shield takes one blast), break the first crate of each axis, burn a power-up lying in
//! their way and set off the bombs they reach. A broken crate may leave a power-up on its cell,
//! a glowing crystal on a pad of its colour with its name over it, for whoever walks there. A
//! bomb that blew up comes back to its sapper's hand.
//!
//! The versus is the last sapper standing; in its last minute the arena closes from its wall in,
//! a cell at a time, each warned of by its floor. The arcade, alone or together, sends waves of
//! mobs (`common::wave`) into the maze, for the points of the crates, the power-ups, the mobs
//! killed and the waves cleared, until the clock runs out or nobody is left.
//!
//! The kit does not pass the clicks of an item on, so the mod is the kit wrapped (`Sapeurs`),
//! which hands those of the bombs to the game.

use common::{Arena, Blast, Bomb, Cell, Entry, Foe, Kit, Mode, Panel, PowerUp, Row, Tile};
use common::{FLOOR_Y, HALF, TICKS_PER_SECOND, WALL_HEIGHT};
use rustcraft_minigame_kit::hud::MAX_ENTRIES;
use rustcraft_minigame_kit::{
    rule, Ctx, Game, GameOption, Host, MiniGame, ModHost, Phase, ResultLine, Settings, Standing,
};
use rustcraft_modapi::client::{HudEntry, RoundHud, Verdict};
use rustcraft_modapi::network::{Credit, QueueOutcome};
use rustcraft_modapi::players::Effect;
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::scenery::Label;

/// The ids of the options of the waiting room.
const MODE: &str = "mode";
const ARENA: &str = "arena";
const START: &str = "start";
/// The effects of a round last it whole.
const ROUND_EFFECT_TICKS: u32 = 72_000;
/// The power of the blast shown at each bomb: its flash, its smoke and its boom, too weak to
/// throw anyone past its own cell. The flames are the game's.
const BOOM_POWER: f32 = 0.8;
/// The hotbar slot of the bombs.
const BOMB_SLOT: u8 = 0;
/// The power of the blast that strikes a sapper the flames caught, at 1 point of health: it
/// reaches twice its power from its centre, so no body but the sapper's own, and its least hit
/// takes that last point, so that the sapper dies blown up, as the death screen says.
const STRIKE_POWER: f32 = 0.05;

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn pos(x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos { x, y, z }
}

/// The box from `(x, y0, z)` to `(x, y1, z)`: a column of a cell.
fn column(x: i32, z: i32, y0: i32, y1: i32) -> Region {
    Region {
        min: pos(x, y0, z),
        max: pos(x, y1, z),
    }
}

/// The id of the label over the power-up of the world's column `(x, z)`.
fn label_id((x, z): (i32, i32)) -> String {
    format!("bombercraft.power_up.{x}.{z}")
}

/// The yaw that looks from `(x, z)` toward the middle of the arena.
fn yaw_to_middle([x, _, z]: [f32; 3]) -> f32 {
    let (dx, dz) = (0.5 - x, 0.5 - z);
    (-dx).atan2(-dz).to_degrees().rem_euclid(360.0)
}

/// The blocks, the items and the mobs the game uses.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Things {
    floor: [BlockId; 2],
    wall: BlockId,
    pillar: BlockId,
    crate_block: BlockId,
    fire: BlockId,
    crystal: BlockId,
    warning: BlockId,
    tnt: BlockId,
    pads: [BlockId; 4],
    bomb: ItemId,
    foes: [MobKind; 3],
}

impl Things {
    fn floor_at(&self, x: i32, z: i32) -> BlockId {
        let index = common::FLOOR_BLOCKS
            .iter()
            .position(|&name| name == common::floor_block(x, z))
            .unwrap_or(0);
        self.floor[index]
    }

    fn pad(&self, power_up: PowerUp) -> BlockId {
        let index = PowerUp::ALL
            .iter()
            .position(|&p| p == power_up)
            .unwrap_or(0);
        self.pads[index]
    }

    fn foe(&self, foe: Foe) -> MobKind {
        match foe {
            Foe::Gnawer => self.foes[0],
            Foe::Stumpling => self.foes[1],
            Foe::Roller => self.foes[2],
        }
    }
}

/// A sapper of the round.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Sapper {
    player: PlayerId,
    kit: Kit,
    /// Its bombs on the floor.
    active: u32,
    /// The sappers its bombs killed (the mobs, in the arcade), its points, the crates it broke
    /// and the power-ups it picked up.
    kills: u32,
    points: u32,
    crates: u32,
    power_ups: u32,
    /// Spared by the blasts until this tick: its shield just broke.
    spared_until: u64,
    /// Hit for good: it dies at the end of the tick, killed by the bomb of this sapper (none for
    /// the closing arena).
    hit: bool,
    blown_by: Option<PlayerId>,
    /// The tick it was hit at.
    #[serde(default)]
    hit_at: u64,
}

/// The flames of a blast on a cell, the sapper whose bomb lit them, the tick they go out at, and
/// the power-up the crate of the cell left, shown once they are out.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Flame {
    cell: Cell,
    owner: PlayerId,
    until: u64,
    reveal: Option<PowerUp>,
}

/// A mob of the arcade.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Mob {
    id: (u64, u64),
    foe: Foe,
}

impl Mob {
    fn id(self) -> MobId {
        MobId {
            hi: self.id.0,
            lo: self.id.1,
        }
    }
}

/// The state of the game.
#[derive(Serialize, Deserialize)]
struct Bombercraft {
    things: Things,
    mode: Mode,
    arena: Arena,
    rng: common::Rng,
    sappers: Vec<Sapper>,
    /// How many began the round.
    started: usize,
    bombs: Vec<Bomb>,
    flames: Vec<Flame>,
    power_ups: Vec<(Cell, PowerUp)>,
    /// The cells the arena of a versus closes, those warned of and those closed.
    shrink: Vec<Cell>,
    warned: usize,
    closed: usize,
    /// The arcade: its wave, the tick the next one comes at, and its mobs about.
    wave: u32,
    waves_cleared: u32,
    next_wave: Option<u64>,
    mobs: Vec<Mob>,
    /// The world's columns whose floor the game changed (pads, warnings), laid again with the
    /// next arena.
    dirty: Vec<(i32, i32)>,
    /// Whether the labels of the power-ups were set since the mod was loaded: they go with it.
    #[serde(skip)]
    labels_shown: bool,
}

impl Bombercraft {
    fn index_of(&self, player: PlayerId) -> Option<usize> {
        self.sappers.iter().position(|s| s.player == player)
    }

    /// The bombs `player` may still drop, as many TNT in its hotbar.
    fn refresh_bombs(&self, host: &mut dyn Host, index: usize) {
        let sapper = &self.sappers[index];
        let left = sapper.kit.bombs.saturating_sub(sapper.active);
        host.set_slot(sapper.player, BOMB_SLOT, self.things.bomb, left);
        host.select_slot(sapper.player, BOMB_SLOT);
    }

    /// The speed of a sapper's kit, as an effect for the round.
    fn refresh_speed(&self, host: &mut dyn Host, index: usize) {
        let sapper = &self.sappers[index];
        if sapper.kit.speed > 0 {
            host.add_effect(
                sapper.player,
                Effect::Swiftness,
                sapper.kit.speed,
                ROUND_EFFECT_TICKS,
            );
        }
    }

    /// Lays the arena of the round: its wall over the whole box of the largest, then its cells,
    /// and the floor the last round changed.
    fn lay(&mut self, host: &mut dyn Host) {
        let things = self.things;
        let (bottom, top) = (FLOOR_Y + 1, FLOOR_Y + WALL_HEIGHT);
        host.fill(
            Region {
                min: pos(-HALF, bottom, -HALF),
                max: pos(HALF, top, HALF),
            },
            things.wall,
        );
        for (x, z) in std::mem::take(&mut self.dirty) {
            host.fill(column(x, z, FLOOR_Y, FLOOR_Y), things.floor_at(x, z));
        }
        let cells: Vec<Cell> = self.arena.cells().collect();
        for cell in cells {
            let (x, z) = self.arena.block_of(cell);
            let (block, height) = match self.arena.tile(cell) {
                Tile::Wall => continue,
                Tile::Pillar => (things.pillar, common::PILLAR_HEIGHT),
                Tile::Crate => (things.crate_block, common::CRATE_HEIGHT),
                Tile::Open => (AIR, 0),
            };
            host.fill(column(x, z, bottom, top), AIR);
            if height > 0 {
                host.fill(column(x, z, bottom, FLOOR_Y + height), block);
            }
        }
    }

    /// Shows the power-up `power_up` on `cell`: its pad, its crystal and its name.
    fn place_power_up(&mut self, host: &mut dyn Host, cell: Cell, power_up: PowerUp) {
        let (x, z) = self.arena.block_of(cell);
        host.fill(column(x, z, FLOOR_Y, FLOOR_Y), self.things.pad(power_up));
        host.fill(column(x, z, FLOOR_Y + 1, FLOOR_Y + 1), self.things.crystal);
        if !self.dirty.contains(&(x, z)) {
            self.dirty.push((x, z));
        }
        self.power_ups.push((cell, power_up));
        self.show_label(cell, power_up);
    }

    fn show_label(&self, cell: Cell, power_up: PowerUp) {
        let (x, z) = self.arena.block_of(cell);
        let label = Label {
            pos: Vec3 {
                x: x as f32 + 0.5,
                y: (FLOOR_Y + 2) as f32,
                z: z as f32 + 0.5,
            },
            text: client::lang(power_up.key(), &[]),
            color: power_up.colour(),
            size: 0.3,
            max_distance: 24.0,
            subtitle: None,
        };
        scenery::set_label(&label_id((x, z)), Some(&label));
    }

    /// Takes the power-up of `cell` off the floor (picked up, burnt or closed in).
    fn remove_power_up(&mut self, host: &mut dyn Host, cell: Cell) -> Option<PowerUp> {
        let index = self.power_ups.iter().position(|&(at, _)| at == cell)?;
        let (_, power_up) = self.power_ups.remove(index);
        let (x, z) = self.arena.block_of(cell);
        host.fill(column(x, z, FLOOR_Y, FLOOR_Y), self.things.floor_at(x, z));
        host.fill(column(x, z, FLOOR_Y + 1, FLOOR_Y + 1), AIR);
        scenery::set_label(&label_id((x, z)), None);
        Some(power_up)
    }

    /// The sapper `index` walks onto a power-up: its kit takes it.
    fn pick_up(&mut self, ctx: &mut Ctx, index: usize, cell: Cell) {
        let Some(power_up) = self.remove_power_up(ctx.host, cell) else {
            return;
        };
        let sapper = &mut self.sappers[index];
        let player = sapper.player;
        let gained = sapper.kit.take(power_up);
        sapper.power_ups += 1;
        if self.mode == Mode::Arcade {
            sapper.points += common::POWER_UP_POINTS;
        }
        match power_up {
            PowerUp::Bomb => self.refresh_bombs(ctx.host, index),
            PowerUp::Speed => self.refresh_speed(ctx.host, index),
            _ => {}
        }
        let key = if gained {
            "bombercraft.took"
        } else {
            "bombercraft.took.most"
        };
        let text = client::lang(key, &[power_up.key()]);
        ctx.host.action_bar_lang(player, &text);
        ctx.host.play_sound_for(player, "player/pickup", 1.0, 1.2);
    }

    /// A right click of `player` with its bombs: one where it aims, as a block would be placed
    /// (`against`, the cell before the face aimed at), on the floor of that cell; at its feet when
    /// it aims at nothing within reach. Only on a free cell of the arena with no bomb yet, and
    /// if it has one left.
    fn drop_bomb(
        &mut self,
        host: &mut dyn Host,
        player: PlayerId,
        against: Option<BlockPos>,
        now: u64,
    ) {
        let Some(index) = self.index_of(player) else {
            return;
        };
        let sapper = &self.sappers[index];
        if sapper.hit || sapper.active >= sapper.kit.bombs {
            return;
        }
        let range = sapper.kit.range;
        let cell = match against {
            Some(at) => self.cell_at(Vec3 {
                x: at.x as f32 + 0.5,
                y: at.y as f32,
                z: at.z as f32 + 0.5,
            }),
            None => host.position(player).and_then(|at| self.cell_at(at)),
        };
        let Some(cell) = cell else {
            return;
        };
        if self.arena.tile(cell) != Tile::Open || self.bombs.iter().any(|b| b.cell == cell) {
            return;
        }
        let (x, z) = self.arena.block_of(cell);
        // a power-up under the feet is picked up first: the bomb takes its place
        if self.power_ups.iter().any(|&(at, _)| at == cell) {
            let _ = self.remove_power_up(host, cell);
        }
        let feet = pos(x, FLOOR_Y + 1, z);
        host.fill(column(x, z, feet.y, feet.y), self.things.tnt);
        if host
            .prime_tnt(feet, common::FUSE_TICKS as u32, false)
            .is_none()
        {
            host.fill(column(x, z, feet.y, feet.y), AIR);
            return;
        }
        self.bombs.push(Bomb {
            cell,
            owner: player,
            range,
            blows_at: now + common::FUSE_TICKS,
        });
        self.sappers[index].active += 1;
        self.refresh_bombs(host, index);
    }

    /// The flames whose time is up go out; a power-up a crate left there shows.
    fn burn_out(&mut self, ctx: &mut Ctx, now: u64) {
        let (out, burning): (Vec<Flame>, Vec<Flame>) =
            self.flames.iter().partition(|flame| flame.until <= now);
        self.flames = burning;
        for flame in out {
            if self.arena.tile(flame.cell) != Tile::Open {
                continue;
            }
            let still = self.flames.iter().any(|other| other.cell == flame.cell);
            if !still {
                let (x, z) = self.arena.block_of(flame.cell);
                ctx.host.fill(column(x, z, FLOOR_Y + 1, FLOOR_Y + 1), AIR);
            }
            if let Some(power_up) = flame.reveal {
                if still {
                    // it shows once the last flames of its cell are out
                    if let Some(other) = self.flames.iter_mut().find(|f| f.cell == flame.cell) {
                        other.reveal = other.reveal.or(Some(power_up));
                    }
                } else {
                    self.place_power_up(ctx.host, flame.cell, power_up);
                }
            }
        }
    }

    /// Blows up every bomb due, each with the chain it sets off.
    fn blow_up(&mut self, ctx: &mut Ctx, now: u64) {
        loop {
            let burning: Vec<Cell> = self.flames.iter().map(|flame| flame.cell).collect();
            let Some(first) = common::due(&self.bombs, now, &burning) else {
                return;
            };
            let lying: Vec<Cell> = self.power_ups.iter().map(|&(cell, _)| cell).collect();
            let blast = common::detonate(&self.arena, &mut self.bombs, first, &lying);
            self.blast(ctx, blast, now);
        }
    }

    /// What a detonation does to the world: the bombs back to their sappers' hands, a boom at
    /// each, the power-ups burnt, the crates broken, and the flames lit.
    fn blast(&mut self, ctx: &mut Ctx, blast: Blast, now: u64) {
        for bomb in &blast.bombs {
            if let Some(index) = self.index_of(bomb.owner) {
                let sapper = &mut self.sappers[index];
                sapper.active = sapper.active.saturating_sub(1);
                if ctx.is_alive(bomb.owner) && !sapper.hit {
                    self.refresh_bombs(ctx.host, index);
                }
            }
            let [x, y, z] = self.arena.feet(bomb.cell);
            ctx.host.explode(&world::Blast {
                at: Vec3 { x, y: y + 0.5, z },
                power: BOOM_POWER,
                breaks: false,
                only: None,
                hurts: false,
                stops: Vec::new(),
            });
        }
        for &cell in &blast.burnt {
            let _ = self.remove_power_up(ctx.host, cell);
        }
        let mut reveals = Vec::new();
        for &cell in &blast.crates {
            let owner = blast
                .flames
                .iter()
                .find(|&&(at, _)| at == cell)
                .map(|&(_, owner)| owner);
            if let Some(power_up) = self.arena.break_crate(cell) {
                reveals.push((cell, power_up));
            }
            let (x, z) = self.arena.block_of(cell);
            ctx.host.fill(
                column(x, z, FLOOR_Y + 1, FLOOR_Y + common::CRATE_HEIGHT),
                AIR,
            );
            if let Some(index) = owner.and_then(|owner| self.index_of(owner)) {
                let sapper = &mut self.sappers[index];
                sapper.crates += 1;
                if self.mode == Mode::Arcade {
                    sapper.points += common::CRATE_POINTS;
                }
            }
        }
        for &(cell, owner) in &blast.flames {
            let (x, z) = self.arena.block_of(cell);
            ctx.host
                .fill(column(x, z, FLOOR_Y + 1, FLOOR_Y + 1), self.things.fire);
            let reveal = reveals
                .iter()
                .find(|&&(at, _)| at == cell)
                .map(|&(_, power_up)| power_up);
            self.flames.push(Flame {
                cell,
                owner,
                until: now + common::FLAME_TICKS,
                reveal,
            });
        }
    }

    /// The cell `player` stands on, if it is in the arena (never over it, on the gallery).
    fn cell_of(&self, ctx: &Ctx, player: PlayerId) -> Option<Cell> {
        let at = ctx.host.position(player)?;
        self.cell_at(at)
    }

    /// The cell of the arena a body at `at` is in: in its maze, not over its walls.
    fn cell_at(&self, at: Vec3) -> Option<Cell> {
        let low = FLOOR_Y as f32;
        let high = (FLOOR_Y + WALL_HEIGHT + 2) as f32;
        if !(low..high).contains(&at.y) {
            return None;
        }
        self.arena.cell_at(at.x, at.z)
    }

    /// The sapper `index` is hit for good: it dies at the end of the tick, blown up by the bomb
    /// of `by`, or crushed by the closing arena (none).
    fn kill(&mut self, ctx: &mut Ctx, index: usize, by: Option<PlayerId>) {
        let sapper = &mut self.sappers[index];
        sapper.hit = true;
        sapper.blown_by = by;
        sapper.hit_at = ctx.elapsed_ticks();
        let player = sapper.player;
        Self::finish(ctx.host, player, by.is_some());
    }

    /// Takes the life of a sapper hit: by a blast of its own when `blown` (`STRIKE_POWER`), else
    /// as the engine kills without a cause of its own (the death screen says the void: the API
    /// has no crushing).
    fn finish(host: &mut dyn Host, player: PlayerId, blown: bool) {
        let Some(at) = host.position(player).filter(|_| blown) else {
            host.set_health(player, 0);
            return;
        };
        host.set_health(player, 1);
        let _ = host.explode(&world::Blast {
            at,
            power: STRIKE_POWER,
            breaks: false,
            only: None,
            hurts: true,
            stops: Vec::new(),
        });
    }

    /// The flames on the sappers, and the power-ups under their feet.
    fn sappers_tick(&mut self, ctx: &mut Ctx, now: u64) {
        for index in 0..self.sappers.len() {
            let sapper = &self.sappers[index];
            let player = sapper.player;
            if !ctx.is_alive(player) {
                continue;
            }
            if sapper.hit {
                // still standing: a blow just before made it immune for a moment; struck again
                // until it falls, then a second on, for good
                let blown = sapper.blown_by.is_some() && now < sapper.hit_at + TICKS_PER_SECOND;
                Self::finish(ctx.host, player, blown);
                continue;
            }
            let Some(cell) = self.cell_of(ctx, player) else {
                continue;
            };
            let flame = self.flames.iter().find(|flame| flame.cell == cell);
            if let Some(owner) = flame.map(|flame| flame.owner) {
                let sapper = &mut self.sappers[index];
                if sapper.spared_until > now {
                    continue;
                }
                if sapper.kit.shield {
                    sapper.kit.shield = false;
                    sapper.spared_until = now + common::SHIELD_GRACE_TICKS;
                    let text = client::lang("bombercraft.shield_broken", &[]);
                    ctx.host.action_bar_lang(player, &text);
                    ctx.host.play_sound_for(player, "combat/critical", 1.0, 0.7);
                    continue;
                }
                self.kill(ctx, index, Some(owner));
                continue;
            }
            if self.power_ups.iter().any(|&(at, _)| at == cell) {
                self.pick_up(ctx, index, cell);
            }
        }
    }

    /// The arcade: the next wave when its time comes, the mobs the flames kill, and the wave
    /// cleared.
    fn mobs_tick(&mut self, ctx: &mut Ctx, now: u64) {
        if self.next_wave.is_some_and(|at| now >= at) {
            self.send_wave(ctx);
        }
        let mut k = 0;
        while k < self.mobs.len() {
            let mob = self.mobs[k];
            let Some(at) = ctx.host.mob_position(mob.id()) else {
                // gone of itself: no points
                self.mobs.remove(k);
                continue;
            };
            let flame = self
                .cell_at(at)
                .and_then(|cell| self.flames.iter().find(|flame| flame.cell == cell))
                .copied();
            let Some(flame) = flame else {
                k += 1;
                continue;
            };
            ctx.host.remove_mob(mob.id());
            self.mobs.remove(k);
            if let Some(index) = self.index_of(flame.owner) {
                let sapper = &mut self.sappers[index];
                sapper.kills += 1;
                sapper.points += mob.foe.points();
                let text = client::lang("bombercraft.mob_down", &[&mob.foe.points().to_string()]);
                ctx.host.action_bar_lang(flame.owner, &text);
            }
        }
        if self.wave > 0 && self.mobs.is_empty() && self.next_wave.is_none() {
            self.waves_cleared += 1;
            let bonus = common::WAVE_POINTS * self.wave;
            for index in 0..self.sappers.len() {
                if ctx.is_alive(self.sappers[index].player) && !self.sappers[index].hit {
                    self.sappers[index].points += bonus;
                }
            }
            let title = client::lang("bombercraft.wave_cleared", &[&self.wave.to_string()]);
            let subtitle = client::lang("bombercraft.wave_bonus", &[&bonus.to_string()]);
            for player in ctx.connected() {
                ctx.host.show_title_lang(player, &title, &subtitle);
                ctx.host.play_sound_for(player, "ui/victory", 1.0, 1.0);
            }
            self.next_wave = Some(now + common::WAVE_BREAK_SECS * TICKS_PER_SECOND);
        }
    }

    /// The next wave of the arcade comes in, far from the sappers.
    fn send_wave(&mut self, ctx: &mut Ctx) {
        self.next_wave = None;
        self.wave += 1;
        let foes = common::wave(self.wave);
        let near: Vec<Cell> = self
            .sappers
            .iter()
            .filter(|s| ctx.is_alive(s.player))
            .filter_map(|s| self.cell_of(ctx, s.player))
            .collect();
        let cells = common::foe_cells(&self.arena, &near, foes.len(), &mut self.rng);
        for (&foe, &cell) in foes.iter().zip(&cells) {
            if self.arena.tile(cell) == Tile::Crate {
                self.arena.clear(cell);
                let (x, z) = self.arena.block_of(cell);
                ctx.host.fill(
                    column(x, z, FLOOR_Y + 1, FLOOR_Y + common::CRATE_HEIGHT),
                    AIR,
                );
            }
            let spawned = ctx
                .host
                .spawn_mob(self.things.foe(foe), vec3(self.arena.feet(cell)));
            if let Some(id) = spawned {
                self.mobs.push(Mob {
                    id: (id.hi, id.lo),
                    foe,
                });
            }
        }
        let title = client::lang("bombercraft.wave", &[&self.wave.to_string()]);
        let subtitle = client::lang("bombercraft.wave.mobs", &[&self.mobs.len().to_string()]);
        for player in ctx.connected() {
            ctx.host.show_title_lang(player, &title, &subtitle);
            ctx.host.play_sound_for(player, "ui/boss_bar", 1.0, 1.0);
        }
    }

    /// The versus' last minute: the arena warns of the cells it closes, then closes them, the
    /// sappers there crushed, the bombs and the power-ups there gone.
    fn shrink_tick(&mut self, ctx: &mut Ctx, now: u64) {
        let cells = self.shrink.len();
        if now == common::SHRINK_FROM_SECS * TICKS_PER_SECOND {
            let title = client::lang("bombercraft.sudden_death", &[]);
            let subtitle = client::lang("bombercraft.sudden_death.rule", &[]);
            for player in ctx.connected() {
                ctx.host.show_title_lang(player, &title, &subtitle);
                ctx.host.play_sound_for(player, "ui/boss_bar", 1.0, 0.8);
            }
        }
        let warn = common::shrunk_by(cells, now + common::SHRINK_WARN_TICKS);
        while self.warned < warn {
            let cell = self.shrink[self.warned];
            self.warned += 1;
            if self.arena.tile(cell) == Tile::Wall {
                continue;
            }
            let (x, z) = self.arena.block_of(cell);
            let _ = self.remove_power_up(ctx.host, cell);
            ctx.host
                .fill(column(x, z, FLOOR_Y, FLOOR_Y), self.things.warning);
            if !self.dirty.contains(&(x, z)) {
                self.dirty.push((x, z));
            }
        }
        let close = common::shrunk_by(cells, now);
        while self.closed < close {
            let cell = self.shrink[self.closed];
            self.closed += 1;
            self.close(ctx, cell);
        }
    }

    fn close(&mut self, ctx: &mut Ctx, cell: Cell) {
        let _ = self.remove_power_up(ctx.host, cell);
        if let Some(index) = self.bombs.iter().position(|bomb| bomb.cell == cell) {
            let bomb = self.bombs.remove(index);
            if let Some(owner) = self.index_of(bomb.owner) {
                self.sappers[owner].active = self.sappers[owner].active.saturating_sub(1);
                if ctx.is_alive(bomb.owner) {
                    self.refresh_bombs(ctx.host, owner);
                }
            }
        }
        self.flames.retain(|flame| flame.cell != cell);
        self.arena.close(cell);
        let (x, z) = self.arena.block_of(cell);
        ctx.host.fill(
            column(x, z, FLOOR_Y + 1, FLOOR_Y + WALL_HEIGHT),
            self.things.wall,
        );
        client::play_sound(
            "dig/stone1",
            Vec3 {
                x: x as f32 + 0.5,
                y: (FLOOR_Y + 2) as f32,
                z: z as f32 + 0.5,
            },
            1.0,
        );
        for index in 0..self.sappers.len() {
            let sapper = &self.sappers[index];
            if sapper.hit || !ctx.is_alive(sapper.player) {
                continue;
            }
            if self.cell_of(ctx, sapper.player) == Some(cell) {
                self.kill(ctx, index, None);
            }
        }
    }

    /// The ticks of the round left on its clock.
    fn left(&self, ctx: &Ctx) -> u64 {
        self.mode.round_ticks().saturating_sub(ctx.elapsed_ticks())
    }

    fn shrinking(&self, ctx: &Ctx) -> bool {
        self.mode == Mode::Versus
            && ctx.elapsed_ticks() >= common::SHRINK_FROM_SECS * TICKS_PER_SECOND
    }

    /// Takes away what a round leaves: the mobs, the labels, the bombs and the flames.
    fn clear(&mut self, host: &mut dyn Host) {
        for mob in self.mobs.drain(..) {
            host.remove_mob(mob.id());
        }
        for (cell, _) in std::mem::take(&mut self.power_ups) {
            scenery::set_label(&label_id(self.arena.block_of(cell)), None);
        }
        self.bombs.clear();
        self.flames.clear();
        self.shrink.clear();
        self.warned = 0;
        self.closed = 0;
        self.wave = 0;
        self.waves_cleared = 0;
        self.next_wave = None;
    }

    /// The value of a sapper on the bar, the panel and the results: its kills in a versus, its
    /// points in the arcade.
    fn value(&self, sapper: &Sapper) -> u32 {
        match self.mode {
            Mode::Versus => sapper.kills,
            Mode::Arcade => sapper.points,
        }
    }
}

impl Game for Bombercraft {
    fn setup(_: &mut Registry) -> Self {
        // the bombs alone hurt: no blows, no hunger, no mob of the world, nothing dropped, no
        // fall; no move that leaves the maze's floor (a crate, a pillar or a wall is never
        // climbed), and the blasts break nothing (the game breaks the crates)
        for (rule, value) in [
            ("pvp", false),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
            ("blast_breaking", false),
            ("sliding", false),
            ("mantling", false),
            ("wall_kicking", false),
            ("gliding", false),
            ("flapping", false),
            ("grappling", false),
            ("ziplining", false),
            ("blinking", false),
            ("climbing", false),
            ("air_jumping", false),
            ("rocketing", false),
            ("charged_jumping", false),
            ("slamming", false),
            ("dashing", false),
            ("rift_pearls", false),
        ] {
            rules::set(rule, value);
        }
        let size = common::MAX_SIZE;
        Bombercraft {
            things: Things {
                floor: common::FLOOR_BLOCKS.map(block),
                wall: block(common::WALL_BLOCK),
                pillar: block(common::PILLAR_BLOCK),
                crate_block: block(common::CRATE_BLOCK),
                fire: block(common::FLAME_BLOCK),
                crystal: block(common::CRYSTAL_BLOCK),
                warning: block(common::WARNING_BLOCK),
                tnt: block(common::BOMB_ITEM),
                pads: PowerUp::ALL.map(|power_up| block(power_up.pad())),
                bomb: item(common::BOMB_ITEM),
                foes: [Foe::Gnawer, Foe::Stumpling, Foe::Roller].map(|foe| mob(foe.mob())),
            },
            mode: Mode::Versus,
            arena: Arena::empty(size),
            rng: common::Rng(0),
            sappers: Vec::new(),
            started: 0,
            bombs: Vec::new(),
            flames: Vec::new(),
            power_ups: Vec::new(),
            shrink: Vec::new(),
            warned: 0,
            closed: 0,
            wave: 0,
            waves_cleared: 0,
            next_wave: None,
            mobs: Vec::new(),
            dirty: Vec::new(),
            labels_shown: true,
        }
    }

    fn settings(&self) -> Settings {
        let spawn = vec3(common::WAITING_SPAWN);
        let mut settings = Settings::new("bombercraft.name", 1, 8, spawn);
        // no accessory: no roll, no slide, no wings out of the maze
        settings.loadout = Some(Vec::new());
        settings.stage = Vec3 {
            x: 0.5,
            y: (FLOOR_Y + 2) as f32,
            z: 0.5,
        };
        settings.stage_radius = (HALF + 2) as f32;
        // the replay of the end: the last blast
        settings.replay_secs = 3;
        settings.intro_goal = "bombercraft.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(common::BOMB_ITEM, "bombercraft.intro.bombs"),
            rule(common::CRATE_BLOCK, "bombercraft.intro.crates"),
            rule(common::CRYSTAL_BLOCK, "bombercraft.intro.power_ups"),
        ];
        settings
    }

    /// Mode (alone the arcade, together the versus, or either for all), the arena's size, and a
    /// boosted start.
    fn options(&self) -> Vec<GameOption> {
        vec![
            GameOption::new(
                MODE,
                "bombercraft.option.mode",
                &[
                    ("auto", "bombercraft.option.mode.auto"),
                    ("versus", "bombercraft.option.mode.versus"),
                    ("arcade", "bombercraft.option.mode.arcade"),
                ],
            ),
            GameOption::new(
                ARENA,
                "bombercraft.option.arena",
                &[
                    ("auto", "bombercraft.option.arena.auto"),
                    ("small", "bombercraft.option.arena.small"),
                    ("medium", "bombercraft.option.arena.medium"),
                    ("large", "bombercraft.option.arena.large"),
                ],
            ),
            GameOption::new(
                START,
                "bombercraft.option.start",
                &[
                    ("classic", "bombercraft.option.start.classic"),
                    ("boosted", "bombercraft.option.start.boosted"),
                ],
            ),
        ]
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        let players = ctx.alive();
        self.clear(ctx.host);
        self.mode = Mode::of(ctx.option(MODE), players.len());
        let size = common::size_of(ctx.option(ARENA), players.len());
        let boosted = ctx.option(START) == "boosted";
        self.rng = common::Rng(terrain::seed() ^ ctx.now().rotate_left(17));
        let starts = common::starts(size, players.len());
        self.arena = Arena::generate(size, &starts, &mut self.rng);
        self.lay(ctx.host);
        self.started = players.len();
        self.sappers = players
            .iter()
            .map(|&player| Sapper {
                player,
                kit: Kit::start(boosted),
                active: 0,
                kills: 0,
                points: 0,
                crates: 0,
                power_ups: 0,
                spared_until: 0,
                hit: false,
                blown_by: None,
                hit_at: 0,
            })
            .collect();
        let spawns = common::spawns(size);
        for (index, &player) in players.iter().enumerate() {
            let feet = self.arena.feet(spawns[index % spawns.len()]);
            ctx.host
                .teleport_facing(player, vec3(feet), yaw_to_middle(feet), 10.0);
            ctx.host.set_game_mode(player, GameMode::Adventure);
            ctx.host
                .set_spawn(player, Some(vec3(common::WAITING_SPAWN)));
            ctx.host.set_health(player, 20);
            // the flames are the game's to hurt with
            ctx.host
                .add_effect(player, Effect::FireResistance, 1, ROUND_EFFECT_TICKS);
            self.refresh_speed(ctx.host, index);
            self.refresh_bombs(ctx.host, index);
        }
        match self.mode {
            Mode::Versus => {
                self.shrink = common::shrink_order(size);
                ctx.tell_all_lang(&client::lang("bombercraft.chat.versus", &[]));
            }
            Mode::Arcade => {
                self.next_wave = Some(common::FIRST_WAVE_SECS * TICKS_PER_SECOND);
                ctx.tell_all_lang(&client::lang("bombercraft.chat.arcade", &[]));
            }
        }
        self.labels_shown = true;
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.elapsed_ticks();
        if !self.labels_shown {
            // a reload of the mod took them away
            for &(cell, power_up) in &self.power_ups {
                self.show_label(cell, power_up);
            }
            self.labels_shown = true;
        }
        self.burn_out(ctx, now);
        self.blow_up(ctx, now);
        self.sappers_tick(ctx, now);
        match self.mode {
            Mode::Arcade => self.mobs_tick(ctx, now),
            Mode::Versus => self.shrink_tick(ctx, now),
        }
        // the last seconds, a tick a second
        let left = self.left(ctx);
        if left > 0 && left <= 5 * TICKS_PER_SECOND && left.is_multiple_of(TICKS_PER_SECOND) {
            for player in ctx.connected() {
                ctx.host.play_sound_for(player, "ui/click", 1.0, 1.4);
            }
        }
    }

    /// A sapper killed (by a blast, the closing arena or a mob) is out: the chat says by whom,
    /// and it watches the rest from the gallery.
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, _: Option<PlayerId>) {
        if let Some(index) = self.index_of(player) {
            let by = self.sappers[index].blown_by.take();
            self.sappers[index].hit = true;
            let name = ctx.name(player);
            let line = match by {
                Some(owner) if owner == player => {
                    client::lang("bombercraft.chat.own_bomb", &[&name])
                }
                Some(owner) => {
                    if let Some(k) = self.index_of(owner) {
                        if self.mode == Mode::Versus {
                            self.sappers[k].kills += 1;
                        }
                    }
                    client::lang("bombercraft.chat.blown", &[&name, &ctx.name(owner)])
                }
                None if self.shrinking(ctx) => client::lang("bombercraft.chat.crushed", &[&name]),
                None => client::lang("bombercraft.chat.caught", &[&name]),
            };
            ctx.tell_all_lang(&line);
        }
        ctx.eliminate(player);
        ctx.host.respawn(player);
    }

    /// A sapper hit still counts until its death is told (`on_death`, at the end of the tick):
    /// the round ends after the kit kept the moment for the replay and brought it back, never
    /// with it lying dead under the results.
    fn is_over(&self, ctx: &Ctx) -> bool {
        let alive = ctx.alive().len();
        common::is_over(self.mode, self.started, alive, ctx.elapsed_ticks())
    }

    /// The arcade is the sappers against the clock: standing at its end is a victory, caught
    /// before it a defeat (the kit's own would call a round nobody won a draw). The versus keeps
    /// the kit's: the last one standing wins, two or more at the clock draw.
    fn verdict(&self, ctx: &Ctx, viewer: PlayerId) -> Option<Verdict> {
        if self.mode != Mode::Arcade {
            return None;
        }
        let standing = self.results(ctx).into_iter().find(|s| s.player == viewer)?;
        Some(if standing.won {
            Verdict::Victory
        } else {
            Verdict::Defeat
        })
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        let entries: Vec<Entry> = self
            .sappers
            .iter()
            .map(|sapper| Entry {
                alive: ctx.is_alive(sapper.player) && !sapper.hit,
                out: ctx.member(sapper.player).and_then(|member| member.out),
                kills: sapper.kills,
                points: sapper.points,
            })
            .collect();
        let places = match self.mode {
            Mode::Versus => common::versus_places(&entries),
            Mode::Arcade => {
                let time_up = ctx.elapsed_ticks() >= self.mode.round_ticks();
                common::arcade_places(&entries, time_up)
            }
        };
        self.sappers
            .iter()
            .zip(places)
            .map(|(sapper, (placement, won))| Standing {
                player: sapper.player,
                placement,
                won,
                score: i64::from(self.value(sapper)),
                time_ms: None,
            })
            .collect()
    }

    /// Before the intro and after Play again: the round's mobs, labels and bombs go, and the
    /// largest arena stands empty, as the worldgen laid it, for the intro's shot.
    fn reset(&mut self, ctx: &mut Ctx) {
        self.clear(ctx.host);
        self.sappers.clear();
        self.started = 0;
        self.arena = Arena::empty(common::MAX_SIZE);
        self.lay(ctx.host);
    }

    /// The clock (red in its last seconds and while the arena shrinks), and each sapper's kills
    /// (points in the arcade).
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let entries = self
            .sappers
            .iter()
            .take(MAX_ENTRIES)
            .map(|sapper| HudEntry {
                label: ctx.name(sapper.player),
                value: self.value(sapper).to_string(),
                color: ctx.colour_of(sapper.player),
                you: sapper.player == viewer,
                out: sapper.hit || !ctx.is_alive(sapper.player),
            })
            .collect();
        let left = self.left(ctx);
        let objective = match self.mode {
            Mode::Versus => "bombercraft.hud.versus",
            Mode::Arcade => "bombercraft.hud.arcade",
        };
        Some(RoundHud {
            clock: common::clock(left),
            urgent: self.shrinking(ctx) || left <= common::URGENT_SECS * TICKS_PER_SECOND,
            entries,
            objective: objective.to_string(),
        })
    }

    /// For the trophies and the challenges of the hub: the kills, the crates and the power-ups,
    /// and the waves cleared in the arcade.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let Some(sapper) = self.sappers.iter().find(|s| s.player == standing.player) else {
            return Vec::new();
        };
        let mut stats = vec![
            ("kills".to_string(), i64::from(sapper.kills)),
            ("crates".to_string(), i64::from(sapper.crates)),
            ("power_ups".to_string(), i64::from(sapper.power_ups)),
        ];
        if self.mode == Mode::Arcade {
            stats.push(("waves".to_string(), i64::from(self.waves_cleared)));
        }
        stats
    }

    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        let stat = match self.mode {
            Mode::Versus => "bombercraft.results.kills",
            Mode::Arcade => "bombercraft.results.points",
        };
        ResultLine {
            score: standing.score.to_string(),
            stat: stat.to_string(),
        }
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let panel = Panel {
            mode: self.mode,
            left: self.left(ctx),
            shrinking: self.shrinking(ctx),
            wave: self.wave,
            foes: self.mobs.len(),
        };
        let rows: Vec<Row> = self
            .sappers
            .iter()
            .map(|sapper| Row {
                name: ctx.name(sapper.player),
                alive: ctx.is_alive(sapper.player) && !sapper.hit,
                kills: sapper.kills,
                points: sapper.points,
            })
            .collect();
        let kit = self
            .index_of(viewer)
            .filter(|_| ctx.is_alive(viewer))
            .map(|index| self.sappers[index].kit);
        common::sidebar(panel, &rows, kit)
    }
}

/// The mod: the kit's round of `Bombercraft`, with the clicks of the bombs handed to it.
struct Sapeurs {
    kit: MiniGame<Bombercraft>,
    bomb: ItemId,
}

impl Gameplay for Sapeurs {
    fn init(reg: &mut Registry) -> Self {
        let kit = <MiniGame<Bombercraft> as Gameplay>::init(reg);
        let bomb = item(common::BOMB_ITEM);
        reg.on_use_item(bomb);
        Sapeurs { kit, bomb }
    }

    fn use_item(&mut self, event: ItemUseEvent) {
        let state = self.kit.state();
        let playing = self.kit.phase() == Phase::Playing
            && state
                .roster
                .get(event.player)
                .is_some_and(|member| member.alive());
        if playing && event.item == self.bomb {
            let now = state.roster.elapsed;
            self.kit
                .game_mut()
                .drop_bomb(&mut ModHost, event.player, event.against, now);
        }
    }

    fn command(&mut self, name: &str, args: &[String], player: PlayerId) -> Result<String, String> {
        Gameplay::command(&mut self.kit, name, args, player)
    }

    fn chat(&mut self, player: PlayerId, message: &str) {
        Gameplay::chat(&mut self.kit, player, message);
    }

    fn tick(&mut self, now: u64) {
        Gameplay::tick(&mut self.kit, now);
    }

    fn player_joined(&mut self, player: PlayerId) {
        Gameplay::player_joined(&mut self.kit, player);
    }

    fn player_left(&mut self, player: PlayerId) {
        Gameplay::player_left(&mut self.kit, player);
    }

    fn player_died(&mut self, player: PlayerId, killer: Option<PlayerId>) {
        Gameplay::player_died(&mut self.kit, player, killer);
    }

    fn player_respawned(&mut self, player: PlayerId) {
        Gameplay::player_respawned(&mut self.kit, player);
    }

    fn queue_result(&mut self, player: PlayerId, outcome: QueueOutcome) {
        Gameplay::queue_result(&mut self.kit, player, outcome);
    }

    fn report_result(&mut self, credited: Result<Vec<Credit>, String>) {
        Gameplay::report_result(&mut self.kit, credited);
    }

    fn save(&self) -> Vec<u8> {
        Gameplay::save(&self.kit)
    }

    fn load(&mut self, state: &[u8]) {
        Gameplay::load(&mut self.kit, state);
    }
}

rustcraft_modapi::gameplay!(Sapeurs);
