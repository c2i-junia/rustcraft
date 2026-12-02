//! A picture of an oak door in a low wall, at noon: the landscape behind it shows through the
//! panes of its window (#196). Saved with `UI_SNAPSHOTS=1`, as `door_window`.

use bevy::prelude::*;
use shared::world::{BlockData, BlockDirection, BlockId};

use super::caves::{place, settled_world, shoot};
use super::shaders::{hour, surface};
use crate::world::ClientWorldMap;

#[test]
#[ignore = "a picture for a human: UI_SNAPSHOTS=1 cargo test -p client e2e::doors -- --ignored"]
fn snapshot_a_door_window() {
    let (mut h, camera) = settled_world();
    let ground = surface(h.world().resource::<ClientWorldMap>(), 0, -3)
        .expect("the ground")
        .0;
    let block = |id| Some(BlockData::new(id, BlockDirection::Front));
    let mut blocks = vec![
        (IVec3::new(0, ground + 1, -3), block(BlockId::Door)),
        (IVec3::new(0, ground + 2, -3), block(BlockId::DoorTop)),
    ];
    for x in [-2, -1, 1, 2] {
        for y in ground + 1..=ground + 2 {
            blocks.push((IVec3::new(x, y, -3), block(BlockId::Cobblestone)));
        }
    }
    place(&mut h, blocks);
    let eye = Vec3::new(0.5, ground as f32 + 2.6, 0.2);
    let window = Vec3::new(0.5, ground as f32 + 2.5, -3.0);
    shoot(&mut h, camera, eye, window, hour(0.75));
    h.snapshot("door_window");
}
