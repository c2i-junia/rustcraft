//! The probe mod of the server's tests: `/probe` and its words do what a test needs a mod to do.

use rustcraft_modapi::prelude::*;

/// How `/probe` is written.
const USAGE: &str = "/probe count | version | set <x> <y> <z> <block> | fill <dx0> <dy0> <dz0> \
                     <dx1> <dy1> <dz1> <block>... | where | loop | panic | panic-on-save | alloc <MiB> | \
                     register";

/// The probe's state. `VERSION`, which `/probe version` answers, tells a build from another,
/// so that a test sees which one a reload put in place.
#[derive(Default, Serialize, Deserialize)]
pub struct Probe<const VERSION: u32> {
    /// How many times `/probe` ran, `/probe version` left out.
    pub count: u32,
    /// Set by `/probe panic-on-save`: its next `save` panics.
    #[serde(skip)]
    panic_on_save: bool,
}

impl<const VERSION: u32> Gameplay for Probe<VERSION> {
    fn init(reg: &mut Registry) -> Self {
        reg.command("probe", USAGE);
        Self::default()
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
