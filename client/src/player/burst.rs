//! A player who dies bursts where it died (`ServerToClientMessage::PlayerSlain`), rather than
//! vanishing: a white flash, then its body in a shower of little cubes of the colours of its own
//! skin, thrown out and up, which bounce on the ground, tumble and shrink away within a second,
//! with a few sparkles and a pop. Nothing red, nothing left behind. Its model is hidden while it
//! is dead (`model::hide_bodies`).
//!
//! The server tells it, wherever the player comes back, so that every client and the replays of
//! the messages draw it alike.

use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use rand::Rng;
use shared::messages::PlayerSlain;
use shared::players::Player;

use super::hand::SkinMaterial;
use super::model::{face_rects, BodyPart, MODEL_PIXELS, SKIN_SIZE};
use crate::audio::playback::PlaySound;
use crate::audio::sounds::Sound;
use crate::portal::particles::spawn_particle;
use crate::state::GameState;

/// A death the server told of.
#[derive(Message, Debug, Clone, Copy)]
pub struct PlayerSlainSeen(pub PlayerSlain);

/// How long the cubes of a burst last, in seconds: they shrink away over the last third.
pub const BURST_SECONDS: f32 = 1.1;
/// How long the flash lasts, in seconds.
pub const FLASH_SECONDS: f32 = 0.2;
/// How wide the flash grows, against the height of the player.
const FLASH_WIDTH: f32 = 1.1;
/// The pull of the cubes, in blocks/s², a little more than the players' so that they snap.
const GRAVITY: f32 = 24.0;
/// How much of its fall a cube keeps when it bounces, and of its run along the ground.
const BOUNCE: f32 = 0.35;
const SLIDE: f32 = 0.6;
/// How many cubes each part of the body bursts in, as many as its size asks for.
const CUBES_PER_PIXEL_AREA: f32 = 1.0 / 7.0;
/// How big a cube is, in pixels of the skin on the model: a block of the body.
const CUBE_PIXELS: (f32, f32) = (2.4, 4.0);
/// The speed of a cube outward and up, in blocks/s.
const OUTWARD: (f32, f32) = (1.0, 2.8);
const UPWARD: (f32, f32) = (2.5, 6.0);
/// The sparkles thrown with the cubes.
const SPARKLES: usize = 14;

/// A cube of a burst: how it flies, turns, and how long it has flown. It rests on `floor`, the
/// height of the feet the player died on.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Shard {
    pub velocity: Vec3,
    pub spin: Vec3,
    pub size: f32,
    pub floor: f32,
    pub age: f32,
}

impl Shard {
    /// Moves the cube `delta` seconds on: it falls, bounces lower off the floor and slides to
    /// rest on it. Returns its place.
    pub fn fly(&mut self, at: Vec3, delta: f32) -> Vec3 {
        self.age += delta;
        self.velocity.y -= GRAVITY * delta;
        let mut at = at + self.velocity * delta;
        let bottom = self.floor + self.size / 2.0;
        if at.y < bottom {
            at.y = bottom;
            if self.velocity.y < 0.0 {
                self.velocity.y = -self.velocity.y * BOUNCE;
                self.velocity.x *= SLIDE;
                self.velocity.z *= SLIDE;
                self.spin *= SLIDE;
                // a cube that only trembles lies still
                if self.velocity.y < 0.5 {
                    self.velocity.y = 0.0;
                }
            }
        }
        at
    }

    /// Its scale at its age: whole, then shrinking to nothing over the last third of the burst.
    pub fn scale(&self) -> f32 {
        let left = (BURST_SECONDS - self.age) / (BURST_SECONDS / 3.0);
        self.size * left.clamp(0.0, 1.0)
    }

    /// Whether it is over.
    pub fn gone(&self) -> bool {
        self.age >= BURST_SECONDS
    }
}

/// The flash of a burst, and how long it has shone.
#[derive(Component, Debug, Clone, Copy)]
pub struct Flash {
    pub width: f32,
    pub age: f32,
}

