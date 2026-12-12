//! The server's updates of the mobs, turned into entities drawn on the timeline of the other
//! players (`interpolation`), between the states of the ticks around the time drawn, which play
//! the clip of what they do.

use std::collections::HashMap;
use web_time::Duration;

use bevy::prelude::*;
use shared::constants::TICKS_PER_SECOND;
use shared::messages::mob::MobEnd;
use shared::world::{Coat, ItemId, Leash, MobAction, MobId, MobKind, ServerMob, GROW_TICKS};

use crate::player::interpolation::{placed, Placement, RemoteClock, Track};

/// A young mob first seen this few ticks into its growth was just born, not come into sight.
const BORN_TICKS: u32 = 2 * TICKS_PER_SECOND as u32;

use super::{
    hurt::MobHurt,
    models::{clip_for, model_lift, scene_path, MobAnimations, MobClip},
    MobRoot,
};
use crate::state::GameState;

/// The most a projectile that landed is drawn on toward where it landed, in ticks of the time
/// drawn ahead of it: past it (the clock reset), it is gone at once.
const MAX_END_WAIT_TICKS: f64 = 60.0;
/// How long a mob takes to go from one clip to the next.
const CLIP_TRANSITION: Duration = Duration::from_millis(250);
/// How many models of mobs are put in the world in a frame, at most (`attach_mob_models`): each
/// spawns a scene of a few dozen entities, and the 50 mobs around a player joining took a frame
/// of 25 to 47 ms at once.
const MODELS_PER_FRAME: usize = 5;

/// The mobs the server told of and not drawn yet, with the server's tick of what it told, the
/// motions it told of since (`MobMotions`), those it took back (`Removal`), and the projectiles
/// that landed, drawn on to where they did (`MobEnd`). They are kept here from the loading
/// screen on, when no mob is drawn yet.
#[derive(Resource, Default)]
pub struct ClientMobs {
    updated: HashMap<MobId, (u64, ServerMob)>,
    motions: HashMap<MobId, Motion>,
    removed: HashMap<MobId, Removal>,
    ends: HashMap<MobId, MobEnd>,
}

/// How a mob the server took back left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Removal {
    /// Only out of the view of the client: it is forgotten, with no effect.
    OutOfView,
    /// Gone from the world: it ends with its effects, a float's reel or a potion's burst.
    Gone,
    /// Killed: it falls on its side before it vanishes (`dying`).
    Slain,
}

/// Where the server said a mob is and how it is turned, on its tick `tick`.
#[derive(Clone, Copy, Debug)]
struct Motion {
    tick: u64,
    position: Vec3,
    rotation: Quat,
}

impl ClientMobs {
    /// Forgets every mob, without their effects: a replay tells the scene again (`replay`).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The whole state of the mob `id`, as of the server's tick `tick`.
    pub fn update(&mut self, id: MobId, tick: u64, mob: ServerMob) {
        self.removed.remove(&id);
        self.ends.remove(&id);
        self.motions.remove(&id);
        self.updated.insert(id, (tick, mob));
    }

    /// Where the mob `id` is, as of the server's tick `tick`, on the unreliable channel: it may
    /// come after a later one, or for a mob the client does not hold, and is then dropped
    /// (`apply_mob_updates`).
    pub fn motion(&mut self, id: MobId, tick: u64, position: Vec3, rotation: Quat) {
        if let Some((told, mob)) = self.updated.get_mut(&id) {
            if tick > *told {
                *told = tick;
                mob.position = position;
                mob.rotation = rotation;
            }
            return;
        }
        let motion = Motion {
            tick,
            position,
            rotation,
        };
        self.motions
            .entry(id)
            .and_modify(|last| {
                if tick > last.tick {
                    *last = motion;
                }
            })
            .or_insert(motion);
    }

    /// The mob `id` is gone from the world: it ends with its effects, a float's reel or a
    /// potion's burst. A projectile that landed (`end`) is first drawn on to where it did, its
    /// state and its motions of before taken, and ends once the time drawn reaches its landing
    /// (`interpolate_mobs`).
    pub fn remove(&mut self, id: MobId, end: Option<MobEnd>) {
        match end {
            Some(end) => {
                self.ends.insert(id, end);
            }
            None => {
                self.updated.remove(&id);
                self.motions.remove(&id);
                self.ends.remove(&id);
                self.removed.insert(id, Removal::Gone);
            }
        }
    }

    /// The mob `id` was killed: it is drawn falling a moment (`dying`), then vanishes.
    pub fn slain(&mut self, id: MobId) {
        self.updated.remove(&id);
        self.motions.remove(&id);
        self.ends.remove(&id);
        self.removed.insert(id, Removal::Slain);
    }

    /// The mob `id` left the view of the client: it is forgotten, with no effect.
    pub fn out_of_view(&mut self, id: MobId) {
        self.updated.remove(&id);
        self.motions.remove(&id);
        self.ends.remove(&id);
        self.removed.insert(id, Removal::OutOfView);
    }
}

/// The entity of each mob drawn.
#[derive(Resource, Default)]
pub struct MobEntities(HashMap<MobId, Entity>);

impl MobEntities {
    /// The entity of the mob `id`, if it is drawn.
    pub fn get(&self, id: MobId) -> Option<Entity> {
        self.0.get(&id).copied()
    }

    /// Forgets every mob drawn, and gives their entities, to be despawned at once: a replay
    /// tells the scene again (`replay`).
    pub fn take_all(&mut self) -> Vec<Entity> {
        self.0.drain().map(|(_, entity)| entity).collect()
    }
}

