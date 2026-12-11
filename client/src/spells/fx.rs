//! What the spells look and sound like, as the server tells (`SeenCast`, `SeenImpact`): the bolts
//! fly from the caster to where they strike by the shared timeline (`travel_ms`), trailing
//! sparks, fire, frost or seeds; a meteor shows in the sky and falls; a grand spell raises a
//! column of light where it gathers; each moment bursts where it happens, with its light, its
//! sound, and a shake of the camera near the strongest. The lightning itself is the weather's
//! (`Strike`), the circles and glyphs the ink's.

use std::collections::HashMap;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use rand::Rng;
use shared::players::spells::{
    travel_ms, Glyph, Impact, Ritual, Spell, SpellImpact, SpellSeen, GRAND_GATHER_MS, METEOR_MS,
    METEOR_SHOWS_MS, RITUAL_STONES, TEMPEST_BOLTS_MS,
};

use super::{glyph_colour, glyph_sound, SeenCast, SeenImpact};
use crate::audio::PlayNamedSound;
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::portal::particles::spawn_particle;
use crate::state::GameState;
use crate::world::tnt::{shake_of, CameraShake};

pub fn fx_plugin(app: &mut App) {
    app.init_resource::<FxLooks>()
        .init_resource::<Later>()
        .add_systems(
            Update,
            (
                show_casts,
                show_impacts,
                run_later,
                fly_bolts,
                fall_meteors,
                crackle,
                spread_waves,
                fade_lights,
                fade_beams,
                show_tracers,
            )
                .chain()
                .run_if(in_state(GameState::Game))
                .run_if(crate::features::feature_enabled(
                    shared::features::ids::MAGIC,
                )),
        )
        .add_systems(OnExit(GameState::Game), |mut later: ResMut<Later>| {
            later.0.clear();
        });
}

/// The meshes and materials of the spells, made once each.
#[derive(Resource, Default)]
pub(super) struct FxLooks {
    meshes: HashMap<&'static str, Handle<Mesh>>,
    materials: HashMap<&'static str, Handle<StandardMaterial>>,
}

impl FxLooks {
    fn mesh(
        &mut self,
        name: &'static str,
        meshes: &mut Assets<Mesh>,
        make: impl FnOnce() -> Mesh,
    ) -> Handle<Mesh> {
        self.meshes
            .entry(name)
            .or_insert_with(|| meshes.add(make()))
            .clone()
    }

    fn cube(&mut self, meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        self.mesh("cube", meshes, || Cuboid::from_length(1.0).into())
    }

    fn sphere(&mut self, meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        self.mesh("sphere", meshes, || Sphere::new(0.5).mesh().ico(2).unwrap())
    }

    /// A material that glows in `colour`, `k` times as bright, added to what is behind it or
    /// solid.
    fn glow(
        &mut self,
        name: &'static str,
        materials: &mut Assets<StandardMaterial>,
        colour: LinearRgba,
        k: f32,
        added: bool,
    ) -> Handle<StandardMaterial> {
        self.materials
            .entry(name)
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: Color::from(colour),
                    emissive: scale(colour, k),
                    unlit: true,
                    alpha_mode: if added {
                        AlphaMode::Add
                    } else {
                        AlphaMode::Opaque
                    },
                    fog_enabled: false,
                    ..default()
                })
            })
            .clone()
    }

    /// A dull material, as smoke or dust, as opaque as the alpha of `colour`.
    fn dull(
        &mut self,
        name: &'static str,
        materials: &mut Assets<StandardMaterial>,
        colour: Color,
    ) -> Handle<StandardMaterial> {
        self.materials
            .entry(name)
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: colour,
                    // blended only when it lets something through: an opaque one is drawn
                    // with the opaque, sorted by nothing and depth-tested early
                    alpha_mode: if colour.alpha() < 1.0 {
                        AlphaMode::Blend
                    } else {
                        AlphaMode::Opaque
                    },
                    ..default()
                })
            })
            .clone()
    }
}

fn scale(colour: LinearRgba, k: f32) -> LinearRgba {
    LinearRgba::rgb(colour.red * k, colour.green * k, colour.blue * k)
}

/// The frame rate the trails were made at: so many particles a frame at this rate.
const TRAIL_FRAME_RATE: f32 = 60.0;
/// The longest frame whose particles a trail makes up for: a longer one, a hitch, makes no
/// more, so that it is never followed by a burst.
const LONGEST_TRAIL_FRAME: f32 = 0.1;

/// How many particles a trail of `per_frame` particles a frame at `TRAIL_FRAME_RATE` makes in a
/// frame of `seconds`, the fraction left over carried in `carry` to the next: as many a second
/// at any frame rate.
fn trail_count(carry: &mut f32, per_frame: f32, seconds: f32) -> usize {
    let due = *carry + per_frame * TRAIL_FRAME_RATE * seconds.clamp(0.0, LONGEST_TRAIL_FRAME);
    let count = due.floor();
    *carry = due - count;
    count as usize
}

/// How far from the caster's eyes a bolt shows and trails, in blocks: nearer, it would fill
/// the caster's view.
const NEAR_FACE: f32 = 1.6;

/// What flies: a spark, a firebolt, a lance of rime, a seed of bloom.
#[derive(Debug, Clone, Copy, PartialEq)]
enum BoltKind {
    Spark,
    Fire,
    Frost,
    Bloom,
}

/// A bolt flying from `from` to `to` in `flight` s.
#[derive(Component)]
struct Bolt {
    kind: BoltKind,
    from: Vec3,
    to: Vec3,
    age: f32,
    flight: f32,
    grand: bool,
    /// The fraction of a particle of its trail left over (`trail_count`).
    carry: f32,
}

/// A meteor falling from `sky` to `at`, in `fall` s.
#[derive(Component)]
struct Meteor {
    sky: Vec3,
    at: Vec3,
    age: f32,
    fall: f32,
    power: f32,
    /// The fraction of a particle of its trail left over (`trail_count`).
    carry: f32,
}

/// A light that fades out in `lasts` s from `intensity`.
#[derive(Component)]
struct FadingLight {
    age: f32,
    lasts: f32,
    intensity: f32,
}