/// A cube a burst throws: where from, its speed, its turn, its size and its colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub at: Vec3,
    pub velocity: Vec3,
    pub spin: Vec3,
    pub size: f32,
    pub colour: [u8; 3],
}

/// The colours of each part of the body as `pixels` (a skin, RGBA, `SKIN_SIZE` wide) paints the
/// front of it: its second layer where it covers the first. A part of no colour (a skin cut
/// out there) takes `fallback`.
pub fn part_colours(pixels: Option<&[u8]>, fallback: [u8; 3]) -> Vec<(BodyPart, Vec<[u8; 3]>)> {
    let side = SKIN_SIZE as usize;
    let pixel = |pixels: &[u8], x: f32, y: f32| -> Option<[u8; 4]> {
        let at = (y as usize * side + x as usize) * 4;
        pixels.get(at..at + 4).map(|p| [p[0], p[1], p[2], p[3]])
    };
    BodyPart::ALL
        .into_iter()
        .map(|part| {
            let mut colours = Vec::new();
            if let Some(pixels) = pixels.filter(|pixels| pixels.len() >= side * side * 4) {
                let (first, second) = part.skin_origins();
                let front = face_rects(first, part.size())[0];
                let over = face_rects(second, part.size())[0];
                let (width, height) = (front.width() as usize, front.height() as usize);
                for dy in 0..height {
                    for dx in 0..width {
                        let (x, y) = (dx as f32, dy as f32);
                        let top = pixel(pixels, over.min.x + x, over.min.y + y);
                        let under = pixel(pixels, front.min.x + x, front.min.y + y);
                        let chosen = match (top, under) {
                            (Some(top), _) if top[3] > 127 => Some(top),
                            (_, Some(under)) if under[3] > 127 => Some(under),
                            _ => None,
                        };
                        if let Some([r, g, b, _]) = chosen {
                            colours.push([r, g, b]);
                        }
                    }
                }
            }
            if colours.is_empty() {
                colours.push(fallback);
            }
            (part, colours)
        })
        .collect()
}

/// Where the middle of `part` is on a model standing with its feet at the origin, facing -Z, in
/// pixels of the skin.
fn part_centre(part: BodyPart) -> Vec3 {
    match part {
        BodyPart::Head => Vec3::new(0.0, 28.0, 0.0),
        BodyPart::Torso => Vec3::new(0.0, 18.0, 0.0),
        BodyPart::RightArm => Vec3::new(6.0, 18.0, 0.0),
        BodyPart::LeftArm => Vec3::new(-6.0, 18.0, 0.0),
        BodyPart::RightLeg => Vec3::new(2.0, 6.0, 0.0),
        BodyPart::LeftLeg => Vec3::new(-2.0, 6.0, 0.0),
    }
}

/// The cubes the body of `slain` bursts in, each part in its own colours (`part_colours`): from
/// where the part was, out from the middle of the body and up.
pub fn pieces(
    slain: &PlayerSlain,
    colours: &[(BodyPart, Vec<[u8; 3]>)],
    rng: &mut impl Rng,
) -> Vec<Piece> {
    let height = if slain.height > 0.0 {
        slain.height
    } else {
        shared::players::PLAYER_HEIGHT
    };
    let pixel = height / MODEL_PIXELS;
    let feet = slain.at - Vec3::Y * height / 2.0;
    let turn = Quat::from_rotation_y(slain.yaw);
    let mut pieces = Vec::new();
    for (part, palette) in colours {
        let size = part.size();
        let count = ((size.x * size.y) * CUBES_PER_PIXEL_AREA).round().max(2.0) as usize;
        let centre = part_centre(*part);
        for _ in 0..count {
            let within = Vec3::new(
                rng.gen_range(-0.5..0.5) * size.x,
                rng.gen_range(-0.5..0.5) * size.y,
                rng.gen_range(-0.5..0.5) * size.z,
            );
            let at = feet + turn * ((centre + within) * pixel);
            let mut out = at - slain.at;
            out.y = 0.0;
            let out = out.try_normalize().unwrap_or_else(|| {
                let angle = rng.gen_range(0.0..std::f32::consts::TAU);
                Vec3::new(angle.cos(), 0.0, angle.sin())
            });
            let velocity = out * rng.gen_range(OUTWARD.0..OUTWARD.1)
                + Vec3::Y * rng.gen_range(UPWARD.0..UPWARD.1);
            let spin = Vec3::new(
                rng.gen_range(-1.0..1.0),
                rng.gen_range(-1.0..1.0),
                rng.gen_range(-1.0..1.0),
            ) * 12.0;
            pieces.push(Piece {
                at,
                velocity,
                spin,
                size: rng.gen_range(CUBE_PIXELS.0..CUBE_PIXELS.1) * pixel,
                colour: palette[rng.gen_range(0..palette.len())],
            });
        }
    }
    pieces
}

