//! The systems that write the cards of the debug overlay, and how they put the values in words.

use std::collections::BTreeMap;

use bevy::prelude::*;
use bevy_renet::RenetClient;
use shared::players::{Player, ViewMode};
use shared::world::solar::Frame;
use shared::world::{block_to_chunk_coord, raycast, BlockData, FaceDirection, ItemId};
use shared::CHUNK_SIZE;
use shared::{DAY_DURATION_IN_TICKS, PROTOCOL_ID};

use super::fps::{fps_color, FrameRate};
use super::setup::{
    graph_bar_height, BiomeSwatch, CompassNeedle, DayMarker, Field, GraphBar, RainFill, TargetIcon,
    GRAPH_BARS,
};
use crate::camera::CameraController;
use crate::constants::INTERACTION_DISTANCE;
use crate::i18n::tr;
use crate::mob::Mob;
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::fps_counter::{bucket_of, frame_graph, FrameTimes, BARS};
use crate::ui::theme;
use crate::world::adaptive_quality::lowered_words;
use crate::world::materials::MaterialResource;
use crate::world::solar::SolarSight;
use crate::world::time::ClientTime;
use crate::world::weather::ClientWeather;
use crate::world::{AdaptiveQuality, ClientWorldMap, MeshBacklog, VideoCeiling, WorldBiomes};

/// Writes each text of `texts` whose field `value` gives a value for, when it changed.
fn write(texts: &mut Query<(&Field, &mut Text)>, value: impl Fn(Field) -> Option<String>) {
    for (field, mut text) in texts.iter_mut() {
        if let Some(value) = value(*field) {
            if text.0 != value {
                text.0 = value;
            }
        }
    }
}

/// `MediumMountain` or `grass_block` as a player reads it: `Medium Mountain`, `Grass Block`.
pub fn spaced_words(name: &str) -> String {
    let mut words = String::new();
    let mut previous: Option<char> = None;
    for c in name.chars() {
        if c == '_' {
            words.push(' ');
        } else if previous.is_none() || previous == Some(' ') || previous == Some('_') {
            words.extend(c.to_uppercase());
        } else {
            if c.is_uppercase() && previous.is_some_and(|p| p.is_lowercase() || p.is_ascii_digit())
            {
                words.push(' ');
            }
            words.push(c);
        }
        previous = Some(c);
    }
    words
}

/// `18513` with its thousands apart: `18 513`.
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// The day, from 1, and the time of day of `tick`, the world starting at 18:00 of the day 1:
/// the first half of a day of ticks is the night (`shared::constants`). The day changes at
/// midnight.
pub fn clock(tick: u64) -> (u64, u32, u32) {
    let since_midnight = tick + DAY_DURATION_IN_TICKS * 3 / 4;
    let day = since_midnight / DAY_DURATION_IN_TICKS + 1;
    let minutes = (since_midnight % DAY_DURATION_IN_TICKS) * 24 * 60 / DAY_DURATION_IN_TICKS;
    (day, (minutes / 60) as u32, (minutes % 60) as u32)
}

/// Where `forward` looks: its heading in degrees, clockwise from the north (-z), in `[0, 360)`,
/// and its pitch, positive up.
pub fn heading(forward: Vec3) -> (f32, f32) {
    let yaw = forward.x.atan2(-forward.z).to_degrees().rem_euclid(360.0);
    let pitch = forward.y.clamp(-1.0, 1.0).asin().to_degrees();
    // Plus zero, so that a level look reads 0.0 and not -0.0
    (yaw + 0.0, pitch + 0.0)
}

/// The point of the compass of a heading in degrees.
pub fn compass_point(yaw: f32) -> &'static str {
    const POINTS: [&str; 8] = [
        "North",
        "North-east",
        "East",
        "South-east",
        "South",
        "South-west",
        "West",
        "North-west",
    ];
    POINTS[((yaw.rem_euclid(360.0) / 45.0).round() as usize) % 8]
}

