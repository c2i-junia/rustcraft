//! Where a thread of `/claude` works, told to the game as it calls a tool that names a place
//! (`ClaudeNews::Activity`): the game shows Claude's spark or the builder of an agent there. One
//! for each call at most; a build tells one for each layer it lays (`crate::world_edit`).

use bevy::math::{IVec3, Vec3};
use shared::world::world_edit::EditBox;
use shared::world::ChunkMap;
use shared::world::{MobId, ServerMob};

use bevy::platform::collections::HashMap;
use shared::claude::ActivityKind;

use super::api::Request;

/// A place a thread works at: what it does there, the point and the box, both corners included.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub kind: ActivityKind,
    pub at: Vec3,
    pub area: Option<(IVec3, IVec3)>,
}

/// The middle of the cell `at`.
fn middle(at: IVec3) -> Vec3 {
    at.as_vec3() + 0.5
}

/// The middle of the box between `a` and `b`, both included.
pub fn middle_of(a: IVec3, b: IVec3) -> Vec3 {
    (a.min(b).as_vec3() + b.max(a).as_vec3() + 1.0) / 2.0
}

/// The middle of the top of the box `area`: where its builder stands.
pub fn top_of(area: EditBox) -> Vec3 {
    let middle = middle_of(area.min, area.max);
    Vec3::new(middle.x, area.max.y as f32 + 1.0, middle.z)
}

/// What the world holds that tells where a call works.
pub struct Around<'a> {
    pub chunks: &'a ChunkMap,
    pub mobs: &'a HashMap<MobId, ServerMob>,
    /// Where a search that names no place starts from.
    pub searched_from: Vec3,
    /// The height of the feet of the player as they asked for the work: that of the land where
    /// its ground is not known.
    pub feet_y: f32,
}

/// Where `request` reads the world, fills a block or uses the hands of the player, if it names a
/// place. `look` and `build` tell theirs where they are taken.
pub fn place_of(request: &Request, around: &Around) -> Option<Place> {
    let read = |at: Vec3, area: Option<(IVec3, IVec3)>| Place {
        kind: ActivityKind::Read,
        at,
        area,
    };
    Some(match request {
        Request::Blocks { min, max } => {
            let (a, b) = (IVec3::from(*min), IVec3::from(*max));
            read(middle_of(a, b), Some((a.min(b), a.max(b))))
        }
        Request::Terrain { min, max, .. } => {
            let (x0, x1) = (min[0].min(max[0]), min[0].max(max[0]));
            let (z0, z1) = (min[1].min(max[1]), min[1].max(max[1]));
            let (x, z) = ((x0 + x1).div_euclid(2), (z0 + z1).div_euclid(2));
            let y = match super::survey::ground_at(around.chunks, x, z) {
                Some(ground) => ground + 1,
                None => around.feet_y.floor() as i32,
            };
            let (a, b) = (IVec3::new(x0, y, z0), IVec3::new(x1, y, z1));
            let middle = middle_of(a, b);
            read(Vec3::new(middle.x, y as f32, middle.z), Some((a, b)))
        }
        Request::Find { near, .. } | Request::Mobs { near, .. } => {
            let at = near.map_or(around.searched_from, |near| middle(IVec3::from(near)));
            read(at, None)
        }
        Request::Inspect { at } => read(middle(IVec3::from(*at)), None),
        Request::Furnish(order) => Place {
            kind: ActivityKind::Furnish,
            at: middle(IVec3::from(order.at)),
            area: None,
        },
        Request::Act { steps } => {
            let at = steps
                .iter()
                .find_map(|step| match (&step.block, &step.mob) {
                    (Some(block), _) => Some(middle(IVec3::from(*block))),
                    (None, Some(mob)) => {
                        let mob = around.mobs.get(&mob.parse::<MobId>().ok()?)?;
                        Some(mob.position)
                    }
                    (None, None) => None,
                })?;
            Place {
                kind: ActivityKind::Hands,
                at,
                area: None,
            }
        }
        _ => return None,
    })
}
