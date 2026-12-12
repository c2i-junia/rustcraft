//! The ground of the balls of the solar system, baked once on a worker into cube maps: its
//! colour, how much it shines, and its height, with their mips, so that a ball costs a few reads
//! of a texture however large it is seen, and does not shimmer seen small.
//!
//! The Earth's is the world itself (`EarthLand`): the land wrapped from where one left, column
//! for column (`Solar::column_under`). A planet's (`PlanetGround`) is drawn from the map colours
//! of its blocks, in the kind of relief its pack says.

use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use shared::world::solar::{sky_axis, Planet, Solar, Terrain};
use shared::world::SEA_LEVEL;

use crate::ui::hud::minimap::colors::MinimapColors;
use crate::world::celestial::smoothstep;
use crate::world::lighting::TerrainSurfaces;
use crate::world::vault_look::far_bodies::{draw, value_noise};
use crate::world::vault_look::globe::paint;

/// A point of the ground of a ball.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ground {
    /// Its colour, linear.
    pub color: Vec3,
    /// How much it shines, as the sea does, from 0 to 1.
    pub shine: f32,
    /// Its height over the ball, in blocks.
    pub height: f32,
}

impl Ground {
    fn mean(four: [Ground; 4]) -> Ground {
        let sum = |value: fn(&Ground) -> f32| four.iter().map(value).sum::<f32>() / 4.;
        Ground {
            color: four.iter().map(|ground| ground.color).sum::<Vec3>() / 4.,
            shine: sum(|ground| ground.shine),
            height: sum(|ground| ground.height),
        }
    }
}

/// The ground of a ball by the way from its middle (a unit, in the axes of space).
pub trait GroundOf {
    fn at(&self, way: Vec3) -> Ground;
}

/// The cube maps of a ball: its colour with how much it shines in alpha, and its height.
pub struct BallMaps {
    pub surface: Image,
    pub height: Image,
    /// What they were made from, each face row by row.
    pub ground: Arc<Vec<Ground>>,
}

/// How many texels the maps of `side` texels a side have, and the way of the one at `index`.
pub fn texels(side: usize) -> usize {
    6 * side * side
}

pub fn texel_way(side: usize, index: usize) -> Vec3 {
    let across = |at: usize| (at as f32 + 0.5) / side as f32 * 2. - 1.;
    let (x, y) = (index % side, index / side % side);
    face_way(index / (side * side), across(x), across(y))
}

/// The way from the middle of a cube map to the point `(u, v)` of its face `face`, each from -1
/// to 1, `v` down, as the GPU reads it.
pub fn face_way(face: usize, u: f32, v: f32) -> Vec3 {
    let way = match face {
        0 => Vec3::new(1., -v, -u),
        1 => Vec3::new(-1., -v, u),
        2 => Vec3::new(u, 1., v),
        3 => Vec3::new(u, -1., -v),
        4 => Vec3::new(u, -v, 1.),
        _ => Vec3::new(-u, -v, -1.),
    };
    way.normalize()
}

/// The bits of `x` as a half float, the smallest flushed to 0.
fn half(x: f32) -> u16 {
    let bits = x.to_bits();
    let sign = (bits >> 16 & 0x8000) as u16;
    let exponent = (bits >> 23 & 0xFF) as i32 - 112;
    if exponent <= 0 {
        return sign;
    }
    sign | (exponent.min(30) as u16) << 10 | (bits >> 13 & 0x3FF) as u16
}