/// A mob drawn, where the server said it was at the last ticks and what it does.
#[derive(Component, Debug)]
pub struct Mob {
    pub kind: MobKind,
    pub action: MobAction,
    /// Where the server said it was at the last ticks, which it is drawn between: a motion of an
    /// earlier tick than the last came late, and is dropped.
    track: Track<Placement>,
    /// The tick a projectile landed at, where it ends once the time drawn reaches it.
    ends: Option<u64>,
    /// How many portals the server said the mob went through.
    passes: u32,
    /// The points of health the server said the mob lost.
    damage: u32,
    /// The time since the mob was last hurt, while it flashes red (`hurt::flash_hurt_mobs`).
    pub hurt_seconds: Option<f32>,
    /// How big the mob is drawn: smaller while young (`ServerMob::is_young`).
    pub scale: f32,
    /// Whether the mob wants a mate: hearts rise over it (`hearts::show_hearts`).
    pub in_love: bool,
    /// Whether the mob was tamed, an animal or a pack's mob a mod tamed (`mobs::tame`): hearts
    /// burst over it when it is.
    pub tamed: bool,
    /// Whether the mob was first seen just born (`audio::cues`): young, its growth hardly begun.
    pub born: bool,
    /// The coat of a horse, which its model was drawn with.
    pub coat: Option<Coat>,
    /// Whether a horse wears its saddle (`show_saddles`).
    pub saddled: bool,
    /// The points of health the mob has at most, for the mount's bar (`ui::hud::mount`).
    pub max_health: u32,
    /// How many blows the mob parried (`ServerMob::parries`): each change is heard.
    parries: u8,
    /// How many times the mob splatted against a wall (`ServerMob::splats`): each change is
    /// heard and bursts into dust.
    splats: u8,
    /// The name of the player whose rod a float hangs from: its line is drawn to it.
    pub angler: Option<String>,
    /// The id of the mob, which a chest on its back is opened by.
    pub id: MobId,
    /// The name of the player who tamed the animal.
    pub owner: Option<String>,
    /// Whether a tamed wolf or cat sits (`sitting_pose`).
    pub sitting: bool,
    /// The horse armour a horse wears (`show_gear`).
    pub horse_armour: Option<ItemId>,
    /// Whether a donkey or a mule carries a chest (`show_gear`).
    pub chested: bool,
    /// What the lead of the mob is tied to: it is drawn (`draw_leads`).
    pub leash: Option<Leash>,
    /// The splash potion a thrown potion is: its burst is of its colour.
    pub potion: Option<ItemId>,
    /// The hex a spell holds the mob in, frozen or burning (`crate::spells::hexes`).
    pub hex: shared::world::mobs::Hex,
    /// What a giant is and does (`super::giants`): its size, its pose.
    pub giant: Option<shared::world::giants::Giant>,
}

#[cfg(test)]
impl Mob {
    /// Where the server last said the mob was.
    pub fn newest(&self) -> Option<&Placement> {
        self.track.newest()
    }

    /// Whether the mob is a projectile that landed, drawn on to where it did.
    pub fn landing(&self) -> bool {
        self.ends.is_some()
    }
}

/// The model of a mob, a child of its entity, scaled with the mob.
#[derive(Component)]
pub struct MobModel;

/// The scene of the model of a mob not drawn yet, loading: `attach_mob_models` puts it in the
/// world once it is loaded, a few a frame, the nearest first.
#[derive(Component)]
pub struct PendingModel(Handle<WorldAsset>);

/// How big a mob of `server` is drawn, against an adult of its kind: a giant at its size
/// against its model's (`Giant::scale`), a boulder as big as its titan threw it.
fn scale_of(server: &ServerMob) -> f32 {
    if let Some(giant) = &server.giant {
        giant.scale(server.kind)
    } else if server.is_young() || server.kind == MobKind::Boulder {
        server.height / server.kind.size().y
    } else {
        1.0
    }
}

/// The transform of the model of a mob of `kind` drawn at `scale`: standing on the bottom of
/// its hitbox; one that sits leans back on its hind legs, its rump lowered.
pub(super) fn model_transform(kind: MobKind, scale: f32, sitting: bool) -> Transform {
    let standing = Transform::from_xyz(0.0, -(kind.size().y / 2.0 + model_lift(kind)) * scale, 0.0)
        .with_scale(Vec3::splat(scale));
    // A training dummy's flag says it spars (`server::mob::dummy::spars`): it never sits
    if !sitting || !kind.sits() {
        return standing;
    }
    // The model faces -Z: raising its front turns it about +X, pivoting on its hind feet
    let size = kind.size() * scale;
    let hind = Vec3::new(0.0, standing.translation.y, size.z * 0.35);
    let tilt = Quat::from_rotation_x(SIT_TILT);
    let lowered = Vec3::Y * (size.y * 0.18);
    Transform {
        translation: hind + tilt * (standing.translation - hind) - lowered,
        rotation: tilt,
        scale: standing.scale,
    }
}

/// How far a sitting wolf or cat leans back, in radians.
const SIT_TILT: f32 = 0.45;

impl Mob {
    /// A mob first seen as `server` says it is, which is no hurt.
    #[cfg(test)]
    pub fn of(id: MobId, server: &ServerMob) -> Self {
        Self::seen(id, 0, server)
    }

