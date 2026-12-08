//! The server's updates of the mobs, turned into entities that move smoothly between them and
//! play the clip of what they do.

use std::collections::HashMap;
use std::time::Duration;

use bevy::prelude::*;
use shared::constants::TICKS_PER_SECOND;
use shared::world::{Coat, ItemId, Leash, MobAction, MobId, MobKind, ServerMob, GROW_TICKS};

/// A young mob first seen this few ticks into its growth was just born, not come into sight.
const BORN_TICKS: u32 = 2 * TICKS_PER_SECOND as u32;

use super::{
    hurt::MobHurt,
    models::{clip_for, model_lift, scene_path, MobAnimations, MobClip},
    MobRoot,
};
use crate::state::GameState;

/// How fast a mob drawn catches up with where the server says it is, per second: the server
/// moves it 20 times a second, the screen many more.
const CATCH_UP_RATE: f32 = 15.0;
/// A mob farther than this from where it is drawn jumps there, in blocks.
const JUMP_DISTANCE: f32 = 4.0;
/// How near, in blocks, and how close in rotation, quaternion component by component, a mob
/// drawn is put right where the server says: too little to be seen.
const SETTLED_DISTANCE: f32 = 1e-4;
const SETTLED_ROTATION: f32 = 1e-5;
/// How long a mob takes to go from one clip to the next.
const CLIP_TRANSITION: Duration = Duration::from_millis(250);