fn cube_image(side: usize, mips: u32, format: TextureFormat, data: Vec<u8>) -> Image {
    // (`Image::new` wants the data of the first mip alone)
    let mut image = Image::default();
    image.texture_descriptor.size = Extent3d {
        width: side as u32,
        height: side as u32,
        depth_or_array_layers: 6,
    };
    image.texture_descriptor.dimension = TextureDimension::D2;
    image.texture_descriptor.format = format;
    image.texture_descriptor.mip_level_count = mips;
    image.data = Some(data);
    image.asset_usage = RenderAssetUsages::RENDER_WORLD;
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// Every mip of a face of `side` texels a side, the largest first.
fn mips_of(mut level: Vec<Ground>, mut side: usize) -> Vec<Vec<Ground>> {
    let mut mips = Vec::new();
    while side > 1 {
        let half = side / 2;
        let next = (0..half * half).map(|at| {
            let (x, y) = (at % half * 2, at / half * 2);
            let texel = |dx: usize, dy: usize| level[(y + dy) * side + x + dx];
            Ground::mean([texel(0, 0), texel(1, 0), texel(0, 1), texel(1, 1)])
        });
        let next = next.collect();
        mips.push(std::mem::replace(&mut level, next));
        side = half;
    }
    mips.push(level);
    mips
}

/// Bakes `ground` into maps of `side` texels a side, a power of two. It lets what waits for its
/// thread go first after each row of texels: the chunks are meshed there too.
pub async fn bake(side: usize, ground: impl GroundOf) -> BallMaps {
    let mut painted = Vec::with_capacity(texels(side));
    for index in 0..texels(side) {
        if index % side == 0 {
            bevy::tasks::futures_lite::future::yield_now().await;
        }
        painted.push(ground.at(texel_way(side, index)));
    }
    maps_of(side, painted)
}

/// The maps of `ground` with what the player saw of it since, each at the index of its texel.
pub async fn bake_seen(
    side: usize,
    ground: Arc<Vec<Ground>>,
    seen: Vec<(u32, Ground)>,
) -> BallMaps {
    let mut ground = ground.to_vec();
    for (index, texel) in seen {
        ground[index as usize] = texel;
    }
    maps_of(side, ground)
}

/// A ball all of sea: the Earth from space until it is painted.
pub fn sea() -> BallMaps {
    let (_, color) = paint(SEA_LEVEL - 40, [0; 3], false);
    let sea = Ground {
        color: color * SEA,
        shine: 1.,
        height: 0.,
    };
    maps_of(1, vec![sea; texels(1)])
}

fn maps_of(side: usize, ground: Vec<Ground>) -> BallMaps {
    let (mut surface, mut height) = (Vec::new(), Vec::new());
    let mut mip_count = 1;
    for face in ground.chunks(side * side) {
        let mips = mips_of(face.to_vec(), side);
        mip_count = mips.len() as u32;
        for ground in mips.iter().flatten() {
            let color = Color::linear_rgb(ground.color.x, ground.color.y, ground.color.z);
            let [r, g, b, _] = color.to_srgba().to_u8_array();
            surface.extend([r, g, b, (ground.shine * 255.) as u8]);
            height.extend(half(ground.height).to_le_bytes());
        }
    }
    BallMaps {
        surface: cube_image(side, mip_count, TextureFormat::Rgba8UnormSrgb, surface),
        height: cube_image(side, mip_count, TextureFormat::R16Float, height),
        ground: Arc::new(ground),
    }
}

/// `color`, sRGB, linear.
pub fn linear(color: [u8; 3]) -> Vec3 {
    let color = Color::srgb_u8(color[0], color[1], color[2]).to_linear();
    Vec3::new(color.red, color.green, color.blue)
}

/// A noise of `octaves` octaves over the ways, the widest `scale` to the radius, from about -1
/// to 1.
fn fbm(seed: u64, way: Vec3, scale: f32, octaves: u32) -> f32 {
    let (mut sum, mut weight, mut at) = (0., 0.5, scale);
    for octave in 0..octaves {
        sum += weight * value_noise(seed.wrapping_add(u64::from(octave)), way, at);
        weight *= 0.5;
        at *= 2.07;
    }
    sum
}

/// How far from the top of the ball (where one left) the land is the world's own, as an angle:
/// wrapped farther, it would be drawn together into a point at the other end.
const OWN_LAND: f32 = 1.95;
/// Where in the world the land of the far side is taken, from the anchor: land of the same seed,
/// wrapped from the other end.
const FAR_LAND: Vec2 = Vec2::new(24_576., -12_288.);
/// The snow at the two ends of the axis the sun goes around, by the cosine from it: little on the
/// side one left from, whose land has none, more on the far one.
const CAPS: [f32; 2] = [0.975, 0.91];

/// The Earth as a ball: the world's ground, wrapped from an anchor.
pub struct EarthLand {
    pub surfaces: Arc<TerrainSurfaces>,
    pub solar: Arc<Solar>,
    pub anchor: IVec2,
}

/// How high the ground of the Earth stands on its ball, against the world's: as it is, its
/// mountains would be spikes on so small a ball.
const RELIEF: f32 = 0.3;

/// How bright its sea is from space, against the globe's.
const SEA: f32 = 0.7;

/// `color`, one of the minimap's, as the ground has it seen from space: softer.
fn from_space(color: Vec3) -> Vec3 {
    let grey = Vec3::splat(color.dot(Vec3::new(0.21, 0.72, 0.07)));
    color.lerp(grey, 0.4) * 0.5
}

impl EarthLand {
    /// The column of the world painted toward `way`.
    fn column(&self, way: Vec3) -> IVec2 {
        let shore = OWN_LAND + 0.18 * fbm(11, way, 3., 3);
        let column = if way.y.clamp(-1., 1.).acos() < shore {
            self.solar.column_under(way, self.anchor)
        } else {
            let behind = Vec3::new(way.x, -way.y, way.z);
            self.solar.column_under(behind, self.anchor) + FAR_LAND
        };
        column.round().as_ivec2()
    }
}

impl GroundOf for EarthLand {
    fn at(&self, way: Vec3) -> Ground {
        let column = self.column(way);
        let (surface, biome, in_well) = self.surfaces.column(column.x, column.y);
        let look = &self.surfaces.noises.biomes().get(biome).look;
        let (y, color) = paint(surface, look.map_colour, in_well);
        let sea = surface < SEA_LEVEL && !in_well;
        let mottled = 1. + 0.5 * fbm(7, way, 60., 3);
        let ground = Ground {
            color: if sea {
                color * SEA
            } else {
                from_space(color) * mottled
            },
            shine: if sea { 1. } else { 0. },
            height: y - SEA_LEVEL as f32,
        };
        let along = way.dot(sky_axis());
        let cap = CAPS[usize::from(along < 0.)];
        let snow = smoothstep(cap, cap + 0.02, along.abs() + 0.03 * fbm(5, way, 9., 4));
        Ground {
            color: ground.color.lerp(Vec3::new(0.52, 0.57, 0.62), snow),
            shine: ground.shine * (1. - snow),
            height: ground.height.max(0.) * RELIEF + 2. * snow,
        }
    }
}

/// The clouds over the Earth: how thick they are toward each way, in `color`.
pub struct Clouds;

impl GroundOf for Clouds {
    fn at(&self, way: Vec3) -> Ground {
        // streaks and swirls: the noise read where others bend it, wide then fine, each by too
        // little to fold it, which would draw it out in straight bands
        let bend = |seed, at: Vec3, size| {
            Vec3::new(
                fbm(seed, at, size, 2),
                fbm(seed + 1, at, size, 2),
                fbm(seed + 2, at, size, 2),
            )
        };
        let bent = way + 0.2 * bend(71, way, 2.3);
        let bent = bent + 0.07 * bend(74, bent, 6.);
        let wide = fbm(81, bent, 2.6, 6);
        let fine = fbm(91, bent * Vec3::new(1., 1.6, 1.), 9., 4);
        let cover = smoothstep(0.02, 0.42, wide + 0.35 * fine);
        Ground {
            color: Vec3::splat(cover),
            ..default()
        }
    }
}

/// A bowl of a planet with craters, or the middle of a plate of one with cracks.
struct Spot {
    way: Vec3,
    /// Its radius, as an angle.
    radius: f32,
    draw: f32,
}

fn spots(seed: u64, count: u64, radius: impl Fn(f32) -> f32) -> Vec<Spot> {
    let spot = |index: u64| {
        let next = |k: u64| draw(seed, index * 4 + k);
        let up = next(0) * 2. - 1.;
        let aside = (1. - up * up).sqrt();
        let (sin, cos) = (next(1) * std::f32::consts::TAU).sin_cos();
        Spot {
            way: Vec3::new(aside * cos, up, aside * sin),
            radius: radius(next(2)),
            draw: next(3),
        }
    };
    (0..count).map(spot).collect()
}

/// The ground of a planet from afar: the colours of its blocks, and a relief of its kind.
pub struct PlanetGround {
    seed: u64,
    radius: f32,
    terrain: Terrain,
    ground: Vec3,
    patches: Vec3,
    poles: Vec3,
    spots: Vec<Spot>,
}

impl PlanetGround {
    pub fn new(planet: &Planet, colours: &MinimapColors) -> Self {
        let body = planet.body;
        let c = body.centre;
        let seed = shared::world::splitmix64(
            (c.x as u32 as u64) ^ (c.y as u32 as u64) << 21 ^ (c.z as u32 as u64) << 42,
        );
        let blocks = move |blocks: f32| blocks / body.half;
        // as many to a square of the ground on a large planet as on a small one
        let many = |for_200: f32| (for_200 * (body.half / 200.).powi(2)) as u64;
        let mut spots = match planet.terrain {
            // the smaller far more often
            Terrain::Craters => spots(seed, many(260.), |t| blocks(4. + 42. * t.powi(5))),
            Terrain::Dunes => Vec::new(),
            Terrain::Cracks => spots(seed, many(160.), |_| 0.),
        };
        // the smaller, younger, cut the larger
        spots.sort_by(|a, b| b.radius.total_cmp(&a.radius));
        Self {
            seed,
            radius: body.half,
            terrain: planet.terrain,
            ground: linear(colours.get(planet.ground)),
            patches: linear(colours.get(planet.patches)),
            poles: linear(colours.get(planet.poles)),
            spots,
        }
    }

    /// A noise over the ground, its widest bumps `blocks` apart.
    fn noise(&self, salt: u64, way: Vec3, blocks: f32, octaves: u32) -> f32 {
        fbm(self.seed ^ salt, way, self.radius / blocks, octaves)
    }

    fn craters(&self, way: Vec3) -> Ground {
        let low = self.noise(1, way, 130., 4);
        let sea = smoothstep(0.12, 0.2, low);
        let mut color = self.ground.lerp(self.patches, 0.75 * sea);
        let mut height = -3. * sea;
        for crater in &self.spots {
            let apart = way.dot(crater.way);
            if apart < (crater.radius * 2.6).cos() {
                continue;
            }
            let t = apart.min(1.).acos() / crater.radius;
            let size = crater.radius * self.radius;
            let (depth, rim) = (0.22 * size + 1., 0.05 * size + 0.6);
            let floor = height;
            if t < 1. {
                height = floor - depth + (depth + rim) * t * t;
                color *= 0.8 + 0.2 * t * t;
            } else if t < 1.5 {
                let up = (1.5 - t) / 0.5;
                height = height.max(floor + rim * up * up);
                color *= 1. + 0.14 * up;
            }
            // the rays the youngest threw around them
            if crater.draw > 0.86 && size > 9. {
                let ray = self.noise(2, way + crater.way, 5., 2).max(0.);
                color *= 1. + 0.5 * ray * (1. - t / 2.6).max(0.);
            }
        }
        Ground {
            color,
            shine: 0.,
            height,
        }
    }

    fn dunes(&self, way: Vec3) -> Ground {
        let on = way * self.radius;
        let high = self.noise(1, way, 74., 4);
        let mesa = 9. * smoothstep(0.16, 0.2, high) + 9. * smoothstep(0.3, 0.34, high);
        let bend = self.noise(2, way, 95., 3).abs();
        let dug = (1. - smoothstep(0.022, 0.06, bend)) * (1. - smoothstep(0.02, 0.14, high));
        let bent = self.noise(3, way, 40., 2) * 18.;
        let swept = Vec3::new((on.x + bent) / 14., on.y / 48., on.z / 48.);
        let crest = 1. - value_noise(self.seed ^ 4, swept, 1.).abs();
        let dunes = 4.5 * crest.powi(3) * (1. - dug) * (1. - smoothstep(0.1, 0.16, high));
        let cliff = (4. * (mesa / 18. % 0.5) * (1. - mesa / 18. % 0.5)).clamp(0., 1.);
        let rock = (0.85 * dug + 0.5 * smoothstep(0.14, 0.2, high) + 0.4 * cliff).min(1.);
        let wide = 1. + 0.22 * self.noise(5, way, 160., 3);
        let mut color = self.ground.lerp(self.patches, rock) * wide * (0.92 + 0.1 * crest);
        let mut height = mesa + dunes - 15. * dug;
        let snow = smoothstep(0.885, 0.91, way.y.abs() + 0.06 * self.noise(6, way, 22., 3));
        color = color.lerp(self.poles, snow);
        height += 1.5 * snow;
        Ground {
            color,
            shine: 0.12 * snow,
            height,
        }
    }

    fn cracks(&self, way: Vec3) -> Ground {
        // the two nearest plates: their middles as far at the crack between them
        let frayed = way + 0.035 * Vec3::splat(self.noise(1, way, 24., 3));
        let frayed = frayed.normalize();
        let (mut first, mut second, mut plate) = (f32::MAX, f32::MAX, 0.);
        for spot in &self.spots {
            let far = frayed.distance_squared(spot.way);
            if far < first {
                (second, first, plate) = (first, far, spot.draw);
            } else if far < second {
                second = far;
            }
        }
        let gap = (second.sqrt() - first.sqrt()) * self.radius;
        let crack = 1. - smoothstep(2., 6.5, gap);
        let bare = smoothstep(0.02, 0.2, self.noise(2, way, 70., 4) + 0.35 * (plate - 0.6));
        let ice = (bare * 0.75 + crack).min(1.);
        let deep = 1. - 0.6 * crack;
        let polar = smoothstep(0.86, 0.93, way.y.abs() + 0.08 * self.noise(3, way, 30., 3));
        let color = self
            .ground
            .lerp(self.patches, ice)
            .lerp(self.poles, polar * 0.6)
            * deep;
        Ground {
            color: color * (0.93 + 0.14 * plate),
            shine: 0.35 * ice * (1. - crack),
            height: 7. * (plate - 0.5) * (1. - crack) - 15. * crack,
        }
    }
}

impl GroundOf for PlanetGround {
    fn at(&self, way: Vec3) -> Ground {
        let ground = match self.terrain {
            Terrain::Craters => self.craters(way),
            Terrain::Dunes => self.dunes(way),
            Terrain::Cracks => self.cracks(way),
        };
        let grain = 1. + 0.12 * self.noise(9, way, 7., 2);
        Ground {
            color: (ground.color * grain).clamp(Vec3::ZERO, Vec3::ONE),
            ..ground
        }
    }
}
