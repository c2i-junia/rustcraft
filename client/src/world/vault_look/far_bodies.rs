//! The far bodies (`docs/rfcs/space-rising.md`, section 4): each body a worldgen pack declares
//! (`Bodies::declared`, the Pâle) is drawn at its true place as a smooth rounded cube, the
//! superellipsoid of `Body`, so that it hangs in the sky from the ground at any distance, by
//! day and by night, long before any of its chunks is loaded.
//!
//! One mesh a body, built once: a cube of `CELLS` × `CELLS` squares a face pushed onto the
//! superellipsoid `INSET` blocks under the body's surface, coloured from the map colour of its
//! look block (`MinimapColors`), patched by a noise and by craters drawn from its centre. Drawn
//! with its back faces culled, it lies under the loaded chunks, which cover it, and fills
//! whatever of the body is not loaded yet; from inside a crater, a cave or a shaft, it is seen
//! from behind, and not at all. `far_bodies.wgsl` lights it by the direction of the sun, even
//! by night, as a moon is, and hides the sky and the stars behind it; with the physical sky,
//! Bevy's aerial perspective hazes it as the rest of the world.

use bevy::asset::embedded_path;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use shared::world::{Body, DeclaredBody};

use super::VaultRise;
use crate::shader_assets::{embed_shader, embedded_shader};
use crate::state::GameState;
use crate::ui::hud::minimap::colors::MinimapColors;
use crate::world::celestial::sky_rotation;
use crate::world::overcast::Overcast;
use crate::world::time::ClientTime;
use crate::world::under_veil::{sky_tick, UnderVeil};
use crate::world::weather::ClientWeather;
use crate::world::{ClientWorldMap, MaterialResource};

/// How many blocks under a body's surface its far mesh lies, in the body's norm (at least as
/// many along any line, the norm growing no faster than the distance): deeper than the bowls
/// of the Pâle's craters (`0.3 r + 1`, `r` up to 40), so that a crater whose chunks are loaded
/// never shows the mesh across its bowl.
pub const INSET: f32 = 16.;
/// How many squares a face of the mesh has along each side: the larger craters show.
const CELLS: usize = 48;
/// Within how many blocks of the camera the mesh is not drawn: there the chunks are loaded, and
/// a shaft dug deeper than `INSET` shows its bottom.
const NEAR: f32 = 24.;
/// How many craters are painted on a face, their radii in blocks, and how far from the middle
/// of the face they lie, as a part of the half size (the Pâle's pack draws its own alike).
const CRATERS_PER_FACE: usize = 14;
const CRATER_RADII: (f32, f32) = (6., 40.);
const CRATER_REACH: f32 = 0.74;
/// How bright the face turned to the sun is on screen, and the faces turned away: a little on
/// the ground, more in the Void, whose light comes from every side.
const SUNLIT: f32 = 1.1;
const GROUND_AMBIENT: f32 = 0.04;
const VOID_AMBIENT: f32 = 0.12;
/// How bright the faces turned down are by day, lit by the sunlit ground under them: a body
/// overhead at noon shows its pale underside, not a dark one. Seen from the ground only: up
/// the vault it fades, as the chunks of the body, lit without it, come near.
const GROUNDSHINE: f32 = 1.0;
/// How much the far body fades into the colour behind the world with the shaders off, from far
/// away on the ground (the air), and in how many blocks.
const OFF_HAZE: f32 = 0.35;
const OFF_HAZE_DISTANCE: f32 = 2000.;

/// `FarBodyParams` in `far_bodies.wgsl`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct FarBodyParams {
    /// Toward the sun, and how bright the faces turned to it are.
    pub sun: Vec4,
    /// The colour behind the world without the physical sky, linear, and in `w` how much of it
    /// the air lays over the body from far away.
    pub behind: Vec4,
    /// How bright the faces turned from the sun are.
    pub ambient: f32,
    /// How bright the faces turned down are, lit by the ground under them.
    pub groundshine: f32,
    /// How much of the body the clouds of the rain hide, from 0 to 1.
    pub hidden: f32,
    /// Within this distance of the camera, nothing is drawn.
    pub near: f32,
    /// In how many blocks the air hazes it as much as `behind.w` says.
    pub haze_distance: f32,
}

/// What `far_bodies.wgsl` draws a far body with: its lighting, and the sky behind it
/// (`WeatherShading`, which `rustcraft::sky` reads).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct FarBodyMaterial {
    #[uniform(100)]
    pub params: FarBodyParams,
    #[storage(107, read_only)]
    pub weather: Handle<ShaderBuffer>,
}