    /// A mob first seen as `server` says it is at the server's tick `tick`.
    pub fn seen(id: MobId, tick: u64, server: &ServerMob) -> Self {
        let mut track = Track::default();
        track.push(Placement {
            tick,
            position: server.position,
            rotation: server.rotation,
            passes: server.passes,
        });
        Self {
            kind: server.kind,
            action: server.action,
            track,
            ends: None,
            passes: server.passes,
            damage: server.damage,
            hurt_seconds: None,
            scale: scale_of(server),
            in_love: server.in_love > 0,
            tamed: server.owner.is_some() && (server.kind.is_animal() || server.kind.is_scripted()),
            born: server.is_young() && server.growing + BORN_TICKS >= GROW_TICKS,
            coat: server.horse.map(|traits| traits.coat),
            saddled: server.saddled,
            max_health: server.max_health(),
            parries: server.parries,
            splats: server.splats,
            angler: server
                .owner
                .clone()
                .filter(|_| server.kind == MobKind::Bobber),
            id,
            owner: server.owner.clone(),
            sitting: server.sitting,
            horse_armour: server.horse_armour,
            chested: server.pack.is_some(),
            leash: server.leash.clone(),
            potion: server.potion,
            hex: server.hex,
            giant: server.giant.clone(),
        }
    }

    /// The points of health the server said the mob lost.
    pub fn damage(&self) -> u32 {
        self.damage
    }

    /// Where the mob is drawn at the time `render_tick`, and how it is turned: between the
    /// states the server sent of the ticks around it, at the last one past them; at the newest
    /// before the first snapshot.
    pub fn placed(&self, render_tick: Option<f64>) -> Option<(Vec3, Quat)> {
        placed(&self.track, render_tick)
    }

    /// Whether a projectile that landed has been drawn to where it did at the time
    /// `render_tick`, and goes.
    pub fn has_ended(&self, render_tick: Option<f64>) -> bool {
        let Some(end) = self.ends else {
            return false;
        };
        render_tick
            .is_none_or(|drawn| drawn >= end as f64 || end as f64 - drawn > MAX_END_WAIT_TICKS)
    }

    /// Takes the landing `end` of a projectile: it is drawn on to there.
    fn end(&mut self, end: MobEnd) {
        let rotation = self
            .track
            .newest()
            .map_or(Quat::IDENTITY, |newest| newest.rotation);
        self.track.push(Placement {
            tick: end.tick,
            position: end.at,
            rotation,
            passes: self.passes,
        });
        self.ends = Some(end.tick);
    }
}

/// The animation player of a mob's model: the mob it belongs to, the clip it plays, and the
/// nodes of the clips of its graph, which a reload of the content does not change.
#[derive(Component)]
pub struct MobAnimator {
    pub(super) mob: Entity,
    pub(super) playing: MobClip,
    /// The poses a giant had started when its clip was last started (`Giant::poses`): a new
    /// one starts its clip again, a second roar too.
    poses: u8,
    pub(super) nodes: HashMap<MobClip, AnimationNodeIndex>,
    /// The graph of the clips, kept while the player is frozen without it (`culling`).
    pub(super) graph: Handle<AnimationGraph>,
}

#[cfg(test)]
impl MobAnimator {
    /// The animator of the model of `mob`, playing its idle clip of `graph`.
    pub(super) fn new(mob: Entity, graph: Handle<AnimationGraph>) -> Self {
        Self {
            mob,
            playing: MobClip::Idle,
            poses: 0,
            nodes: HashMap::new(),
            graph,
        }
    }
}

