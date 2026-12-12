//! The weather of the world, held by the server: it counts down and changes on its own, and
//! `/weather` sets it. The clients only hear its kind. During a thunderstorm the server also
//! draws the lightning strikes, so that every player sees the same ones; a lightning rod near
//! one draws it to itself (`power::strikes`).

use std::ops::RangeInclusive;

use bevy::prelude::*;
use bevy_renet::RenetServer;
use rand::seq::SliceRandom;
use rand::Rng;
use shared::messages::{PlayerId, ServerToClientMessage};
use shared::players::accessories::BACK_SLOT;
use shared::players::constants::STORM_CHARGE_MS;
use shared::players::game_mode::DamageSource;
use shared::players::wings::WingKind;
use shared::players::Player;
use shared::world::ItemId;
use shared::world::{
    next_kind, spell_ticks, under_a_veil, ChunkMap, SkyWell, WeatherKind, LIGHTNING_REACH,
};
use shared::CHUNK_SIZE;

use crate::init::ServerLobby;
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;
use crate::world::format::SavedWeather;
use crate::world::power::strikes::{rod_takes_strike, STRIKE_SOUND};
use crate::world::power::Power;

/// Ticks between two lightning strikes of a thunderstorm: 3 to 15 seconds.
pub const STRIKE_INTERVAL_TICKS: RangeInclusive<u32> = 60..=300;
/// How far from a player a strike lands, along the ground, in blocks.
const STRIKE_DISTANCE: RangeInclusive<f32> = 16.0..=160.0;
/// The weather and the ticks it has left before the next one.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct ServerWeather {
    pub kind: WeatherKind,
    pub ticks_left: u32,
    /// Ticks to the next lightning strike, counted during a thunderstorm only. Not saved: a
    /// storm loaded draws its own.
    pub strike_in: u32,
}

impl ServerWeather {
    /// The weather of a new world: clear, for a clear spell.
    #[cfg(test)]
    pub fn new(rng: &mut impl Rng) -> Self {
        Self::from_saved(None, rng)
    }

    /// The weather `saved` in a world, or that of a new world when it saved none.
    pub fn from_saved(saved: Option<SavedWeather>, rng: &mut impl Rng) -> Self {
        let saved = saved.unwrap_or_else(|| SavedWeather {
            kind: WeatherKind::Clear,
            ticks_left: spell_ticks(WeatherKind::Clear, rng),
        });
        Self {
            kind: saved.kind,
            ticks_left: saved.ticks_left,
            strike_in: rng.gen_range(STRIKE_INTERVAL_TICKS),
        }
    }

    /// What `world.ron` keeps of it.
    pub fn saved(&self) -> SavedWeather {
        SavedWeather {
            kind: self.kind,
            ticks_left: self.ticks_left,
        }
    }

    /// Puts `kind`, for a spell of the length it would naturally have.
    pub fn set(&mut self, kind: WeatherKind, rng: &mut impl Rng) {
        self.kind = kind;
        self.ticks_left = spell_ticks(kind, rng);
        self.strike_in = rng.gen_range(STRIKE_INTERVAL_TICKS);
    }

    /// One tick: the weather counts down, and changes once its time is out. The new kind, when
    /// it changed.
    pub fn tick(&mut self, rng: &mut impl Rng) -> Option<WeatherKind> {
        self.ticks_left = self.ticks_left.saturating_sub(1);
        if self.ticks_left > 0 {
            return None;
        }
        self.set(next_kind(self.kind, rng), rng);
        Some(self.kind)
    }

    /// One tick of lightning: during a thunderstorm, whether a strike falls on this tick.
    pub fn strike_due(&mut self, rng: &mut impl Rng) -> bool {
        if self.kind != WeatherKind::Thunder {
            return false;
        }
        self.strike_in = self.strike_in.saturating_sub(1);
        if self.strike_in > 0 {
            return false;
        }
        self.strike_in = rng.gen_range(STRIKE_INTERVAL_TICKS);
        true
    }
}