impl Material for FarBodyMaterial {
    fn fragment_shader() -> ShaderRef {
        embedded_shader(embedded_path!("far_bodies.wgsl"))
    }

    // It discards near the camera, which the prepass would not
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// The far mesh of a declared body, drawn at its middle.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct FarBody(pub DeclaredBody);

/// `x` to the fourth.
fn fourth(x: f32) -> f32 {
    let square = x * x;
    square * square
}

/// The point of the superellipsoid of half size `half` in the direction `p` from its middle.
fn on_surface(p: Vec3, half: f32) -> Vec3 {
    let norm = (fourth(p.x) + fourth(p.y) + fourth(p.z)).sqrt().sqrt();
    p * (half / norm)
}

/// A number from 0 to 1 drawn from `seed` and `index`.
pub(super) fn draw(seed: u64, index: u64) -> f32 {
    (shared::world::splitmix64(seed ^ index.wrapping_mul(0x9E37_79B9_7F4A_7C15)) >> 40) as f32
        / (1u64 << 24) as f32
}

/// A smooth noise from about -1 to 1 over the directions `dir`, on a lattice `scale` apart.
pub(super) fn value_noise(seed: u64, dir: Vec3, scale: f32) -> f32 {
    let at = dir * scale;
    let cell = at.floor();
    let t = at - cell;
    let t = t * t * (Vec3::splat(3.) - 2. * t);
    let corner = |dx: i32, dy: i32, dz: i32| {
        let c = cell.as_ivec3() + IVec3::new(dx, dy, dz);
        let key = (c.x as u32 as u64) | (c.y as u32 as u64) << 21 | (c.z as u32 as u64) << 42;
        draw(seed, key) * 2. - 1.
    };
    let x00 = corner(0, 0, 0).lerp(corner(1, 0, 0), t.x);
    let x10 = corner(0, 1, 0).lerp(corner(1, 1, 0), t.x);
    let x01 = corner(0, 0, 1).lerp(corner(1, 0, 1), t.x);
    let x11 = corner(0, 1, 1).lerp(corner(1, 1, 1), t.x);
    x00.lerp(x10, t.y).lerp(x01.lerp(x11, t.y), t.z)
}

/// A crater painted on a face: its middle on the face, in parts of the half size, and its
/// radius, likewise.
struct Crater {
    face: usize,
    middle: Vec2,
    radius: f32,
}

/// The craters of `body`, drawn from its centre: the same each time.
fn craters(body: &Body) -> Vec<Crater> {
    let c = body.centre;
    let seed = shared::world::splitmix64(
        (c.x as u32 as u64) ^ (c.y as u32 as u64) << 21 ^ (c.z as u32 as u64) << 42,
    );
    let mut index = 0;
    let mut next = || {
        index += 1;
        draw(seed, index)
    };
    let mut craters = Vec::new();
    for face in 0..6 {
        for _ in 0..CRATERS_PER_FACE {
            // the smaller far more often
            let t = next();
            let radius = (CRATER_RADII.0 + (CRATER_RADII.1 - CRATER_RADII.0) * t * t * t)
                / body.half.max(1.);
            let room = (CRATER_REACH - radius * 1.3).max(0.);
            let middle = Vec2::new(next() * 2. - 1., next() * 2. - 1.) * room;
            craters.push(Crater {
                face,
                middle,
                radius,
            });
        }
    }
    craters
}

/// The axes of the face `face` (+x, -x, +y, -y, +z, -z): its normal, then the two across it,
/// so that `u × v` is the normal.
fn face_axes(face: usize) -> (Vec3, Vec3, Vec3) {
    let sign = if face.is_multiple_of(2) { 1. } else { -1. };
    match face / 2 {
        0 => (Vec3::X * sign, Vec3::Y * sign, Vec3::Z),
        1 => (Vec3::Y * sign, Vec3::Z * sign, Vec3::X),
        _ => (Vec3::Z * sign, Vec3::X * sign, Vec3::Y),
    }
}

/// How much brighter or darker the craters make the ground at `uv` of the face `face`: their
/// bowls darker, their rims lighter.
fn crater_shade(craters: &[Crater], face: usize, uv: Vec2) -> f32 {
    let mut shade = 1.;
    for crater in craters.iter().filter(|crater| crater.face == face) {
        let d = uv.distance(crater.middle) / crater.radius;
        if d < 1. {
            shade *= 0.78 + 0.12 * d * d;
        } else if d < 1.4 {
            shade *= 1. + 0.12 * (1. - ((d - 1.2) / 0.2).abs());
        }
    }
    shade
}

/// The far mesh of `declared`, from its middle: a rounded cube `INSET` under its surface,
/// facing out, painted from `colour` (sRGB).
pub fn far_body_mesh(declared: &DeclaredBody, colour: [u8; 3]) -> Mesh {
    let body = &declared.body;
    let half = (body.half - INSET).max(body.half * 0.5);
    let base = Color::srgb_u8(colour[0], colour[1], colour[2]).to_linear();
    let base = Vec3::new(base.red, base.green, base.blue);
    let craters = craters(body);
    let seed = shared::world::splitmix64(body.centre.x as u32 as u64 ^ 0x5EED);
    let side = CELLS + 1;
    let mut positions = Vec::with_capacity(6 * side * side);
    let mut normals = Vec::with_capacity(positions.capacity());
    let mut colors = Vec::with_capacity(positions.capacity());
    let mut indices = Vec::with_capacity(6 * CELLS * CELLS * 6);
    for face in 0..6 {
        let (normal, u, v) = face_axes(face);
        let first = positions.len() as u32;
        for j in 0..side {
            for i in 0..side {
                let uv = Vec2::new(i as f32, j as f32) / CELLS as f32 * 2. - 1.;
                let point = on_surface(normal + u * uv.x + v * uv.y, half);
                let gradient = point * point * point;
                let dir = point.normalize();
                let patches =
                    1. + 0.1 * value_noise(seed, dir, 6.) + 0.05 * value_noise(seed, dir, 17.);
                let shade = patches * crater_shade(&craters, face, uv);
                let color = base * shade;
                positions.push(point.to_array());
                normals.push(gradient.normalize().to_array());
                colors.push([color.x, color.y, color.z, 1.]);
            }
        }
        let at = |i: usize, j: usize| first + (j * side + i) as u32;
        for j in 0..CELLS {
            for i in 0..CELLS {
                // u × v is the outward normal: counter-clockwise seen from outside
                let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                indices.extend([a, b, c, a, c, d]);
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

/// Keeps one far mesh for each declared body of the world, and none without; and gives their
/// material the sun, the haze and the clouds of the moment.
#[allow(clippy::too_many_arguments)]
fn far_bodies_system(
    world_map: Option<Res<ClientWorldMap>>,
    colours: Option<Res<MinimapColors>>,
    (time, under_veil, weather): (
        Option<Res<ClientTime>>,
        Option<Res<UnderVeil>>,
        Option<Res<ClientWeather>>,
    ),
    (rise, clear): (Option<Res<VaultRise>>, Option<Res<ClearColor>>),
    resources: Option<Res<MaterialResource>>,
    far: Query<(Entity, &FarBody)>,
    mut material: Local<Option<Handle<FarBodyMaterial>>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<FarBodyMaterial>>,
    mut commands: Commands,
) {
    let declared = world_map
        .as_ref()
        .map_or(&[][..], |map| map.blocks.bodies().declared());
    let shown: Vec<&DeclaredBody> = far.iter().map(|(_, far)| &far.0).collect();
    let recoloured = colours.as_ref().is_some_and(|colours| colours.is_changed());
    if recoloured
        || shown.len() != declared.len()
        || shown.iter().zip(declared).any(|(a, b)| *a != b)
    {
        for (entity, _) in &far {
            commands.entity(entity).despawn();
        }
        let handle = material
            .get_or_insert_with(|| {
                materials.add(FarBodyMaterial {
                    params: FarBodyParams::default(),
                    weather: resources
                        .as_ref()
                        .map(|resources| resources.weather.clone())
                        .unwrap_or_default(),
                })
            })
            .clone();
        for body in declared {
            let colour = colours.as_deref().map_or_else(
                || MinimapColors::default().get(body.look),
                |colours| colours.get(body.look),
            );
            commands.spawn((
                FarBody(*body),
                Mesh3d(meshes.add(far_body_mesh(body, colour))),
                MeshMaterial3d(handle.clone()),
                Transform::from_translation(body.body.middle()),
                NotShadowCaster,
                NotShadowReceiver,
                // Thousands of blocks off, past the far plane of the culling
                NoFrustumCulling,
                DespawnOnExit(GameState::Game),
            ));
        }
    }
    let Some(handle) = material.as_ref() else {
        return;
    };
    let tick = time.map_or(0, |time| sky_tick(time.0, under_veil.as_deref()));
    let rise = rise.map_or(0., |rise| rise.0);
    let behind = clear.map_or(Color::BLACK, |clear| clear.0).to_linear();
    let sun = sky_rotation(tick) * Vec3::Z;
    let params = FarBodyParams {
        sun: sun.extend(SUNLIT),
        behind: Vec4::new(
            behind.red,
            behind.green,
            behind.blue,
            OFF_HAZE * (1. - rise),
        ),
        ambient: GROUND_AMBIENT + VOID_AMBIENT * rise,
        groundshine: GROUNDSHINE * (sun.y * 4.).clamp(0., 1.) * (1. - rise),
        hidden: 1. - Overcast::current(weather.as_deref()).celestial_visibility(),
        near: NEAR,
        haze_distance: OFF_HAZE_DISTANCE,
    };
    if materials
        .get(handle)
        .is_some_and(|material| material.params != params)
    {
        if let Some(mut material) = materials.get_mut(handle) {
            material.params = params;
        }
    }
}

/// Draws the far bodies.
pub fn far_bodies_plugin(app: &mut App) {
    embed_shader!(app, "far_bodies.wgsl");
    app.add_plugins(MaterialPlugin::<FarBodyMaterial>::default())
        .add_systems(Update, far_bodies_system.run_if(in_state(GameState::Game)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use shared::world::{BlockId, Bodies};

    fn pale(centre: IVec3) -> DeclaredBody {
        DeclaredBody {
            body: Body {
                centre,
                half: 192.,
                strength: 0.4,
                round: false,
            },
            look: BlockId::Stone,
        }
    }

    /// The far bodies shown for a world whose packs declared `declared`.
    fn shown(app: &mut App, declared: Vec<DeclaredBody>) -> Vec<DeclaredBody> {
        let mut map = ClientWorldMap::default();
        map.blocks
            .set_bodies(Bodies::default().with_declared(declared));
        app.insert_resource(map);
        app.world_mut().run_system_once(far_bodies_system).unwrap();
        app.world_mut().flush();
        let world = app.world_mut();
        world
            .query::<&FarBody>()
            .iter(world)
            .map(|far| far.0)
            .collect()
    }

    #[test]
    fn each_declared_body_has_its_far_mesh_and_none_shows_without_one() {
        let mut app = App::new();
        app.insert_resource(Assets::<Mesh>::default())
            .insert_resource(Assets::<FarBodyMaterial>::default());
        assert!(shown(&mut app, Vec::new()).is_empty(), "nothing declared");
        let one = vec![pale(IVec3::new(258, 4200, -757))];
        assert_eq!(shown(&mut app, one.clone()), one);
        assert_eq!(shown(&mut app, one.clone()), one, "kept, not doubled");
        let two = vec![one[0], pale(IVec3::new(-3000, 5000, 100))];
        let mut now = shown(&mut app, two.clone());
        now.sort_by_key(|far| far.body.centre.x);
        let mut wanted = two;
        wanted.sort_by_key(|far| far.body.centre.x);
        assert_eq!(now, wanted);
        assert!(shown(&mut app, Vec::new()).is_empty(), "gone with them");
    }

    #[test]
    fn the_far_mesh_lies_under_the_surface_of_its_body_and_faces_out() {
        let declared = pale(IVec3::new(258, 4200, -757));
        let body = declared.body;
        let mesh = far_body_mesh(&declared, [200, 200, 200]);
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let middle = body.middle();
        let mut deepest = 0f32;
        for p in positions {
            let at = middle + Vec3::from_array(*p);
            let norm = body.norm(at);
            // never out of the body: under its surface by `INSET`, whatever the face
            assert!(norm <= body.half - INSET + 0.01, "{p:?}: {norm}");
            deepest = deepest.max(body.half - norm);
        }
        assert!(deepest < body.half / 2., "a shell, not a point");
        let Some(Indices::U32(indices)) = mesh.indices() else {
            panic!("no indices");
        };
        for t in indices.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| Vec3::from_array(positions[i as usize]));
            let normal = (b - a).cross(c - a);
            assert!(normal.dot(a + b + c) > 0., "a face turned in: {a} {b} {c}");
        }
    }

    #[test]
    fn a_far_body_looks_the_same_each_time() {
        let declared = pale(IVec3::new(258, 4200, -757));
        let colours = |mesh: &Mesh| format!("{:?}", mesh.attribute(Mesh::ATTRIBUTE_COLOR));
        assert_eq!(
            colours(&far_body_mesh(&declared, [180, 180, 190])),
            colours(&far_body_mesh(&declared, [180, 180, 190]))
        );
    }
}