pub fn apply_mob_updates(
    mut commands: Commands,
    mut client_mobs: ResMut<ClientMobs>,
    mut entities: ResMut<MobEntities>,
    mut mobs: Query<(&mut Mob, &mut Transform)>,
    models: Query<(), With<MobModel>>,
    children: Query<&Children>,
    asset_server: Res<AssetServer>,
    mut hurts: MessageWriter<MobHurt>,
    mut sounds: MessageWriter<crate::audio::PlaySound>,
    mut bites: MessageWriter<super::fishing::BobberBite>,
    mut bursts: MessageWriter<super::potions::PotionBurst>,
) {
    shared::perf_scope!("client.mobs.apply_updates");
    use crate::audio::{PlaySound, Sound};
    for (id, removal) in std::mem::take(&mut client_mobs.removed) {
        if let Some(entity) = entities.0.remove(&id) {
            if removal == Removal::Slain {
                // A boat or a minecart broken does not fall: it is gone at once
                if let Some((mob, transform)) = mobs
                    .get(entity)
                    .ok()
                    .filter(|(mob, _)| !mob.kind.is_vehicle())
                {
                    // The blow that killed it is heard, as the others
                    hurts.write(MobHurt {
                        kind: mob.kind,
                        at: transform.translation,
                        struck: None,
                    });
                    super::dying::fall(&mut commands, entity, mob, transform, (&children, &models));
                    continue;
                }
            }
            // A float drawn in winds the reel
            if let Some((mob, transform)) =
                mobs.get(entity).ok().filter(|_| removal == Removal::Gone)
            {
                if mob.kind == MobKind::Bobber {
                    sounds.write(PlaySound::at(Sound::FishingReel, transform.translation));
                }
                // A splash potion bursts where it ends
                if mob.kind == MobKind::ThrownPotion {
                    sounds.write(PlaySound::at(Sound::PotionShatter, transform.translation));
                    bursts.write(super::potions::PotionBurst {
                        at: transform.translation,
                        potion: mob.potion,
                        color: None,
                    });
                }
                // A rift pearl lands: a snap and a puff of sparks, where its thrower comes
                if mob.kind == MobKind::ThrownPearl {
                    sounds.write(PlaySound::at(Sound::PearlLand, transform.translation));
                    bursts.write(super::potions::PotionBurst {
                        at: transform.translation,
                        potion: None,
                        color: Some(super::potions::PEARL_SPARKS),
                    });
                }
            }
            commands.entity(entity).despawn();
        }
    }
    for (id, (tick, server)) in std::mem::take(&mut client_mobs.updated) {
        if let Some((mut mob, _)) = entities.0.get(&id).and_then(|&e| mobs.get_mut(e).ok()) {
            if mob.parries != server.parries {
                mob.parries = server.parries;
                sounds.write(crate::audio::PlaySound::at(
                    crate::audio::Sound::ShieldBlock,
                    server.position,
                ));
            }
            // Thrown into a wall, it splats: a thud and the dust of the wall
            if mob.splats != server.splats {
                mob.splats = server.splats;
                sounds.write(PlaySound::at(Sound::SlamThud, server.position));
                bursts.write(super::potions::PotionBurst {
                    at: server.position,
                    potion: None,
                    color: Some(super::strikes::SPLAT_DUST),
                });
            }
            // A fish bites: the float plunges with a plop and bubbles
            if server.kind == MobKind::Bobber
                && server.action == MobAction::Attack
                && mob.action != MobAction::Attack
            {
                sounds.write(PlaySound::at(Sound::FishingBite, server.position));
                bites.write(super::fishing::BobberBite {
                    at: server.position,
                });
            }
            if take_update(&mut mob, tick, &server) {
                hurts.write(MobHurt {
                    kind: server.kind,
                    at: server.position,
                    struck: server.struck,
                });
            }
            continue;
        }
        if server.kind == MobKind::Bobber {
            sounds.write(PlaySound::at(Sound::FishingCast, server.position));
        }
        if server.kind == MobKind::ThrownPearl {
            sounds.write(PlaySound::at(Sound::PearlThrow, server.position));
        }
        let entity = spawn_mob(&mut commands, id, tick, &server, &asset_server);
        entities.0.insert(id, entity);
    }
    // After the states: a motion of a mob not drawn, or older than what the mob drawn was told,
    // is dropped
    for (id, motion) in std::mem::take(&mut client_mobs.motions) {
        if let Some((mut mob, _)) = entities.0.get(&id).and_then(|&e| mobs.get_mut(e).ok()) {
            take_motion(&mut mob, motion);
        }
    }
    // Then where the projectiles landed: drawn on to there, then gone
    for (id, end) in std::mem::take(&mut client_mobs.ends) {
        match entities.0.get(&id).and_then(|&e| mobs.get_mut(e).ok()) {
            Some((mut mob, _)) => mob.end(end),
            None => {
                client_mobs.updated.remove(&id);
                client_mobs.removed.insert(id, Removal::Gone);
            }
        }
    }
}

/// Takes the motion `motion` of `mob`, unless the mob was told of a later tick.
fn take_motion(mob: &mut Mob, motion: Motion) {
    let passes = mob.passes;
    mob.track.push(Placement {
        tick: motion.tick,
        position: motion.position,
        rotation: motion.rotation,
        passes,
    });
}

/// Takes the update `server` of the mob `mob` as of the server's tick `tick`: the mob is drawn
/// on to where the server says (`interpolate_mobs`), unless a motion of a later tick came first,
/// but one that went through a portal since the last update (`ServerMob::passes`) is put there
/// at once, turned as it is, rather than eased across the gap between the portals. Returns
/// whether the mob was hurt: whether its damage rose, which starts its red flash.
fn take_update(mob: &mut Mob, tick: u64, server: &ServerMob) -> bool {
    let hurt = server.damage > mob.damage;
    mob.damage = server.damage;
    if hurt {
        mob.hurt_seconds = Some(0.0);
    }
    mob.action = server.action;
    mob.scale = scale_of(server);
    mob.in_love = server.in_love > 0;
    mob.tamed = server.owner.is_some() && (server.kind.is_animal() || server.kind.is_scripted());
    mob.saddled = server.saddled;
    mob.owner.clone_from(&server.owner);
    mob.sitting = server.sitting;
    mob.hex = server.hex;
    mob.horse_armour = server.horse_armour;
    mob.chested = server.pack.is_some();
    mob.leash.clone_from(&server.leash);
    mob.max_health = server.max_health();
    mob.giant.clone_from(&server.giant);
    mob.passes = server.passes;
    mob.track.push(Placement {
        tick,
        position: server.position,
        rotation: server.rotation,
        passes: server.passes,
    });
    hurt
}

/// The entity of a mob: its position is the middle of its hitbox, its model stands on the
/// bottom of it, once its scene is loaded and its turn comes (`attach_mob_models`).
fn spawn_mob(
    commands: &mut Commands,
    id: MobId,
    tick: u64,
    server: &ServerMob,
    asset_server: &AssetServer,
) -> Entity {
    let path = scene_path(server.kind, server.horse.map(|traits| traits.coat));
    let scene = asset_server.load(GltfAssetLabel::Scene(0).from_asset(path));
    commands
        .spawn((
            MobRoot,
            Mob::seen(id, tick, server),
            Transform::from_translation(server.position).with_rotation(server.rotation),
            Visibility::default(),
            DespawnOnExit(GameState::Game),
            PendingModel(scene),
        ))
        .id()
}

