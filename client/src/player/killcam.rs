//! The killcam (`docs/rfcs/combat.md`, F3): slain by another player under crossing blades,
//! this player sees the last `TAPE_SECONDS` before its death again from its killer's eyes,
//! before the death screen. The client keeps them itself: a sample of every player it sees each
//! `SAMPLE_SECONDS` (`Tape`), with the blows of the moment (`PlayerStruckSeen`). At the death, the
//! killer and the victim come back as replays of themselves (`ghost`, `GhostStyle::Replay`) fed
//! with those samples, the camera at the killer's eyes, its body hidden, as a shot of the camera
//! (`camera::shot`): in bands, its line naming the killer, the bodies of the players hidden, the
//! jump key or a click skipping it. The view model is the killer's meanwhile: its arms, what it
//! held, its blows and its guard (`hold_the_killers_weapon`). The server is told nothing and sends nothing more.

use std::collections::{HashMap, VecDeque};

use bevy::prelude::*;
use shared::messages::{
    CameraShotView, CameraSubjectView, GhostFrame, GhostGear, GhostStyle, GhostView, LangText,
    PlayerId,
};
use shared::players::bow::{draw_stage_of, full_draw_ms, power_of};
use shared::players::constants::EYE_HEIGHT;
use shared::players::game_mode::DeathCause;
use shared::players::hands::Hand;
use shared::players::Player;
use shared::world::CombatStyle;

use super::armour::Worn;
use super::ghost::{Ghost, GhostUpdate};
use super::hand::{
    draw_bow, guard_melee, hand_offset, view_model_transform, HandMotion, HeldItem, ItemHolder,
    SkinMaterial, ViewModel, ViewModelArm, ViewModelMaterials,
};
use super::model::PlayerAnimation;
use super::off_hand::{off_hand_transform, OffHandArm, OffHandItem, OffHandViewModel};
use super::CurrentPlayerMarker;
use super::PlayerLabel;
use crate::camera::shot::Shot;
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::mob::strikes::PlayerStruckSeen;
use crate::state::KeyMap;

/// How long a stretch the tape keeps, and plays back, in seconds.
pub const TAPE_SECONDS: f32 = 3.0;
/// The seconds between two samples: a tick of the server, as the replays of the ghosts expect.
pub const SAMPLE_SECONDS: f32 = 0.05;
/// How long the last picture holds once the tape ran out, the victim fallen.
pub const HOLD_SECONDS: f32 = 0.6;
/// The line of the shot of a killcam, which tells it from the shots of the server.
pub const CAPTION: &str = "killcam.caption";
/// The ids of the ghosts of a killcam: those of the players, far above the playbacks of the
/// server.
pub const GHOST_IDS: u64 = 1 << 62;

/// The samples of a moment, each player's as a frame of its ghost.
type Sample = Vec<(PlayerId, GhostFrame)>;

/// The last `TAPE_SECONDS` of the players this client sees: their samples, the oldest first,
/// the time since the last one, the acts of the blows seen since it, and the blows each player
/// had struck at it (`Fencing::blows`), those that hit nothing included.
#[derive(Resource, Debug, Default)]
pub struct Tape {
    pub samples: VecDeque<Sample>,
    since: f32,
    acts: Vec<(PlayerId, u8)>,
    blows: HashMap<PlayerId, u8>,
}

impl Tape {
    /// The samples it keeps at most.
    pub const LENGTH: usize = (TAPE_SECONDS / SAMPLE_SECONDS) as usize;

    /// Whether `player` struck a blow since the last sample.
    fn struck(&mut self, player: &Player) -> bool {
        let blows = player.fencing.blows;
        self.blows
            .insert(player.id, blows)
            .is_some_and(|before| before != blows)
    }

    /// Adds a sample; past `LENGTH`, the oldest goes. The acts of the blows seen since the last
    /// one go into it.
    pub fn push(&mut self, mut sample: Sample) {
        for (id, frame) in &mut sample {
            for (by, acts) in &self.acts {
                if by == id {
                    frame.acts |= acts;
                }
            }
        }
        self.acts.clear();
        self.samples.push_back(sample);
        while self.samples.len() > Self::LENGTH {
            self.samples.pop_front();
        }
    }

    /// The frames of the ghosts of `killer` and `victim` in each sample, as `ghost_id` numbers
    /// them; none when the killer is in none of them.
    pub fn reel(&self, killer: PlayerId, victim: PlayerId) -> Option<Vec<Vec<GhostFrame>>> {
        let reel: Vec<Vec<GhostFrame>> = self
            .samples
            .iter()
            .map(|sample| {
                sample
                    .iter()
                    .filter(|(id, _)| *id == killer || *id == victim)
                    .map(|&(id, frame)| GhostFrame {
                        id: ghost_id(id),
                        ..frame
                    })
                    .collect()
            })
            .collect();
        reel.iter()
            .flatten()
            .any(|frame| frame.id == ghost_id(killer))
            .then_some(reel)
    }
}

