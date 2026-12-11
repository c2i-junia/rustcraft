//! The seas of clouds of the veils: a worldgen may lay a veil in its sky well (`SkyWell::veil`),
//! a sea of clouds the client draws over the cells of the well whose surface is under its
//! bottom and over those within `SPREAD` cells of them. It is a volume, drawn by a pass of its
//! own (`veil_render.rs`, `veil.wgsl`) that marches the rays of the eye through it up to the
//! rock: no face, so nothing to fight with the rock's. It turns slowly around the well with the
//! world clock, the same for every player (`docs/rfcs/living-veil.md`). Its clouds part
//! around the camera, in a bubble that only shows where it meets them (`VeilParams::bubble`).

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::{
        extract_resource::ExtractResource,
        render_resource::{Extent3d, ShaderType, TextureDimension, TextureFormat},
        storage::ShaderBuffer,
    },
};
use std::sync::{Arc, OnceLock};

use shared::world::{SkyWell, Veil, SKY_WELL_STEP};
use shared::{CHUNK_SIZE, TICKS_PER_SECOND};

use super::veil_noise;
use super::{cloud_tint, overcast_cloud_color};
use crate::portal::PortalCamera;
use crate::state::{GameSet, GameState};
use crate::world::celestial::{sky_rotation, smoothstep, sun_height};
use crate::world::overcast::Overcast;
use crate::world::shaders::{cloud_brightness, Antialiasing, ShaderFeatures};
use crate::world::time::ClientTime;
use crate::world::under_veil::{sky_tick, UnderVeil};
use crate::world::weather::ClientWeather;
use crate::world::{
    granted_render_distance, GraphicsSettings, MaterialResource, RenderDistance,
    ServerRenderDistanceLimit, ShaderQuality, WorldSkyWells,
};

/// How far the sea spreads from the cells of its well lowered under the veil's bottom, in cells
/// of the well (8 blocks): one sample per cell misses the air beside a wall or a spire that
/// rises out of the sea, and over the cells that are not lowered, the sea hides in their rock.
pub const SPREAD: i32 = 6;

/// How many cells of the well past `SPREAD` the sea thins out over, in its field: its end is a
/// slope, not a cliff, where the walls are too far to be drawn.
const EDGE: f32 = 3.;

/// The side of a texel of the field of a sea, in blocks.
pub const FIELD_TEXEL: i32 = 2;

/// How far the heads of the clouds, the tongues against the rock and the plumes rise over the
/// veil's top at most, in blocks: the ceiling of the volume the rays march through.
pub const HEADROOM: f32 = 60.;

/// The farthest from the rock the field measures, in blocks.
pub const FARTHEST: f32 = 63.;

/// How far under the veil's top the surface of a cell may be and still count as rock that rises
/// through the sea, which the mist climbs.
const ROCK_UNDER_TOP: i32 = 8;

/// How long the masses of the sea take to turn once around the well, in seconds.
pub const GYRE_PERIOD: f64 = 430.;

/// How long a phase of the rolling of the heads lasts, in seconds (`veil.wgsl`).
pub const FLOW_CYCLE: f64 = 60.;

/// How fast the noise of the erosion slides, in its texture per second.
const EROSION_SPEED: f64 = 0.016;

/// The light of the sea by the height of the sun, in degrees: the colour of the sun (or of the
/// moon, the first) times its strength, and the light of the sky on the tops and on the
/// undersides, as on screen for clouds whose lit tops are white at 1.
struct LightKey {
    height: f32,
    sun: Vec3,
    top: Vec3,
    under: Vec3,
}

const LIGHT_KEYS: [LightKey; 5] = [
    LightKey {
        height: -10.,
        sun: Vec3::new(0.158, 0.203, 0.333),
        top: Vec3::new(0.020, 0.030, 0.070),
        under: Vec3::new(0.010, 0.016, 0.040),
    },
    LightKey {
        height: -2.,
        sun: Vec3::new(0.225, 0.125, 0.100),
        top: Vec3::new(0.10, 0.10, 0.20),
        under: Vec3::new(0.05, 0.05, 0.11),
    },
    LightKey {
        height: 4.,
        sun: Vec3::new(1.80, 0.86, 0.50),
        top: Vec3::new(0.26, 0.26, 0.48),
        under: Vec3::new(0.12, 0.11, 0.26),
    },
    LightKey {
        height: 26.,
        sun: Vec3::new(2.50, 1.40, 0.68),
        top: Vec3::new(0.24, 0.26, 0.48),
        under: Vec3::new(0.12, 0.11, 0.28),
    },
    LightKey {
        height: 62.,
        sun: Vec3::new(2.60, 2.50, 2.34),
        top: Vec3::new(0.30, 0.42, 0.68),
        under: Vec3::new(0.20, 0.27, 0.42),
    },
];

/// How bright the keys are drawn, for lit tops as bright as the sky clouds' at noon.
const LIGHT_SCALE: f32 = 0.62;

/// How much brighter the night is drawn, as the eye adapts.
const NIGHT_BOOST: f32 = 2.2;

/// The side of the shade map of a sea, in texels (`SHADE_MAP_SIZE` in `veil.wgsl`): over the
/// field of a well hundreds of blocks across, a few blocks a texel, finer than the clouds.
pub const SHADE_MAP_SIZE: u32 = 128;

/// The thickness of the clouds along the light (their optical depth, `shade_map` in
/// `veil.wgsl`) under which the sun comes through whole, and over which it is dimmest: the
/// valleys of the sea let it through, the masses and their heads hold it back.
const SHADE_THIN: f32 = 14.;
const SHADE_THICK: f32 = 27.;

/// How much of the sun's direct light comes through the thickest clouds: never none, so that
/// what lies under them stays lit by a dimmer light, and the crowns and the rock keep a lit side
/// and a shaded one.
const SHADE_LEAST: f32 = 0.65;

/// The even light the clouds over them throw down on what lies under a veil, as a part of the
/// sun's direct light, of the colour of `under_tint`.
const UNDER_LIGHT: f32 = 0.3;

/// How warm the light under a veil is, over the colour of the sun it comes from: the clouds
/// soften the sun's colour by half toward white, then warm it, so that the depths are lit by a
/// warm daylight, golden in the evening, and never by the blue of the sky over the veil.
const UNDER_WARMTH: Vec3 = Vec3::new(1.03, 1.0, 0.92);

/// How bright the rays of light under a veil are: how much of the sun's light a block of the
/// haze scatters (`shafts` in `veil.wgsl`).
const RAYS: f32 = 0.001;

/// The seas of the veils, drawn while in game.
pub fn veil_sea_plugin(app: &mut App) {
    app.init_resource::<VeilDraw>()
        .add_plugins(super::veil_render::VeilRenderPlugin)
        // Under the loading card too: the seas of a world are built as soon as its wells are
        // known, a frame of up to 60 ms that the card hides
        .add_systems(
            Update,
            (veil_sea_system, veil_uniforms_system)
                .chain()
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game).or_else(in_state(GameState::PreGameLoading)))
                .run_if(crate::features::feature_enabled(
                    shared::features::ids::ABYSS,
                )),
        )
        .add_systems(OnEnter(GameState::PreGameLoading), start_making_the_noises)
        .add_systems(OnExit(GameState::Game), forget_the_seas)
        .add_systems(
            OnTransition {
                exited: GameState::PreGameLoading,
                entered: GameState::Menu,
            },
            forget_the_seas,
        );
}