/// The frame time, the 1 % low and the graph of the last frames.
/// The numbers change with the frame rate, once a second; the graph each time a bar ends.
pub fn write_performance(
    time: Res<Time<Real>>,
    frames: Res<FrameTimes>,
    rate: Res<FrameRate>,
    mut drawn: Local<Option<u64>>,
    mut written: Local<Option<u64>>,
    mut texts: Query<(&Field, &mut Text)>,
    mut bars: Query<(&GraphBar, &mut Node, &mut BackgroundColor)>,
    new_bars: Query<(), Added<GraphBar>>,
) {
    let current = bucket_of(time.elapsed());
    let redraw = *drawn != Some(current) || !new_bars.is_empty();
    let rewrite = *written != Some(rate.generation);
    let graph = (redraw || rewrite).then(|| frame_graph(&frames.0, current));
    if rewrite {
        *written = Some(rate.generation);
        let ms = rate.shown.map(|average| average.ms);
        let low = graph
            .as_ref()
            .and_then(|graph| graph.stats.as_ref())
            .map(|stats| format!("{:.0}", stats.one_percent_low_fps));
        write(&mut texts, |field| match field {
            Field::FrameMs => Some(ms.map_or("N/A".into(), |ms| format!("{ms:.1} ms"))),
            Field::OnePercentLow => Some(low.clone().unwrap_or("N/A".into())),
            _ => None,
        });
    }
    if !redraw {
        return;
    }
    let Some(graph) = graph else {
        return;
    };
    *drawn = Some(current);
    for (GraphBar(n), mut node, mut color) in &mut bars {
        let (height, bar_color) = match graph.bars[BARS - GRAPH_BARS + n] {
            Some(ms) => (graph_bar_height(ms), fps_color(1000.0 / ms as f64)),
            None => (0.0, theme::text()),
        };
        // A write marks the node changed, which lays the UI out again: only on a change
        if node.height != px(height) {
            node.height = px(height);
        }
        color.set_if_neq(BackgroundColor(bar_color));
    }
}

/// What the target frame rate lowers (`adaptive_quality`), in the performance card: "Target
/// 60 fps: step 3/24 (scale 70%, clouds Fast)".
pub fn write_adaptive_quality(
    ceiling: Res<VideoCeiling>,
    adaptive: Res<AdaptiveQuality>,
    mut texts: Query<(&Field, &mut Text)>,
) {
    let line = adaptive_words(&ceiling, &adaptive);
    write(&mut texts, |field| {
        (field == Field::AdaptiveQuality).then(|| line.clone())
    });
}

/// The words of `write_adaptive_quality`.
pub fn adaptive_words(ceiling: &VideoCeiling, adaptive: &AdaptiveQuality) -> String {
    let Some(fps) = ceiling.graphics.target_fps.fps() else {
        return "Target FPS off".to_string();
    };
    // Held lower when the screen is slower than the target
    let held = adaptive
        .budget
        .map(|budget| 1000.0 / budget.target_ms)
        .filter(|held| (held - fps as f32).abs() >= 0.5)
        .map_or(String::new(), |held| format!(" (screen {held:.0})"));
    let level = adaptive.level();
    let mut line = format!("Target {fps}{held}: step {level}/{}", adaptive.depth());
    if let Some(drawn) = adaptive.quality().filter(|_| level > 0) {
        line.push_str(&format!(" ({})", lowered_words(ceiling, drawn)));
    }
    if adaptive.controller.on_probation() {
        line.push_str(", trying a step up");
    }
    // Steps up taken back lengthen the wait before the next try
    let backoff = adaptive.controller.backoff();
    if backoff > 1.0 {
        line.push_str(&format!(", next try waits x{backoff:.0}"));
    }
    line
}