/// The id of the ghost of `player` in a killcam.
pub fn ghost_id(player: PlayerId) -> u64 {
    GHOST_IDS + player
}

/// The player whose blow, arrow or spell killed this one, when another did.
pub fn killer_of(cause: Option<DeathCause>, me: PlayerId) -> Option<PlayerId> {
    match cause? {
        DeathCause::Slain(id) | DeathCause::Shot(id) | DeathCause::Spellbound(id) if id != me => {
            Some(id)
        }
        _ => None,
    }
}

/// The killcam that plays: the killer and the victim, the frames of their ghosts, how many were
/// fed, and since when it plays.
#[derive(Resource, Debug, Default)]
pub struct Killcam {
    pub playing: Option<Playing>,
}

#[derive(Debug)]
pub struct Playing {
    pub killer: PlayerId,
    pub victim: PlayerId,
    reel: Vec<Vec<GhostFrame>>,
    fed: usize,
    clock: f32,
}

impl Killcam {
    /// Whether a killcam plays: the death screen waits meanwhile.
    pub fn plays(&self) -> bool {
        self.playing.is_some()
    }
}

/// The frame of `player` now, as its ghost's: the centre of its body, its look, its pose, the
/// swing of its arm, and what it holds and wears.
fn frame_of(player: &Player, at: Vec3, gear: GhostGear) -> GhostFrame {
    let forward = player.camera_transform.rotation * Vec3::NEG_Z;
    let mut pose = 0;
    for (on, bit) in [
        (player.on_ground, GhostFrame::ON_GROUND),
        (player.is_sneaking, GhostFrame::SNEAKING),
        (player.is_flying, GhostFrame::FLYING),
        (player.is_swimming, GhostFrame::SWIMMING),
        (player.fencing.guard_ms > 0, GhostFrame::GUARDING),
    ] {
        if on {
            pose |= bit;
        }
    }
    let mut acts = 0;
    // A held blow charging is no swing of the arm (`fencing`)
    if player.is_swinging && !player.fencing.charging() {
        acts |= GhostFrame::SWINGING;
    }
    if player.bow_draw_ms > 0 {
        acts |= GhostFrame::DRAWING;
    }
    GhostFrame {
        id: player.id,
        position: at,
        yaw: f32::atan2(-forward.x, -forward.z),
        pitch: -forward.y.clamp(-1.0, 1.0).asin(),
        pose,
        acts,
        gear: Some(gear),
    }
}

/// Where the camera of a killcam is: at the eyes of the killer's ghost shown as `frame`,
/// looking as it looked.
pub fn eyes_of(frame: &GhostFrame) -> Transform {
    Transform::from_translation(frame.position + Vec3::Y * EYE_HEIGHT).with_rotation(
        Quat::from_euler(EulerRot::YXZ, frame.yaw, -frame.pitch, 0.0),
    )
}

pub fn forget_the_killcam(mut tape: ResMut<Tape>, mut killcam: ResMut<Killcam>) {
    *tape = Tape::default();
    killcam.playing = None;
}