/// A column of light where a grand spell gathers: it brightens until `lasts`, then fades.
#[derive(Component)]
struct Beam {
    age: f32,
    lasts: f32,
    width: f32,
}

/// Sparks crackling up from `at` for `lasts` s: a storm gathering.
#[derive(Component)]
struct Crackle {
    at: Vec3,
    age: f32,
    lasts: f32,
    grand: bool,
    /// The fraction of a burst of sparks left over (`trail_count`).
    carry: f32,
}

/// A wave spreading from `centre` to `radius` at `speed` blocks/s: the rime, the bloom.
#[derive(Component)]
struct Wave {
    centre: Vec3,
    radius: f32,
    speed: f32,
    age: f32,
    frost: bool,
    /// The fraction of a particle of its edge left over (`trail_count`).
    carry: f32,
}

/// What is to be shown later, in s from now.
#[derive(Resource, Default)]
struct Later(Vec<(f32, LaterFx)>);

#[derive(Debug, Clone, Copy)]
enum LaterFx {
    /// A meteor shows in the sky over `at`, from the side of `from`.
    Meteor { at: Vec3, from: Vec3, power: f32 },
}

fn sound(name: &str, at: Vec3, volume: f32) -> PlayNamedSound {
    PlayNamedSound {
        name: name.into(),
        at: Some(at),
        volume,
        pitch: None,
    }
}

/// A random unit vector, its height between `low` and `high`.
fn random_dir(rng: &mut impl Rng, low: f32, high: f32) -> Vec3 {
    Vec3::new(
        rng.gen_range(-1.0..1.0),
        rng.gen_range(low..high),
        rng.gen_range(-1.0..1.0),
    )
    .normalize_or(Vec3::Y)
}

/// Shows each cast: its bolt, its meteor, its storm gathering, its column of light, the sound
/// of its glyph.
#[allow(clippy::too_many_arguments)]
fn show_casts(
    mut commands: Commands,
    mut seen: MessageReader<SeenCast>,
    mut looks: ResMut<FxLooks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut later: ResMut<Later>,
    mut sounds: MessageWriter<PlayNamedSound>,
    me: Query<&shared::players::Player, With<CurrentPlayerMarker>>,
    mut notice: ResMut<crate::ui::hud::action_bar::ModActionBar>,
) {
    let me = me.single().map(|player| player.id).ok();
    let mut rng = rand::thread_rng();
    for SeenCast(cast) in seen.read() {
        let SpellSeen {
            caster,
            spell,
            grand,
            power,
            from,
            to,
            ritual,
            ..
        } = *cast;
        if let (Some((ritual, centre)), Spell::Glyph(glyph)) = (ritual, spell) {
            show_ritual(
                &mut commands,
                (&mut looks, &mut meshes, &mut materials),
                &mut sounds,
                (ritual, glyph, centre),
                &mut notice,
            );
            continue;
        }
        let distance = from.distance(to);
        let total = travel_ms(spell, grand, distance) as f32 / 1000.0;
        // the others hear the glyph flare; the caster heard it as it released it
        if let (Spell::Glyph(glyph), false) = (spell, Some(caster) == me) {
            sounds.write(sound(glyph_sound(glyph), from, 0.9));
        }
        let bolt = |kind: BoltKind, flight: f32| Bolt {
            kind,
            from: from + (to - from).normalize_or_zero() * NEAR_FACE.min(distance),
            to,
            age: 0.0,
            flight: flight.max(0.05),
            grand,
            carry: 0.0,
        };
        // the bolt shows a little before the eyes (`fly_bolts` keeps it hidden nearer)
        let start = from + (to - from).normalize_or_zero() * NEAR_FACE.min(distance);
        let sphere = looks.sphere(&mut meshes);
        let spawn_bolt = |commands: &mut Commands,
                          bolt: Bolt,
                          size: Vec3,
                          material,
                          light: (LinearRgba, f32, f32)| {
            let mesh = sphere.clone();
            commands.spawn((
                bolt,
                Mesh3d(mesh),
                MeshMaterial3d(material),
                Transform::from_translation(start)
                    .looking_to((to - from).normalize_or(Vec3::X), Vec3::Y)
                    .with_scale(size),
                NotShadowCaster,
                DespawnOnExit(GameState::Game),
                children![PointLight {
                    color: Color::from(light.0),
                    intensity: light.1,
                    range: light.2,
                    shadow_maps_enabled: false,
                    ..default()
                }],
            ));
        };
        match (spell, grand) {
            (Spell::Spark, _) => {
                let material = looks.glow("spark", &mut materials, glyph_colour(None), 6.0, false);
                spawn_bolt(
                    &mut commands,
                    bolt(BoltKind::Spark, total),
                    Vec3::splat(0.14),
                    material,
                    (glyph_colour(None), 4.0e5, 6.0),
                );
                sounds.write(PlayNamedSound {
                    pitch: Some(rng.gen_range(0.9..1.15)),
                    ..sound("spells/spark", from, 0.5)
                });
            }
            (Spell::Glyph(Glyph::Fire), false) => {
                let colour = glyph_colour(Some(Glyph::Fire));
                let material = looks.glow("firebolt", &mut materials, colour, 8.0, false);
                spawn_bolt(
                    &mut commands,
                    bolt(BoltKind::Fire, total),
                    Vec3::splat(0.3 * power),
                    material,
                    (colour, 3.0e6, 12.0),
                );
                sounds.write(sound("spells/firebolt_launch", from, 1.0));
            }
            (Spell::Glyph(Glyph::Fire), true) => {
                sounds.write(sound("spells/meteor_call", from, 1.0));
                sounds.write(sound("spells/rune_circle", to, 1.0));
                later.0.push((
                    METEOR_SHOWS_MS as f32 / 1000.0,
                    LaterFx::Meteor {
                        at: to,
                        from,
                        power,
                    },
                ));
                spawn_beam(
                    &mut commands,
                    &mut looks,
                    &mut meshes,
                    &mut materials,
                    Glyph::Fire,
                    to,
                    total,
                    1.6,
                );
            }
            (Spell::Glyph(Glyph::Frost), _) => {
                let colour = glyph_colour(Some(Glyph::Frost));
                let material = looks.glow("frost", &mut materials, colour, 5.0, false);
                let gather = if grand {
                    GRAND_GATHER_MS as f32 / 1000.0
                } else {
                    0.0
                };
                spawn_bolt(
                    &mut commands,
                    bolt(BoltKind::Frost, total - gather),
                    Vec3::new(0.14, 0.14, 1.1) * if grand { 1.6 } else { 1.0 },
                    material,
                    (colour, 1.5e6, 9.0),
                );
                sounds.write(sound("spells/frost_cast", from, 0.9));
                if grand {
                    spawn_beam(
                        &mut commands,
                        &mut looks,
                        &mut meshes,
                        &mut materials,
                        Glyph::Frost,
                        to,
                        total,
                        1.2,
                    );
                }
            }
            (Spell::Glyph(Glyph::Bloom), _) => {
                let colour = glyph_colour(Some(Glyph::Bloom));
                let material = looks.glow("bloom", &mut materials, colour, 4.0, false);
                let gather = if grand {
                    GRAND_GATHER_MS as f32 / 1000.0
                } else {
                    0.0
                };
                spawn_bolt(
                    &mut commands,
                    bolt(BoltKind::Bloom, total - gather),
                    Vec3::splat(if grand { 0.4 } else { 0.26 }),
                    material,
                    (colour, 1.2e6, 8.0),
                );
                if grand {
                    spawn_beam(
                        &mut commands,
                        &mut looks,
                        &mut meshes,
                        &mut materials,
                        Glyph::Bloom,
                        to,
                        total,
                        1.2,
                    );
                }
            }
            (Spell::Glyph(Glyph::Storm), _) => {
                let lasts = if grand {
                    TEMPEST_BOLTS_MS[TEMPEST_BOLTS_MS.len() - 1] as f32 / 1000.0
                } else {
                    total
                };
                commands.spawn((
                    Crackle {
                        at: to,
                        age: 0.0,
                        lasts,
                        grand,
                        carry: 0.0,
                    },
                    Transform::from_translation(to),
                    DespawnOnExit(GameState::Game),
                ));
                sounds.write(sound(
                    "spells/storm_charge",
                    to,
                    if grand { 1.0 } else { 0.8 },
                ));
                if grand {
                    spawn_beam(
                        &mut commands,
                        &mut looks,
                        &mut meshes,
                        &mut materials,
                        Glyph::Storm,
                        to,
                        lasts,
                        1.4,
                    );
                }
            }
            (Spell::Glyph(Glyph::Blink), _) => {
                // the caster goes up in shadow where it stood, and trails it to the spot
                let shadow = looks.dull(
                    "shadow",
                    &mut materials,
                    Color::srgba(0.12, 0.04, 0.2, 0.75),
                );
                let violet = looks.glow(
                    "blink",
                    &mut materials,
                    glyph_colour(Some(Glyph::Blink)),
                    4.0,
                    false,
                );
                let cube = looks.cube(&mut meshes);
                let feet = from - Vec3::Y * 1.0;
                for i in 0..36 {
                    let material = if i % 3 == 0 {
                        violet.clone()
                    } else {
                        shadow.clone()
                    };
                    commands.queue(spawn_particle(
                        cube.clone(),
                        material,
                        feet + Vec3::new(
                            rng.gen_range(-0.4..0.4),
                            rng.gen_range(0.0..1.8),
                            rng.gen_range(-0.4..0.4),
                        ),
                        rng.gen_range(0.4..0.9),
                        rng.gen_range(0.12..0.3),
                        random_dir(&mut rng, -0.2, 1.0) * rng.gen_range(0.5..2.5),
                    ));
                }
                let steps = (distance * 2.0).min(60.0) as usize;
                for i in 0..steps {
                    let t = i as f32 / steps.max(1) as f32;
                    commands.queue(spawn_particle(
                        cube.clone(),
                        violet.clone(),
                        from.lerp(to, t) + random_dir(&mut rng, -1.0, 1.0) * 0.2,
                        rng.gen_range(0.2..0.5),
                        0.08,
                        Vec3::ZERO,
                    ));
                }
                sounds.write(sound("spells/blink_out", from, 0.9));
                sounds.write(sound("spells/blink_in", to, 0.9));
            }
            (Spell::Glyph(Glyph::Lift), _) => {
                sounds.write(sound("spells/lift", to, 0.9));
            }
            (Spell::Glyph(Glyph::Wall | Glyph::Gust), _) => {}
        }
    }
}