/// The surface of the cell `cell` of `well` (from its first), if the pack set it.
fn cell_surface(well: &SkyWell, cell: IVec2) -> Option<i32> {
    let at = well.min + cell * SKY_WELL_STEP;
    well.surface(at.x, at.y)
}

/// Whether the cell `cell` of `well` (from its first) is in the well and lowered under the
/// bottom of `veil`.
fn lowered(well: &SkyWell, veil: &Veil, cell: IVec2) -> bool {
    cell_surface(well, cell).is_some_and(|surface| surface < i32::from(veil.bottom))
}

/// How much of the sea of `veil` there is over the cell `cell` of `well` (from its first): 1
/// over the cells lowered under the veil's bottom and within `SPREAD` cells of one, thinning
/// out to 0 over `EDGE` cells beyond.
pub(crate) fn sea_amount(well: &SkyWell, veil: &Veil, cell: IVec2) -> f32 {
    if cell.cmplt(IVec2::ZERO).any() || cell.cmpge(well.size).any() {
        return 0.;
    }
    let reach = SPREAD + EDGE.ceil() as i32;
    let mut nearest = f32::MAX;
    for dx in -reach..=reach {
        for dz in -reach..=reach {
            if lowered(well, veil, cell + IVec2::new(dx, dz)) {
                nearest = nearest.min(((dx * dx + dz * dz) as f32).sqrt());
            }
        }
    }
    let past = ((nearest - SPREAD as f32) / EDGE).clamp(0., 1.);
    1. - past * past * (3. - 2. * past)
}

/// `sea_amount` of every cell of `well`, row after row along z (`cx + cz * size.x`), the same
/// to the bit: the distance to the nearest lowered cell within `SPREAD + EDGE` cells along x
/// and z found by rows, the nearest along x in each row, then the nearest of the rows, rather
/// than over the whole square around each cell. On a well of the Abyss, the field of its sea
/// took most of a frame of 190 ms entering the world.
pub(crate) fn sea_amounts(well: &SkyWell, veil: &Veil) -> Vec<f32> {
    let reach = SPREAD + EDGE.ceil() as i32;
    let (w, h) = (well.size.x.max(0) as usize, well.size.y.max(0) as usize);
    // The distance along x to the nearest lowered cell of the same row, if within `reach`
    let mut along: Vec<Option<i32>> = vec![None; w * h];
    for z in 0..h {
        let row = &mut along[z * w..(z + 1) * w];
        let mut last: Option<i32> = None;
        for (x, cell) in row.iter_mut().enumerate() {
            if lowered(well, veil, IVec2::new(x as i32, z as i32)) {
                last = Some(x as i32);
            }
            *cell = last.map(|last| x as i32 - last);
        }
        let mut next: Option<i32> = None;
        for x in (0..w).rev() {
            if row[x] == Some(0) {
                next = Some(x as i32);
            }
            let after = next.map(|next| next - x as i32);
            row[x] = match (row[x], after) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            }
            .filter(|&dx| dx <= reach);
        }
    }
    let mut amounts = Vec::with_capacity(w * h);
    for z in 0..h as i32 {
        for x in 0..w as i32 {
            let nearest = (-reach..=reach)
                .filter_map(|dz| {
                    let row = z + dz;
                    if row < 0 || row >= h as i32 {
                        return None;
                    }
                    along[row as usize * w + x as usize].map(|dx| dx * dx + dz * dz)
                })
                .min()
                .map_or(f32::MAX, |squared| (squared as f32).sqrt());
            let past = ((nearest - SPREAD as f32) / EDGE).clamp(0., 1.);
            amounts.push(1. - past * past * (3. - 2. * past));
        }
    }
    amounts
}

/// What the pass knows of the sea of a well that does not change with the time: where its field
/// lies and the heights of the veil, where it turns around (`VeilParams`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeaPlace {
    /// The first column of the field and its size, in blocks.
    pub min: Vec2,
    pub size: Vec2,
    pub top: f32,
    pub bottom: f32,
    /// The middle of the cells lowered under the veil's bottom, around which the sea turns,
    /// and the radius of a disc of their area.
    pub centre: Vec2,
    pub radius: f32,
}

/// The field of the sea of `veil` over `well`: RGBA8 texels of `FIELD_TEXEL` blocks over the
/// well, row after row along z, with
///
/// - red, how much of the sea there is (`sea_amount`);
/// - green, the distance to the rock that rises through the sea, over `FARTHEST` blocks: a cell
///   out of the well, or whose surface is at most `ROCK_UNDER_TOP` under the veil's top;
/// - blue, the height of the rock from the veil's bottom, in blocks up to 255: a cell's surface,
///   or for one whose surface is the engine's, the rim's (`rim` below);
///
/// with its width and its depth in texels, and where it lies.
pub fn sea_field(well: &SkyWell, veil: &Veil) -> (Vec<u8>, UVec2, SeaPlace) {
    let per_cell = SKY_WELL_STEP / FIELD_TEXEL;
    let texels = (well.size * per_cell).as_uvec2();
    let (top, bottom) = (i32::from(veil.top), i32::from(veil.bottom));
    let cells = |f: &dyn Fn(IVec2) -> f32| -> Vec<f32> {
        (0..well.size.y)
            .flat_map(|cz| (0..well.size.x).map(move |cx| IVec2::new(cx, cz)))
            .map(f)
            .collect()
    };
    let covered = sea_amounts(well, veil);
    // the rim: most of the pack's surfaces that rise over the veil, the walls', not the
    // highest of them, which may be a spire's
    let mut high: Vec<i32> = well
        .surfaces
        .iter()
        .filter(|&&s| s != SkyWell::KEEP && i32::from(s) >= top)
        .map(|&s| i32::from(s))
        .collect();
    high.sort_unstable();
    let rim = high.get(high.len() * 3 / 4).copied().unwrap_or(top + 40);
    let heights =
        cells(&|cell| (cell_surface(well, cell).unwrap_or(rim) - bottom).clamp(0, 255) as f32);
    let rock: Vec<bool> = cells(&|cell| {
        let surface = cell_surface(well, cell).unwrap_or(i32::MAX);
        f32::from(u8::from(surface > top - ROCK_UNDER_TOP))
    })
    .into_iter()
    .map(|rock| rock > 0.5)
    .collect();
    // A value of the cells at the texel `(x, z)`, from the middles of the cells around it
    let bilinear = |values: &[f32], x: u32, z: u32| {
        let at = (Vec2::new(x as f32, z as f32) + 0.5) / per_cell as f32 - 0.5;
        let base = at.floor();
        let f = at - base;
        let value = |dx: i32, dz: i32| {
            let cell = (base.as_ivec2() + IVec2::new(dx, dz)).clamp(IVec2::ZERO, well.size - 1);
            values[(cell.y * well.size.x + cell.x) as usize]
        };
        let row = |dz: i32| value(0, dz) + (value(1, dz) - value(0, dz)) * f.x;
        row(0) + (row(1) - row(0)) * f.y
    };
    let distances = rock_distances(texels, |x, z| {
        let cell = UVec2::new(x, z) / per_cell as u32;
        rock[(cell.y * well.size.x as u32 + cell.x) as usize]
    });
    let mut data = Vec::with_capacity((texels.x * texels.y * 4) as usize);
    for z in 0..texels.y {
        for x in 0..texels.x {
            let distance = distances[(z * texels.x + x) as usize] * FIELD_TEXEL as f32;
            data.extend([
                (bilinear(&covered, x, z) * 255.).round() as u8,
                (distance.min(FARTHEST) / FARTHEST * 255.).round() as u8,
                bilinear(&heights, x, z).round() as u8,
                255,
            ]);
        }
    }
    let lowered: Vec<Vec2> = (0..well.size.x)
        .flat_map(|cx| (0..well.size.y).map(move |cz| IVec2::new(cx, cz)))
        .filter(|&cell| lowered(well, veil, cell))
        .map(|cell| (well.min + cell * SKY_WELL_STEP).as_vec2() + SKY_WELL_STEP as f32 / 2.)
        .collect();
    let (centre, radius) = if lowered.is_empty() {
        (
            well.min.as_vec2() + (well.size * SKY_WELL_STEP).as_vec2() / 2.,
            1.,
        )
    } else {
        let centre = lowered.iter().sum::<Vec2>() / lowered.len() as f32;
        let area = lowered.len() as f32 * (SKY_WELL_STEP * SKY_WELL_STEP) as f32;
        (centre, (area / std::f32::consts::PI).sqrt())
    };
    let place = SeaPlace {
        min: well.min.as_vec2(),
        size: (well.size * SKY_WELL_STEP).as_vec2(),
        top: top as f32,
        bottom: bottom as f32,
        centre,
        radius,
    };
    (data, texels, place)
}