/// The meshes and the materials of the bursts, made the first time, a material per colour.
#[derive(Resource, Default)]
pub struct BurstLooks {
    cube: Option<Handle<Mesh>>,
    ball: Option<Handle<Mesh>>,
    sparkles: Vec<Handle<StandardMaterial>>,
    colours: HashMap<[u8; 3], Handle<StandardMaterial>>,
}

impl BurstLooks {
    fn cube(&mut self, meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        self.cube
            .get_or_insert_with(|| meshes.add(Cuboid::from_length(1.0)))
            .clone()
    }

    fn ball(&mut self, meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        self.ball
            .get_or_insert_with(|| meshes.add(Sphere::new(0.5).mesh().ico(2).unwrap()))
            .clone()
    }

    /// The material of a cube of `colour`, a little lit from within so that it reads in the
    /// dark; the colours are few, quantised a little.
    fn colour(
        &mut self,
        colour: [u8; 3],
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        let key = colour.map(|c| c & 0xF8);
        self.colours
            .entry(key)
            .or_insert_with(|| {
                let color = Color::srgb_u8(key[0], key[1], key[2]);
                materials.add(StandardMaterial {
                    base_color: color,
                    emissive: color.to_linear() * 0.35,
                    perceptual_roughness: 0.8,
                    ..default()
                })
            })
            .clone()
    }

    fn sparkles(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
    ) -> Vec<Handle<StandardMaterial>> {
        if self.sparkles.is_empty() {
            for color in [
                Color::srgb(1.0, 1.0, 1.0),
                Color::srgb(1.0, 0.86, 0.35),
                Color::srgb(0.6, 0.9, 1.0),
            ] {
                self.sparkles.push(materials.add(StandardMaterial {
                    base_color: color,
                    emissive: color.to_linear() * 4.0,
                    unlit: true,
                    ..default()
                }));
            }
        }
        self.sparkles.clone()
    }
}

/// The colour of a cube of a body whose skin is not at hand: a pale grey.
const NO_SKIN: [u8; 3] = [200, 200, 205];