/// The highest block of the column at `x`, `z`, looked for from the top of its highest chunk
/// loaded down. `None` when that is not known: when the column holds no block in its chunks
/// loaded, when a chunk is missing between its top and its highest block, or when that block is
/// at the very top of the chunks loaded, as under a player deep down, the sky being somewhere
/// above.
pub fn struck_block(chunks: &ChunkMap, x: i32, z: i32) -> Option<IVec3> {
    let (chunk_x, chunk_z) = (x.div_euclid(CHUNK_SIZE), z.div_euclid(CHUNK_SIZE));
    let top = chunks
        .chunk_positions()
        .filter(|chunk| chunk.x == chunk_x && chunk.z == chunk_z)
        .map(|chunk| chunk.y)
        .max()?;
    let highest = (top + 1) * CHUNK_SIZE - 1;
    let mut y = highest;
    loop {
        if !chunks.is_chunk_loaded(IVec3::new(chunk_x, y.div_euclid(CHUNK_SIZE), chunk_z)) {
            return None;
        }
        let pos = IVec3::new(x, y, z);
        if chunks.get_block(pos).is_some() {
            return (y < highest).then_some(pos);
        }
        y -= 1;
    }
}

/// Where a strike lands: on the top block of a column drawn around one of the `players`, in
/// any direction and `STRIKE_DISTANCE` away. `None` without players, or when that column has
/// no block loaded: the strike is skipped.
pub fn draw_strike(players: &[Vec3], chunks: &ChunkMap, rng: &mut impl Rng) -> Option<IVec3> {
    let player = players.choose(rng)?;
    let angle = rng.gen_range(0.0..std::f32::consts::TAU);
    let column = player.xz() + Vec2::from_angle(angle) * rng.gen_range(STRIKE_DISTANCE);
    let column = column.floor().as_ivec2();
    struck_block(chunks, column.x, column.y)
}

/// The chance a strike that falls while a player glides on the Ember Wings under the open sky
/// goes to that player rather than to the ground around one.
pub const GLIDER_STRIKE_CHANCE: f64 = 0.25;
/// The health a strike takes from the player it hits, as a burn: two hearts.
pub const STRIKE_DAMAGE: u32 = 4;

/// Whether lightning may strike `player`: it glides on the Ember Wings worn on its back, with
/// nothing over its head up to the top of the loaded world.
pub fn may_be_struck(player: &Player, chunks: &ChunkMap) -> bool {
    if !player.is_gliding || player.inventory.wings() != Some(WingKind::Ember) {
        return false;
    }
    let column = player.position.floor().as_ivec3();
    struck_block(chunks, column.x, column.z)
        .is_none_or(|top| (top.y + 1) as f32 <= player.position.y - player.height / 2.0)
}

/// Lightning strikes `player`, which glides on the Ember Wings: it burns
/// (`STRIKE_DAMAGE`), and if it lives on, the wings on its back turn into the Storm Wings, their
/// enchantments kept, their charge full. Returns whether they turned.
pub fn strike_glider(player: &mut Player) -> bool {
    player.hurt(STRIKE_DAMAGE, DamageSource::Fire);
    if player.is_dead() {
        return false;
    }
    let Some(stack) = player.inventory.inner.get_mut(&BACK_SLOT) else {
        return false;
    };
    if stack.item_id != ItemId::Elytra {
        return false;
    }
    stack.item_id = ItemId::StormWings;
    player.footwork.storm_charge_ms = STORM_CHARGE_MS;
    true
}