/// The distance of each texel of a grid of `size` to the nearest texel `rock` says is rock, in
/// texels, by two sweeps of chamfer distances (1 along, √2 across): within a few hundredths of
/// the true one. Without rock, every texel is far.
fn rock_distances(size: UVec2, rock: impl Fn(u32, u32) -> bool) -> Vec<f32> {
    const FAR: f32 = 1e6;
    let (w, h) = (size.x as usize, size.y as usize);
    let mut d: Vec<f32> = (0..h)
        .flat_map(|z| (0..w).map(move |x| (x, z)))
        .map(|(x, z)| if rock(x as u32, z as u32) { 0. } else { FAR })
        .collect();
    let diagonal = std::f32::consts::SQRT_2;
    for z in 0..h {
        for x in 0..w {
            let mut best = d[z * w + x];
            if x > 0 {
                best = best.min(d[z * w + x - 1] + 1.);
            }
            if z > 0 {
                best = best.min(d[(z - 1) * w + x] + 1.);
                if x > 0 {
                    best = best.min(d[(z - 1) * w + x - 1] + diagonal);
                }
                if x + 1 < w {
                    best = best.min(d[(z - 1) * w + x + 1] + diagonal);
                }
            }
            d[z * w + x] = best;
        }
    }
    for z in (0..h).rev() {
        for x in (0..w).rev() {
            let mut best = d[z * w + x];
            if x + 1 < w {
                best = best.min(d[z * w + x + 1] + 1.);
            }
            if z + 1 < h {
                best = best.min(d[(z + 1) * w + x] + 1.);
                if x + 1 < w {
                    best = best.min(d[(z + 1) * w + x + 1] + diagonal);
                }
                if x > 0 {
                    best = best.min(d[(z + 1) * w + x - 1] + diagonal);
                }
            }
            d[z * w + x] = best;
        }
    }
    d
}

/// The uniforms of `veil.wgsl` for the sea of a well.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct VeilParams {
    /// The first column of the field and its size, in blocks.
    pub area: Vec4,
    /// The veil's top and bottom, the ceiling of the volume (`HEADROOM`), and `FARTHEST`.
    pub heights: Vec4,
    /// Where the sea turns around, the radius of the well, and how far the masses have turned,
    /// in radians.
    pub gyre: Vec4,
    /// How far through its cycle the rolling of the heads is, from 0 to 1, the length of the
    /// cycle in seconds, nothing, and how far the noise of the erosion has slid.
    pub flow: Vec4,
    /// The direction toward the light, the sun's or the moon's, and in `w` how much it shapes
    /// the clouds: none as it crosses the horizon.
    pub light: Vec4,
    /// The colour of the light on the tops, as on screen, and in `w` how much of the night it
    /// is, from 0 to 1.
    pub sun: Vec4,
    /// The light of the sky, all around, on the tops and on the undersides.
    pub sky_top: Vec4,
    pub sky_under: Vec4,
    /// The colour of the fog of distance, and in `w` which: 0 none, 1 a linear fog, 2 the fade
    /// of the chunks into the physical sky.
    pub fog_color: Vec4,
    /// Where the fog of distance starts and where it is whole, in blocks, and in `z` how far
    /// along x and z the chunks are shown, 0 if it is not known.
    pub fog: Vec4,
    /// The steps of the march through the clouds, of the search for their envelope, the taps
    /// toward the light, and the flags: 1 the erosion near the eye, 2 the steps scattered from
    /// frame to frame (smoothed by TAA).
    pub steps: UVec4,
    /// How the sea shades what lies under it, from its shade map (`sun_through` in
    /// `veil.wgsl`): the thickness of the clouds the sun comes through whole, the one it is
    /// dimmest from (none without a shade map), how much of it is left then, and how much the
    /// patches of light show, 0 at night: an even light.
    pub shade: Vec4,
    /// The steps of the rays of light under the sea (none without), how bright they are, and
    /// nothing.
    pub rays: Vec4,
    /// The middle of the bubble the clouds part in, the player's camera, and in `w` whether
    /// there is one: 1 or 0.
    pub bubble: Vec4,
}

/// How a veil shades the chunks under it, `VeilShading` in `chunk.wgsl`, bound at 110 in the
/// chunk materials with its shade map at 111: the sea's whose field holds the camera, if the
/// shaders draw its light.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct VeilShading {
    /// The first column of the shade map and its size, in blocks: the field's.
    pub area: Vec4,
    /// The veil's top and bottom, the ceiling of its sea, and nothing.
    pub heights: Vec4,
    /// The direction toward the light, and nothing.
    pub light: Vec4,
    /// `VeilParams::shade`: no shade while `y` is 0.
    pub shade: Vec4,
    /// The even light the clouds throw down under them, as a part of the sun's direct light on
    /// each channel, and nothing.
    pub under: Vec4,
    /// The colour of the light under the veil, of a luminance of 1 (`under_tint`): what the
    /// light of the sky and the sun's patches take there, and nothing.
    pub tint: Vec4,
}

/// The buffer of `VeilShading`, with no veil.
pub fn new_veil_shading_buffer() -> ShaderBuffer {
    ShaderBuffer::from(VeilShading::default())
}

/// The shade map the pass of the seas draws for the sea around the camera (`veil_render.rs`),
/// which the chunk materials read: made once, drawn into on the GPU only.
pub fn new_shade_map() -> Image {
    let mut image = Image::new_target_texture(
        SHADE_MAP_SIZE,
        SHADE_MAP_SIZE,
        TextureFormat::Rgba16Float,
        None,
    );
    image.asset_usage = RenderAssetUsages::RENDER_WORLD;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
}

/// How finely the quality `quality` draws the sea: the steps through the clouds, the steps of
/// the search for their envelope, the taps toward the light, and the erosion.
pub fn veil_steps(quality: ShaderQuality) -> (u32, u32, u32, bool) {
    match quality {
        ShaderQuality::Off | ShaderQuality::Low => (16, 40, 1, false),
        ShaderQuality::Medium => (22, 48, 3, true),
        ShaderQuality::High => (26, 56, 3, true),
        ShaderQuality::Ultra => (32, 64, 3, true),
    }
}