/// Records the tape while this player lives under crossing blades; at its death by another
/// player, starts the killcam; while it plays, feeds the ghosts their frames, a sample a tick;
/// once its shot is over or skipped, takes the ghosts away, and the death screen comes.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn roll_the_killcam(
    time: Res<Time>,
    mut tape: ResMut<Tape>,
    mut killcam: ResMut<Killcam>,
    mut shot: ResMut<Shot>,
    mut struck: MessageReader<PlayerStruckSeen>,
    mut ghosts: MessageWriter<GhostUpdate>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    key_map: Res<KeyMap>,
    mut was_dead: Local<bool>,
    me: Query<&Player, With<CurrentPlayerMarker>>,
    players: Query<(
        &Player,
        &Transform,
        Option<&HeldItem>,
        Option<&OffHandItem>,
        Option<&Worn>,
    )>,
) {
    let Ok(me) = me.single() else {
        return;
    };
    let ours = |shot: &Shot| {
        shot.view
            .as_ref()
            .is_some_and(|view| view.caption.key == CAPTION)
    };
    if let Some(playing) = killcam.playing.as_mut() {
        if shot.plays() && ours(&shot) && me.is_dead() {
            if mouse.just_pressed(MouseButton::Left)
                || is_action_just_pressed(GameAction::Jump, &keys, &key_map)
            {
                shot.over = true;
            }
            playing.clock += time.delta_secs();
            while playing.fed < playing.reel.len()
                && playing.fed as f32 * SAMPLE_SECONDS <= playing.clock
            {
                ghosts.write(GhostUpdate::Frames(playing.reel[playing.fed].clone()));
                playing.fed += 1;
            }
            struck.clear();
            return;
        }
        // Over, skipped, replaced by a shot of the server, or the player back
        for id in [playing.killer, playing.victim] {
            ghosts.write(GhostUpdate::Stop(ghost_id(id)));
        }
        if ours(&shot) {
            *shot = Shot::default();
        }
        killcam.playing = None;
    }
    let dead = me.is_dead();
    let died = dead && !*was_dead;
    *was_dead = dead;
    if died {
        let killer = killer_of(me.death_cause, me.id).filter(|_| me.combat == CombatStyle::Crossed);
        let reel = killer.and_then(|killer| Some((killer, tape.reel(killer, me.id)?)));
        // A shot of the server plays first
        if let Some((killer, reel)) = reel.filter(|_| !shot.plays()) {
            let name = |id: PlayerId| players.iter().find(|(p, ..)| p.id == id).map(|(p, ..)| p);
            for id in [killer, me.id] {
                let Some(player) = name(id) else { continue };
                ghosts.write(GhostUpdate::Start(GhostView {
                    id: ghost_id(id),
                    name: player.name.clone(),
                    skin: player.skin.clone(),
                    color: 0xffffff,
                    style: GhostStyle::Replay,
                }));
            }
            let seconds = reel.len() as f32 * SAMPLE_SECONDS + HOLD_SECONDS;
            let killer_name = name(killer).map_or_else(String::new, |p| p.name.clone());
            // From the killer's eyes at once, before its ghost is shown
            let first = reel
                .iter()
                .flatten()
                .find(|frame| frame.id == ghost_id(killer))
                .map(eyes_of)
                .unwrap_or_default();
            *shot = Shot {
                view: Some(CameraShotView {
                    subject: held_at(&first),
                    seconds,
                    caption: LangText {
                        key: CAPTION.to_string(),
                        args: vec![killer_name],
                    },
                }),
                elapsed: 0.0,
                over: false,
            };
            killcam.playing = Some(Playing {
                killer,
                victim: me.id,
                reel,
                fed: 0,
                clock: 0.0,
            });
        }
        tape.samples.clear();
        return;
    }
    if dead {
        return;
    }
    if me.combat != CombatStyle::Crossed {
        struck.clear();
        return;
    }
    for PlayerStruckSeen(blow) in struck.read() {
        if blow.kind.is_blow() {
            tape.acts.push((blow.striker, GhostFrame::SWINGING));
            tape.acts.push((blow.target, GhostFrame::HURT));
        }
    }
    tape.since += time.delta_secs();
    if tape.since < SAMPLE_SECONDS {
        return;
    }
    tape.since = (tape.since - SAMPLE_SECONDS).min(SAMPLE_SECONDS);
    let sample = players
        .iter()
        .filter(|(player, at, ..)| !player.is_dead() && at.translation.is_finite())
        .map(|(player, at, held, off_hand, worn)| {
            let gear = GhostGear {
                held: held.and_then(|held| held.0),
                off_hand: off_hand.and_then(|off| off.0),
                worn: worn.map(|worn| worn.armour).unwrap_or_default(),
                wings: worn.and_then(|worn| worn.wings),
            };
            let mut frame = frame_of(player, at.translation, gear);
            if tape.struck(player) {
                frame.acts |= GhostFrame::SWINGING;
            }
            (player.id, frame)
        })
        .collect();
    tape.push(sample);
}