/// Counts the weather down and tells the players when it changes, then lets a lightning
/// strike fall when one is due, told to the players within `LIGHTNING_REACH` of it: on a
/// glider on the Ember Wings out in the storm one time in four (`may_be_struck`), else near a
/// player, or on the lightning rod near there that takes it, heard too.
#[allow(clippy::too_many_arguments)]
pub fn weather_system(
    mut weather: ResMut<ServerWeather>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
    mut world_map: ResMut<ServerWorldMap>,
    rules: Option<Res<shared::world::WorldRules>>,
    mods: Option<Res<crate::mods::Mods>>,
    mut power: Option<ResMut<Power>>,
) {
    let mut rng = rand::thread_rng();
    // without `WorldRules::weather`, it stays as it is, its lightning included
    let changes = crate::world::rules::rules_of(rules.as_deref()).weather;
    if let Some(kind) = changes.then(|| weather.tick(&mut rng)).flatten() {
        info!("The weather turns to {}", kind.name());
        send_to_players(&mut server, &lobby, ServerToClientMessage::WeatherSet(kind));
    }
    if !weather.strike_due(&mut rng) {
        return;
    }
    // no weather comes through a veil: the lightning strikes nothing under one
    let wells: Vec<SkyWell> = mods.map_or_else(Vec::new, |mods| mods.sky_wells());
    let players: Vec<Vec3> = world_map
        .players
        .values()
        .map(|player| player.position)
        .collect();
    // A glider on the Ember Wings out in the storm draws the lightning
    let gliders: Vec<PlayerId> = world_map
        .players
        .values()
        .filter(|player| {
            may_be_struck(player, &world_map.chunks)
                && !under_a_veil(&wells, player.position.floor().as_ivec3())
        })
        .map(|player| player.id)
        .collect();
    let target = gliders
        .choose(&mut rng)
        .filter(|_| rng.gen_bool(GLIDER_STRIKE_CHANCE));
    let (at, caught) = if let Some(player) = target.and_then(|id| world_map.players.get_mut(id)) {
        let at = player.position.floor().as_ivec3();
        if strike_glider(player) {
            info!(
                "Lightning turns the Ember Wings of {} into the Storm Wings",
                player.name
            );
        }
        (at, false)
    } else {
        let Some(at) = draw_strike(&players, &world_map.chunks, &mut rng) else {
            return;
        };
        if under_a_veil(&wells, at) {
            return;
        }
        // a lightning rod near there takes it, while electricity is on
        match power
            .as_deref_mut()
            .and_then(|power| rod_takes_strike(&mut world_map, power, at, &wells))
        {
            Some(rod) => (rod, true),
            None => (at, false),
        }
    };
    let caught = caught.then(|| ServerToClientMessage::ModSound {
        name: STRIKE_SOUND.to_string(),
        at: at.as_vec3() + Vec3::new(0.5, 1.0, 0.5),
        volume: 1.0,
    });
    show_strike(&mut server, &lobby, &world_map, at, rng.gen(), caught);
}

/// Shows the players near `at` the lightning that strikes it, drawn from `seed`, and what
/// `caught` it, if anything did.
pub fn show_strike(
    server: &mut RenetServer,
    lobby: &ServerLobby,
    world_map: &ServerWorldMap,
    at: IVec3,
    seed: u32,
    caught: Option<ServerToClientMessage>,
) {
    let message = ServerToClientMessage::LightningStrike { at, seed };
    // Farther off, it would be neither heard nor seen
    let struck = at.xz().as_vec2() + 0.5;
    for &id in lobby.players.keys() {
        let near = world_map
            .players
            .get(&id)
            .is_some_and(|player| player.position.xz().distance(struck) <= LIGHTNING_REACH);
        if near {
            server.send_game_message(id, message.clone());
            if let Some(sound) = &caught {
                server.send_game_message(id, sound.clone());
            }
        }
    }
}

