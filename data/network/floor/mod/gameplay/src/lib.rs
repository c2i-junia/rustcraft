//! Breaking Ground's gameplay, as the pack's `gameplay.wasm`: a round of the kit of the
//! mini-games (`docs/MINIGAMES.md`). Each player starts on the top floor of snow with a shovel;
//! the snow it stands on crumbles a moment later; whoever falls below the last floor is out, and
//! the last one up wins.

use common::Viewer;
use rustcraft_minigame_kit::hud::{default_hud, survival_line};
use rustcraft_minigame_kit::{
    rule, Ctx, Game, MiniGame, ResultLine, Settings, Standing, TICKS_PER_SECOND,
};
use rustcraft_modapi::client::RoundHud;
use rustcraft_modapi::prelude::*;

/// The tool each player gets: quick on snow, and never worn out within a round.
const SHOVEL: &str = "diamond_shovel";

/// The state of the round: the blocks it plays with, and the snow crumbling under the players.
#[derive(Serialize, Deserialize)]
struct Floor {
    snow: BlockId,
    shovel: ItemId,
    /// The cells of snow a player stood on, with the tick of the round they vanish at.
    crumbling: Vec<([i32; 3], u64)>,
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

fn array(at: Vec3) -> [f32; 3] {
    [at.x, at.y, at.z]
}

impl Game for Floor {
    fn setup(_: &mut Registry) -> Self {
        // nothing but the snow and the fall: no blows, no hunger, no mob, nothing dropped (the
        // snow gives no snowball), no harm from a fall onto the next floor
        for (rule, value) in [
            ("pvp", false),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
        ] {
            rules::set(rule, value);
        }
        Floor {
            snow: block("snow"),
            shovel: item(SHOVEL),
            crumbling: Vec::new(),
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("Breaking Ground", 2, 12, vec3(common::WAITING_SPAWN));
        settings.spectator_spawn = vec3(common::SPECTATOR_SPAWN);
        settings.display_name = "floor.name".to_string();
        settings.intro_goal = "floor.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(SHOVEL, "floor.intro.dig"),
            rule("snow", "floor.intro.crumble"),
            rule("feather", "floor.intro.fall"),
        ];
        settings
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        self.crumbling.clear();
        let players = ctx.alive();
        for (&player, at) in players.iter().zip(common::start_positions(players.len())) {
            ctx.host.teleport(player, vec3(at));
            ctx.host.set_game_mode(player, GameMode::Survival);
            ctx.host.give_item(player, self.shovel, 1);
        }
        ctx.tell_all("Dig the snow under the others: the last one standing wins");
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.elapsed_ticks();
        for player in ctx.alive() {
            let Some(at) = ctx.host.position(player).map(array) else {
                continue;
            };
            if common::is_out(at) {
                let name = ctx.name(player);
                ctx.eliminate(player);
                let left = ctx.alive().len();
                ctx.tell_all(&format!("{name} fell! {left} left"));
                continue;
            }
            if now < common::GRACE_TICKS {
                continue;
            }
            for cell in common::cells_under(at) {
                if !self.crumbling.iter().any(|(other, _)| *other == cell)
                    && world::get_block(pos(cell)) == self.snow
                {
                    self.crumbling.push((cell, now + common::CRUMBLE_TICKS));
                }
            }
        }
        self.crumbling.retain(|&(cell, at)| {
            if at > now {
                return true;
            }
            if world::get_block(pos(cell)) == self.snow {
                world::set_block(pos(cell), AIR);
            }
            false
        });
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        ctx.alive().len() <= 1
    }

    /// The players chose to play again: the snow comes back where it went.
    fn reset(&mut self, _: &mut Ctx) {
        self.crumbling.clear();
        for cell in common::snow_cells() {
            if world::get_block(pos(cell)) != self.snow {
                world::set_block(pos(cell), self.snow);
            }
        }
    }

    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let mut hud = default_hud(ctx, viewer)?;
        hud.objective = "floor.hud.objective".to_string();
        Some(hud)
    }

    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        survival_line(standing)
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        ctx.survival_standings()
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let alive: Vec<String> = ctx
            .alive()
            .into_iter()
            .map(|player| ctx.name(player))
            .collect();
        let viewer = if ctx.is_alive(viewer) {
            Viewer::On(
                ctx.host
                    .position(viewer)
                    .and_then(|at| common::floor_of(array(at))),
            )
        } else {
            Viewer::Spectating
        };
        common::sidebar(
            ctx.elapsed_ticks() / TICKS_PER_SECOND,
            &alive,
            ctx.participants().len(),
            viewer,
        )
    }
}

rustcraft_modapi::gameplay!(MiniGame<Floor>);
