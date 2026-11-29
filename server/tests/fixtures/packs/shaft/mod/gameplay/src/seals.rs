//! The two seals of the shaft, which open when given their keys with right clicks: one for the
//! mouth, three for the second. A click holding a key gives it; once the seal has all its keys,
//! its whole disc goes, with a sound and a title.

use common::Site;
use rustcraft_modapi::prelude::*;

/// The keys the mouth's seal and the second one want.
pub const KEYS_NEEDED: [u32; 2] = [1, 3];

/// The cells of a seal's disc, at most, that its opening removes.
const DISC_CELLS: u32 = 4096;

/// A right click on a seal: the key held, if it is one, is given to the seal, which opens once
/// it has all it wants, or tells the player how many more it wants. `keys` are the keys given to
/// each seal so far.
pub fn use_seal(keys: &mut [u32; 2], site: &Site, event: UseEvent) {
    let seal = which(site, event.pos);
    let key = item("abyss_key");
    if event.held == Some(key) && players::take_item(event.player, key, 1) == 1 {
        keys[seal] += 1;
    }
    let wanted = KEYS_NEEDED[seal].saturating_sub(keys[seal]);
    if wanted > 0 {
        players::tell(
            event.player,
            &format!("The seal wants {wanted} more key(s)"),
        );
        return;
    }
    world::flood_remove(event.pos, &[event.block], DISC_CELLS);
    let at = Vec3 {
        x: event.pos.x as f32 + 0.5,
        y: event.pos.y as f32 + 0.5,
        z: event.pos.z as f32 + 0.5,
    };
    client::play_sound("abyss/seal_open", at, 1.0);
    client::show_title(event.player, "The seal gives way", "");
}

/// What `/abyss` tells of the seal `seal`: open, or the keys it was given of those it wants.
pub fn state(keys: &[u32; 2], seal: usize) -> String {
    if keys[seal] >= KEYS_NEEDED[seal] {
        "open".to_owned()
    } else {
        format!("closed, {}/{} keys", keys[seal], KEYS_NEEDED[seal])
    }
}

/// Which seal the cell `pos` is in: 0 for the mouth's, above `top - 10`, 1 for the second one
/// below it.
fn which(site: &Site, pos: BlockPos) -> usize {
    usize::from(pos.y < site.top - 10)
}