/// Sends `message` to every authenticated client: the others learn the weather when they are.
pub fn send_to_players(
    server: &mut RenetServer,
    lobby: &ServerLobby,
    message: ServerToClientMessage,
) {
    for &id in lobby.players.keys() {
        server.send_game_message(id, message.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init::LobbyPlayer;
    use rand::rngs::StdRng;
    use rand::SeedableRng;
    use shared::world::{
        BlockData, BlockDirection, BlockId, ItemStack, ItemType, CLEAR_TICKS, STORM_TICKS,
    };

    /// A player gliding at `at` on the wings `item` worn on its back, with the wear of an old
    /// save.
    fn glider_on(item: ItemId, at: Vec3) -> Player {
        let mut player = Player::new(7, "p".into(), at, Transform::default());
        player.on_ground = false;
        player.is_gliding = true;
        let wings = ItemStack {
            item_id: item,
            item_type: ItemType::Tool { wear: 30 },
            nb: 1,
        };
        player.inventory.inner.insert(BACK_SLOT, wings);
        player
    }

    #[test]
    fn lightning_may_strike_a_glider_on_the_ember_wings_under_the_open_sky_only() {
        let chunks = flat_ground();
        let up = Vec3::new(0.5, 12.0, 0.5);
        assert!(may_be_struck(&glider_on(ItemId::Elytra, up), &chunks));
        // Not on other wings, nor folded, nor under a roof
        assert!(!may_be_struck(&glider_on(ItemId::StormWings, up), &chunks));
        assert!(!may_be_struck(&glider_on(ItemId::VeilWings, up), &chunks));
        let mut walker = glider_on(ItemId::Elytra, up);
        walker.is_gliding = false;
        assert!(!may_be_struck(&walker, &chunks));
        // Nor wings in the chest slot, as an old save wore them
        let mut chest = glider_on(ItemId::Elytra, up);
        let wings = chest.inventory.inner.remove(&BACK_SLOT).unwrap();
        let chest_slot = shared::players::armour::ArmourPiece::Chestplate.slot();
        chest.inventory.inner.insert(chest_slot, wings);
        assert!(!may_be_struck(&chest, &chunks));
        let mut roofed = chunks.clone();
        roofed.set_block(IVec3::new(0, 14, 0), stone());
        assert!(!may_be_struck(&glider_on(ItemId::Elytra, up), &roofed));
    }

    #[test]
    fn a_glider_that_survives_a_strike_has_its_ember_wings_turned_into_storm_wings() {
        let mut player = glider_on(ItemId::Elytra, Vec3::new(0.5, 12.0, 0.5));
        let health = player.health;
        assert!(strike_glider(&mut player));
        assert_eq!(player.health, health - STRIKE_DAMAGE);
        let wings = &player.inventory.inner[&BACK_SLOT];
        assert_eq!(wings.item_id, ItemId::StormWings);
        assert_eq!(
            wings.item_type,
            ItemType::Tool { wear: 30 },
            "kept as it was"
        );
        assert_eq!(player.footwork.storm_charge_ms, STORM_CHARGE_MS);
        // One that dies of it keeps the Ember Wings
        let mut dying = glider_on(ItemId::Elytra, Vec3::new(0.5, 12.0, 0.5));
        dying.health = 1;
        assert!(!strike_glider(&mut dying));
        let wings = &dying.inventory.inner[&BACK_SLOT];
        assert_eq!(wings.item_id, ItemId::Elytra);
    }

    #[test]
    fn the_lightning_of_a_storm_finds_a_glider_on_the_ember_wings() {
        let mut app = App::new();
        let mut server = RenetServer::new(shared::get_shared_renet_config());
        let mut client = server.new_local_client(7);
        let mut lobby = ServerLobby::default();
        lobby.players.insert(7, LobbyPlayer::new("p".into()));
        let mut world_map = ServerWorldMap {
            chunks: flat_ground(),
            ..default()
        };
        world_map
            .players
            .insert(7, glider_on(ItemId::Elytra, Vec3::new(0.5, 12.0, 0.5)));
        app.insert_resource(server)
            .insert_resource(lobby)
            .insert_resource(world_map)
            .insert_resource(ServerWeather {
                kind: WeatherKind::Thunder,
                ticks_left: 100_000,
                strike_in: 1,
            })
            .add_systems(Update, weather_system);
        // One strike in four goes to it: within a hundred, surely
        let mut turned = false;
        for _ in 0..100 {
            app.world_mut().resource_mut::<ServerWeather>().strike_in = 1;
            app.world_mut()
                .resource_mut::<ServerWorldMap>()
                .players
                .get_mut(&7)
                .unwrap()
                .health = shared::players::game_mode::MAX_HEALTH;
            app.update();
            let messages = received(&mut app, 7, &mut client);
            let player = &app.world().resource::<ServerWorldMap>().players[&7];
            if player.inventory.inner[&BACK_SLOT].item_id == ItemId::StormWings {
                let [ServerToClientMessage::LightningStrike { at, .. }] = messages[..] else {
                    panic!("{messages:?}");
                };
                assert_eq!(at, IVec3::new(0, 12, 0));
                turned = true;
                break;
            }
        }
        assert!(turned);
    }

    #[test]
    fn a_new_weather_is_clear_for_a_clear_spell() {
        let weather = ServerWeather::new(&mut StdRng::seed_from_u64(1));
        assert_eq!(weather.kind, WeatherKind::Clear);
        assert!(CLEAR_TICKS.contains(&weather.ticks_left));
    }

    #[test]
    fn the_weather_counts_down_then_changes_for_a_spell_of_the_next_kind() {
        let mut rng = StdRng::seed_from_u64(1);
        let mut weather = ServerWeather {
            kind: WeatherKind::Rain,
            ticks_left: 2,
            strike_in: 0,
        };
        assert_eq!(weather.tick(&mut rng), None);
        assert_eq!(weather.ticks_left, 1);
        assert_eq!(weather.tick(&mut rng), Some(WeatherKind::Clear));
        assert_eq!(weather.kind, WeatherKind::Clear);
        assert!(CLEAR_TICKS.contains(&weather.ticks_left));

        weather.ticks_left = 1;
        let next = weather.tick(&mut rng).unwrap();
        assert_ne!(next, WeatherKind::Clear);
        assert_eq!(weather.kind, next);
        assert!(STORM_TICKS.contains(&weather.ticks_left));
    }

    #[test]
    fn a_weather_set_lasts_a_natural_spell_of_its_kind() {
        let mut rng = StdRng::seed_from_u64(1);
        let mut weather = ServerWeather::new(&mut rng);
        weather.set(WeatherKind::Thunder, &mut rng);
        assert_eq!(weather.kind, WeatherKind::Thunder);
        assert!(STORM_TICKS.contains(&weather.ticks_left));
    }

    #[test]
    fn a_saved_weather_is_taken_back_and_a_world_without_one_starts_clear() {
        let mut rng = StdRng::seed_from_u64(1);
        let saved = SavedWeather {
            kind: WeatherKind::Rain,
            ticks_left: 345,
        };
        let weather = ServerWeather::from_saved(Some(saved), &mut rng);
        assert_eq!((weather.kind, weather.ticks_left), (WeatherKind::Rain, 345));
        assert_eq!(weather.saved(), saved);

        let weather = ServerWeather::from_saved(None, &mut rng);
        assert_eq!(weather.kind, WeatherKind::Clear);
        assert!(CLEAR_TICKS.contains(&weather.ticks_left));
    }

    /// The messages of the gameplay and the standard channels the server sent to the local
    /// client `client`, decoded, but the states of the players.
    fn received(
        app: &mut App,
        id: u64,
        client: &mut bevy_renet::renet::RenetClient,
    ) -> Vec<ServerToClientMessage> {
        app.world_mut()
            .resource_mut::<RenetServer>()
            .process_local_client(id, client)
            .unwrap();
        let mut messages = Vec::new();
        let channels = [shared::STC_GAMEPLAY_CHANNEL, shared::STC_STANDARD_CHANNEL];
        while let Some(payload) = channels
            .iter()
            .find_map(|&channel| client.receive_message(channel))
        {
            let message = shared::payload_to_game_message(&payload).unwrap();
            if !matches!(
                message,
                ServerToClientMessage::PlayerState(_)
                    | ServerToClientMessage::OwnInventory(_)
                    | ServerToClientMessage::OwnVitals(_)
            ) {
                messages.push(message);
            }
        }
        messages
    }

    #[test]
    fn a_change_of_weather_is_sent_to_every_authenticated_client() {
        let mut app = App::new();
        let mut server = RenetServer::new(shared::get_shared_renet_config());
        let (mut player, mut stranger) = (server.new_local_client(7), server.new_local_client(8));
        let mut lobby = ServerLobby::default();
        lobby.players.insert(7, LobbyPlayer::new("p".into()));
        app.insert_resource(server)
            .insert_resource(lobby)
            .insert_resource(ServerWeather {
                kind: WeatherKind::Rain,
                ticks_left: 2,
                strike_in: 0,
            })
            .init_resource::<ServerWorldMap>()
            .add_systems(Update, weather_system);

        app.update();
        assert!(received(&mut app, 7, &mut player).is_empty());

        app.update();
        assert!(matches!(
            received(&mut app, 7, &mut player)[..],
            [ServerToClientMessage::WeatherSet(WeatherKind::Clear)]
        ));
        assert!(received(&mut app, 8, &mut stranger).is_empty());
    }

    #[test]
    fn lightning_strikes_only_in_a_thunderstorm_every_3_to_15_seconds() {
        let mut rng = StdRng::seed_from_u64(1);
        let mut weather = ServerWeather {
            kind: WeatherKind::Rain,
            ticks_left: 100_000,
            strike_in: 1,
        };
        assert!((0..1000).all(|_| !weather.strike_due(&mut rng)));

        weather.kind = WeatherKind::Thunder;
        weather.strike_in = 3;
        assert!(!weather.strike_due(&mut rng));
        assert!(!weather.strike_due(&mut rng));
        assert!(weather.strike_due(&mut rng));
        let mut since = 0;
        let mut intervals = Vec::new();
        for _ in 0..20_000 {
            since += 1;
            if weather.strike_due(&mut rng) {
                intervals.push(since);
                since = 0;
            }
        }
        assert!(intervals.len() > 50);
        assert!(intervals.iter().all(|ticks| (60..=300).contains(ticks)));
        assert!(intervals.iter().any(|&ticks| ticks < 90));
        assert!(intervals.iter().any(|&ticks| ticks > 270));
    }

    #[test]
    fn a_thunderstorm_set_or_saved_waits_3_to_15_seconds_for_its_first_strike() {
        let mut rng = StdRng::seed_from_u64(1);
        let mut weather = ServerWeather::new(&mut rng);
        weather.set(WeatherKind::Thunder, &mut rng);
        assert!(STRIKE_INTERVAL_TICKS.contains(&weather.strike_in));
        let saved = SavedWeather {
            kind: WeatherKind::Thunder,
            ticks_left: 500,
        };
        let weather = ServerWeather::from_saved(Some(saved), &mut rng);
        assert!(STRIKE_INTERVAL_TICKS.contains(&weather.strike_in));
    }

    fn stone() -> BlockData {
        BlockData::new(BlockId::Stone, BlockDirection::Front)
    }

    #[test]
    fn the_struck_block_is_the_highest_of_its_column() {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(0, -16, 0), IVec3::new(15, 255, 15));
        chunks.set_block(IVec3::new(3, 2, 4), stone());
        chunks.set_block(
            IVec3::new(3, 9, 4),
            BlockData::new(BlockId::OakLeaves, BlockDirection::Front),
        );
        assert_eq!(struck_block(&chunks, 3, 4), Some(IVec3::new(3, 9, 4)));
        // however high above
        chunks.set_block(IVec3::new(3, 200, 4), stone());
        assert_eq!(struck_block(&chunks, 3, 4), Some(IVec3::new(3, 200, 4)));
        // an empty column, and one whose chunks are not loaded
        assert_eq!(struck_block(&chunks, 5, 5), None);
        assert_eq!(struck_block(&chunks, 40, 4), None);
    }

    #[test]
    fn the_struck_block_is_on_the_ground_above_a_player_deep_in_a_cave() {
        let (min, max) = (IVec3::new(0, -320, 0), IVec3::new(15, 31, 15));
        let mut chunks = ChunkMap::with_loaded_region(min, max);
        // rock from the ground down past the player, at -200: 128 blocks above it the column is
        // still rock
        chunks.fill_box(min, max.with_y(0), BlockId::Stone);
        assert_eq!(struck_block(&chunks, 3, 4), Some(IVec3::new(3, 0, 4)));
    }

    #[test]
    fn a_column_whose_top_is_not_loaded_is_not_struck() {
        // rock up to the top of the chunks loaded, as under a player deep down: the open sky is
        // somewhere above, not known
        let (min, max) = (IVec3::new(0, -320, 0), IVec3::new(15, -1, 15));
        let mut chunks = ChunkMap::with_loaded_region(min, max);
        chunks.fill_box(min, max, BlockId::Stone);
        assert_eq!(struck_block(&chunks, 3, 4), None);
        // nor one with a chunk missing between the air above and the ground
        let mut chunks = ChunkMap::with_loaded_region(IVec3::new(0, 0, 0), IVec3::new(15, 63, 15));
        chunks.set_block(IVec3::new(3, 5, 4), stone());
        chunks.remove_chunk(IVec3::new(0, 2, 0));
        assert_eq!(struck_block(&chunks, 3, 4), None);
    }

    /// Ground at y = 0 everywhere within 176 blocks of the origin.
    fn flat_ground() -> ChunkMap {
        let (min, max) = (IVec3::new(-176, 0, -176), IVec3::new(175, 15, 175));
        let mut chunks = ChunkMap::with_loaded_region(min, max);
        chunks.fill_box(min, max.with_y(0), BlockId::Stone);
        chunks
    }

    #[test]
    fn a_strike_lands_16_to_160_blocks_from_a_player_on_the_ground() {
        let mut rng = StdRng::seed_from_u64(1);
        let chunks = flat_ground();
        let player = Vec3::new(0.5, 1.0, 0.5);
        let mut distances = Vec::new();
        for _ in 0..500 {
            let at = draw_strike(&[player], &chunks, &mut rng).unwrap();
            assert_eq!(at.y, 0);
            let column = Vec2::new(at.x as f32 + 0.5, at.z as f32 + 0.5);
            distances.push(column.distance(player.xz()));
        }
        assert!(
            distances.iter().all(|d| (15.0..=161.5).contains(d)),
            "{distances:?}"
        );
        assert!(distances.iter().any(|&d| d < 30.0));
        assert!(distances.iter().any(|&d| d > 145.0));

        assert_eq!(draw_strike(&[], &chunks, &mut rng), None);
        // a player flying high above the ground
        let at = draw_strike(&[player.with_y(400.)], &chunks, &mut rng).unwrap();
        assert_eq!(at.y, 0);
        let bare = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        assert_eq!(draw_strike(&[player], &bare, &mut rng), None);
    }

    #[test]
    fn a_strike_is_sent_to_the_authenticated_client_near_it() {
        let mut app = App::new();
        let mut server = RenetServer::new(shared::get_shared_renet_config());
        let mut client = server.new_local_client(7);
        let mut lobby = ServerLobby::default();
        lobby.players.insert(7, LobbyPlayer::new("p".into()));
        let mut world_map = ServerWorldMap {
            chunks: flat_ground(),
            ..default()
        };
        world_map.players.insert(
            7,
            Player::new(
                7,
                "p".into(),
                Vec3::new(0.5, 1.0, 0.5),
                Transform::default(),
            ),
        );
        app.insert_resource(server)
            .insert_resource(lobby)
            .insert_resource(world_map)
            .insert_resource(ServerWeather {
                kind: WeatherKind::Thunder,
                ticks_left: 100_000,
                strike_in: 1,
            })
            .add_systems(Update, weather_system);

        app.update();
        let messages = received(&mut app, 7, &mut client);
        let [ServerToClientMessage::LightningStrike { at, .. }] = messages[..] else {
            panic!("{messages:?}");
        };
        assert_eq!(at.y, 0);
        assert!(at.xz().as_vec2().length() >= 14.0, "{at}");
    }

    #[test]
    fn a_strike_is_sent_only_to_the_players_close_enough_to_see_it() {
        let mut app = App::new();
        let mut server = RenetServer::new(shared::get_shared_renet_config());
        let (mut near, mut far) = (server.new_local_client(7), server.new_local_client(8));
        let mut lobby = ServerLobby::default();
        let mut world_map = ServerWorldMap {
            chunks: flat_ground(),
            ..default()
        };
        for (id, at) in [
            (7, Vec3::new(0.5, 1., 0.5)),
            (8, Vec3::new(2_000., 1., 0.5)),
        ] {
            lobby.players.insert(id, LobbyPlayer::new("p".into()));
            world_map
                .players
                .insert(id, Player::new(id, "p".into(), at, Transform::default()));
        }
        app.insert_resource(server)
            .insert_resource(lobby)
            .insert_resource(world_map)
            .insert_resource(ServerWeather {
                kind: WeatherKind::Thunder,
                ticks_left: 100_000,
                strike_in: 1,
            })
            .add_systems(Update, weather_system);

        // the strikes fall around either player, but only the ground of the near one is loaded
        let mut struck = 0;
        for _ in 0..40 {
            app.world_mut().resource_mut::<ServerWeather>().strike_in = 1;
            app.update();
            struck += received(&mut app, 7, &mut near).len();
            assert!(received(&mut app, 8, &mut far).is_empty());
        }
        assert!(struck > 0);
        // the far one moves close enough
        let mut world_map = app.world_mut().resource_mut::<ServerWorldMap>();
        world_map.players.get_mut(&8).unwrap().position = Vec3::new(LIGHTNING_REACH - 20., 1., 0.5);
        let mut heard = 0;
        for _ in 0..40 {
            app.world_mut().resource_mut::<ServerWeather>().strike_in = 1;
            app.update();
            heard += received(&mut app, 8, &mut far).len();
        }
        assert!(heard > 0);
    }

    #[test]
    fn a_strike_near_a_lightning_rod_lands_on_it_heard_and_charges_its_battery() {
        use crate::world::power::strikes::ROD_REACH;
        let mut chunks = flat_ground();
        let rod = IVec3::new(3, 1, 3);
        let battery = rod + IVec3::X;
        for (at, id) in [(rod, BlockId::LightningRod), (battery, BlockId::Battery)] {
            chunks.set_block(at, BlockData::new(id, BlockDirection::Front));
        }
        let mut power = Power::default();
        let loaded: Vec<IVec3> = chunks.chunk_positions().collect();
        for chunk in loaded {
            power.sim.load_chunk(&chunks, chunk);
        }
        while power.sim.pending() > 0 {
            power.sim.rebuild(&chunks);
        }
        let mut app = App::new();
        let mut server = RenetServer::new(shared::get_shared_renet_config());
        let mut client = server.new_local_client(7);
        let mut lobby = ServerLobby::default();
        lobby.players.insert(7, LobbyPlayer::new("p".into()));
        let mut world_map = ServerWorldMap {
            chunks,
            ..default()
        };
        let feet = Vec3::new(0.5, 1.0, 0.5);
        world_map
            .players
            .insert(7, Player::new(7, "p".into(), feet, Transform::default()));
        app.insert_resource(server)
            .insert_resource(lobby)
            .insert_resource(world_map)
            .insert_resource(power)
            .insert_resource(ServerWeather {
                kind: WeatherKind::Thunder,
                ticks_left: 100_000,
                strike_in: 1,
            })
            .add_systems(Update, weather_system);

        let (mut caught, mut heard) = (0, 0);
        for _ in 0..40 {
            app.world_mut().resource_mut::<ServerWeather>().strike_in = 1;
            app.update();
            for message in received(&mut app, 7, &mut client) {
                match message {
                    ServerToClientMessage::LightningStrike { at, .. } if at == rod => caught += 1,
                    ServerToClientMessage::LightningStrike { at, .. } => {
                        let distance = at.as_vec3().distance(rod.as_vec3());
                        assert!(distance > ROD_REACH, "{at} is {distance} from the rod");
                    }
                    ServerToClientMessage::ModSound { name, .. } => {
                        assert_eq!(name, STRIKE_SOUND);
                        heard += 1;
                    }
                    _ => {}
                }
            }
        }
        assert!(caught > 0);
        assert_eq!(heard, caught, "each strike a rod takes is heard");
        let chunks = &app.world().resource::<ServerWorldMap>().chunks;
        assert!(chunks
            .power_cell(battery)
            .is_some_and(|cell| cell.energy > 0));
    }
}
