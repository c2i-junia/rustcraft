//! The saved maps of the packs (`maps` of the mod API): a pack's `maps/<name>.ron`, read by the
//! store of its mod, placed and reset in the world's `placed_maps` (`world::saved_map`), and laid
//! into the chunks of their boxes as these load (`lay_maps_system`).

use std::sync::Arc;

use bevy::math::IVec3;
use bevy::prelude::*;

use super::host::{block_pos, in_world, Quota, WORLD_EXTENT};
use super::runtime::rustcraft::modapi::maps;
use super::runtime::rustcraft::modapi::types::{BlockPos, Region};
use super::runtime::HostState;
use crate::world::data::ServerWorldMap;
use crate::world::saved_map::{is_map_name, Placement, SavedMap, PLACEMENTS_PER_PACK};

impl HostState {
    /// The saved map `name` of the pack, read from its folder the first time, or why it cannot
    /// be.
    fn saved_map(&mut self, name: &str) -> Result<Arc<SavedMap>, String> {
        if let Some(map) = self.maps.get(name) {
            return Ok(map.clone());
        }
        if !is_map_name(name) {
            return Err(format!(
                "{name:?} is no name of a map: 1 to 64 of a-z, 0-9, _ and -"
            ));
        }
        let dir = self
            .dir
            .as_ref()
            .ok_or_else(|| "this pack has no folder".to_string())?;
        let file = dir.join("maps").join(format!("{name}.ron"));
        let text = std::fs::read_to_string(&file)
            .map_err(|err| format!("cannot read maps/{name}.ron: {err}"))?;
        let map =
            Arc::new(SavedMap::parse(&text).map_err(|err| format!("maps/{name}.ron: {err}"))?);
        self.maps.insert(name.to_string(), map.clone());
        Ok(map)
    }

    /// Spends the cells of `map` of the quota of the tick, or says it is spent.
    fn spend_map(&mut self, map: &SavedMap) -> Result<(), String> {
        let cells = (map.size.x * map.size.y * map.size.z) as u32;
        if self.spent.spend_many(Quota::MapCells, cells) {
            Ok(())
        } else {
            Err("the cells of saved maps of this tick are spent".to_string())
        }
    }
}

impl maps::Host for HostState {
    fn info(&mut self, name: String) -> Result<maps::MapInfo, String> {
        let map = self.saved_map(&name)?;
        Ok(maps::MapInfo {
            size: block_pos(map.size),
            marks: map
                .marks
                .iter()
                .map(|(name, at)| maps::MapMark {
                    name: name.clone(),
                    at: block_pos(*at),
                })
                .collect(),
        })
    }

    fn place(&mut self, name: String, at: BlockPos, turns: u8) -> Result<u64, String> {
        let map = self.saved_map(&name)?;
        let origin = in_world(at).ok_or_else(|| "past the edge of the world".to_string())?;
        if turns > 3 {
            return Err(format!("{turns} quarter turns: 0 to 3"));
        }
        let placement = Placement::new(origin, turns, map.size);
        if placement.bounds().1.max_element() > WORLD_EXTENT {
            return Err("past the edge of the world".to_string());
        }
        self.spend_map(&map)?;
        let world = &mut self.world;
        world
            .placed_maps
            .place(&self.pack, map, placement, &mut world.chunks)
            .map(|(id, _)| id)
            .ok_or_else(|| format!("{PLACEMENTS_PER_PACK} maps are placed already: forget one"))
    }

    fn reset(&mut self, placement: u64) -> Result<u32, String> {
        let map = self
            .world
            .placed_maps
            .get(&self.pack, placement)
            .map(|placed| placed.map.clone())
            .ok_or_else(|| format!("no map is placed as {placement}"))?;
        self.spend_map(&map)?;
        let world = &mut self.world;
        Ok(world
            .placed_maps
            .reset(&self.pack, placement, &mut world.chunks)
            .unwrap_or_default())
    }

    fn bounds(&mut self, placement: u64) -> Option<Region> {
        let placed = self.world.placed_maps.get(&self.pack, placement)?;
        let (min, max) = placed.placement.bounds();
        Some(Region {
            min: block_pos(min),
            max: block_pos(max),
        })
    }

    fn mark(&mut self, placement: u64, name: String) -> Option<BlockPos> {
        let placed = self.world.placed_maps.get(&self.pack, placement)?;
        let at: IVec3 = *placed.map.marks.get(&name)?;
        Some(block_pos(placed.placement.to_world(at)))
    }

    fn pending(&mut self, placement: u64) -> Option<u32> {
        let placed = self.world.placed_maps.get(&self.pack, placement)?;
        Some(placed.pending() as u32)
    }

    fn forget(&mut self, placement: u64) {
        self.world.placed_maps.forget(&self.pack, placement);
    }
}

/// Lays the saved maps the mods placed into the chunks of their boxes that loaded since:
/// generated, or read back. Runs before the world is sent, so that a chunk goes out with them.
pub fn lay_maps_system(mut world_map: ResMut<ServerWorldMap>) {
    if !world_map.placed_maps.has_pending() {
        return;
    }
    let world = world_map.as_mut();
    world.placed_maps.lay_loaded(&mut world.chunks);
}
