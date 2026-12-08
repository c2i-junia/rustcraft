//! The look of the zones the worldgen mods declare (`shared::world::Zones`): inside one, the
//! light of what nothing lights is the zone's (`ChunkShading::dark_light`), the light of the
//! blocks takes its tint (`ChunkShading::block_tint`, one tint per zone rather than a colour per
//! block), the fog is its colour, and where no chunk is drawn a backdrop of its colours shows,
//! from `above` toward +y to `below` toward -y. It eases in over the zone's last blocks
//! (`ZoneAmbience::amount`), as the camera goes in.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use shared::world::ZoneLook;

use crate::world::celestial::smoothstep;
use crate::world::{ChunkMaterial, ClientWorldMap, GlobalMaterial, MaterialResource};

/// Over how many blocks inside a zone its look eases in.
pub const EASE_BLOCKS: f32 = 6.0;

/// The colour of the light of the blocks out of every zone, as of a flame: `BLOCK_LIGHT_COLOR`
/// in `chunk.wgsl`.
pub const FLAME: Vec3 = Vec3::new(1.0, 0.82, 0.6);
/// The colour of the light of what nothing lights out of every zone, a little cold:
/// `CAVE_LIGHT_COLOR` in `graphics.rs`.
pub const CAVE: Vec3 = crate::world::rendering::graphics::CAVE_LIGHT_COLOR;

/// The look of the zone around the camera, and how much of it shows: 0 out of every zone, 1
/// past its first `EASE_BLOCKS`.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct ZoneAmbience {
    pub look: Option<ZoneLook>,
    pub amount: f32,
}

impl ZoneAmbience {
    /// A colour of the look as linear RGB.
    fn linear(rgb: [u8; 3]) -> Vec3 {
        let c = Color::srgb_u8(rgb[0], rgb[1], rgb[2]).to_linear();
        Vec3::new(c.red, c.green, c.blue)
    }

    /// The light of what nothing lights, as a factor of a cave's brightness, per channel: the
    /// cave's out of the zones.
    pub fn dark_light(&self) -> Vec3 {
        match self.look {
            Some(look) => {
                let zone = Self::linear(look.light);
                // its hue at the zone's brightness: the brightest channel at `brightness`
                let zone = zone / zone.max_element().max(1e-3) * look.brightness;
                CAVE.lerp(zone, self.amount)
            }
            None => CAVE,
        }
    }

    /// The tint of the light of the blocks: the flame's, turned toward the zone's light.
    pub fn block_tint(&self) -> Vec3 {
        match self.look {
            Some(look) => {
                let zone = Self::linear(look.light);
                let zone = zone / zone.max_element().max(1e-3);
                FLAME.lerp(FLAME.lerp(zone, 0.7), self.amount)
            }
            None => FLAME,
        }
    }

    /// Whether the zone's fog shows over the sky's: past the zone's first blocks
    /// (`underwater_fog_system`, `shaders::sky_fog`).
    pub fn shows_fog(&self) -> bool {
        self.look.is_some() && self.amount > 0.5
    }

    /// The colour of the fog in the zone: between its backdrop's two.
    pub fn fog(&self) -> Option<Color> {
        let look = self.look?;
        let mid = Self::linear(look.above).lerp(Self::linear(look.below), 0.5);
        Some(Color::linear_rgb(mid.x, mid.y, mid.z))
    }
}

/// Finds the zone around the player's camera and how far into it the camera is.
pub fn zone_ambience_system(
    world_map: Option<Res<ClientWorldMap>>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<crate::portal::PortalCamera>)>,
    mut ambience: ResMut<ZoneAmbience>,
) {
    let eye = cameras.iter().next().map(GlobalTransform::translation);
    let found = match (world_map, eye) {
        (Some(world_map), Some(eye)) => world_map.blocks.zones().look(eye),
        _ => None,
    };
    let now = match found {
        Some((look, depth)) => ZoneAmbience {
            look: Some(look),
            amount: (smoothstep(0.0, EASE_BLOCKS, depth) * 20.0).round() / 20.0,
        },
        None => ZoneAmbience::default(),
    };
    ambience.set_if_neq(now);
}

