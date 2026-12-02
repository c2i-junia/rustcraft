//! A pack of the tests, not a mode of the network: a round of the kit in a saved room
//! (`maps/room.ron`), laid when the mod starts, the players waiting in it. The round makes a
//! Stumpling appear at the room's `boss` mark, its bar at the top of every player's screen, and
//! ends once it is beaten, or when no player is left. Playing again puts the room back as it was
//! saved.

use rustcraft_minigame_kit::{
    Arena, BarColour, BossFight, BossState, Ctx, Game, MiniGame, ModHost, Settings, Standing,
};
use rustcraft_modapi::prelude::*;

/// The lowest corner of the room: its floor at y 63, its middle over the origin.
const AT: BlockPos = BlockPos {
    x: -6,
    y: 63,
    z: -6,
};
/// Where the players wait: on the floor of the room, by its door.
const WAITING_SPAWN: Vec3 = Vec3 {
    x: 0.5,
    y: 64.0,
    z: -3.5,
};

#[derive(Serialize, Deserialize)]
struct BossRoom {
    arena: Arena,
    sword: ItemId,
    boss: MobKind,
    fight: Option<BossFight>,
    beaten: bool,
}

impl Game for BossRoom {
    fn setup(_: &mut Registry) -> Self {
        for (rule, value) in [
            ("mob_spawning", false),
            ("pvp", false),
            ("hunger", false),
            ("daylight_cycle", false),
            ("weather", false),
        ] {
            rules::set(rule, value);
        }
        // laid at once, so that the players wait in it: its chunks get it as they load
        let mut arena = Arena::new("room", AT, 0);
        if let Err(err) = arena.lay(&mut ModHost) {
            log::warn(&format!("the room could not be laid: {err}"));
        }
        BossRoom {
            arena,
            sword: item("iron_sword"),
            boss: mob("stumpling"),
            fight: None,
            beaten: false,
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("Boss room", 1, 4, WAITING_SPAWN);
        settings.intro_secs = 0;
        settings
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        self.beaten = false;
        let door = self.arena.mark(ctx.host, "enter").unwrap_or(WAITING_SPAWN);
        for player in ctx.alive() {
            // looking into the room, toward the boss
            ctx.host.teleport_facing(player, door, 180.0, 10.0);
            ctx.host.give_item(player, self.sword, 1);
        }
        let Some(lair) = self.arena.mark(ctx.host, "boss") else {
            return;
        };
        let title = LangText {
            key: "mob.Stumpling".to_string(),
            args: Vec::new(),
        };
        self.fight = BossFight::spawn(ctx.host, self.boss, lair, title, BarColour::Braise);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let viewers = ctx.participants();
        // the fight is kept until the next round: its end removes what is left of the boss
        if let (false, Some(fight)) = (self.beaten, &mut self.fight) {
            self.beaten = fight.update(ctx.host, &viewers) == BossState::Beaten;
        }
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        self.beaten || ctx.alive().is_empty()
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        ctx.participants()
            .into_iter()
            .map(|player| Standing {
                player,
                placement: 1,
                won: self.beaten,
                score: self.beaten as i64,
                time_ms: None,
            })
            .collect()
    }

    /// The players chose to play again: the room as it was saved, the boss of the last round
    /// gone.
    fn reset(&mut self, ctx: &mut Ctx) {
        if let Err(err) = self.arena.lay(ctx.host) {
            ctx.host
                .log(&format!("the room could not be put back: {err}"));
        }
        if let Some(mut fight) = self.fight.take() {
            fight.end(ctx.host);
        }
        self.beaten = false;
    }
}

rustcraft_modapi::gameplay!(MiniGame<BossRoom>);