/// How the quality `quality` draws the light of the sea under it, with the shadows on if
/// `shadows`: whether the sea shades what lies under it, and the steps of the rays of light
/// there, if any. Nothing with the shaders off or without the shadows.
pub fn veil_light_steps(quality: ShaderQuality, shadows: bool) -> (bool, u32) {
    match quality {
        _ if !shadows => (false, 0),
        ShaderQuality::Off => (false, 0),
        ShaderQuality::Low | ShaderQuality::Medium => (true, 0),
        ShaderQuality::High => (true, 12),
        ShaderQuality::Ultra => (true, 16),
    }
}

/// What the pass draws: the noises, and the field and the uniforms of each sea, in the main
/// world and handed to the render world. No sea while the world has no veil. The shade map, and
/// which sea it is drawn for, if any. None is drawn while `hidden`: from inside a zone of the
/// worldgen mods (`zone_look`), far under the veils, where no chunk stands between.
#[derive(Resource, Clone, Default, ExtractResource)]
pub struct VeilDraw {
    pub noise: Handle<Image>,
    pub cube: Handle<Image>,
    pub seas: Vec<(Handle<Image>, VeilParams)>,
    pub shade_map: Handle<Image>,
    pub shaded: Option<usize>,
    pub hidden: bool,
}

/// The seas of a world: its wells, and the field and the place of each sea.
struct SeaFields {
    wells: Arc<[SkyWell]>,
    seas: Vec<(Handle<Image>, SeaPlace)>,
}

/// The worlds whose seas are kept built, as entering one of the last worlds again, as a
/// transfer back to a lobby, need not build them again.
const SEAS_KEPT: usize = 4;

/// A texture that repeats, smoothed between its texels.
fn repeating(image: &mut Image) {
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
}

/// The noises of the seas (`veil_noise`): the plane and the cube.
static NOISES: OnceLock<(Vec<u8>, Vec<u8>)> = OnceLock::new();

/// The noises of the seas, made at once if no thread made them (`start_making_the_noises`),
/// or once the one making them is done.
fn noises() -> &'static (Vec<u8>, Vec<u8>) {
    NOISES.get_or_init(|| (veil_noise::plane(), veil_noise::cube()))
}

/// Starts making the noises of the seas on a thread of their own while a world loads, so that
/// the first world with a veil does not wait for them on the frame it builds its seas: tens of
/// milliseconds of the CPU, many more in a build for debugging.
fn start_making_the_noises() {
    if NOISES.get().is_none() {
        let _ = std::thread::Builder::new()
            .name("veil noises".into())
            .spawn(|| {
                noises();
            });
    }
}

/// The noises of the seas, made the first time a world has one.
fn noise_images(images: &mut Assets<Image>) -> (Handle<Image>, Handle<Image>) {
    let (plane_noise, cube_noise) = noises();
    let side = veil_noise::PLANE as u32;
    let mut plane = Image::new(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        plane_noise.clone(),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    repeating(&mut plane);
    let side = veil_noise::CUBE as u32;
    let mut cube = Image::new(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: side,
        },
        TextureDimension::D3,
        cube_noise.clone(),
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    repeating(&mut cube);
    (images.add(plane), images.add(cube))
}

/// The field of a sea as a texture, smoothed between its texels, its edges stretched beyond.
fn field_image(data: Vec<u8>, texels: UVec2) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: texels.x,
            height: texels.y,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
}

/// The fields of the seas of the last worlds entered, and the noises.
#[derive(Default)]
struct BuiltSeas {
    worlds: Vec<SeaFields>,
    noise: Option<(Handle<Image>, Handle<Image>)>,
}

/// The uniforms of the sea at `place` that do not change with the time.
fn placed_params(place: &SeaPlace) -> VeilParams {
    VeilParams {
        area: Vec4::new(place.min.x, place.min.y, place.size.x, place.size.y),
        heights: Vec4::new(place.top, place.bottom, place.top + HEADROOM, FARTHEST),
        gyre: Vec4::new(place.centre.x, place.centre.y, place.radius, 0.),
        ..default()
    }
}

/// Builds the field of each sea of the world when the wells change, and none where the world
/// has no veil.
fn veil_sea_system(
    wells: Option<Res<WorldSkyWells>>,
    mut images: ResMut<Assets<Image>>,
    mut draw: ResMut<VeilDraw>,
    mut built: Local<BuiltSeas>,
) {
    let Some(wells) = wells else {
        if !draw.seas.is_empty() {
            draw.seas.clear();
        }
        return;
    };
    if !wells.is_changed() {
        return;
    }
    shared::perf_scope!("client.clouds.veil_sea");
    let kept = built.worlds.iter().position(|world| {
        *world.wells == *wells.0 && world.seas.iter().all(|(field, _)| images.contains(field))
    });
    let world = match kept {
        Some(index) => built.worlds.remove(index),
        None => SeaFields {
            wells: wells.0.clone(),
            seas: wells
                .0
                .iter()
                .filter_map(|well| {
                    let veil = well.veil.as_ref()?;
                    let (data, texels, place) = sea_field(well, veil);
                    (place.radius > 1.).then(|| (images.add(field_image(data, texels)), place))
                })
                .collect(),
        },
    };
    // the last world entered last, the oldest forgotten
    built.worlds.push(world);
    if built.worlds.len() > SEAS_KEPT {
        built.worlds.remove(0);
    }
    let has_seas = built
        .worlds
        .last()
        .is_some_and(|world| !world.seas.is_empty());
    if has_seas && built.noise.is_none() {
        built.noise = Some(noise_images(&mut images));
    }
    let world = built.worlds.last().expect("just pushed");
    let (noise, cube) = built.noise.clone().unwrap_or_default();
    let seas = world
        .seas
        .iter()
        .map(|(field, place)| (field.clone(), placed_params(place)))
        .collect();
    *draw = VeilDraw {
        noise,
        cube,
        seas,
        shade_map: draw.shade_map.clone(),
        shaded: None,
        hidden: draw.hidden,
    };
}

/// No sea out of the game.
fn forget_the_seas(mut draw: ResMut<VeilDraw>) {
    draw.seas.clear();
    draw.shaded = None;
}

/// How much the patches of light under a sea show at the world clock `tick` under
/// `overcast`: all while the sun is well up, none at night, when the light under it is even,
/// nor under the overcast, which dims the sun.
fn sun_patches(tick: u64, overcast: Overcast) -> f32 {
    let height = sun_height(tick).clamp(-1., 1.).asin().to_degrees();
    smoothstep(0., 8., height) * (1. - overcast.level)
}

/// The colour of the light under a sea whose sun (or moon) is `sun`, under `overcast`, of a
/// luminance of 1: the sun's colour softened by the clouds and warmed (`UNDER_WARMTH`), grey
/// under the overcast.
fn under_tint(sun: Vec3, overcast: Overcast) -> Vec3 {
    const LUMA: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);
    let luma = |c: Vec3| c.dot(LUMA);
    let sun = if luma(sun) > 1e-4 {
        sun / luma(sun)
    } else {
        Vec3::ONE
    };
    let tint = Vec3::ONE.lerp(sun, 0.5) * UNDER_WARMTH;
    let tint = tint.lerp(Vec3::ONE, overcast.level);
    tint / luma(tint)
}