/// The mobs the server told of and not drawn yet, with the server's tick of what it told, the
/// motions it told of since (`MobMotions`), and those it took back (`Removal`). They are kept
/// here from the loading screen on, when no mob is drawn yet.
#[derive(Resource, Default)]
pub struct ClientMobs {
    updated: HashMap<MobId, (u64, ServerMob)>,
    motions: HashMap<MobId, Motion>,
    removed: HashMap<MobId, Removal>,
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
    /// The whole state of the mob `id`, as of the server's tick `tick`.
    pub fn update(&mut self, id: MobId, tick: u64, mob: ServerMob) {
        self.removed.remove(&id);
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
    /// potion's burst.
    pub fn remove(&mut self, id: MobId) {
        self.updated.remove(&id);
        self.motions.remove(&id);
        self.removed.insert(id, Removal::Gone);
    }

    /// The mob `id` was killed: it is drawn falling a moment (`dying`), then vanishes.
    pub fn slain(&mut self, id: MobId) {
        self.updated.remove(&id);
        self.motions.remove(&id);
        self.removed.insert(id, Removal::Slain);
    }

    /// The mob `id` left the view of the client: it is forgotten, with no effect.
    pub fn out_of_view(&mut self, id: MobId) {
        self.updated.remove(&id);
        self.motions.remove(&id);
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
}

/// A mob drawn, and where the server last said it is and what it does.
#[derive(Component, Debug)]
pub struct Mob {
    pub kind: MobKind,
    pub action: MobAction,
    position: Vec3,
    rotation: Quat,
    /// The server's tick of `position`: a motion of an earlier one came late, and is dropped.
    tick: u64,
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
}

/// The model of a mob, a child of its entity, scaled with the mob.
#[derive(Component)]
pub struct MobModel;

/// How big a mob of `server` is drawn, against an adult of its kind.
fn scale_of(server: &ServerMob) -> f32 {
    if server.is_young() {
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
    pub fn of(id: MobId, server: &ServerMob) -> Self {
        Self {
            kind: server.kind,
            action: server.action,
            position: server.position,
            rotation: server.rotation,
            tick: 0,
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
        }
    }

    /// The points of health the server said the mob lost.
    pub fn damage(&self) -> u32 {
        self.damage
    }
}

/// The animation player of a mob's model: the mob it belongs to, the clip it plays, and the
/// nodes of the clips of its graph, which a reload of the content does not change.
#[derive(Component)]
pub struct MobAnimator {
    mob: Entity,
    playing: MobClip,
    nodes: HashMap<MobClip, AnimationNodeIndex>,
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
        if let Some((mut mob, mut transform)) =
            entities.0.get(&id).and_then(|&e| mobs.get_mut(e).ok())
        {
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
            if take_update(&mut mob, &mut transform, tick, &server) {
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
}

/// Takes the motion `motion` of `mob`, unless the mob was told of a later tick.
fn take_motion(mob: &mut Mob, motion: Motion) {
    if motion.tick > mob.tick {
        mob.tick = motion.tick;
        mob.position = motion.position;
        mob.rotation = motion.rotation;
    }
}

/// Takes the update `server` of the mob `mob`, drawn at `transform`, as of the server's tick
/// `tick`: the mob drawn moves on toward where the server says (`smooth_mob_motion`), unless a
/// motion of a later tick came first, but one that went through a portal since the last update
/// (`ServerMob::passes`) is put there at once, turned as it is, rather than eased across the gap
/// between the portals. Returns whether the mob was hurt: whether its damage rose, which starts
/// its red flash.
fn take_update(mob: &mut Mob, transform: &mut Transform, tick: u64, server: &ServerMob) -> bool {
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
    if tick >= mob.tick {
        mob.tick = tick;
        mob.position = server.position;
        mob.rotation = server.rotation;
    }
    if mob.passes != server.passes {
        mob.passes = server.passes;
        transform.translation = mob.position;
        transform.rotation = mob.rotation;
    }
    hurt
}

/// The entity of a mob: its position is the middle of its hitbox, its model stands on the
/// bottom of it.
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
            Mob {
                tick,
                ..Mob::of(id, server)
            },
            Transform::from_translation(server.position).with_rotation(server.rotation),
            Visibility::default(),
            DespawnOnExit(GameState::Game),
            children![(
                WorldAssetRoot(scene),
                MobModel,
                model_transform(server.kind, scale_of(server), server.sitting),
            )],
        ))
        .id()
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

/// Moves each mob drawn toward where the server last said it is. A mob that caught up is put
/// right there, then left alone: its transform is not marked changed again each frame.
pub fn smooth_mob_motion(time: Res<Time>, mut mobs: Query<(&Mob, &mut Transform)>) {
    shared::perf_scope!("client.mobs.smooth_motion");
    let catch_up = 1.0 - (-CATCH_UP_RATE * time.delta_secs()).exp();
    for (mob, mut transform) in &mut mobs {
        let distance = transform.translation.distance(mob.position);
        let translation = if distance > JUMP_DISTANCE || distance < SETTLED_DISTANCE {
            mob.position
        } else {
            transform.translation.lerp(mob.position, catch_up)
        };
        // A quaternion and its opposite are the same rotation
        let settled = transform
            .rotation
            .abs_diff_eq(mob.rotation, SETTLED_ROTATION)
            || transform
                .rotation
                .abs_diff_eq(-mob.rotation, SETTLED_ROTATION);
        let rotation = if settled {
            mob.rotation
        } else {
            transform.rotation.slerp(mob.rotation, catch_up)
        };
        if transform.translation != translation || transform.rotation != rotation {
            transform.translation = translation;
            transform.rotation = rotation;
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
        let wanted = clip_for(mob.kind, mob.action);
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
            AnimationGraphHandle(graph),
            transitions,
            MobAnimator {
                mob: mob_entity,
                playing: clip,
                nodes: kind_animations.nodes.clone(),
            },
        ));
    }
}

/// Plays the clip of what each mob does now.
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
        let clip = clip_for(mob.kind, mob.action);
        if clip == animator.playing {
            continue;
        }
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
/// They are parts of the models of the steeds (`scripts/generate_animals.py`).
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

/// Shows the gear of each steed (`shows_part`) and hides the rest.
pub fn show_saddles(
    mobs: Query<(Entity, &Mob)>,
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
            mobs.remove(1);
            mobs.remove(2);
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
        let mut transform = Transform::default();
        assert!(!take_update(&mut mob, &mut transform, 1, &server));
        server.damage = 3;
        assert!(take_update(&mut mob, &mut transform, 2, &server));
        // The same damage told again, as a moving mob is, is no new hurt
        assert!(!take_update(&mut mob, &mut transform, 3, &server));
        // A mob first seen hurt is not flashing
        assert_eq!(Mob::of(0, &server).hurt_seconds, None);
    }

    #[test]
    fn a_mob_that_went_through_a_portal_is_put_on_the_other_side_at_once() {
        let shown = Vec3::new(1.0, 1.625, -2.6);
        let mut mob = Mob {
            kind: MobKind::Sheep,
            action: MobAction::Walk,
            position: shown,
            rotation: Quat::from_rotation_y(PI),
            tick: 0,
            passes: 0,
            damage: 0,
            hurt_seconds: None,
            scale: 1.0,
            in_love: false,
            tamed: false,
            born: false,
            coat: None,
            saddled: false,
            max_health: 8,
            parries: 0,
            splats: 0,
            angler: None,
            id: 0,
            owner: None,
            sitting: false,
            horse_armour: None,
            chested: false,
            leash: None,
            potion: None,
            hex: Default::default(),
        };
        let mut transform = Transform::from_translation(shown).with_rotation(mob.rotation);
        let mut server = ServerMob {
            action: MobAction::Walk,
            ..ServerMob::new(MobKind::Sheep, shown - Vec3::Z * 0.05)
        };

        // A step on the same side is eased
        take_update(&mut mob, &mut transform, 1, &server);
        assert_eq!(transform.translation, shown);

        // Out of a portal two blocks away, closer than a mob ever jumps by itself, turned west
        server.position = Vec3::new(2.9, 1.625, -1.0);
        server.rotation = Quat::from_rotation_y(-FRAC_PI_2);
        server.passes = 1;
        take_update(&mut mob, &mut transform, 2, &server);
        assert_eq!(transform.translation, server.position);
        assert_eq!(transform.rotation, server.rotation);
        assert_eq!(mob.passes, 1);
    }

    /// The position the mob of id `id` of `app` is told it is at.
    fn told_position(app: &mut App, id: MobId) -> Vec3 {
        let entity = app.world().resource::<MobEntities>().0[&id];
        app.world().get::<Mob>(entity).unwrap().position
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