/// The coordinates, the block, the chunk, the facing and the biome of the player, or, out of the
/// world, the planet it is near or the open space.
#[allow(clippy::type_complexity)]
pub fn write_position(
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    camera: Query<&Transform, With<CameraController>>,
    (biomes, sight): (Option<Res<WorldBiomes>>, Option<Res<SolarSight>>),
    mut texts: Query<(&Field, &mut Text)>,
    mut swatches: Query<&mut BackgroundColor, With<BiomeSwatch>>,
    mut needles: Query<&mut UiTransform, With<CompassNeedle>>,
    view_mode: Option<Res<ViewMode>>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    let position = player.translation;
    let block = position.floor().as_ivec3();
    let chunk = block.map(block_to_chunk_coord);
    let in_chunk = block.map(|c| c.rem_euclid(CHUNK_SIZE));
    // The way the player looks, which the camera in front of it does not
    let view = view_mode.as_deref().copied().unwrap_or_default();
    let facing = camera
        .single()
        .ok()
        .map(|camera| heading(view.look_direction(*camera.forward())));
    let biome = biomes.map(|biomes| {
        let biome = biomes.0.column_shape(block.x, block.z).biome;
        let def = biomes.0.biomes().get(biome);
        (spaced_words(&def.name), def.look.map_colour)
    });
    let sight = sight.as_ref().and_then(|sight| sight.0.as_ref());
    let out_of_the_world = sight.and_then(|sight| match sight.frame {
        Frame::Earth => None,
        Frame::Space => Some(tr("minimap.void").to_string()),
        Frame::Planet(rank) => {
            let planet = &sight.solar.planets[rank];
            Some(tr(&format!("planet.{}", planet.id)).to_string())
        }
    });
    write(&mut texts, |field| match field {
        Field::Axis(axis) => Some(format!("{:.2}", position[axis])),
        Field::ShortAxis(axis) => Some(format!("{:.1}", position[axis])),
        Field::Block => Some(format!("{} {} {}", block.x, block.y, block.z)),
        Field::Chunk => Some(format!("{} {} {}", chunk.x, chunk.y, chunk.z)),
        Field::InChunk => Some(format!("in {} {} {}", in_chunk.x, in_chunk.y, in_chunk.z)),
        Field::Facing => facing.map(|(yaw, _)| compass_point(yaw).into()),
        Field::FacingAngles => facing.map(|(yaw, pitch)| format!("{yaw:.1}° / {pitch:.1}°")),
        Field::Biome => out_of_the_world
            .clone()
            .or_else(|| biome.as_ref().map(|(name, _)| name.clone())),
        _ => None,
    });
    if let Some((_, [r, g, b])) = biome {
        for mut swatch in &mut swatches {
            swatch.0 = Color::srgb_u8(r, g, b);
        }
    }
    if let Some((yaw, _)) = facing {
        for mut needle in &mut needles {
            needle.rotation = Rot2::degrees(yaw);
        }
    }
}

/// `Clear` and `rain 0.85`: the weather the server told, then the rain level, and the thunder
/// level while there is some.
pub fn weather_words(weather: &ClientWeather) -> (String, String) {
    let mut levels = format!("rain {:.2}", weather.rain);
    if weather.thunder > 0.0 {
        levels += &format!(" · thunder {:.2}", weather.thunder);
    }
    (spaced_words(weather.kind.name()), levels)
}

/// The day and the time, the weather, and the chunks loaded and waiting for their mesh.
#[allow(clippy::too_many_arguments)]
pub fn write_world(
    time: Res<ClientTime>,
    weather: Res<ClientWeather>,
    world_map: Res<ClientWorldMap>,
    backlog: Option<Res<MeshBacklog>>,
    mut texts: Query<(&Field, &mut Text)>,
    mut marker: Query<&mut Node, (With<DayMarker>, Without<RainFill>)>,
    mut rain: Query<&mut Node, (With<RainFill>, Without<DayMarker>)>,
) {
    let (day, hours, minutes) = clock(time.0);
    let (kind, levels) = weather_words(&weather);
    let chunks = world_map.blocks.chunk_count();
    write(&mut texts, |field| match field {
        Field::Day => Some(format!("day {day}")),
        Field::Clock => Some(format!("{hours:02}:{minutes:02}")),
        Field::Tick => Some(format!("tick {}", thousands(time.0 as usize))),
        Field::Weather => Some(kind.clone()),
        Field::WeatherLevels => Some(levels.clone()),
        Field::Chunks => Some(thousands(chunks)),
        Field::Meshing => Some(backlog.as_ref().map_or(0, |b| b.0).to_string()),
        _ => None,
    });
    let phase = (time.0 % DAY_DURATION_IN_TICKS) as f32 / DAY_DURATION_IN_TICKS as f32;
    // A write marks the node changed, which lays the UI out again: only on a change
    let left = percent(phase * 100.0);
    for mut node in &mut marker {
        if node.left != left {
            node.left = left;
        }
    }
    let width = percent(weather.rain.clamp(0.0, 1.0) * 100.0);
    for mut node in &mut rain {
        if node.width != width {
            node.width = width;
        }
    }
}

/// The face of a block as the compass names it: the top, the bottom, or the side looking north
/// (-z), south, east (+x) or west.
pub fn face_name(face: FaceDirection) -> &'static str {
    match face {
        FaceDirection::PlusY => "top",
        FaceDirection::MinusY => "bottom",
        FaceDirection::MinusZ => "north face",
        FaceDirection::PlusZ => "south face",
        FaceDirection::PlusX => "east face",
        FaceDirection::MinusX => "west face",
    }
}

/// What the overlay says of the block aimed at: its name, then its position and the face aimed
/// at.
pub fn target_words(block: &BlockData, position: IVec3, face: FaceDirection) -> (String, String) {
    let key = block.id.name().unwrap_or("?");
    let name = ItemId::from_name(key)
        .map(crate::ui::hud::inventory::item_name)
        .unwrap_or_else(|| spaced_words(key));
    (
        name,
        format!(
            "{} {} {} · {}",
            position.x,
            position.y,
            position.z,
            face_name(face)
        ),
    )
}