/// The colours of the seas at the world clock `tick` under `overcast`, in linear RGB: the tint
/// of their tops, that of the sky clouds brightened as theirs is (`cloud_brightness`), and the
/// grey of the overcast, which takes over from it with the overcast level.
fn sea_colors(tick: u64, overcast: Overcast, graphics: Option<&GraphicsSettings>) -> (Vec3, Vec3) {
    let physical_sky = graphics.is_some_and(|graphics| ShaderFeatures::of(graphics.shaders).sky);
    let tint = cloud_tint(tick).to_linear().to_vec3() * cloud_brightness(graphics);
    let grey = overcast_cloud_color(overcast, sun_height(tick), physical_sky);
    (tint, grey)
}

/// The light of the seas at the world clock `tick` under `overcast`: the direction toward the
/// sun by day and the moon by night, how much it shapes the clouds, its colour on the tops, how
/// much of the night it is, and the light of the sky on the tops and the undersides. By the
/// height of the sun (`LIGHT_KEYS`), as bright as the sky clouds (`cloud_brightness`), and grey
/// under the overcast.
pub(crate) fn sea_light(
    tick: u64,
    overcast: Overcast,
    graphics: Option<&GraphicsSettings>,
) -> (Vec4, Vec4, Vec4, Vec4) {
    let (_, grey) = sea_colors(tick, overcast, graphics);
    let sun = sky_rotation(tick) * Vec3::Z;
    let height = sun.y.clamp(-1., 1.).asin().to_degrees();
    let i = (0..LIGHT_KEYS.len() - 2)
        .find(|&i| height <= LIGHT_KEYS[i + 1].height)
        .unwrap_or(LIGHT_KEYS.len() - 2);
    let (a, b) = (&LIGHT_KEYS[i], &LIGHT_KEYS[i + 1]);
    let k = ((height - a.height) / (b.height - a.height)).clamp(0., 1.);
    let night = smoothstep(2., -8., height);
    let scale = LIGHT_SCALE * cloud_brightness(graphics) * (1. + (NIGHT_BOOST - 1.) * night);
    // the moon once the sun is 2° down, faded in from the horizon
    let moon = height < -2.;
    let toward = if moon { -sun } else { sun };
    let mut light = if moon {
        LIGHT_KEYS[0].sun * smoothstep(-2., -8., height)
    } else {
        a.sun.lerp(b.sun, k)
    } * scale;
    let mut top = a.top.lerp(b.top, k) * scale;
    let mut under = a.under.lerp(b.under, k) * scale;
    // the light shapes nothing while it crosses the horizon
    let mut shaping = if moon {
        smoothstep(-2., -8., height)
    } else {
        smoothstep(-2., 3., height)
    };
    // under the overcast, the sun fades and the sky goes grey
    light *= 1. - 0.85 * overcast.level;
    shaping *= 1. - 0.6 * overcast.level;
    top = top.lerp(grey * 0.8, overcast.level);
    under = under.lerp(grey * 0.45, overcast.level);
    (
        toward.extend(shaping),
        light.extend(night),
        top.extend(1.),
        under.extend(1.),
    )
}

/// Gives each sea the uniforms of the frame: the time of the world clock, the light of the hour
/// and the weather, the fog of the player's camera, and the steps of the quality. The sea whose
/// field holds the camera gets the shade map, if the quality draws its light, and the chunks
/// are told how it shades them (`VeilShading`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn veil_uniforms_system(
    time: Res<ClientTime>,
    under_veil: Option<Res<UnderVeil>>,
    fixed: Option<Res<Time<Fixed>>>,
    weather: Option<Res<ClientWeather>>,
    graphics: Option<Res<GraphicsSettings>>,
    render_distance: Option<Res<RenderDistance>>,
    server_limit: Option<Res<ServerRenderDistanceLimit>>,
    cameras: Query<(&DistanceFog, &GlobalTransform), (With<Camera3d>, Without<PortalCamera>)>,
    materials: Option<Res<MaterialResource>>,
    mut buffers: Option<ResMut<Assets<ShaderBuffer>>>,
    mut draw: ResMut<VeilDraw>,
    mut written: Local<Option<VeilShading>>,
) {
    if let Some(materials) = materials.as_deref() {
        if draw.shade_map != materials.veil_shade_map {
            draw.shade_map = materials.veil_shade_map.clone();
        }
    }
    let mut shading = VeilShading::default();
    if draw.seas.is_empty() {
        draw.shaded = None;
        write_veil_shading(
            shading,
            materials.as_deref(),
            buffers.as_deref_mut(),
            &mut written,
        );
        return;
    }
    let overcast = Overcast::current(weather.as_deref());
    let fraction = fixed.map_or(0., |fixed| fixed.overstep_fraction()) as f64;
    let seconds = (time.0 as f64 + fraction) / TICKS_PER_SECOND as f64;
    // the light of the hour, that of noon for a camera under the veil (`sky_tick`)
    let tick = sky_tick(time.0, under_veil.as_deref());
    let (light, sun, sky_top, sky_under) = sea_light(tick, overcast, graphics.as_deref());
    let camera = cameras.iter().next();
    // Every chunk within the render distance of the player's chunk is shown, and no other
    let shown = granted_render_distance(render_distance.as_deref(), server_limit.as_deref())
        * CHUNK_SIZE as u32;
    let (fog_color, mut fog) = match camera.map(|(fog, _)| fog) {
        Some(fog) => match fog.falloff {
            // With the physical sky the fog is clear and the chunks fade into the sky instead,
            // over a smoothstep (`sky_fog`, `chunk.wgsl`): 2 in `w` says so
            FogFalloff::Linear { start, end } => (
                fog.color
                    .to_linear()
                    .to_vec3()
                    .extend(if fog.color.alpha() == 0. { 2. } else { 1. }),
                Vec4::new(start, end, 0., 0.),
            ),
            _ => (Vec4::ZERO, Vec4::ZERO),
        },
        None => (Vec4::ZERO, Vec4::ZERO),
    };
    fog.z = shown as f32;
    let quality = graphics
        .as_deref()
        .map_or(ShaderQuality::Off, |g| g.shaders);
    let (march, search, taps, erosion) = veil_steps(quality);
    let taa = ShaderFeatures::of(quality).antialiasing == Antialiasing::Taa;
    let flags = u32::from(erosion) | (u32::from(taa) << 1);
    let gyre = (seconds / GYRE_PERIOD).fract() * std::f64::consts::TAU;
    let flow = Vec4::new(
        (seconds / FLOW_CYCLE).fract() as f32,
        FLOW_CYCLE as f32,
        0.,
        (seconds * EROSION_SPEED).fract() as f32,
    );
    let shadows = graphics.as_deref().is_none_or(|graphics| graphics.shadows);
    let (shaded, rays) = veil_light_steps(quality, shadows);
    // the sea whose field holds the camera, if a shade map can be drawn for it
    let eye = camera.map(|(_, transform)| transform.translation().xz());
    let has_map = materials.is_some();
    draw.shaded = eye.filter(|_| shaded && has_map).and_then(|eye| {
        draw.seas.iter().position(|(_, params)| {
            let (min, size) = (params.area.xy(), params.area.zw());
            eye.cmpge(min).all() && eye.cmplt(min + size).all()
        })
    });
    let shade = Vec4::new(
        SHADE_THIN,
        SHADE_THICK,
        SHADE_LEAST,
        sun_patches(tick, overcast),
    );
    let shaded = draw.shaded;
    let tint = under_tint(sun.truncate(), overcast);
    // the bubble around the player's camera, which the portals' views see where it is
    let bubble = camera.map_or(Vec4::ZERO, |(_, transform)| {
        transform.translation().extend(1.)
    });
    for (i, (_, params)) in draw.seas.iter_mut().enumerate() {
        params.bubble = bubble;
        params.flow = flow;
        params.gyre.w = gyre as f32;
        params.light = light;
        params.sun = sun;
        params.sky_top = sky_top;
        params.sky_under = sky_under;
        params.fog_color = fog_color;
        params.fog = fog;
        params.steps = UVec4::new(march, search, taps, flags);
        (params.shade, params.rays) = if shaded == Some(i) {
            shading = VeilShading {
                area: params.area,
                heights: params.heights.with_w(0.),
                light: light.with_w(0.),
                shade,
                under: (tint * UNDER_LIGHT * (1. - overcast.level)).extend(0.),
                tint: tint.extend(0.),
            };
            (shade, Vec4::new(rays as f32, RAYS, 0., 0.))
        } else {
            (Vec4::ZERO, Vec4::ZERO)
        };
    }
    write_veil_shading(
        shading,
        materials.as_deref(),
        buffers.as_deref_mut(),
        &mut written,
    );
}