/// Puts in the world the models of the mobs whose scenes are loaded, `MODELS_PER_FRAME` at most
/// in a frame, the nearest to the camera first: the scenes of many mobs spawned in one frame
/// made a long one. A scene that failed to load is put in too, as it was before, to show nothing.
pub fn attach_mob_models(
    mut commands: Commands,
    pending: Query<(Entity, &Mob, &Transform, &PendingModel)>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<crate::portal::PortalCamera>)>,
    asset_server: Res<AssetServer>,
) {
    use bevy::asset::RecursiveDependencyLoadState;
    if pending.is_empty() {
        return;
    }
    let eye = cameras.iter().next().map(GlobalTransform::translation);
    let mut ready: Vec<(f32, Entity, &Mob, &PendingModel)> = pending
        .iter()
        .filter(|(.., model)| {
            matches!(
                asset_server.recursive_dependency_load_state(&model.0),
                RecursiveDependencyLoadState::Loaded | RecursiveDependencyLoadState::Failed(_)
            )
        })
        .map(|(entity, mob, transform, model)| {
            let distance = eye.map_or(0.0, |eye| eye.distance_squared(transform.translation));
            (distance, entity, mob, model)
        })
        .collect();
    if ready.len() > MODELS_PER_FRAME {
        ready.select_nth_unstable_by(MODELS_PER_FRAME, |a, b| a.0.total_cmp(&b.0));
        ready.truncate(MODELS_PER_FRAME);
    }
    for (_, entity, mob, model) in ready {
        commands
            .entity(entity)
            .remove::<PendingModel>()
            .with_child((
                WorldAssetRoot(model.0.clone()),
                MobModel,
                model_transform(mob.kind, mob.scale, mob.sitting),
            ));
    }
}

/// Scales the model of each mob that grew up, or was first drawn young.
pub fn scale_mob_models(
    mobs: Query<(&Mob, &Children), Changed<Mob>>,
    mut models: Query<&mut Transform, With<MobModel>>,
) {
    for (mob, children) in &mobs {
        for &child in children {
            if let Ok(mut transform) = models.get_mut(child) {
                let wanted = model_transform(mob.kind, mob.scale, mob.sitting);
                if *transform != wanted {
                    *transform = wanted;
                }
            }
        }
    }
}

/// Places each mob drawn where it was at the time drawn (`RemoteClock::render_tick`), on the
/// timeline of the other players, between the states the server sent of the ticks around it; a
/// projectile that landed goes once the time drawn reaches its landing, where it ends with its
/// effects. A mob that stands is left alone: its transform is not marked changed again.
pub fn interpolate_mobs(
    time: Res<Time<Real>>,
    clock: Option<Res<RemoteClock>>,
    mut client_mobs: ResMut<ClientMobs>,
    mut mobs: Query<(&mut Mob, &mut Transform)>,
) {
    shared::perf_scope!("client.mobs.interpolate");
    let render_tick = clock.and_then(|clock| clock.render_tick(time.elapsed_secs_f64()));
    for (mut mob, mut transform) in &mut mobs {
        if let Some(render_tick) = render_tick {
            if mob.track.has_past(render_tick) {
                mob.bypass_change_detection()
                    .track
                    .forget_before(render_tick);
            }
        }
        if let Some((translation, rotation)) = mob.placed(render_tick) {
            if transform.translation != translation || transform.rotation != rotation {
                transform.translation = translation;
                transform.rotation = rotation;
            }
        }
        if mob.has_ended(render_tick) {
            client_mobs.removed.insert(mob.id, Removal::Gone);
        }
    }
}

/// Gives the animation player of a model just loaded the graph of its mob, and starts the clip
/// of what the mob does.
pub fn setup_mob_animators(
    mut commands: Commands,
    mut players: Query<(Entity, &mut AnimationPlayer), Added<AnimationPlayer>>,
    parents: Query<&ChildOf>,
    mobs: Query<&Mob>,
    mut animations: ResMut<MobAnimations>,
    asset_server: Res<AssetServer>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    for (entity, mut player) in &mut players {
        let Some((mob_entity, mob)) = parents
            .iter_ancestors(entity)
            .find_map(|ancestor| mobs.get(ancestor).ok().map(|mob| (ancestor, mob)))
        else {
            continue;
        };
        let kind_animations = animations.of(mob.kind, &asset_server, &mut graphs);
        let graph = kind_animations.graph.clone();
        // the graph and the clip read the content apart: should a reload come between them,
        // the graph's Idle, which every model has (`shared::content::mobs`)
        let wanted = clip_of(mob);
        let Some((clip, &node)) = [wanted, MobClip::Idle]
            .into_iter()
            .find_map(|clip| Some((clip, kind_animations.nodes.get(&clip)?)))
        else {
            continue;
        };

        let mut transitions = AnimationTransitions::new();
        // The clips start through the transitions, which would be confused by a clip started
        // on the player directly
        let active = transitions.play(&mut player, node, Duration::ZERO);
        if !clip.plays_once() {
            active.repeat();
        }
        commands.entity(entity).insert((
            AnimationGraphHandle(graph.clone()),
            transitions,
            MobAnimator {
                mob: mob_entity,
                playing: clip,
                poses: poses_of(mob),
                nodes: kind_animations.nodes.clone(),
                graph,
            },
        ));
    }
}