/// The block the player looks at, if one is within reach: its icon, its name, where it is and
/// how far.
#[allow(clippy::too_many_arguments)]
pub fn write_target(
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    camera: Query<&Transform, With<CameraController>>,
    world_map: Res<ClientWorldMap>,
    view_mode: Res<ViewMode>,
    materials: Res<MaterialResource>,
    mut texts: Query<(&Field, &mut Text)>,
    mut icons: Query<(&mut ImageNode, &mut Node), With<TargetIcon>>,
) {
    let (Ok(camera), Ok(player)) = (camera.single(), player.single()) else {
        return;
    };
    let look = view_mode.look(camera);
    let aimed =
        raycast::raycast(&world_map.blocks, &look, &player.translation, *view_mode).filter(|res| {
            (res.position.as_vec3() - player.translation).length() < INTERACTION_DISTANCE
        });
    let words = aimed.as_ref().map(|res| {
        let (name, detail) = target_words(&res.block, res.position, res.face);
        let distance = (res.position.as_vec3() + Vec3::splat(0.5)).distance(camera.translation);
        (name, detail, format!("{distance:.1} m"))
    });
    write(&mut texts, |field| match (field, &words) {
        (Field::TargetName, Some((name, _, _))) => Some(name.clone()),
        (Field::TargetDetail, Some((_, detail, _))) => Some(detail.clone()),
        (Field::TargetDistance, Some((_, _, distance))) => Some(distance.clone()),
        (Field::TargetName, None) => Some("Nothing in reach".into()),
        (Field::TargetDetail | Field::TargetDistance, None) => Some(String::new()),
        _ => None,
    });
    let item = aimed.and_then(|res| ItemId::from_name(res.block.id.name()?));
    let sprite = item
        .zip(materials.items.as_ref())
        .and_then(|(item, atlas)| {
            Some((atlas.texture.clone(), atlas.sprite(&format!("{item:?}"))?))
        });
    for (mut icon, mut node) in &mut icons {
        match &sprite {
            Some((texture, atlas)) => {
                if icon.image != *texture {
                    icon.image = texture.clone();
                }
                if icon.texture_atlas.as_ref() != Some(atlas) {
                    icon.texture_atlas = Some(atlas.clone());
                }
                if node.display != Display::Flex {
                    node.display = Display::Flex;
                }
            }
            None => {
                if node.display != Display::None {
                    node.display = Display::None;
                }
            }
        }
    }
}