/// Writes `shading` in the buffer of the chunk materials, when it changes.
fn write_veil_shading(
    shading: VeilShading,
    materials: Option<&MaterialResource>,
    buffers: Option<&mut Assets<ShaderBuffer>>,
    written: &mut Option<VeilShading>,
) {
    if *written == Some(shading) {
        return;
    }
    let buffer = materials
        .zip(buffers)
        .and_then(|(materials, buffers)| buffers.get_mut(&materials.veil_shading));
    if let Some(mut buffer) = buffer {
        // The same size: the buffer on the GPU is written in place, and stays bound
        buffer.set_data(shading);
        *written = Some(shading);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use bevy::state::app::StatesPlugin;

    const VEIL: Veil = Veil {
        top: -40,
        bottom: -90,
        flock: 0,
    };

    /// A well of 4 by 4 cells from `(-16, 8)`, the cells `(1, 2)` and `(3, 0)` lowered to -200
    /// and `(0, 0)` to -60 (over the bottom), with `veil`.
    fn well(veil: Option<Veil>) -> SkyWell {
        let mut surfaces = vec![SkyWell::KEEP; 16];
        surfaces[4 + 2] = -200;
        surfaces[3 * 4] = -200;
        surfaces[0] = -60;
        SkyWell {
            zones: Vec::new(),
            min: IVec2::new(-16, 8),
            size: IVec2::splat(4),
            surfaces,
            veil,
        }
    }

    /// A well of 16 by 3 cells from `(-16, 8)`, the cell `(1, 1)` lowered to -200 and `(2, 1)`
    /// to -60 (over the bottom), the cell `(12, 1)` a spire up to 30, with `VEIL`.
    fn long_well() -> SkyWell {
        let mut surfaces = vec![SkyWell::KEEP; 16 * 3];
        surfaces[3 + 1] = -200;
        surfaces[2 * 3 + 1] = -60;
        surfaces[12 * 3 + 1] = 30;
        SkyWell {
            zones: Vec::new(),
            min: IVec2::new(-16, 8),
            size: IVec2::new(16, 3),
            surfaces,
            veil: Some(VEIL),
        }
    }

    /// The cells of `long_well` its sea covers: those within `SPREAD` (6) cells of `(1, 1)`,
    /// up to `(7, 1)` on its row and `(6, 0)` and `(6, 2)` on the others.
    fn long_well_covers(cell: IVec2) -> bool {
        (0..3).contains(&cell.y) && cell.x >= 0 && cell.x <= if cell.y == 1 { 7 } else { 6 }
    }

    /// The cells of `long_well` its sea reaches, thinning out: those less than `SPREAD` and
    /// `EDGE` (9) cells from `(1, 1)`.
    fn long_well_reaches(cell: IVec2) -> bool {
        (0..3).contains(&cell.y) && cell.x >= 0 && cell.x <= 9
    }

    /// The amounts of the sea over every cell found by rows (`sea_amounts`) are those found
    /// cell by cell (`sea_amount`), to the bit: on the wells of the tests, and on a well with
    /// lowered cells scattered over it, near its edges too.
    #[test]
    fn the_amounts_of_the_sea_by_rows_are_those_cell_by_cell() {
        let mut scattered = SkyWell {
            zones: Vec::new(),
            min: IVec2::new(40, -24),
            size: IVec2::new(37, 29),
            surfaces: vec![SkyWell::KEEP; 37 * 29],
            veil: Some(VEIL),
        };
        let mut seed = 7u64;
        for surface in &mut scattered.surfaces {
            seed = shared::world::splitmix64(seed);
            *surface = match seed % 23 {
                0 => -200,
                1 => -60,
                2 => 30,
                _ => SkyWell::KEEP,
            };
        }
        for well in [well(Some(VEIL)), long_well(), scattered] {
            let veil = well.veil.unwrap();
            let amounts = sea_amounts(&well, &veil);
            assert_eq!(amounts.len(), (well.size.x * well.size.y) as usize);
            for cz in 0..well.size.y {
                for cx in 0..well.size.x {
                    let cell = IVec2::new(cx, cz);
                    let amount = amounts[(cz * well.size.x + cx) as usize];
                    assert_eq!(
                        amount.to_bits(),
                        sea_amount(&well, &veil, cell).to_bits(),
                        "{cell}"
                    );
                }
            }
        }
    }

    /// The texel of the field of `long_well` in the middle of the cell `cell`.
    fn texel(data: &[u8], texels: UVec2, cell: IVec2) -> [u8; 4] {
        let per_cell = (SKY_WELL_STEP / FIELD_TEXEL) as u32;
        let (x, z) = (
            cell.x as u32 * per_cell + per_cell / 2,
            cell.y as u32 * per_cell + per_cell / 2,
        );
        let i = ((z * texels.x + x) * 4) as usize;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    }

    #[test]
    fn the_field_holds_the_sea_the_distance_to_the_rock_and_its_height() {
        let well = long_well();
        let (data, texels, place) = sea_field(&well, &VEIL);
        assert_eq!(texels, UVec2::new(16 * 4, 3 * 4));
        assert_eq!(data.len(), (texels.x * texels.y * 4) as usize);
        // the sea over the covered cells, thinning out past them, none farther
        for cx in 0..16 {
            for cz in 0..3 {
                let cell = IVec2::new(cx, cz);
                let [sea, ..] = texel(&data, texels, cell);
                // the middle of a cell is between two texels: within one step of the cell's own
                if long_well_covers(cell) && long_well_covers(cell + IVec2::X) {
                    assert!(sea > 200, "{cell}: {sea}");
                } else if !long_well_reaches(cell) && !long_well_reaches(cell - IVec2::X) {
                    assert!(sea < 55, "{cell}: {sea}");
                }
            }
        }
        let thinning = |x: i32| texel(&data, texels, IVec2::new(x, 1))[0];
        assert!(
            thinning(7) > thinning(8) && thinning(8) > thinning(9) && thinning(9) > thinning(10)
        );
        assert!((60..200).contains(&thinning(8)), "{}", thinning(8));
        // the rock: the cells left to the engine, the spire, and not the cells under the top
        let distance = |cell: IVec2| f32::from(texel(&data, texels, cell)[1]) / 255. * FARTHEST;
        assert!(
            distance(IVec2::new(12, 1)) < 3.,
            "{}",
            distance(IVec2::new(12, 1))
        );
        assert!(distance(IVec2::new(0, 0)) < 3.);
        // (1, 1) is lowered, the cells over and under it are the engine's: rock 4 blocks from
        // its middle
        assert!(
            (3.5..=4.5).contains(&distance(IVec2::new(1, 1))),
            "{}",
            distance(IVec2::new(1, 1))
        );
        // the height of the rock from the bottom: the spire, the lowered cell at the bottom
        let height =
            |cell: IVec2| i32::from(texel(&data, texels, cell)[2]) + i32::from(VEIL.bottom);
        assert!(
            (height(IVec2::new(12, 1)) - 30).abs() <= 25,
            "{}",
            height(IVec2::new(12, 1))
        );
        // (the texel in the middle of a cell takes an eighth of its neighbours')
        assert!(height(IVec2::new(1, 1)) < i32::from(VEIL.bottom) + 25);
        // the engine's cells are at the rim: of the pack's surfaces over the veil, the spire
        assert_eq!(height(IVec2::new(15, 0)), 30);
        // the sea turns around the lowered cell, of the area of one cell
        assert_eq!(place.centre, Vec2::new(-16. + 8. + 4., 8. + 8. + 4.));
        assert!((place.radius - (64. / std::f32::consts::PI).sqrt()).abs() < 1e-4);
        assert_eq!((place.top, place.bottom), (-40., -90.));
        assert_eq!(
            (place.min, place.size),
            (Vec2::new(-16., 8.), Vec2::new(128., 24.))
        );
    }

    #[test]
    fn the_distance_to_the_rock_is_near_the_true_one() {
        let size = UVec2::new(40, 30);
        let rocks = [UVec2::new(3, 4), UVec2::new(30, 25), UVec2::new(20, 2)];
        let distances = rock_distances(size, |x, z| rocks.contains(&UVec2::new(x, z)));
        for z in 0..size.y {
            for x in 0..size.x {
                let truth = rocks
                    .iter()
                    .map(|rock| rock.as_vec2().distance(Vec2::new(x as f32, z as f32)))
                    .fold(f32::MAX, f32::min);
                let found = distances[(z * size.x + x) as usize];
                assert!(
                    found >= truth - 1e-3 && found <= truth * 1.09 + 1e-3,
                    "{x} {z}: {found} {truth}"
                );
            }
        }
        // without rock, all is far
        assert!(rock_distances(size, |_, _| false).iter().all(|&d| d > 1e5));
    }

    #[test]
    fn the_quality_sets_the_steps_from_the_fewest_to_the_most() {
        let steps: Vec<u32> = [
            ShaderQuality::Off,
            ShaderQuality::Low,
            ShaderQuality::Medium,
            ShaderQuality::High,
            ShaderQuality::Ultra,
        ]
        .into_iter()
        .map(|quality| veil_steps(quality).0)
        .collect();
        assert!(steps.windows(2).all(|pair| pair[0] <= pair[1]), "{steps:?}");
        assert!(!veil_steps(ShaderQuality::Low).3 && veil_steps(ShaderQuality::Ultra).3);
    }

    #[test]
    fn the_light_comes_from_the_sun_by_day_and_the_moon_by_night() {
        use shared::{DAY_DURATION_IN_TICKS, MIDNIGHT_IN_DAY, NOON_IN_DAY};
        let clear = Overcast::default();
        let (light, sun, ..) = sea_light(NOON_IN_DAY, clear, None);
        // the sun's path leans: it is 60° high at noon
        assert!(light.y > 0.85 && light.w > 0.9, "{light}");
        assert!(sun.w < 0.01);
        // a white sun at noon
        assert!(sun.x > 1. && sun.z / sun.x > 0.85, "{sun}");
        // a warm one low in the sky
        let evening = NOON_IN_DAY + DAY_DURATION_IN_TICKS * 5 / 24;
        let (light, low, ..) = sea_light(evening, clear, None);
        assert!(light.y > 0.05 && light.y < 0.4, "{light}");
        assert!(low.z / low.x < 0.4, "{low}");
        let (light, sun, ..) = sea_light(DAY_DURATION_IN_TICKS + MIDNIGHT_IN_DAY, clear, None);
        assert!(light.y > 0.5, "the moon is up: {light}");
        assert!(sun.w > 0.99);
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<VeilDraw>()
            .insert_state(GameState::Game)
            .insert_resource(ClientTime(0))
            .add_systems(
                Update,
                (veil_sea_system, veil_uniforms_system)
                    .chain()
                    .run_if(in_state(GameState::Game)),
            );
        app
    }

    fn seas(app: &App) -> Vec<(Handle<Image>, VeilParams)> {
        app.world().resource::<VeilDraw>().seas.clone()
    }

    #[test]
    fn no_veil_draws_no_sea() {
        let mut app = app();
        app.update();
        assert!(seas(&app).is_empty());
        app.insert_resource(WorldSkyWells(Arc::from(vec![well(None)])));
        app.update();
        app.update();
        assert!(seas(&app).is_empty());
    }

    #[test]
    fn a_veil_draws_a_sea_built_again_when_the_wells_change_and_gone_with_the_veil() {
        let mut app = app();
        app.insert_resource(WorldSkyWells(Arc::from(vec![well(Some(VEIL))])));
        app.update();
        let first = seas(&app);
        assert_eq!(first.len(), 1);
        let draw = app.world().resource::<VeilDraw>().clone();
        let images = app.world().resource::<Assets<Image>>();
        assert!(images.contains(&draw.noise) && images.contains(&draw.cube));
        assert!(images.contains(&first[0].0));
        // where the field lies, and the steps of the quality
        let params = first[0].1;
        assert_eq!(params.area, Vec4::new(-16., 8., 32., 32.));
        assert_eq!(
            params.heights,
            Vec4::new(-40., -90., -40. + HEADROOM, FARTHEST)
        );
        assert_eq!(params.steps.x, veil_steps(ShaderQuality::Off).0);
        // kept while the wells stay
        app.update();
        assert_eq!(seas(&app)[0].0, first[0].0);
        // two veils, two seas
        app.insert_resource(WorldSkyWells(Arc::from(vec![
            well(Some(VEIL)),
            well(Some(VEIL)),
        ])));
        app.update();
        assert_eq!(seas(&app).len(), 2);
        // gone with the veil, and the first world's field again when it comes back
        app.insert_resource(WorldSkyWells(Arc::from(vec![well(None)])));
        app.update();
        assert!(seas(&app).is_empty());
        app.insert_resource(WorldSkyWells(Arc::from(vec![well(Some(VEIL))])));
        app.update();
        assert_eq!(seas(&app)[0].0, first[0].0);
    }

    /// The sea turns with the world clock: the same at the same tick for every player, a full
    /// turn every `GYRE_PERIOD` seconds.
    #[test]
    fn the_sea_turns_with_the_world_clock() {
        let mut app = app();
        app.insert_resource(WorldSkyWells(Arc::from(vec![well(Some(VEIL))])));
        let at = |app: &mut App, tick: u64| {
            app.insert_resource(ClientTime(tick));
            app.update();
            seas(app)[0].1
        };
        let quarter = (GYRE_PERIOD / 4.) as u64 * TICKS_PER_SECOND;
        let start = at(&mut app, 0);
        let later = at(&mut app, quarter);
        assert!(
            (later.gyre.w - std::f32::consts::FRAC_PI_2).abs() < 0.05,
            "{}",
            later.gyre.w
        );
        assert!(start.gyre.w < 0.01);
        // the same tick, the same sea, but for the part of a tick the frame is into
        assert!(at(&mut app, quarter).flow.abs_diff_eq(later.flow, 0.01));
        // the cycle of the heads wraps around in `FLOW_CYCLE` seconds
        let cycle = FLOW_CYCLE as u64 * TICKS_PER_SECOND;
        assert!((at(&mut app, cycle + cycle / 4).flow.x - 0.25).abs() < 0.01);
    }

    /// With the physical sky, the tops are as bright as the sky clouds, brightened once.
    #[test]
    fn the_sea_is_as_bright_as_the_sky_clouds_with_the_physical_sky() {
        use crate::world::shaders::cloud_brightness;
        let mut app = app();
        app.insert_resource(WorldSkyWells(Arc::from(vec![well(Some(VEIL))])));
        app.update();
        let plain = seas(&app)[0].1.sun.truncate();
        app.insert_resource(GraphicsSettings::default());
        app.update();
        let brightness = cloud_brightness(Some(&GraphicsSettings::default()));
        assert!(brightness > 1.);
        let sun = seas(&app)[0].1.sun.truncate();
        assert!(sun.abs_diff_eq(plain * brightness, 1e-4), "{sun} {plain}");
    }

    #[test]
    fn the_light_under_a_sea_follows_the_quality_and_the_shadows() {
        assert_eq!(veil_light_steps(ShaderQuality::Off, true), (false, 0));
        assert_eq!(veil_light_steps(ShaderQuality::Low, true), (true, 0));
        let (shaded, rays) = veil_light_steps(ShaderQuality::High, true);
        assert!(shaded && rays > 0);
        assert!(veil_light_steps(ShaderQuality::Ultra, true).1 >= rays);
        assert_eq!(veil_light_steps(ShaderQuality::Ultra, false), (false, 0));
    }

    #[test]
    fn the_light_under_a_sea_is_warm_by_day_and_grey_under_the_overcast() {
        use shared::{DAY_DURATION_IN_TICKS, NOON_IN_DAY};
        let luma = |c: Vec3| c.dot(Vec3::new(0.2126, 0.7152, 0.0722));
        let clear = Overcast::default();
        let tint = |tick: u64, overcast: Overcast| {
            under_tint(sea_light(tick, overcast, None).1.truncate(), overcast)
        };
        let noon = tint(NOON_IN_DAY, clear);
        assert!((luma(noon) - 1.).abs() < 1e-4, "{noon}");
        // warm, never the blue of the sky
        assert!(noon.x > noon.y && noon.y > noon.z, "{noon}");
        // warmer in the evening
        let evening = tint(NOON_IN_DAY + DAY_DURATION_IN_TICKS * 5 / 24, clear);
        assert!(evening.x / evening.z > noon.x / noon.z, "{evening} {noon}");
        let overcast = Overcast {
            level: 1.,
            ..Overcast::default()
        };
        assert!(tint(NOON_IN_DAY, overcast).abs_diff_eq(Vec3::ONE, 1e-4));
        // no sun nor moon: the warm light, still of a luminance of 1
        assert!((luma(under_tint(Vec3::ZERO, clear)) - 1.).abs() < 1e-4);
    }

    #[test]
    fn the_patches_of_light_show_by_day_only() {
        use shared::{DAY_DURATION_IN_TICKS, MIDNIGHT_IN_DAY, NOON_IN_DAY};
        let clear = Overcast::default();
        assert!(sun_patches(NOON_IN_DAY, clear) > 0.99);
        assert_eq!(
            sun_patches(DAY_DURATION_IN_TICKS + MIDNIGHT_IN_DAY, clear),
            0.
        );
        let overcast = Overcast {
            level: 1.,
            ..Overcast::default()
        };
        assert_eq!(sun_patches(NOON_IN_DAY, overcast), 0.);
    }

    /// The clouds part around the player's camera wherever it moves, and not around a portal's;
    /// without a camera, nowhere.
    #[test]
    fn the_clouds_part_around_the_player_s_camera() {
        let mut app = app();
        app.insert_resource(WorldSkyWells(Arc::from(vec![well(Some(VEIL))])));
        app.update();
        assert_eq!(seas(&app)[0].1.bubble.w, 0.);
        app.world_mut().spawn((
            Camera3d::default(),
            PortalCamera {
                owner: 1,
                color: shared::world::PortalColor::Blue,
                level: 1,
            },
            DistanceFog::default(),
            GlobalTransform::from_translation(Vec3::new(50., 0., 50.)),
        ));
        let camera = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                DistanceFog::default(),
                GlobalTransform::from_translation(Vec3::new(3., -45., 7.)),
            ))
            .id();
        app.update();
        assert_eq!(seas(&app)[0].1.bubble, Vec4::new(3., -45., 7., 1.));
        *app.world_mut().get_mut::<GlobalTransform>(camera).unwrap() =
            GlobalTransform::from_translation(Vec3::new(4., -60., 7.));
        app.update();
        assert_eq!(seas(&app)[0].1.bubble, Vec4::new(4., -60., 7., 1.));
    }

    /// The sea whose field holds the camera gets the shade map with the shaders on, and the
    /// chunks are told how it shades them; with the shaders off, nothing is shaded.
    #[test]
    fn the_sea_around_the_camera_shades_the_chunks_with_the_shaders_on() {
        let mut app = app();
        app.init_asset::<ShaderBuffer>();
        let world = app.world_mut();
        let veil_shading = world
            .resource_mut::<Assets<ShaderBuffer>>()
            .add(new_veil_shading_buffer());
        let veil_shade_map = world.resource_mut::<Assets<Image>>().add(new_shade_map());
        world.insert_resource(MaterialResource {
            veil_shading: veil_shading.clone(),
            veil_shade_map: veil_shade_map.clone(),
            ..default()
        });
        world.insert_resource(GraphicsSettings {
            shaders: ShaderQuality::High,
            ..default()
        });
        world.insert_resource(WorldSkyWells(Arc::from(vec![well(Some(VEIL))])));
        world.spawn((
            Camera3d::default(),
            DistanceFog::default(),
            GlobalTransform::from_translation(Vec3::new(0., -120., 24.)),
        ));
        app.update();
        let shading = |app: &App| {
            let buffers = app.world().resource::<Assets<ShaderBuffer>>();
            let data = buffers.get(&veil_shading).unwrap().data.clone().unwrap();
            data.iter().any(|&byte| byte != 0)
        };
        let draw = app.world().resource::<VeilDraw>().clone();
        assert_eq!(draw.shaded, Some(0));
        assert_eq!(draw.shade_map, veil_shade_map);
        let params = draw.seas[0].1;
        assert!(params.shade.y > params.shade.x && params.rays.x > 0.);
        assert!(shading(&app), "the chunks are told");
        app.insert_resource(GraphicsSettings {
            shaders: ShaderQuality::Off,
            ..default()
        });
        app.update();
        let draw = app.world().resource::<VeilDraw>().clone();
        assert_eq!(draw.shaded, None);
        assert_eq!(draw.seas[0].1.shade, Vec4::ZERO);
        assert!(!shading(&app), "nothing is shaded");
    }
}