/// A ritual cast in the circle of stones about `centre`: a column of light rises from each
/// stone, the circle sounds, and its name is told to those who see it.
fn show_ritual(
    commands: &mut Commands,
    (looks, meshes, materials): (
        &mut FxLooks,
        &mut Assets<Mesh>,
        &mut Assets<StandardMaterial>,
    ),
    sounds: &mut MessageWriter<PlayNamedSound>,
    (ritual, glyph, centre): (Ritual, Glyph, IVec3),
    notice: &mut crate::ui::hud::action_bar::ModActionBar,
) {
    let middle = centre.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    for (x, z) in RITUAL_STONES {
        let stone = middle + Vec3::new(x as f32, 0.0, z as f32);
        spawn_beam(commands, looks, meshes, materials, glyph, stone, 1.6, 0.7);
    }
    spawn_beam(commands, looks, meshes, materials, glyph, middle, 2.2, 1.6);
    sounds.write(sound("spells/rune_circle", middle, 1.0));
    let (name, voice) = match ritual {
        Ritual::StormCall => ("StormCall", "spells/storm_charge"),
        Ritual::Dawn => ("Dawn", "spells/bloom_grand"),
        Ritual::Beacon => ("Beacon", "spells/lift"),
        Ritual::Home => ("Home", "spells/blink_out"),
    };
    sounds.write(sound(voice, middle, 1.0));
    notice.0 = Some(crate::i18n::tr(&format!("spells.ritual.{name}")).to_string());
}