/// Bursts each player the server says died: the flash, the cubes of its skin, the sparkles and
/// the pop, where it died.
#[allow(clippy::too_many_arguments)]
pub fn burst_slain_players(
    mut commands: Commands,
    mut seen: MessageReader<PlayerSlainSeen>,
    players: Query<(&Player, Option<&SkinMaterial>)>,
    images: Res<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut looks: ResMut<BurstLooks>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let mut rng = rand::thread_rng();
    for PlayerSlainSeen(slain) in seen.read() {
        let skin = players
            .iter()
            .find(|(player, _)| player.id == slain.id)
            .and_then(|(_, skin)| skin)
            .and_then(|skin| materials.get(&skin.0))
            .and_then(|material| material.base_color_texture.as_ref())
            .and_then(|texture| images.get(texture))
            .filter(|image| image.width() == SKIN_SIZE && image.height() == SKIN_SIZE)
            .and_then(|image| image.data.clone());
        let colours = part_colours(skin.as_deref(), NO_SKIN);
        let cube = looks.cube(&mut meshes);
        let floor = slain.at.y - slain.height / 2.0;
        for piece in pieces(slain, &colours, &mut rng) {
            let material = looks.colour(piece.colour, &mut materials);
            commands.spawn((
                Shard {
                    velocity: piece.velocity,
                    spin: piece.spin,
                    size: piece.size,
                    floor,
                    age: 0.0,
                },
                Mesh3d(cube.clone()),
                MeshMaterial3d(material),
                Transform::from_translation(piece.at).with_scale(Vec3::splat(piece.size)),
                NotShadowCaster,
                DespawnOnExit(GameState::Game),
            ));
        }
        // The flash, a ball of light at the chest that swells and fades
        let ball = looks.ball(&mut meshes);
        let flash = materials.add(StandardMaterial {
            base_color: Color::srgba(1.0, 1.0, 0.95, 0.9),
            emissive: LinearRgba::rgb(6.0, 6.0, 5.5),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            ..default()
        });
        let chest = slain.at + Vec3::Y * slain.height * 0.1;
        commands.spawn((
            Flash {
                width: slain.height * FLASH_WIDTH,
                age: 0.0,
            },
            Mesh3d(ball),
            MeshMaterial3d(flash),
            Transform::from_translation(chest).with_scale(Vec3::splat(0.2)),
            NotShadowCaster,
            DespawnOnExit(GameState::Game),
        ));
        let sparkles = looks.sparkles(&mut materials);
        for index in 0..SPARKLES {
            let out = Vec3::new(
                rng.gen_range(-1.0..1.0),
                rng.gen_range(-0.2..1.0),
                rng.gen_range(-1.0..1.0),
            )
            .normalize_or(Vec3::Y);
            commands.queue(spawn_particle(
                cube.clone(),
                sparkles[index % sparkles.len()].clone(),
                chest,
                rng.gen_range(0.45..0.8),
                rng.gen_range(0.05..0.09),
                out * rng.gen_range(5.0..9.0),
            ));
        }
        sounds.write(PlaySound::at(Sound::PotionShatter, slain.at));
        sounds.write(PlaySound::at(Sound::Orb, slain.at));
    }
}