/// The two kinds of mob most seen, with their count: `Sheep 12 · Cow 9`.
pub fn most_seen(kinds: impl IntoIterator<Item = String>) -> String {
    let mut counts = BTreeMap::<String, usize>::new();
    for kind in kinds {
        *counts.entry(kind).or_default() += 1;
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    counts
        .iter()
        .take(2)
        .map(|(kind, n)| format!("{kind} {n}"))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The mobs drawn, the players, the round trip to the server and the protocol.
pub fn write_network(
    mobs: Query<&Mob>,
    players: Query<(), With<Player>>,
    client: Option<Res<RenetClient>>,
    link: Option<Res<crate::network::friends::FriendLink>>,
    mut texts: Query<(&Field, &mut Text, &mut TextColor)>,
) {
    let link = link.and_then(|link| link.line());
    let ping = client.map(|client| client.rtt() * 1000.0);
    let mut mob_count = 0;
    let kinds = mobs.iter().map(|mob| {
        mob_count += 1;
        mob.kind.display_name()
    });
    let kinds = most_seen(kinds);
    for (field, mut text, mut color) in &mut texts {
        let value = match field {
            Field::Entities => mob_count.to_string(),
            Field::EntityKinds => kinds.clone(),
            Field::Players => players.iter().count().to_string(),
            Field::Ping => {
                color.0 = match ping {
                    Some(ms) if ms < 50.0 => theme::ok(),
                    Some(ms) if ms < 150.0 => theme::accent(),
                    Some(_) => theme::danger(),
                    None => theme::text(),
                };
                ping.map_or("N/A".into(), |ms| format!("{ms:.0} ms"))
            }
            Field::Protocol => PROTOCOL_ID.to_string(),
            Field::FriendLink => link.clone().unwrap_or_else(|| "-".into()),
            _ => continue,
        };
        if text.0 != value {
            text.0 = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use shared::world::{TerrainNoises, WeatherKind};
    use std::sync::Arc;

    #[test]
    fn names_are_split_into_words() {
        assert_eq!(spaced_words("MediumMountain"), "Medium Mountain");
        assert_eq!(spaced_words("grass_block"), "Grass Block");
        assert_eq!(spaced_words("clear"), "Clear");
        assert_eq!(spaced_words("Forest"), "Forest");
    }

    #[test]
    fn thousands_are_set_apart() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(18513), "18 513");
        assert_eq!(thousands(1234567), "1 234 567");
    }

    #[test]
    fn the_world_starts_at_dusk_and_the_day_changes_at_midnight() {
        use shared::{MIDNIGHT_IN_DAY, NOON_IN_DAY};
        assert_eq!(clock(0), (1, 18, 0));
        assert_eq!(clock(MIDNIGHT_IN_DAY), (2, 0, 0));
        assert_eq!(clock(NOON_IN_DAY), (2, 12, 0));
        assert_eq!(clock(DAY_DURATION_IN_TICKS + NOON_IN_DAY), (3, 12, 0));
        assert_eq!(clock(DAY_DURATION_IN_TICKS / 2), (2, 6, 0));
    }

    #[test]
    fn the_heading_turns_clockwise_from_the_north() {
        let (north, level) = heading(Vec3::NEG_Z);
        assert!(north.abs() < 1e-3 && level.abs() < 1e-3);
        assert!((heading(Vec3::X).0 - 90.0).abs() < 1e-3);
        assert!((heading(Vec3::Z).0 - 180.0).abs() < 1e-3);
        assert!((heading(Vec3::NEG_X).0 - 270.0).abs() < 1e-3);
        assert!((heading(Vec3::new(0.0, 1.0, -1.0).normalize()).1 - 45.0).abs() < 1e-3);
        assert_eq!(compass_point(0.0), "North");
        assert_eq!(compass_point(44.0), "North-east");
        assert_eq!(compass_point(359.0), "North");
        assert_eq!(compass_point(270.0), "West");
    }

    #[test]
    fn the_weather_tells_its_levels() {
        let mut weather = ClientWeather::settled(WeatherKind::Clear);
        weather.kind = WeatherKind::Rain;
        weather.rain = 0.854;
        assert_eq!(weather_words(&weather), ("Rain".into(), "rain 0.85".into()));
        weather.kind = WeatherKind::Thunder;
        weather.thunder = 0.4;
        assert_eq!(
            weather_words(&weather),
            ("Thunder".into(), "rain 0.85 · thunder 0.40".into())
        );
    }

    #[test]
    fn the_two_most_seen_mobs_are_named() {
        let kinds = ["Cow", "Sheep", "Sheep", "Pig", "Cow", "Sheep"].map(String::from);
        assert_eq!(most_seen(kinds), "Sheep 3 · Cow 2");
        assert_eq!(most_seen(Vec::new()), "");
    }

    #[test]
    fn the_overlay_shows_the_biome_of_the_column_the_player_stands_in() {
        let mut world = World::new();
        let text = world.spawn((Field::Biome, Text::new("N/A"))).id();
        world.spawn((
            CurrentPlayerMarker {},
            Transform::from_xyz(868.6, 70.0, -795.6),
        ));
        world.run_system_once(write_position).unwrap();
        // No seed yet: the biome is left as it is
        assert_eq!(world.get::<Text>(text).unwrap().0, "N/A");

        // A forest for the seed 42, pinned by `terrain_is_pinned_for_a_fixed_seed` on the server
        world.insert_resource(WorldBiomes(Arc::new(TerrainNoises::new(42))));
        world.run_system_once(write_position).unwrap();
        assert_eq!(world.get::<Text>(text).unwrap().0, "Forest");
    }

    #[test]
    fn the_overlay_shows_the_block_the_chunk_and_the_place_in_it() {
        let mut world = World::new();
        let fields = [Field::Axis(1), Field::Block, Field::Chunk, Field::InChunk];
        let texts = fields.map(|field| world.spawn((field, Text::default())).id());
        world.spawn((
            CurrentPlayerMarker {},
            Transform::from_xyz(341.19, -102.10, 742.80),
        ));
        world.run_system_once(write_position).unwrap();
        let shown = texts.map(|text| world.get::<Text>(text).unwrap().0.clone());
        assert_eq!(shown, ["-102.10", "341 -103 742", "21 -7 46", "in 5 9 6"]);
    }
}