/// A column of light at `at`, gathering for `lasts` s.
#[allow(clippy::too_many_arguments)]
fn spawn_beam(
    commands: &mut Commands,
    looks: &mut FxLooks,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    glyph: Glyph,
    at: Vec3,
    lasts: f32,
    width: f32,
) {
    let mesh = looks.mesh("beam", meshes, || {
        Cylinder::new(0.5, 1.0)
            .mesh()
            .resolution(16)
            .build()
            .translated_by(Vec3::Y * 0.5)
    });
    let name = match glyph {
        Glyph::Fire => "beam_fire",
        Glyph::Frost => "beam_frost",
        Glyph::Storm => "beam_storm",
        Glyph::Bloom => "beam_bloom",
        _ => "beam",
    };
    let material = looks.glow(
        name,
        materials,
        scale(glyph_colour(Some(glyph)), 0.6),
        2.0,
        true,
    );
    commands.spawn((
        Beam {
            age: 0.0,
            lasts,
            width,
        },
        Mesh3d(mesh),
        MeshMaterial3d(material),
        Transform::from_translation(at).with_scale(Vec3::new(0.01, 90.0, 0.01)),
        NotShadowCaster,
        DespawnOnExit(GameState::Game),
    ));
}

/// Shows the moments of the spells where they happen.
#[allow(clippy::too_many_arguments)]
fn show_impacts(
    mut commands: Commands,
    mut seen: MessageReader<SeenImpact>,
    mut looks: ResMut<FxLooks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    mut shake: ResMut<CameraShake>,
    mut sounds: MessageWriter<PlayNamedSound>,
) {
    let eye = camera.iter().next().map(GlobalTransform::translation);
    let mut rng = rand::thread_rng();
    for SeenImpact(impact) in seen.read() {
        let SpellImpact {
            impact, at, power, ..
        } = *impact;
        let distance = eye.map_or(0.0, |eye| eye.distance(at));
        let cube = looks.cube(&mut meshes);
        let light = |commands: &mut Commands,
                     colour: LinearRgba,
                     intensity: f32,
                     range: f32,
                     lasts: f32| {
            commands.spawn((
                FadingLight {
                    age: 0.0,
                    lasts,
                    intensity,
                },
                PointLight {
                    color: Color::from(colour),
                    intensity,
                    range,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(at + Vec3::Y * 0.5),
                DespawnOnExit(GameState::Game),
            ));
        };
        let burst = |commands: &mut Commands,
                     material: &Handle<StandardMaterial>,
                     count: usize,
                     speed: (f32, f32),
                     size: (f32, f32),
                     life: (f32, f32),
                     rng: &mut rand::rngs::ThreadRng| {
            for _ in 0..count {
                let out = random_dir(rng, -0.3, 1.2);
                commands.queue(spawn_particle(
                    cube.clone(),
                    material.clone(),
                    at + out * rng.gen_range(0.0..0.4),
                    rng.gen_range(life.0..life.1),
                    rng.gen_range(size.0..size.1),
                    out * rng.gen_range(speed.0..speed.1),
                ));
            }
        };
        match impact {
            Impact::Spark => {
                let violet = looks.glow("spark", &mut materials, glyph_colour(None), 6.0, false);
                burst(
                    &mut commands,
                    &violet,
                    12,
                    (2.0, 6.0),
                    (0.05, 0.12),
                    (0.15, 0.4),
                    &mut rng,
                );
                light(&mut commands, glyph_colour(None), 8.0e5, 6.0, 0.25);
                sounds.write(PlayNamedSound {
                    pitch: Some(rng.gen_range(0.85..1.2)),
                    ..sound("spells/spark_hit", at, 0.6)
                });
            }
            Impact::Firebolt => {
                let fire = looks.glow(
                    "fire",
                    &mut materials,
                    glyph_colour(Some(Glyph::Fire)),
                    6.0,
                    false,
                );
                let ember = looks.glow(
                    "ember",
                    &mut materials,
                    LinearRgba::rgb(1.0, 0.85, 0.3),
                    8.0,
                    false,
                );
                let smoke =
                    looks.dull("smoke", &mut materials, Color::srgba(0.25, 0.22, 0.2, 0.75));
                burst(
                    &mut commands,
                    &fire,
                    30,
                    (4.0, 11.0),
                    (0.15, 0.4),
                    (0.25, 0.55),
                    &mut rng,
                );
                burst(
                    &mut commands,
                    &ember,
                    16,
                    (6.0, 14.0),
                    (0.06, 0.12),
                    (0.3, 0.8),
                    &mut rng,
                );
                burst(
                    &mut commands,
                    &smoke,
                    18,
                    (1.5, 4.0),
                    (0.4, 0.8),
                    (0.8, 1.6),
                    &mut rng,
                );
                light(
                    &mut commands,
                    glyph_colour(Some(Glyph::Fire)),
                    2.0e7,
                    16.0,
                    0.45,
                );
                shake.trauma = (shake.trauma + 0.5 * shake_of(distance, 2.0 * power)).min(1.0);
                sounds.write(sound("spells/firebolt_impact", at, 1.0));
            }
            Impact::Meteor => {
                let fire = looks.glow(
                    "fire",
                    &mut materials,
                    glyph_colour(Some(Glyph::Fire)),
                    6.0,
                    false,
                );
                let ember = looks.glow(
                    "ember",
                    &mut materials,
                    LinearRgba::rgb(1.0, 0.85, 0.3),
                    8.0,
                    false,
                );
                let smoke =
                    looks.dull("smoke", &mut materials, Color::srgba(0.25, 0.22, 0.2, 0.75));
                let rock = looks.dull("rock", &mut materials, Color::srgba(0.18, 0.12, 0.1, 1.0));
                burst(
                    &mut commands,
                    &fire,
                    110,
                    (8.0, 26.0),
                    (0.4, 1.2),
                    (0.4, 1.1),
                    &mut rng,
                );
                burst(
                    &mut commands,
                    &ember,
                    60,
                    (12.0, 30.0),
                    (0.1, 0.25),
                    (0.6, 1.6),
                    &mut rng,
                );
                burst(
                    &mut commands,
                    &smoke,
                    70,
                    (3.0, 9.0),
                    (1.0, 2.6),
                    (1.6, 3.4),
                    &mut rng,
                );
                burst(
                    &mut commands,
                    &rock,
                    40,
                    (10.0, 24.0),
                    (0.25, 0.6),
                    (0.8, 1.6),
                    &mut rng,
                );
                light(
                    &mut commands,
                    glyph_colour(Some(Glyph::Fire)),
                    3.0e8,
                    60.0,
                    1.4,
                );
                shake.trauma = (shake.trauma + shake_of(distance, 8.0)).min(1.0);
                sounds.write(PlayNamedSound {
                    volume: (1.0 - distance / 200.0).clamp(0.35, 1.0),
                    ..sound("spells/meteor_impact", at, 1.0)
                });
            }
            Impact::Rime { radius } => {
                spawn_wave(&mut commands, at, radius, 16.0, true);
                let frost = looks.glow(
                    "frost",
                    &mut materials,
                    glyph_colour(Some(Glyph::Frost)),
                    5.0,
                    false,
                );
                let snow = looks.dull("snow", &mut materials, Color::srgba(0.92, 0.96, 1.0, 0.9));
                burst(
                    &mut commands,
                    &frost,
                    24,
                    (3.0, 8.0),
                    (0.1, 0.25),
                    (0.3, 0.7),
                    &mut rng,
                );
                burst(
                    &mut commands,
                    &snow,
                    30,
                    (1.0, 4.0),
                    (0.15, 0.35),
                    (0.8, 1.6),
                    &mut rng,
                );
                light(
                    &mut commands,
                    glyph_colour(Some(Glyph::Frost)),
                    6.0e6,
                    radius * 2.5,
                    0.8,
                );
                sounds.write(sound(
                    "spells/frost_burst",
                    at,
                    if radius > 6.0 { 1.0 } else { 0.85 },
                ));
            }
            Impact::Lightning { greatest } => {
                let storm = looks.glow(
                    "storm",
                    &mut materials,
                    glyph_colour(Some(Glyph::Storm)),
                    8.0,
                    false,
                );
                burst(
                    &mut commands,
                    &storm,
                    if greatest { 60 } else { 26 },
                    (4.0, 14.0),
                    (0.05, 0.14),
                    (0.2, 0.6),
                    &mut rng,
                );
                light(
                    &mut commands,
                    LinearRgba::rgb(0.8, 0.8, 1.0),
                    if greatest { 6.0e7 } else { 1.5e7 },
                    if greatest { 40.0 } else { 20.0 },
                    0.35,
                );
                let strength = if greatest { 6.0 } else { 2.5 };
                shake.trauma = (shake.trauma + 0.7 * shake_of(distance, strength)).min(1.0);
            }
            Impact::Bloom { radius } => {
                spawn_wave(&mut commands, at, radius, 11.0, false);
                let green = looks.glow(
                    "bloom",
                    &mut materials,
                    glyph_colour(Some(Glyph::Bloom)),
                    4.0,
                    false,
                );
                let petal = looks.glow(
                    "petal",
                    &mut materials,
                    LinearRgba::rgb(1.0, 0.55, 0.8),
                    2.0,
                    false,
                );
                burst(
                    &mut commands,
                    &green,
                    30,
                    (1.5, 5.0),
                    (0.06, 0.14),
                    (0.8, 1.6),
                    &mut rng,
                );
                burst(
                    &mut commands,
                    &petal,
                    20,
                    (1.0, 3.5),
                    (0.08, 0.16),
                    (1.0, 2.0),
                    &mut rng,
                );
                light(
                    &mut commands,
                    glyph_colour(Some(Glyph::Bloom)),
                    4.0e6,
                    radius * 2.5,
                    1.0,
                );
                let name = if radius > 8.0 {
                    "spells/bloom_grand"
                } else {
                    "spells/bloom"
                };
                sounds.write(sound(name, at, 1.0));
            }
            Impact::Gust { toward, reach } => {
                let wind = looks.dull("wind", &mut materials, Color::srgba(0.9, 0.97, 1.0, 0.45));
                let toward = toward.normalize_or(Vec3::X);
                for _ in 0..(reach * 5.0) as usize {
                    let spread =
                        (random_dir(&mut rng, -0.5, 0.5) * 0.45 + toward).normalize_or(toward);
                    commands.queue(spawn_particle(
                        cube.clone(),
                        wind.clone(),
                        at + random_dir(&mut rng, -1.0, 1.0) * 0.6
                            + toward * rng.gen_range(0.5..2.0),
                        rng.gen_range(0.4..0.8),
                        rng.gen_range(0.05..0.14),
                        spread * reach * rng.gen_range(1.6..3.0),
                    ));
                }
                sounds.write(sound(
                    "spells/gust",
                    at,
                    if reach > 12.0 { 1.0 } else { 0.8 },
                ));
            }
            Impact::Shadow => {
                let violet = looks.glow(
                    "blink",
                    &mut materials,
                    glyph_colour(Some(Glyph::Blink)),
                    4.0,
                    false,
                );
                let shadow = looks.dull(
                    "shadow",
                    &mut materials,
                    Color::srgba(0.12, 0.04, 0.2, 0.75),
                );
                for i in 0..72 {
                    let angle = i as f32 / 72.0 * std::f32::consts::TAU;
                    let out = Vec3::new(angle.cos(), rng.gen_range(0.0..0.2), angle.sin());
                    let material = if i % 2 == 0 { &violet } else { &shadow };
                    commands.queue(spawn_particle(
                        cube.clone(),
                        material.clone(),
                        at + out * 0.5,
                        rng.gen_range(0.4..0.8),
                        rng.gen_range(0.15..0.35),
                        out * rng.gen_range(10.0..16.0),
                    ));
                }
                light(
                    &mut commands,
                    glyph_colour(Some(Glyph::Blink)),
                    6.0e6,
                    14.0,
                    0.5,
                );
                shake.trauma = (shake.trauma + 0.5 * shake_of(distance, 3.0)).min(1.0);
                sounds.write(sound("spells/blink_in", at, 1.0));
            }
            Impact::Rise => {
                let dust = looks.dull("dust", &mut materials, Color::srgba(0.55, 0.5, 0.45, 0.7));
                let gold = looks.glow(
                    "rune",
                    &mut materials,
                    glyph_colour(Some(Glyph::Wall)),
                    4.0,
                    false,
                );
                burst(
                    &mut commands,
                    &dust,
                    10,
                    (1.0, 3.0),
                    (0.2, 0.45),
                    (0.6, 1.2),
                    &mut rng,
                );
                burst(
                    &mut commands,
                    &gold,
                    4,
                    (1.0, 3.0),
                    (0.05, 0.1),
                    (0.4, 0.9),
                    &mut rng,
                );
                sounds.write(PlayNamedSound {
                    pitch: Some(rng.gen_range(0.85..1.1)),
                    ..sound("spells/wall_rise", at, 0.55)
                });
            }
            Impact::Crumble => {
                let dust = looks.dull("dust", &mut materials, Color::srgba(0.55, 0.5, 0.45, 0.7));
                let stone = looks.dull("stone", &mut materials, Color::srgba(0.42, 0.4, 0.42, 1.0));
                burst(
                    &mut commands,
                    &dust,
                    14,
                    (0.8, 2.5),
                    (0.25, 0.5),
                    (0.8, 1.5),
                    &mut rng,
                );
                burst(
                    &mut commands,
                    &stone,
                    8,
                    (1.5, 4.0),
                    (0.1, 0.2),
                    (0.4, 0.8),
                    &mut rng,
                );
                sounds.write(PlayNamedSound {
                    pitch: Some(rng.gen_range(0.85..1.1)),
                    ..sound("spells/wall_crumble", at, 0.6)
                });
            }
            Impact::Thaw => {
                let drop = looks.dull("drop", &mut materials, Color::srgba(0.6, 0.8, 1.0, 0.7));
                for _ in 0..8 {
                    commands.queue(spawn_particle(
                        cube.clone(),
                        drop.clone(),
                        at + random_dir(&mut rng, -1.0, 1.0) * 0.6,
                        rng.gen_range(0.4..0.8),
                        0.07,
                        Vec3::new(0.0, -rng.gen_range(1.0..3.0), 0.0),
                    ));
                }
                sounds.write(sound("spells/thaw", at, 0.4));
            }
        }
    }
}

fn spawn_wave(commands: &mut Commands, centre: Vec3, radius: f32, speed: f32, frost: bool) {
    commands.spawn((
        Wave {
            centre,
            radius,
            speed,
            age: 0.0,
            frost,
            carry: 0.0,
        },
        Transform::from_translation(centre),
        DespawnOnExit(GameState::Game),
    ));
}

/// Shows what was set for later when its time comes.
#[allow(clippy::too_many_arguments)]
fn run_later(
    mut commands: Commands,
    mut later: ResMut<Later>,
    time: Res<Time>,
    mut looks: ResMut<FxLooks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sounds: MessageWriter<PlayNamedSound>,
) {
    let seconds = time.delta_secs();
    let mut due = Vec::new();
    later.0.retain_mut(|(left, fx)| {
        *left -= seconds;
        if *left <= 0.0 {
            due.push(*fx);
            false
        } else {
            true
        }
    });
    for fx in due {
        match fx {
            LaterFx::Meteor { at, from, power } => {
                // high in the sky, from the side of the caster, falling steep
                let side = Vec3::new(from.x - at.x, 0.0, from.z - at.z).normalize_or(Vec3::X);
                let sky = at + side * 70.0 + Vec3::Y * 130.0;
                let fall = (METEOR_MS - METEOR_SHOWS_MS) as f32 / 1000.0;
                let mesh = looks.sphere(&mut meshes);
                let colour = glyph_colour(Some(Glyph::Fire));
                let material = looks.glow("meteor", &mut materials, colour, 10.0, false);
                commands.spawn((
                    Meteor {
                        sky,
                        at,
                        age: 0.0,
                        fall,
                        power,
                        carry: 0.0,
                    },
                    Mesh3d(mesh),
                    MeshMaterial3d(material),
                    Transform::from_translation(sky).with_scale(Vec3::splat(3.2 * power)),
                    NotShadowCaster,
                    DespawnOnExit(GameState::Game),
                    children![PointLight {
                        color: Color::from(colour),
                        intensity: 6.0e7,
                        range: 80.0,
                        shadow_maps_enabled: false,
                        ..default()
                    }],
                ));
                sounds.write(sound("spells/meteor_fall", at, 1.0));
            }
        }
    }
}

/// Moves each bolt along its flight, trailing what it is made of, and takes it away when it
/// gets there: the server tells of its burst.
#[allow(clippy::type_complexity)]
fn fly_bolts(
    mut commands: Commands,
    mut bolts: Query<(Entity, &mut Bolt, &mut Transform)>,
    time: Res<Time>,
    mut looks: ResMut<FxLooks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if bolts.is_empty() {
        return;
    }
    let seconds = time.delta_secs();
    let mut rng = rand::thread_rng();
    let cube = looks.cube(&mut meshes);
    for (entity, mut bolt, mut transform) in &mut bolts {
        bolt.age += seconds;
        let t = (bolt.age / bolt.flight).min(1.0);
        let direction = (bolt.to - bolt.from).normalize_or(Vec3::X);
        let arc = match bolt.kind {
            // a seed of bloom arcs up and down
            BoltKind::Bloom => {
                Vec3::Y * (std::f32::consts::PI * t).sin() * bolt.from.distance(bolt.to) * 0.12
            }
            _ => Vec3::ZERO,
        };
        let at = bolt.from.lerp(bolt.to, t) + arc;
        transform.translation = at;
        // nothing trails it before the caster's face, which it would fill
        if at.distance(bolt.from) < NEAR_FACE {
            continue;
        }
        let (per_frame, materials_of) = match bolt.kind {
            BoltKind::Spark => (2.0, ["spark", "spark"]),
            BoltKind::Fire => (6.0, ["fire", "smoke"]),
            BoltKind::Frost => (4.0, ["frost", "snow"]),
            BoltKind::Bloom => (3.0, ["bloom", "petal"]),
        };
        for _ in 0..trail_count(&mut bolt.carry, per_frame, seconds) {
            // half of each, as few are made in a frame at a high frame rate
            let name = materials_of[usize::from(rng.gen_bool(0.5))];
            let material = match name {
                "spark" => looks.glow("spark", &mut materials, glyph_colour(None), 6.0, false),
                "fire" => looks.glow(
                    "fire",
                    &mut materials,
                    glyph_colour(Some(Glyph::Fire)),
                    6.0,
                    false,
                ),
                "smoke" => looks.dull("smoke", &mut materials, Color::srgba(0.25, 0.22, 0.2, 0.75)),
                "frost" => looks.glow(
                    "frost",
                    &mut materials,
                    glyph_colour(Some(Glyph::Frost)),
                    5.0,
                    false,
                ),
                "snow" => looks.dull("snow", &mut materials, Color::srgba(0.92, 0.96, 1.0, 0.9)),
                "bloom" => looks.glow(
                    "bloom",
                    &mut materials,
                    glyph_colour(Some(Glyph::Bloom)),
                    4.0,
                    false,
                ),
                _ => looks.glow(
                    "petal",
                    &mut materials,
                    LinearRgba::rgb(1.0, 0.55, 0.8),
                    2.0,
                    false,
                ),
            };
            let size = match bolt.kind {
                BoltKind::Spark => 0.06,
                BoltKind::Fire => 0.22,
                BoltKind::Frost => 0.1,
                BoltKind::Bloom => 0.09,
            } * if bolt.grand { 1.5 } else { 1.0 };
            commands.queue(spawn_particle(
                cube.clone(),
                material,
                at - direction * rng.gen_range(0.0..0.5) + random_dir(&mut rng, -1.0, 1.0) * 0.12,
                rng.gen_range(0.2..0.5),
                size * rng.gen_range(0.6..1.3),
                random_dir(&mut rng, -1.0, 1.0) * 0.6 - direction * 1.5,
            ));
        }
        if t >= 1.0 {
            commands.entity(entity).despawn();
        }
    }
}

/// Lets each meteor fall, trailing fire and smoke, and takes it away as it strikes: the server
/// tells of the strike.
fn fall_meteors(
    mut commands: Commands,
    mut meteors: Query<(Entity, &mut Meteor, &mut Transform)>,
    time: Res<Time>,
    mut looks: ResMut<FxLooks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if meteors.is_empty() {
        return;
    }
    let seconds = time.delta_secs();
    let mut rng = rand::thread_rng();
    let cube = looks.cube(&mut meshes);
    let fire = looks.glow(
        "fire",
        &mut materials,
        glyph_colour(Some(Glyph::Fire)),
        6.0,
        false,
    );
    let smoke = looks.dull("smoke", &mut materials, Color::srgba(0.25, 0.22, 0.2, 0.75));
    for (entity, mut meteor, mut transform) in &mut meteors {
        meteor.age += seconds;
        // slow at first, then faster and faster
        let t = (meteor.age / meteor.fall).min(1.0);
        let eased = t * t;
        let at = meteor.sky.lerp(meteor.at, eased);
        transform.translation = at;
        transform.rotate_local_y(seconds * 3.0);
        let back = (meteor.sky - meteor.at).normalize_or(Vec3::Y);
        for _ in 0..trail_count(&mut meteor.carry, 14.0, seconds) {
            // a third of smoke
            let material = if rng.gen_bool(1.0 / 3.0) {
                smoke.clone()
            } else {
                fire.clone()
            };
            commands.queue(spawn_particle(
                cube.clone(),
                material,
                at + back * rng.gen_range(0.5..4.0)
                    + random_dir(&mut rng, -1.0, 1.0) * 1.2 * meteor.power,
                rng.gen_range(0.4..1.2),
                rng.gen_range(0.4..1.2) * meteor.power,
                random_dir(&mut rng, -1.0, 1.0) * 2.0 + back * 6.0,
            ));
        }
        if t >= 1.0 {
            commands.entity(entity).despawn();
        }
    }
}

/// Sparks crackling up where a storm gathers.
fn crackle(
    mut commands: Commands,
    mut crackles: Query<(Entity, &mut Crackle)>,
    time: Res<Time>,
    mut looks: ResMut<FxLooks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if crackles.is_empty() {
        return;
    }
    let seconds = time.delta_secs();
    let mut rng = rand::thread_rng();
    let cube = looks.cube(&mut meshes);
    let storm = looks.glow(
        "storm",
        &mut materials,
        glyph_colour(Some(Glyph::Storm)),
        8.0,
        false,
    );
    let cloud = looks.dull("cloud", &mut materials, Color::srgba(0.2, 0.2, 0.28, 0.6));
    for (entity, mut crackle) in &mut crackles {
        crackle.age += seconds;
        // a burst of sparks and a puff of cloud, as many a second at any frame rate
        for _ in 0..trail_count(&mut crackle.carry, 1.0, seconds) {
            spark_burst(&mut commands, &mut rng, &crackle, (&cube, &storm, &cloud));
        }
        if crackle.age >= crackle.lasts {
            commands.entity(entity).despawn();
        }
    }
}

/// A burst of sparks of a crackle around it, and a puff of its cloud overhead.
fn spark_burst(
    commands: &mut Commands,
    rng: &mut impl Rng,
    crackle: &Crackle,
    (cube, storm, cloud): (
        &Handle<Mesh>,
        &Handle<StandardMaterial>,
        &Handle<StandardMaterial>,
    ),
) {
    let spread = if crackle.grand { 8.0 } else { 2.0 };
    let count = if crackle.grand { 8 } else { 4 };
    for _ in 0..count {
        let foot = crackle.at
            + Vec3::new(
                rng.gen_range(-spread..spread),
                0.1,
                rng.gen_range(-spread..spread),
            );
        commands.queue(spawn_particle(
            cube.clone(),
            storm.clone(),
            foot,
            rng.gen_range(0.15..0.4),
            rng.gen_range(0.04..0.1),
            Vec3::new(
                rng.gen_range(-1.0..1.0),
                rng.gen_range(4.0..10.0),
                rng.gen_range(-1.0..1.0),
            ),
        ));
    }
    // a dark cloud gathers overhead
    let over = crackle.at + Vec3::Y * if crackle.grand { 22.0 } else { 14.0 };
    commands.queue(spawn_particle(
        cube.clone(),
        cloud.clone(),
        over + Vec3::new(
            rng.gen_range(-spread..spread) * 1.5,
            rng.gen_range(-1.0..1.0),
            rng.gen_range(-spread..spread) * 1.5,
        ),
        rng.gen_range(0.8..1.6),
        rng.gen_range(1.5..3.5),
        Vec3::ZERO,
    ));
}

/// Spreads each wave of rime or bloom on the ground, frost or petals along its edge.
fn spread_waves(
    mut commands: Commands,
    mut waves: Query<(Entity, &mut Wave)>,
    time: Res<Time>,
    mut looks: ResMut<FxLooks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if waves.is_empty() {
        return;
    }
    let seconds = time.delta_secs();
    let mut rng = rand::thread_rng();
    let cube = looks.cube(&mut meshes);
    for (entity, mut wave) in &mut waves {
        wave.age += seconds;
        let radius = (wave.age * wave.speed).min(wave.radius);
        let (a, b) = if wave.frost {
            (
                looks.glow(
                    "frost",
                    &mut materials,
                    glyph_colour(Some(Glyph::Frost)),
                    5.0,
                    false,
                ),
                looks.dull("snow", &mut materials, Color::srgba(0.92, 0.96, 1.0, 0.9)),
            )
        } else {
            (
                looks.glow(
                    "bloom",
                    &mut materials,
                    glyph_colour(Some(Glyph::Bloom)),
                    4.0,
                    false,
                ),
                looks.glow(
                    "petal",
                    &mut materials,
                    LinearRgba::rgb(1.0, 0.55, 0.8),
                    2.0,
                    false,
                ),
            )
        };
        let per_frame = ((radius * 3.0) as usize + 4) as f32;
        for _ in 0..trail_count(&mut wave.carry, per_frame, seconds) {
            let angle = rng.gen_range(0.0..std::f32::consts::TAU);
            let out = Vec3::new(angle.cos(), 0.0, angle.sin());
            commands.queue(spawn_particle(
                cube.clone(),
                if rng.gen_bool(0.5) {
                    a.clone()
                } else {
                    b.clone()
                },
                wave.centre + out * radius + Vec3::Y * rng.gen_range(0.0..0.5),
                rng.gen_range(0.3..0.7),
                rng.gen_range(0.06..0.16),
                out * 1.5 + Vec3::Y * rng.gen_range(0.5..2.5),
            ));
        }
        if radius >= wave.radius {
            commands.entity(entity).despawn();
        }
    }
}

/// Fades the lights of the impacts, then takes them away.
fn fade_lights(
    mut commands: Commands,
    time: Res<Time>,
    mut lights: Query<(Entity, &mut FadingLight, &mut PointLight)>,
) {
    for (entity, mut fading, mut light) in &mut lights {
        fading.age += time.delta_secs();
        let left = 1.0 - fading.age / fading.lasts;
        if left <= 0.0 {
            commands.entity(entity).despawn();
        } else {
            light.intensity = fading.intensity * left * left;
        }
    }
}

/// Widens each column of light as its spell gathers, then thins it out.
fn fade_beams(
    mut commands: Commands,
    time: Res<Time>,
    mut beams: Query<(Entity, &mut Beam, &mut Transform)>,
) {
    for (entity, mut beam, mut transform) in &mut beams {
        beam.age += time.delta_secs();
        let width = if beam.age < beam.lasts {
            let t = beam.age / beam.lasts;
            beam.width * (0.15 + 0.6 * t * t) * (1.0 + 0.08 * (beam.age * 30.0).sin())
        } else {
            let left = 1.0 - (beam.age - beam.lasts) / 0.4;
            if left <= 0.0 {
                commands.entity(entity).despawn();
                continue;
            }
            beam.width * 1.6 * left
        };
        transform.scale.x = width;
        transform.scale.z = width;
    }
}

/// Motes of ether swirl before each other wizard while it holds its staff raised, on the ring.
fn show_tracers(
    mut commands: Commands,
    players: Query<(&shared::players::Player, &Transform), Without<CurrentPlayerMarker>>,
    time: Res<Time>,
    mut looks: ResMut<FxLooks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut tracing = players
        .iter()
        .filter(|(player, _)| player.spellbook.tracing && !player.is_dead())
        .peekable();
    if tracing.peek().is_none() {
        return;
    }
    let mut rng = rand::thread_rng();
    let cube = looks.cube(&mut meshes);
    let ether = looks.glow("spark", &mut materials, glyph_colour(None), 6.0, false);
    let elapsed = time.elapsed_secs();
    let count = (40.0 * time.delta_secs()).ceil() as usize;
    for (player, transform) in tracing {
        let forward = (transform.rotation * Vec3::NEG_Z)
            .with_y(0.0)
            .normalize_or(Vec3::NEG_Z);
        let side = forward.cross(Vec3::Y);
        let centre = player.position + Vec3::Y * 0.5 + forward * 0.8;
        for i in 0..count {
            let angle = elapsed * 4.0 + i as f32 * 2.1 + rng.gen_range(0.0..0.6);
            let at = centre + side * angle.cos() * 0.45 + Vec3::Y * angle.sin() * 0.45;
            commands.queue(spawn_particle(
                cube.clone(),
                ether.clone(),
                at,
                rng.gen_range(0.3..0.6),
                rng.gen_range(0.03..0.06),
                Vec3::Y * 0.3,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The particles of a trail over a second, made in frames of `seconds`.
    fn made_in_a_second(per_frame: f32, seconds: f32) -> usize {
        let mut carry = 0.0;
        let frames = (1.0 / seconds).round() as usize;
        (0..frames)
            .map(|_| trail_count(&mut carry, per_frame, seconds))
            .sum()
    }

    #[test]
    fn a_trail_makes_as_many_particles_a_second_at_any_frame_rate() {
        for per_frame in [1.0, 2.0, 14.0] {
            let at_60 = made_in_a_second(per_frame, 1.0 / 60.0);
            for rate in [30.0, 144.0, 240.0] {
                let made = made_in_a_second(per_frame, 1.0 / rate);
                assert!(
                    made.abs_diff(at_60) <= 1,
                    "{per_frame} at {rate} Hz: {made} against {at_60}"
                );
            }
        }
    }

    #[test]
    fn a_hitch_makes_no_burst_of_particles() {
        let mut carry = 0.0;
        let after_a_hitch = trail_count(&mut carry, 14.0, 2.0);
        let mut carry = 0.0;
        let in_a_tenth = trail_count(&mut carry, 14.0, LONGEST_TRAIL_FRAME);
        assert!(after_a_hitch <= in_a_tenth);
    }
}