/// Flies, turns and shrinks the cubes of the bursts, and swells and fades their flashes.
pub fn fly_bursts(
    mut commands: Commands,
    time: Res<Time>,
    mut shards: Query<(Entity, &mut Shard, &mut Transform), Without<Flash>>,
    mut flashes: Query<(
        Entity,
        &mut Flash,
        &mut Transform,
        &MeshMaterial3d<StandardMaterial>,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    replays: Option<Res<crate::replay::Replays>>,
) {
    // a burst in a slowed replay flies as slowly as the replay goes
    let delta = time.delta_secs().min(0.1) * crate::replay::Replays::pace(replays.as_deref());
    for (entity, mut shard, mut transform) in &mut shards {
        transform.translation = shard.fly(transform.translation, delta);
        if shard.gone() {
            commands.entity(entity).despawn();
            continue;
        }
        let turn = shard.spin * delta;
        transform.rotation = Quat::from_scaled_axis(turn) * transform.rotation;
        transform.scale = Vec3::splat(shard.scale());
    }
    for (entity, mut flash, mut transform, material) in &mut flashes {
        flash.age += delta;
        let t = flash.age / FLASH_SECONDS;
        if t >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        // quick to swell, then fading as it grows on
        transform.scale = Vec3::splat(flash.width * (1.0 - (1.0 - t).powi(3)).max(0.15));
        if let Some(mut material) = materials.get_mut(&material.0) {
            let left = (1.0 - t) * (1.0 - t);
            material.base_color = Color::srgba(1.0, 1.0, 0.95, 0.9 * left);
            material.emissive = LinearRgba::rgb(6.0, 6.0, 5.5) * left;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    fn slain() -> PlayerSlain {
        PlayerSlain {
            id: 3,
            at: Vec3::new(4.0, 70.9, -2.0),
            yaw: 0.8,
            height: shared::players::PLAYER_HEIGHT,
        }
    }

    #[test]
    fn a_body_bursts_from_within_its_box_outward_and_up_in_the_colours_of_its_skin() {
        // a skin whose every pixel is the colour of the part it lies in, its second layer bare
        let mut skin = vec![0u8; (SKIN_SIZE * SKIN_SIZE * 4) as usize];
        let painted: Vec<(BodyPart, [u8; 3])> = BodyPart::ALL
            .into_iter()
            .enumerate()
            .map(|(index, part)| (part, [40 * index as u8 + 20, 100, 200]))
            .collect();
        for (part, colour) in &painted {
            for rect in face_rects(part.skin_origins().0, part.size()) {
                for y in rect.min.y as usize..rect.max.y as usize {
                    for x in rect.min.x as usize..rect.max.x as usize {
                        let at = (y * SKIN_SIZE as usize + x) * 4;
                        skin[at..at + 4].copy_from_slice(&[colour[0], colour[1], colour[2], 255]);
                    }
                }
            }
        }
        let colours = part_colours(Some(&skin), NO_SKIN);
        for (part, palette) in &colours {
            let wanted = painted.iter().find(|(p, _)| p == part).unwrap().1;
            assert!(palette.iter().all(|c| *c == wanted), "{part:?}");
        }
        let slain = slain();
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let pieces = pieces(&slain, &colours, &mut rng);
        assert!(pieces.len() > BodyPart::ALL.len() * 2, "a shower of cubes");
        let half = slain.height / 2.0;
        for piece in &pieces {
            let from = piece.at - slain.at;
            assert!(from.y.abs() <= half + 1e-3, "within the body: {from}");
            assert!(Vec2::new(from.x, from.z).length() < half, "{from}");
            assert!(piece.velocity.y > 0.0, "thrown up");
            let out = Vec2::new(from.x, from.z);
            if out.length() > 0.05 {
                let flying = Vec2::new(piece.velocity.x, piece.velocity.z);
                assert!(flying.dot(out) > 0.0, "thrown outward");
            }
            assert!(painted.iter().any(|(_, c)| *c == piece.colour));
        }
        // the head's cubes start higher than the legs'
        let head = painted[1].1;
        let leg = painted[4].1;
        let mean_y = |colour: [u8; 3]| {
            let ys: Vec<f32> = pieces
                .iter()
                .filter(|p| p.colour == colour)
                .map(|p| p.at.y)
                .collect();
            ys.iter().sum::<f32>() / ys.len() as f32
        };
        assert!(mean_y(head) > mean_y(leg));
    }

    #[test]
    fn a_body_with_no_skin_at_hand_still_bursts() {
        let colours = part_colours(None, NO_SKIN);
        assert_eq!(colours.len(), BodyPart::ALL.len());
        let mut rng = rand::rngs::StdRng::seed_from_u64(1);
        let pieces = pieces(&slain(), &colours, &mut rng);
        assert!(!pieces.is_empty());
        assert!(pieces.iter().all(|piece| piece.colour == NO_SKIN));
    }

    #[test]
    fn a_cube_falls_bounces_lower_rests_on_the_floor_and_is_gone_within_the_burst() {
        let floor = 70.0;
        let mut shard = Shard {
            velocity: Vec3::new(2.0, 5.0, 0.0),
            spin: Vec3::ONE,
            size: 0.15,
            floor,
            age: 0.0,
        };
        let mut at = Vec3::new(0.0, floor + 1.0, 0.0);
        let mut peaks = Vec::new();
        let mut rising = true;
        let delta = 1.0 / 120.0;
        let mut frames = 0;
        while !shard.gone() {
            let before = at.y;
            at = shard.fly(at, delta);
            assert!(
                at.y >= floor + shard.size / 2.0 - 1e-4,
                "never in the floor"
            );
            if rising && at.y < before {
                peaks.push(before);
            }
            rising = at.y > before;
            frames += 1;
        }
        assert!(frames as f32 * delta <= BURST_SECONDS + delta);
        assert!(peaks.len() >= 2, "it bounced: {peaks:?}");
        assert!(peaks[1] < peaks[0], "lower each time: {peaks:?}");
        assert!(
            (at.y - (floor + shard.size / 2.0)).abs() < 1e-3,
            "at rest on the floor"
        );
        assert_eq!(shard.scale(), 0.0, "shrunk away");
        let fresh = Shard { age: 0.0, ..shard };
        assert_eq!(fresh.scale(), shard.size, "whole at first");
    }
}
