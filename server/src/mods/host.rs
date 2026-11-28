//! The imports of the mods (`crates/modapi/wit/modapi.wit`), on the data of their store.

use bevy::math::IVec3;
use bevy::prelude::*;
use shared::content::{content, mob_name};
use shared::world::{global_block_to_chunk_pos, BlockData, BlockDirection, BlockId, MobKind};

use super::runtime::rustcraft::modapi::types::{BlockPos, PlayerId, Vec3 as WitVec3};
use super::runtime::rustcraft::modapi::{
    content as wit_content, log, players, registry, types, world,
};
use super::runtime::{HostState, Outgoing};

/// The number of air in the contract.
const AIR: u16 = 0xFFFF;

fn ivec(pos: BlockPos) -> IVec3 {
    IVec3::new(pos.x, pos.y, pos.z)
}

impl types::Host for HostState {}

impl log::Host for HostState {
    fn log(&mut self, level: log::Level, message: String) {
        let pack = &self.pack;
        match level {
            log::Level::Info => info!("Mod {pack}: {message}"),
            log::Level::Warn => {
                warn!("Mod {pack}: {message}");
                self.last_warning = Some(message);
            }
            log::Level::Error => {
                error!("Mod {pack}: {message}");
                self.last_error = Some(message);
            }
        }
    }
}

impl wit_content::Host for HostState {
    fn block(&mut self, name: String) -> Option<u16> {
        content().block_named(&name).map(|id| id.index() as u16)
    }

    fn item(&mut self, name: String) -> Option<u16> {
        content().item_named(&name).map(|id| id.index() as u16)
    }

    fn mob(&mut self, name: String) -> Option<u16> {
        MobKind::ALL
            .into_iter()
            .find(|kind| mob_name(*kind) == name)
            .map(|kind| kind.index() as u16)
    }
}

impl registry::Host for HostState {
    fn command(&mut self, name: String, usage: String) -> wasmtime::Result<()> {
        if !self.registering {
            wasmtime::bail!("the registry is open during init only");
        }
        self.commands.push((name, usage));
        Ok(())
    }
}

impl world::Host for HostState {
    fn now(&mut self) -> u64 {
        self.now
    }

    fn get_block(&mut self, pos: BlockPos) -> u16 {
        self.world
            .chunks
            .get_block(ivec(pos))
            .map_or(AIR, |block| block.id.index() as u16)
    }

    fn set_block(&mut self, pos: BlockPos, block: u16) -> bool {
        let pos = ivec(pos);
        let chunks = &mut self.world.chunks;
        if chunks.chunk(global_block_to_chunk_pos(&pos)).is_none() {
            return false;
        }
        if block == AIR {
            chunks.remove_block(pos);
        } else if usize::from(block) < content().blocks.len() {
            chunks.set_block(
                pos,
                BlockData::new(BlockId::from_index(block), BlockDirection::Front),
            );
        } else {
            return false;
        }
        true
    }
}

impl players::Host for HostState {
    fn name(&mut self, player: PlayerId) -> Option<String> {
        self.world.players.get(&player).map(|p| p.name.clone())
    }

    fn position(&mut self, player: PlayerId) -> Option<WitVec3> {
        self.world.players.get(&player).map(|p| WitVec3 {
            x: p.position.x,
            y: p.position.y,
            z: p.position.z,
        })
    }

    fn tell(&mut self, player: PlayerId, message: String) {
        self.outbox.push(Outgoing::Tell {
            player,
            text: message,
        });
    }
}