/// While a killcam plays, its camera is at the killer's eyes, the killer's body and name hidden:
/// the shot is held at that one point (`CameraSubjectView::Path`), so that the camera glides
/// back from it once it ended.
pub fn aim_the_killcam(
    killcam: Res<Killcam>,
    mut shot: ResMut<Shot>,
    mut ghosts: Query<(Entity, &Ghost, &mut Visibility)>,
    mut labels: Query<(&PlayerLabel, &mut Visibility), Without<Ghost>>,
) {
    let Some(playing) = killcam.playing.as_ref() else {
        return;
    };
    let killer = ghost_id(playing.killer);
    let Some((entity, frame)) = ghosts
        .iter()
        .find(|(_, ghost, _)| ghost.id == killer && ghost.seen())
        .map(|(entity, ghost, _)| (entity, ghost.shown()))
    else {
        return;
    };
    if let Ok((_, _, mut visibility)) = ghosts.get_mut(entity) {
        visibility.set_if_neq(Visibility::Hidden);
    }
    for (label, mut visibility) in &mut labels {
        if label.entity == entity {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
    let eyes = eyes_of(&frame);
    let Some(view) = shot
        .view
        .as_mut()
        .filter(|view| view.caption.key == CAPTION)
    else {
        return;
    };
    view.subject = held_at(&eyes);
}

/// Whose skin the arms of the view model wear while a killcam plays, and for how long the killer
/// has been drawing its bow in it, in seconds.
#[derive(Default)]
pub struct KillersArms {
    skin: Option<Handle<StandardMaterial>>,
    drawing: f32,
}

type ViewModelRoot<'a> = (
    &'a mut HandMotion,
    &'a mut Transform,
    &'a mut Visibility,
    &'a Children,
    Has<OffHandViewModel>,
);

/// While a killcam plays, the view model is the killer's, as its ghost is shown: its arms, what
/// it holds in each hand, its blows, its uses, its guard and its bow drawn. After the systems
/// that move the local player's own hands, which take them back once it ended.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn hold_the_killers_weapon(
    time: Res<Time>,
    killcam: Res<Killcam>,
    mut arms: Local<KillersArms>,
    ghosts: Query<(&Ghost, &PlayerAnimation, &SkinMaterial)>,
    me: Query<&SkinMaterial, With<CurrentPlayerMarker>>,
    mut roots: Query<ViewModelRoot, Or<(With<ViewModel>, With<OffHandViewModel>)>>,
    mut holders: Query<&mut ItemHolder>,
    arm_parts: Query<&Children, Or<(With<ViewModelArm>, With<OffHandArm>)>>,
    mut skins: Query<&mut MeshMaterial3d<StandardMaterial>>,
    mut unlit: ResMut<ViewModelMaterials>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let killer = killcam.playing.as_ref().and_then(|playing| {
        let id = ghost_id(playing.killer);
        ghosts
            .iter()
            .find(|(ghost, ..)| ghost.id == id && ghost.seen())
    });
    let skin = killer.map(|(_, _, skin)| skin.0.clone());
    if skin != arms.skin {
        if let Some(worn) = skin.as_ref().or(me.single().ok().map(|skin| &skin.0)) {
            let worn = unlit.unlit(worn, &mut materials);
            for part in arm_parts.iter().flatten() {
                if let Ok(mut material) = skins.get_mut(*part) {
                    material.0 = worn.clone();
                }
            }
        }
        if let Some(before) = arms.skin.take() {
            unlit.forget(&before);
        }
        *arms = KillersArms { skin, drawing: 0.0 };
    }
    let Some((ghost, animation, _)) = killer else {
        return;
    };
    let shown = ghost.shown();
    arms.drawing = if shown.does(GhostFrame::DRAWING) {
        arms.drawing + time.delta_secs()
    } else {
        0.0
    };
    let draw_ms = (arms.drawing * 1000.0) as u32;
    for (mut motion, mut transform, mut visibility, children, off) in &mut roots {
        let held = if off {
            ghost.gear.off_hand
        } else {
            ghost.gear.held
        };
        let item = held.map(|held| held.item);
        // In its hand from the first picture on
        motion.shown = item;
        motion.enchanted = held.is_some_and(|held| held.enchanted);
        motion.lowered = 0.0;
        let hand = if off { Hand::Off } else { Hand::Main };
        if animation.used(hand) {
            motion.using = Some(0.0);
        }
        // An empty left hand stays out of sight, as the player's own
        visibility.set_if_neq(if off && item.is_none() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
        let swing = animation.swing.filter(|_| !off);
        let mut offset = hand_offset(&motion, swing, animation.walk_phase, animation.walk_amount);
        let mut draw = None;
        if !off {
            draw = item.and_then(|item| draw_stage_of(item, draw_ms));
            if let Some(full) = item.and_then(full_draw_ms).filter(|_| draw.is_some()) {
                offset = offset.then(draw_bow(power_of(draw_ms, full), time.elapsed_secs()));
            } else if shown.has(GhostFrame::GUARDING) {
                offset = offset.then(guard_melee());
            }
        }
        *transform = if off {
            off_hand_transform(offset)
        } else {
            view_model_transform(offset)
        };
        let mut holders = holders.iter_many_mut(children);
        while let Some(mut holder) = holders.fetch_next() {
            let wanted = (item, draw, motion.enchanted);
            if (holder.wanted, holder.draw, holder.enchanted) != wanted {
                (holder.wanted, holder.draw, holder.enchanted) = wanted;
            }
        }
    }
}

/// A shot held at `eyes`, looking where they look.
fn held_at(eyes: &Transform) -> CameraSubjectView {
    CameraSubjectView::Path(vec![(
        eyes.translation,
        eyes.translation + eyes.forward() * 4.0,
    )])
}

/// Whether the shot that plays is a killcam's.
pub fn is_killcam(shot: &Shot) -> bool {
    shot.view
        .as_ref()
        .is_some_and(|view| view.caption.key == CAPTION)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(id: PlayerId, x: f32) -> (PlayerId, GhostFrame) {
        (
            id,
            GhostFrame {
                id,
                position: Vec3::new(x, 65.9, 0.5),
                ..default()
            },
        )
    }

    #[test]
    fn the_tape_keeps_three_seconds_and_the_blows_seen_between_two_samples() {
        let mut tape = Tape::default();
        for n in 0..Tape::LENGTH + 10 {
            tape.push(vec![frame(1, n as f32), frame(2, 0.0)]);
        }
        assert_eq!(tape.samples.len(), 60);
        assert_eq!(tape.samples[0][0].1.position.x, 10.0, "the oldest went");
        tape.acts.push((1, GhostFrame::SWINGING));
        tape.acts.push((2, GhostFrame::HURT));
        tape.push(vec![frame(1, 0.0), frame(2, 0.0), frame(3, 0.0)]);
        let last = tape.samples.back().unwrap();
        assert_eq!(last[0].1.acts, GhostFrame::SWINGING);
        assert_eq!(last[1].1.acts, GhostFrame::HURT);
        assert_eq!(last[2].1.acts, 0);
        assert!(tape.acts.is_empty());
    }

    #[test]
    fn a_sample_tells_the_guard_the_bow_and_each_blow_struck_even_in_the_air() {
        let mut player = Player { id: 4, ..default() };
        let frame = |player: &Player| frame_of(player, Vec3::ZERO, GhostGear::default());
        assert!(!frame(&player).has(GhostFrame::GUARDING));
        player.fencing.guard_ms = 1;
        player.bow_draw_ms = 1;
        assert!(frame(&player).has(GhostFrame::GUARDING));
        assert!(frame(&player).does(GhostFrame::DRAWING));

        let mut tape = Tape::default();
        assert!(!tape.struck(&player), "the first time it is seen");
        player.fencing.blows = player.fencing.blows.wrapping_add(1);
        assert!(tape.struck(&player));
        assert!(!tape.struck(&player), "a blow is told once");
    }

    #[test]
    fn the_reel_holds_the_killer_and_the_victim_as_ghosts_of_their_own() {
        let mut tape = Tape::default();
        tape.push(vec![frame(1, 0.0), frame(2, 1.0), frame(3, 2.0)]);
        let reel = tape.reel(1, 2).unwrap();
        let ids: Vec<u64> = reel[0].iter().map(|frame| frame.id).collect();
        assert_eq!(ids, [GHOST_IDS + 1, GHOST_IDS + 2]);
        // a killer this client never saw: no killcam
        assert!(tape.reel(9, 2).is_none());
    }

    #[test]
    fn only_a_death_by_another_player_has_a_killcam() {
        assert_eq!(killer_of(Some(DeathCause::Slain(4)), 2), Some(4));
        assert_eq!(killer_of(Some(DeathCause::Shot(4)), 2), Some(4));
        assert_eq!(killer_of(Some(DeathCause::Spellbound(4)), 2), Some(4));
        assert_eq!(killer_of(Some(DeathCause::Shot(2)), 2), None);
        assert_eq!(killer_of(Some(DeathCause::Fall), 2), None);
        assert_eq!(killer_of(None, 2), None);
    }

    #[test]
    fn the_killcam_looks_out_of_the_killers_eyes() {
        // facing +x (a quarter turn to the right of -z), looking a little down
        let frame = GhostFrame {
            position: Vec3::new(0.5, 65.9, 0.5),
            yaw: -std::f32::consts::FRAC_PI_2,
            pitch: 0.2,
            ..default()
        };
        let eyes = eyes_of(&frame);
        assert_eq!(eyes.translation, Vec3::new(0.5, 65.9 + EYE_HEIGHT, 0.5));
        let forward = eyes.forward();
        assert!(forward.x > 0.9, "{forward}");
        assert!(forward.y < -0.1, "{forward}");
        assert!(forward.z.abs() < 1e-3, "{forward}");
    }
}