/// Shades the chunks with the look of the zone: the light of what nothing lights and the tint
/// of the light of the blocks (`ChunkShading`), only when they change, as a change prepares
/// every chunk drawn again.
pub fn zone_shading_system(
    ambience: Res<ZoneAmbience>,
    materials: Option<Res<MaterialResource>>,
    chunk_materials: Option<ResMut<Assets<ChunkMaterial>>>,
) {
    let (Some(materials), Some(mut chunk_materials)) = (materials, chunk_materials) else {
        return;
    };
    let dark = ambience.dark_light().extend(1.0);
    let tint = ambience.block_tint().extend(1.0);
    for material in [
        GlobalMaterial::Blocks,
        GlobalMaterial::OpaqueBlocks,
        GlobalMaterial::Liquids,
    ] {
        let Some(handle) = materials.chunk_materials.get(&material) else {
            continue;
        };
        let same = chunk_materials.get(handle).is_some_and(|material| {
            material.extension.shading.dark_light == dark
                && material.extension.shading.block_tint == tint
        });
        if same {
            continue;
        }
        if let Some(mut material) = chunk_materials.get_mut(handle) {
            material.extension.shading.dark_light = dark;
            material.extension.shading.block_tint = tint;
        }
    }
}

/// The backdrop of a zone: a sphere round the camera, past the chunks, of the zone's colours
/// from `above` at its top to `below` at its bottom, drawn over the sky as much as the zone's
/// look shows.
#[derive(Component)]
pub struct ZoneBackdrop {
    /// The look its colours are of.
    look: Option<ZoneLook>,
}

/// How far the backdrop is from the camera, past the chunks shown.
const BACKDROP_RADIUS: f32 = 900.0;

