//! The probe mod of the server's tests: `/probe` and its words do what a test needs a mod to do,
//! and its hooks: a right click on `probe_seal` with a stone held takes the stone and removes
//! the seal and the seals joined to it; a random tick turns a torch into `probe_block`; a timer
//! counts every 20 ticks; `/locate probe` answers (123, 64, -45); `/probe spawn` makes a
//! `probe_moth` appear where the caller stands. The hooks of the blocks are
//! registered only when the content has the pack's blocks, which a test may leave out.

use rustcraft_modapi::bindings::rustcraft::modapi::content as names;
use rustcraft_modapi::prelude::*;

/// How `/probe` is written.
const USAGE: &str = "/probe count | version | set <x> <y> <z> <block> | fill <dx0> <dy0> <dz0> \
                     <dx1> <dy1> <dz1> <block>... | where | show | spawn | ticks | timer | loop | \
                     panic | panic-on-save | alloc <MiB> | register";

/// Where `/locate probe` finds the place `probe`.
const PROBE_PLACE: BlockPos = BlockPos {
    x: 123,
    y: 64,
    z: -45,
};

/// The probe's state. `VERSION`, which `/probe version` answers, tells a build from another,
/// so that a test sees which one a reload put in place.
#[derive(Default, Serialize, Deserialize)]
pub struct Probe<const VERSION: u32> {
    /// How many times `/probe` ran, `/probe version` left out.
    pub count: u32,
    /// Set by `/probe panic-on-save`: its next `save` panics.
    #[serde(skip)]
    panic_on_save: bool,
    /// The calls of `random_ticks`, and the ticks they held, which `/probe ticks` answers.
    #[serde(skip)]
    random_calls: u32,
    #[serde(skip)]
    random_ticks: u32,
    /// The calls of `tick`, which `/probe timer` answers.
    #[serde(skip)]
    timer: u32,
}

impl<const VERSION: u32> Gameplay for Probe<VERSION> {
    fn init(reg: &mut Registry) -> Self {
        reg.command("probe", USAGE);
        if let Some(seal) = names::block("probe_seal") {
            reg.on_use(seal);
        }
        if names::block("probe_block").is_some() {
            reg.on_random_tick(block("torch"));
        }
        reg.every(20);
        reg.locate_place("probe");
        Self::default()
    }

    fn use_block(&mut self, event: UseEvent) {
        let stone = item("stone");
        if event.held == Some(stone) && players::take_item(event.player, stone, 1) == 1 {
            world::flood_remove(event.pos, &[event.block], 4096);
        }
    }

    fn random_ticks(&mut self, events: &[TickEvent]) {
        self.random_calls += 1;
        self.random_ticks += events.len() as u32;
        let (torch, probe_block) = (block("torch"), block("probe_block"));
        for event in events.iter().filter(|event| event.block == torch) {
            world::set_block(event.pos, probe_block);
        }
    }

    fn tick(&mut self, _now: u64) {
        self.timer += 1;
    }

    fn locate(&mut self, place: &str, _from: BlockPos) -> Option<BlockPos> {
        (place == "probe").then_some(PROBE_PLACE)
    }

    fn command(&mut self, _: &str, args: &[String], player: PlayerId) -> Result<String, String> {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        if args[..] == ["version"] {
            return Ok(VERSION.to_string());
        }
        self.count += 1;
        match args[..] {
            ["count"] => Ok(self.count.to_string()),
            ["set", x, y, z, name] => {
                let pos = BlockPos {
                    x: number(x)?,
                    y: number(y)?,
                    z: number(z)?,
                };
                if world::set_block(pos, block(name)) {
                    Ok("ok".to_owned())
                } else {
                    Err("not loaded".to_owned())
                }
            }
            // Boxes of blocks, 7 words each, from `dx0 dy0 dz0` to `dx1 dy1 dz1` from the block of
            // the caller, included
            ["fill", ref boxes @ ..] if !boxes.is_empty() && boxes.len() % 7 == 0 => {
                let at = block_of(player)?;
                for words in boxes.chunks(7) {
                    let offset = |i: usize| number::<i32>(words[i]);
                    let id = block(words[6]);
                    for x in offset(0)?..=offset(3)? {
                        for y in offset(1)?..=offset(4)? {
                            for z in offset(2)?..=offset(5)? {
                                let pos = BlockPos {
                                    x: at.x + x,
                                    y: at.y + y,
                                    z: at.z + z,
                                };
                                world::set_block(pos, id);
                            }
                        }
                    }
                }
                Ok("ok".to_owned())
            }
            // The title `Probe` over `sub`, and the sound of a depth tier where the caller is
            ["show"] => {
                let at = players::position(player).ok_or("no such player")?;
                client::show_title(player, "Probe", "sub");
                client::play_sound("ui/depth", at, 1.0);
                Ok("ok".to_owned())
            }
            ["spawn"] => {
                let at = players::position(player).ok_or("no such player")?;
                let feet = Vec3 {
                    y: at.y.floor(),
                    ..at
                };
                mobs::spawn(mob("probe_moth"), feet).ok_or("not spawned")?;
                Ok("ok".to_owned())
            }
            ["ticks"] => Ok(format!("{} {}", self.random_calls, self.random_ticks)),
            ["timer"] => Ok(self.timer.to_string()),
            ["where"] => {
                let at = block_of(player)?;
                Ok(format!("{} {} {}", at.x, at.y, at.z))
            }
            ["loop"] => loop {
                std::hint::spin_loop();
            },
            ["panic"] => panic!("probe panicked"),
            ["panic-on-save"] => {
                self.panic_on_save = true;
                Ok("ok".to_owned())
            }
            ["alloc", mib] => {
                let bytes = vec![1u8; number::<usize>(mib)? << 20];
                std::hint::black_box(&bytes);
                Ok("ok".to_owned())
            }
            // Out of `init`, where the host refuses it: through the bindings, since the SDK lends
            // its `Registry` to `init` alone
            ["register"] => {
                rustcraft_modapi::bindings::rustcraft::modapi::registry::command("late", "/late");
                Ok("registered".to_owned())
            }
            _ => Err(USAGE.to_owned()),
        }
    }

    fn save(&self) -> Vec<u8> {
        assert!(!self.panic_on_save, "probe panicked in save");
        state::to_bytes(self)
    }

    fn load(&mut self, bytes: &[u8]) {
        if let Some(saved) = state::from_bytes(bytes) {
            *self = saved;
        }
    }
}

/// The block `player` is in.
fn block_of(player: PlayerId) -> Result<BlockPos, String> {
    let at = players::position(player).ok_or("no such player")?;
    Ok(BlockPos {
        x: at.x.floor() as i32,
        y: at.y.floor() as i32,
        z: at.z.floor() as i32,
    })
}

/// The number `word` writes.
fn number<T: std::str::FromStr>(word: &str) -> Result<T, String> {
    word.parse().map_err(|_| format!("{word} is not a number"))
}