/// The clip `mob` plays: a giant's, that of its pose (`GiantPose::clip`); any other's, that of
/// what it does (`clip_for`).
pub(super) fn clip_of(mob: &Mob) -> MobClip {
    match &mob.giant {
        Some(giant) => giant.pose.clip(),
        None => clip_for(mob.kind, mob.action),
    }
}

/// How many poses a giant started (`Giant::poses`); 0 for any other mob.
fn poses_of(mob: &Mob) -> u8 {
    mob.giant.as_ref().map_or(0, |giant| giant.poses)
}

/// Plays the clip of what each mob does now; a giant's again at each pose it starts, so that a
/// second roar is seen as the first.
pub fn play_mob_clips(
    mut animators: Query<(
        &mut MobAnimator,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
    )>,
    mobs: Query<&Mob>,
) {
    shared::perf_scope!("client.mobs.clips");
    for (mut animator, mut player, mut transitions) in &mut animators {
        let Ok(mob) = mobs.get(animator.mob) else {
            continue;
        };
        let clip = clip_of(mob);
        let poses = poses_of(mob);
        if clip == animator.playing && poses == animator.poses {
            continue;
        }
        animator.poses = poses;
        // a clip its model lacked before a reload stays unplayed until the model is drawn anew
        let Some(&node) = animator.nodes.get(&clip) else {
            continue;
        };
        let active = transitions.play(&mut player, node, CLIP_TRANSITION);
        if !clip.plays_once() {
            active.repeat();
        }
        animator.playing = clip;
    }
}

/// A mob the local player just struck, whose clip holds still a moment (`player::blows`): the
/// seconds left.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct MobHold(pub f32);

/// Holds the clips of the mobs struck while their `MobHold` lasts, and lets them go on after.
pub fn hold_struck_mobs(
    mut commands: Commands,
    time: Res<Time>,
    mut holds: Query<(Entity, &mut MobHold)>,
    mut animators: Query<(&MobAnimator, &mut AnimationPlayer)>,
) {
    for (_, mut hold) in &mut holds {
        hold.0 -= time.delta_secs();
    }
    for (animator, mut player) in &mut animators {
        let Ok((_, hold)) = holds.get(animator.mob) else {
            continue;
        };
        let held = hold.0 > 0.0;
        if held && !player.all_paused() {
            player.pause_all();
        } else if !held && player.all_paused() {
            player.resume_all();
        }
    }
    for (entity, hold) in &holds {
        if hold.0 <= 0.0 {
            commands.entity(entity).remove::<MobHold>();
        }
    }
}

/// Whether the part `name` of the model of `mob` shows: the saddle of a saddled steed, the
/// horse armour a horse wears, the chest a donkey or a mule carries; every other part always.
/// They are parts of the models of the steeds (`tools/assetgen/generate_animals.py`).
pub fn shows_part(mob: &Mob, name: &str) -> bool {
    match name {
        "saddle" => mob.saddled,
        "chest" => mob.chested,
        _ => match name.strip_prefix("armour_") {
            Some(material) => mob
                .horse_armour
                .is_some_and(|armour| armour_part(armour) == material),
            None => true,
        },
    }
}

/// The name of the part of the horse's model that shows `armour`, after `armour_`.
fn armour_part(armour: ItemId) -> &'static str {
    match armour {
        ItemId::LeatherHorseArmour => "leather",
        ItemId::IronHorseArmour => "iron",
        ItemId::GoldHorseArmour => "gold",
        _ => "diamond",
    }
}