/// The sphere of the backdrop, of radius 1: rings from the top down, each vertex coloured by
/// its height between `above` and `below`.
fn backdrop_mesh(above: Vec3, below: Vec3) -> Mesh {
    const RINGS: u32 = 24;
    const SECTORS: u32 = 32;
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    for ring in 0..=RINGS {
        let polar = std::f32::consts::PI * ring as f32 / RINGS as f32;
        let (y, across) = (polar.cos(), polar.sin());
        // the backdrop's colour: `above` down to the horizon's band, then toward `below`
        let t = smoothstep(0.35, -0.6, y);
        let color = above.lerp(below, t);
        for sector in 0..=SECTORS {
            let azimuth = std::f32::consts::TAU * sector as f32 / SECTORS as f32;
            positions.push([across * azimuth.cos(), y, across * azimuth.sin()]);
            colors.push([color.x, color.y, color.z, 1.0]);
        }
    }
    let mut indices = Vec::new();
    let row = SECTORS + 1;
    for ring in 0..RINGS {
        for sector in 0..SECTORS {
            let a = ring * row + sector;
            let b = a + row;
            indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

/// Keeps the backdrop round the player's camera, of the zone's colours, as opaque as its look
/// shows; made at the first zone met.
pub fn zone_backdrop_system(
    ambience: Res<ZoneAmbience>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<crate::portal::PortalCamera>)>,
    mut backdrops: Query<(
        &mut ZoneBackdrop,
        &mut Transform,
        &mut Visibility,
        &Mesh3d,
        &MeshMaterial3d<StandardMaterial>,
    )>,
    curve: Option<Res<crate::camera::ToneCurve>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    let Some(eye) = cameras.iter().next().map(GlobalTransform::translation) else {
        return;
    };
    // the colours that show as the look's once tonemapped, as the fog's
    let shown = |rgb: [u8; 3]| match curve.as_deref() {
        Some(curve) => curve.stimulus_for(ZoneAmbience::linear(rgb)),
        None => ZoneAmbience::linear(rgb),
    };
    let colors = |look: ZoneLook| (shown(look.above), shown(look.below));
    let Ok((mut backdrop, mut transform, mut visibility, mesh, material)) = backdrops.single_mut()
    else {
        if let Some(look) = ambience.look {
            let (above, below) = colors(look);
            commands.spawn((
                ZoneBackdrop { look: Some(look) },
                Mesh3d(meshes.add(backdrop_mesh(above, below))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: Color::WHITE.with_alpha(ambience.amount),
                    unlit: true,
                    fog_enabled: false,
                    alpha_mode: AlphaMode::Blend,
                    cull_mode: None,
                    double_sided: true,
                    ..default()
                })),
                Transform::from_translation(eye).with_scale(Vec3::splat(BACKDROP_RADIUS)),
                bevy::light::NotShadowCaster,
                bevy::camera::visibility::NoFrustumCulling,
            ));
        }
        return;
    };
    let shown = ambience.look.is_some() && ambience.amount > 0.0;
    visibility.set_if_neq(if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if !shown {
        return;
    }
    transform.translation = eye;
    if backdrop.look != ambience.look {
        backdrop.look = ambience.look;
        if let (Some(look), Some(mut mesh)) = (ambience.look, meshes.get_mut(&mesh.0)) {
            let (above, below) = colors(look);
            *mesh = backdrop_mesh(above, below);
        }
    }
    let handle = &material.0;
    let stale = materials
        .get(handle)
        .is_some_and(|material| material.base_color.alpha() != ambience.amount);
    if stale {
        if let Some(mut material) = materials.get_mut(handle) {
            material.base_color = Color::WHITE.with_alpha(ambience.amount);
        }
    }
}

/// Hides the seas of the veils from inside a zone, far under them: where the chunks between are
/// not loaded, nothing would stand in front of them.
pub fn zone_hides_the_veils_system(
    ambience: Res<ZoneAmbience>,
    draw: Option<ResMut<crate::world::clouds::veil::VeilDraw>>,
) {
    let hidden = ambience.shows_fog();
    if let Some(mut draw) = draw.filter(|draw| draw.hidden != hidden) {
        draw.hidden = hidden;
    }
}

/// Keeps `ZoneAmbience` up to date while in a world, and the chunks' shading and the backdrop
/// with it.
pub fn zone_look_plugin(app: &mut App) {
    use crate::state::GameState;
    app.init_resource::<ZoneAmbience>()
        .add_systems(
            PreUpdate,
            zone_ambience_system
                .run_if(in_state(GameState::Game).or_else(in_state(GameState::PreGameLoading))),
        )
        .add_systems(
            Update,
            (
                zone_shading_system,
                zone_backdrop_system,
                zone_hides_the_veils_system,
            )
                .run_if(in_state(GameState::Game).or_else(in_state(GameState::PreGameLoading))),
        )
        .add_systems(
            OnExit(GameState::Game),
            |mut ambience: ResMut<ZoneAmbience>| {
                *ambience = ZoneAmbience::default();
            },
        );
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOREST: ZoneLook = ZoneLook {
        light: [0x5A, 0xA8, 0x78],
        brightness: 1.6,
        above: [0x07, 0x17, 0x0E],
        below: [0x9C, 0xEB, 0xD7],
    };

    #[test]
    fn out_of_the_zones_the_light_is_a_cave_s_and_a_flame_s() {
        let out = ZoneAmbience::default();
        assert_eq!(out.dark_light(), CAVE);
        assert_eq!(out.block_tint(), FLAME);
        assert!(out.fog().is_none());
        // a zone not yet entered shows nothing of its look
        let edge = ZoneAmbience {
            look: Some(FOREST),
            amount: 0.0,
        };
        assert_eq!(edge.dark_light(), CAVE);
        assert_eq!(edge.block_tint(), FLAME);
    }

    #[test]
    fn inside_the_forest_the_light_is_green_and_brighter() {
        let inside = ZoneAmbience {
            look: Some(FOREST),
            amount: 1.0,
        };
        let dark = inside.dark_light();
        assert!(dark.y > dark.x && dark.y > dark.z, "{dark}");
        assert!((dark.max_element() - 1.6).abs() < 1e-4, "{dark}");
        let tint = inside.block_tint();
        assert!(tint.y > tint.x, "{tint}");
    }
}
