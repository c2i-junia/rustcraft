//! The probe mod of the server's tests: `/probe` and its words do what a test needs a mod to do.

use rustcraft_modapi::prelude::*;

/// How `/probe` is written.
const USAGE: &str = "/probe count | set <x> <y> <z> <block> | where | loop | panic | alloc <MiB>";

/// The probe's state.
#[derive(Default, Serialize, Deserialize)]
pub struct Probe {
    /// How many times `/probe` ran.
    count: u32,
}

impl Gameplay for Probe {
    fn init(reg: &mut Registry) -> Self {
        reg.command("probe", USAGE);
        Self::default()
    }

    fn command(&mut self, _: &str, args: &[String], player: PlayerId) -> Result<String, String> {
        self.count += 1;
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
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
            ["where"] => {
                let at = players::position(player).ok_or("no such player")?;
                let (x, y, z) = (
                    at.x.floor() as i32,
                    at.y.floor() as i32,
                    at.z.floor() as i32,
                );
                Ok(format!("{x} {y} {z}"))
            }
            ["loop"] => loop {
                std::hint::spin_loop();
            },
            ["panic"] => panic!("probe panicked"),
            ["alloc", mib] => {
                let bytes = vec![1u8; number::<usize>(mib)? << 20];
                std::hint::black_box(&bytes);
                Ok("ok".to_owned())
            }
            _ => Err(USAGE.to_owned()),
        }
    }

    fn save(&self) -> Vec<u8> {
        state::to_bytes(self)
    }

    fn load(&mut self, bytes: &[u8]) {
        if let Some(saved) = state::from_bytes(bytes) {
            *self = saved;
        }
    }
}

/// The number `word` writes.
fn number<T: std::str::FromStr>(word: &str) -> Result<T, String> {
    word.parse().map_err(|_| format!("{word} is not a number"))
}