/// Shows the gear of each steed (`shows_part`) and hides the rest: of a steed told of anew, or
/// whose model was just spawned (`ModelReady`).
#[allow(clippy::type_complexity)]
pub fn show_saddles(
    mobs: Query<(Entity, &Mob), Or<(Changed<Mob>, Added<super::culling::ModelReady>)>>,
    children: Query<&Children>,
    mut parts: Query<(&Name, &mut Visibility), Without<Mob>>,
) {
    for (entity, mob) in &mobs {
        if !mob.kind.is_steed() {
            continue;
        }
        for descendant in children.iter_descendants(entity) {
            if let Ok((name, mut visibility)) = parts.get_mut(descendant) {
                let wanted = if shows_part(mob, name.as_str()) {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                visibility.set_if_neq(wanted);
            }
        }
    }
}

/// Puts the mount the local player drives under it, where its prediction says, rather than
/// where the server last said: the mount would trail behind its rider.
pub fn place_ridden_mount(
    local: Query<&shared::players::Player, With<crate::player::CurrentPlayerMarker>>,
    entities: Res<MobEntities>,
    mut mobs: Query<&mut Transform, With<Mob>>,
) {
    let Ok(player) = local.single() else {
        return;
    };
    let Some(riding) = player.riding.filter(|riding| !riding.is_carried()) else {
        return;
    };
    let Some(mut transform) = entities.get(riding.mob).and_then(|e| mobs.get_mut(e).ok()) else {
        return;
    };
    transform.translation = player.position - riding.seat_offset();
    transform.rotation = Quat::from_rotation_y(riding.heading);
}

/// Forgets the mobs of a session that ended: their entities are despawned with the game.
pub fn forget_mobs(mut client_mobs: ResMut<ClientMobs>, mut entities: ResMut<MobEntities>) {
    *client_mobs = ClientMobs::default();
    entities.0.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, PI};

    /// An app that applies the mob updates, holding a thrown potion and a float drawn, of ids
    /// 1 and 2.
    fn app_with_a_potion_and_a_float() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_resource::<ClientMobs>()
            .init_resource::<MobEntities>()
            .add_message::<MobHurt>()
            .add_message::<crate::audio::PlaySound>()
            .add_message::<super::super::fishing::BobberBite>()
            .add_message::<super::super::potions::PotionBurst>()
            .add_systems(Update, apply_mob_updates);
        for (id, kind) in [(1, MobKind::ThrownPotion), (2, MobKind::Bobber)] {
            let server = ServerMob::new(kind, Vec3::X * id as f32);
            let entity = app
                .world_mut()
                .spawn((Mob::of(id, &server), Transform::default()))
                .id();
            app.world_mut()
                .resource_mut::<MobEntities>()
                .0
                .insert(id, entity);
        }
        app
    }

    /// The sounds and the potion bursts of the last update of `app`.
    fn effects(app: &mut App) -> (usize, usize) {
        let world = app.world_mut();
        let sounds = world
            .resource_mut::<Messages<crate::audio::PlaySound>>()
            .drain()
            .count();
        let bursts = world
            .resource_mut::<Messages<super::super::potions::PotionBurst>>()
            .drain()
            .count();
        (sounds, bursts)
    }

    #[test]
    fn a_mob_out_of_view_is_forgotten_without_the_effects_of_one_that_ends() {
        let mut app = app_with_a_potion_and_a_float();
        {
            let mut mobs = app.world_mut().resource_mut::<ClientMobs>();
            mobs.out_of_view(1);
            mobs.out_of_view(2);
        }
        app.update();
        assert_eq!(effects(&mut app), (0, 0));
        assert!(app.world().resource::<MobEntities>().0.is_empty());
        assert_eq!(app.world_mut().query::<&Mob>().iter(app.world()).count(), 0);

        // Gone from the world, the potion shatters and bursts, the float winds the reel
        let mut app = app_with_a_potion_and_a_float();
        {
            let mut mobs = app.world_mut().resource_mut::<ClientMobs>();
            mobs.remove(1, None);
            mobs.remove(2, None);
        }
        app.update();
        assert_eq!(effects(&mut app), (2, 1));
        assert!(app.world().resource::<MobEntities>().0.is_empty());
    }

    #[test]
    fn a_mob_killed_leaves_a_corpse_and_its_blow_is_heard() {
        let mut app = app_with_a_potion_and_a_float();
        let server = ServerMob::new(MobKind::Pig, Vec3::Y);
        let pig = app
            .world_mut()
            .spawn((Mob::of(3, &server), Transform::default()))
            .id();
        app.world_mut()
            .resource_mut::<MobEntities>()
            .0
            .insert(3, pig);
        app.world_mut().resource_mut::<ClientMobs>().slain(3);
        app.update();
        assert!(!app.world().resource::<MobEntities>().0.contains_key(&3));
        assert!(app.world().get_entity(pig).is_err());
        let corpses = app
            .world_mut()
            .query::<&super::super::dying::Corpse>()
            .iter(app.world())
            .count();
        assert_eq!(corpses, 1);
        let hurts = app
            .world_mut()
            .resource_mut::<Messages<MobHurt>>()
            .drain()
            .count();
        assert_eq!(hurts, 1);
    }

    #[test]
    fn an_update_that_raises_the_damage_of_a_mob_is_a_hurt() {
        let mut server = ServerMob::new(MobKind::Pig, Vec3::ZERO);
        let mut mob = Mob::of(0, &server);
        assert!(!take_update(&mut mob, 1, &server));
        server.damage = 3;
        assert!(take_update(&mut mob, 2, &server));
        // The same damage told again, as a moving mob is, is no new hurt
        assert!(!take_update(&mut mob, 3, &server));
        // A mob first seen hurt is not flashing
        assert_eq!(Mob::of(0, &server).hurt_seconds, None);
    }

    #[test]
    fn a_mob_that_went_through_a_portal_is_put_on_the_other_side_at_once() {
        let shown = Vec3::new(1.0, 1.625, -2.6);
        let mut server = ServerMob {
            action: MobAction::Walk,
            rotation: Quat::from_rotation_y(PI),
            ..ServerMob::new(MobKind::Sheep, shown)
        };
        let mut mob = Mob::seen(0, 3, &server);

        // A step on the same side is eased
        server.position = shown - Vec3::Z * 0.3;
        take_update(&mut mob, 6, &server);
        let (eased, _) = mob.placed(Some(4.5)).unwrap();
        assert!(
            (eased - (shown - Vec3::Z * 0.15)).length() < 1e-5,
            "{eased}"
        );

        // Out of a portal two blocks away, closer than a mob ever jumps by itself, turned west:
        // drawn there at once, whatever the time drawn
        server.position = Vec3::new(2.9, 1.625, -1.0);
        server.rotation = Quat::from_rotation_y(-FRAC_PI_2);
        server.passes = 1;
        take_update(&mut mob, 9, &server);
        for drawn in [5.0, 7.5, 9.0] {
            assert_eq!(
                mob.placed(Some(drawn)),
                Some((server.position, server.rotation))
            );
        }
        assert_eq!(mob.passes, 1);
    }

    #[test]
    fn a_bolt_at_55_blocks_a_second_glides_without_a_snap_to_where_it_landed() {
        use crate::player::interpolation::{RemoteClock, TICK_SECS};
        // A bolt flying east at 55 blocks a second, its motions at every real-time tick, 60 ms
        // away with up to 10 ms of jitter, drawn at 144 frames a second; it lands on a wall at
        // x = 30 at tick 33, its last motion at tick 32
        let speed = 55.0 * TICK_SECS as f32;
        let at = |tick: u64| Vec3::new(tick as f32 * speed, 70.0, 0.0);
        let wall = Vec3::new(30.0, 70.0, 0.0);
        let mut clock = RemoteClock::default();
        let mut mobs = ClientMobs::default();
        let server = ServerMob::new(MobKind::Arrow, at(0));
        let mut bolt = Mob::seen(1, 0, &server);
        let mut arrivals: Vec<(f64, u64)> = (1..=33)
            .map(|tick| {
                let jitter = 0.01 * ((tick * 7919) % 13) as f64 / 13.0;
                (tick as f64 * TICK_SECS + 0.06 + jitter, tick)
            })
            .collect();
        arrivals.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut drawn: Vec<Vec3> = Vec::new();
        let mut gone = None;
        let mut frame = 0.0;
        while frame < 1.5 && gone.is_none() {
            frame += 1.0 / 144.0;
            while arrivals
                .first()
                .is_some_and(|(arrives, _)| *arrives <= frame)
            {
                let (_, tick) = arrivals.remove(0);
                clock.observe(frame, tick);
                if tick < 33 {
                    mobs.motion(1, tick, at(tick), Quat::IDENTITY);
                } else {
                    mobs.remove(1, Some(MobEnd { tick, at: wall }));
                }
            }
            for (_, motion) in std::mem::take(&mut mobs.motions) {
                take_motion(&mut bolt, motion);
            }
            for (_, end) in std::mem::take(&mut mobs.ends) {
                bolt.end(end);
            }
            let render_tick = clock.render_tick(frame);
            if let Some(render_tick) = render_tick {
                bolt.track.forget_before(render_tick);
            }
            drawn.push(bolt.placed(render_tick).unwrap().0);
            if bolt.has_ended(render_tick) {
                gone = Some(frame);
            }
        }
        assert!(gone.is_some(), "it went");
        // It glides: never back, never a step of more than three frames of its flight
        let most = 3.0 * 55.0 / 144.0;
        for pair in drawn.windows(2) {
            let step = pair[1].x - pair[0].x;
            assert!((-1e-4..most).contains(&step), "a snap of {step}");
        }
        // and it reached the wall before it went
        assert_eq!(*drawn.last().unwrap(), wall);
    }

    /// The position the mob of id `id` of `app` was last told it is at.
    fn told_position(app: &mut App, id: MobId) -> Vec3 {
        let entity = app.world().resource::<MobEntities>().0[&id];
        app.world()
            .get::<Mob>(entity)
            .unwrap()
            .placed(None)
            .unwrap()
            .0
    }

    #[test]
    fn a_motion_older_than_what_a_mob_was_told_or_of_a_mob_not_held_is_dropped() {
        let mut app = app_with_a_potion_and_a_float();
        let at = |x: f32| Vec3::new(x, 0.0, 0.0);
        {
            let mut mobs = app.world_mut().resource_mut::<ClientMobs>();
            mobs.motion(1, 10, at(10.0), Quat::IDENTITY);
            // came late, after the motion of tick 10
            mobs.motion(1, 9, at(9.0), Quat::IDENTITY);
            // a mob the client does not hold
            mobs.motion(77, 10, at(5.0), Quat::IDENTITY);
        }
        app.update();
        assert_eq!(told_position(&mut app, 1), at(10.0));
        assert!(!app.world().resource::<MobEntities>().0.contains_key(&77));
        app.world_mut()
            .resource_mut::<ClientMobs>()
            .motion(1, 8, at(8.0), Quat::IDENTITY);
        app.update();
        assert_eq!(told_position(&mut app, 1), at(10.0));

        // A state of tick 12, then a motion of tick 11 that came after it: the state stands
        let state = ServerMob::new(MobKind::ThrownPotion, at(12.0));
        {
            let mut mobs = app.world_mut().resource_mut::<ClientMobs>();
            mobs.update(1, 12, state);
            mobs.motion(1, 11, at(11.0), Quat::IDENTITY);
        }
        app.update();
        assert_eq!(told_position(&mut app, 1), at(12.0));
        app.world_mut()
            .resource_mut::<ClientMobs>()
            .motion(1, 13, at(13.0), Quat::IDENTITY);
        app.update();
        assert_eq!(told_position(&mut app, 1), at(13.0));

        // A motion after the mob was taken back is dropped: it is not drawn again
        {
            let mut mobs = app.world_mut().resource_mut::<ClientMobs>();
            mobs.out_of_view(1);
            mobs.motion(1, 14, at(14.0), Quat::IDENTITY);
        }
        app.update();
        assert!(!app.world().resource::<MobEntities>().0.contains_key(&1));
    }

    #[test]
    fn a_motion_of_a_mob_not_drawn_yet_moves_the_state_it_will_be_drawn_with() {
        let mut mobs = ClientMobs::default();
        mobs.update(5, 3, ServerMob::new(MobKind::Pig, Vec3::ZERO));
        mobs.motion(5, 4, Vec3::ONE, Quat::IDENTITY);
        mobs.motion(5, 2, Vec3::NEG_ONE, Quat::IDENTITY);
        let (tick, mob) = &mobs.updated[&5];
        assert_eq!((*tick, mob.position), (4, Vec3::ONE));
    }
}
