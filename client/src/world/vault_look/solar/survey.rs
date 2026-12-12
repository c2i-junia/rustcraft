//! The true ground of the planet the player is on, read from its chunks a few texels a frame and
//! painted over the one drawn from its pack's words (`bake::PlanetGround`): who takes off sees the
//! craters left, not others, once past the crossing out of its frame.

use bevy::prelude::*;
use shared::world::solar::{Frame, Planet};
use shared::world::{BlockId, ChunkMap};

use super::bake::{linear, texel_way, texels, Ground};
use super::ball::{BallBakes, PLANET_SIDE};
use crate::ui::hud::minimap::colors::MinimapColors;
use crate::world::solar::SolarSight;
use crate::world::ClientWorldMap;

/// How many texels are read each frame, and how many that changed are painted at once.
const PER_FRAME: usize = 256;
const PAINTED_AT_ONCE: usize = 48_000;
/// How far from where the ground is painted its true surface is looked for, in blocks.
const REACH: i32 = 48;

/// What was seen of the ground of a planet, and not painted yet.
#[derive(Resource, Default)]
pub struct Survey {
    rank: usize,
    next: usize,
    seen: Vec<(u32, Ground)>,
}

/// The block on the surface of `planet` toward `way`, and its height over the ball, looked for
/// from `height`: none where its chunk is not loaded.
pub fn surface(map: &ChunkMap, planet: &Planet, way: Vec3, height: f32) -> Option<(BlockId, f32)> {
    let block = |height: f32| {
        let at = planet.body.middle() + way * (planet.body.half + height);
        let pos = at.floor().as_ivec3();
        map.chunk(shared::world::global_block_to_chunk_pos(&pos))?;
        Some(map.get_block(pos).map(|block| block.id))
    };
    let mut found = block(height)?;
    let up = if found.is_some() { 1. } else { -1. };
    for step in 1..=REACH {
        let at = height + up * step as f32;
        match (found, block(at)?) {
            // the last one going up, the first one going down
            (Some(last), None) => return Some((last, at - 0.5)),
            (None, Some(first)) => return Some((first, at + 0.5)),
            (_, now) => found = now,
        }
    }
    None
}

/// Reads the ground of the planet whose frame the camera is in, and has it painted once enough
/// of it changed, or all of it was read, or the camera leaves.
pub fn survey_system(
    sight: Res<SolarSight>,
    map: Res<ClientWorldMap>,
    colours: Option<Res<MinimapColors>>,
    mut bakes: ResMut<BallBakes>,
    mut survey: ResMut<Survey>,
) {
    let (Some(sight), Some(colours)) = (&sight.0, colours) else {
        return;
    };
    let survey = &mut *survey;
    let here = match sight.frame {
        Frame::Planet(rank) => Some(rank),
        _ => None,
    };
    let mut paint = here != Some(survey.rank);
    if let Some(rank) = here.filter(|_| survey.seen.is_empty() || !paint) {
        survey.rank = rank;
        let Some(ground) = bakes.ground(rank) else {
            return;
        };
        let planet = &sight.solar.planets[rank];
        for _ in 0..PER_FRAME {
            let index = survey.next;
            survey.next = (index + 1) % texels(PLANET_SIDE);
            paint |= survey.next == 0;
            let known = ground[index];
            let way = texel_way(PLANET_SIDE, index);
            let Some((block, height)) = surface(&map.blocks, planet, way, known.height) else {
                continue;
            };
            let color = linear(colours.get(block));
            if (height - known.height).abs() > 0.6 || color.distance(known.color) > 0.02 {
                let seen = Ground {
                    color,
                    shine: 0.,
                    height,
                };
                survey.seen.push((index as u32, seen));
            }
        }
        paint |= survey.seen.len() >= PAINTED_AT_ONCE;
    }
    if paint && !survey.seen.is_empty() {
        bakes.paint_seen(survey.rank, &mut survey.seen);
    }
}
