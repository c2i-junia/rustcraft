use super::bow::{draw_bow, DRAW_SPEED_MULTIPLIER};
use super::turned::Turned;
use crate::{
    gravity::Gravity,
    messages::{NetworkAction, PlayerFrameInput},
    players::{
        accessories::AccessoryMove,
        air_moves::{
            air_jump, cape, charge_spring, count_down_dash, dash, end_dash, give_air_jumps_back,
            glide_thrust, gust, land_slam, recharge_gusts, refuel, slam, spring_velocity,
            start_dash, thrust,
        },
        constants::{
            BOUNCE_GAIN, BOUNCE_HEIGHT, BOUNCE_MAX_HEIGHT, BOUNCE_SHOW_MS, CLIMB_REFILL, COYOTE_MS,
            DIVE_BONUS, DIVE_BURST_MS, DIVE_MAX_GAIN, DIVE_MIN_MS, DIVE_PULL_OUT, DIVE_STEEP,
            DRAG_SPEED, DRIFT_TOP_SPEED, FALLS_CURRENT, FLAPS, FLAP_FORWARD, FLAP_UP,
            FLY_SPEED_MULTIPLIER, FLY_SPRINT_SPEED_MULTIPLIER, GRAVITY, GROUND_BLEED,
            GROUND_BLEED_FLOOR, GROUND_BRAKE, GROUND_STEER, JUMP_BUFFER_MS, JUMP_VELOCITY,
            LAVA_SPEED_MULTIPLIER, LONG_JUMP_BOOST, LONG_JUMP_TOP_SPEED, MANTLE_KEPT_SPEED,
            MANTLE_MAX_FALL_SPEED, MANTLE_MAX_RISE, MANTLE_MS, MANTLE_RISE_SHARE,
            MAX_PITCH_DEGREES, MAX_UPWARD_VELOCITY, PUSH_SPEED, ROLL_ABSORBED, ROLL_IMPACT_SHARE,
            ROLL_MAX_GAIN, ROLL_MS, ROLL_WINDOW_MS, SLIDE_DOWNHILL, SLIDE_FRICTION,
            SLIDE_FRICTION_FLOOR, SLIDE_SLOPE_PROBE, SLIDE_START_BOOST, SLIDE_TOP_SPEED,
            SNEAK_GROUND_PROBE, SNEAK_SPEED_MULTIPLIER, SPEED, SPRING_BOUNCE,
            SPRINT_SPEED_MULTIPLIER, SWIM_DOWN_VELOCITY, SWIM_SPEED, SWIM_UP_VELOCITY,
            TERMINAL_VELOCITY, THERMAL_EASE, THERMAL_LIFT, THERMAL_RECHARGE_MS, THERMAL_RISE,
            WALL_KICKS, WALL_KICK_AWAY, WALL_KICK_MS, WALL_KICK_UP, WALL_REACH, WATER_DRAG,
            WATER_EXIT_VELOCITY, WATER_GRAVITY, WATER_SPEED_MULTIPLIER,
        },
        effects::JUMP_BOOST_PER_LEVEL,
        ether::{cast_rune, column_lift, levitate},
        game_mode::{impact_height, landing_damage, SAFE_FALL_DISTANCE},
        grapple::{hold_rope, reel, swing, tighten_rope, update_grapple, vault},
        hunger::{JUMP_EXHAUSTION, SPRINT_EXHAUSTION, SPRINT_JUMP_EXHAUSTION, SWIM_EXHAUSTION},
        ice_axes::Climb,
        space_moves::{jetpack, jump_off, refill_jetpack, toggle_dampeners},
        thermal::thermal_under,
        wings::{charge_in_storm, dashing, hover, ride_wind, storm_dash, Glide, WingKind},
    },
    world::{crystals, world_position_to_chunk_position, BlockId, ChunkMap, CombatStyle, Passage},
};
use bevy::{
    math::{bounding::Aabb3d, Affine3A, Vec3A},
    prelude::*,
};
use serde::{Deserialize, Serialize};

use super::Player;

/// Longest frame the simulation integrates, so a client cannot cover any distance in one input.
pub const MAX_FRAME_DELTA_MS: u64 = 100;

/// Whether the terrain `position` is in and the terrain below it are in `world_map`. A player
/// is not simulated without them: it would fall through chunks that are only missing, not empty.
pub fn is_terrain_loaded(position: Vec3, world_map: &ChunkMap) -> bool {
    is_terrain_loaded_toward(position, Gravity::Down, world_map)
}

/// `is_terrain_loaded` for a body under `gravity`: the terrain it falls toward is on the side
/// the gravity pulls to.
pub fn is_terrain_loaded_toward(position: Vec3, gravity: Gravity, world_map: &ChunkMap) -> bool {
    let chunk = world_position_to_chunk_position(position);
    world_map.is_chunk_loaded(chunk) && world_map.is_chunk_loaded(chunk + gravity.pull())
}

/// The chunks the simulation of `player` waits for (`is_player_terrain_loaded`): its own, and
/// the one it falls toward along its gravity; or, for a drifter (`Player::drifts`), which falls
/// toward nothing, the one along the axis it goes fastest along (its own again while still).
/// The server makes them at once (`held_by`).
pub fn terrain_held_by(player: &Player) -> [IVec3; 2] {
    let chunk = world_position_to_chunk_position(player.position);
    let toward = if player.drifts() {
        let speed = player.velocity.abs();
        let axis = speed.max_position();
        let mut step = IVec3::ZERO;
        if speed[axis] > 0.0 {
            step[axis] = player.velocity[axis].signum() as i32;
        }
        step
    } else {
        player.gravity.pull()
    };
    [chunk, chunk + toward]
}

/// Whether the terrain the simulation of `player` needs is in `world_map`
/// (`terrain_held_by`): `is_terrain_loaded_toward` its gravity, or along its velocity for a
/// drifter. A player is not simulated without it.
pub fn is_player_terrain_loaded(player: &Player, world_map: &ChunkMap) -> bool {
    terrain_held_by(player)
        .iter()
        .all(|chunk| world_map.is_chunk_known(*chunk))
}

/// How far under the floor of its world (`ChunkMap::floor`) a player has fallen out of it.
pub const FALL_MARGIN: f32 = 50.0;

/// Below this height a player has fallen out of the world whose floor is `floor`: the server
/// takes it back to the spawn, or kills it in survival.
pub fn fall_limit(floor: i32) -> f32 {
    floor as f32 - FALL_MARGIN
}

/// Room left between a player and the block it lands on or bumps into: a box that touches a
/// cell to the last bit could be read as inside it.
const CONTACT_GAP: f32 = 1e-3;

/// Speed of a player up or down a ladder, in blocks/s.
const LADDER_SPEED: f32 = 3.0;

/// How high a player on the ground steps up without jumping, onto a slab or a stair.
const STEP_HEIGHT: f32 = 0.5 + 2.0 * CONTACT_GAP;

/// Longest vertical move tested at once, in blocks, so that a fast fall cannot cross a block.
const MAX_VERTICAL_STEP: f32 = 0.5;

/// What one input did to the player, beyond its state.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct MovementOutcome {
    /// How many blocks the player fell, when it landed on the ground in this input: for the
    /// server to hurt it.
    pub fallen: Option<f32>,
    /// Where the camera looks after going through a portal in this input, set upright: for the
    /// client to turn its camera to, which the next inputs bring.
    pub turned: Option<Look>,
    /// The crossing of the player into another frame of the solar system in this input
    /// (`crossing::cross_frames`): for the client to turn its view by it.
    pub crossed: Option<crate::world::solar::Crossing>,
    /// How much the move tired the player (`Player::exhaust`): for the server to apply, the
    /// client's prediction drops it.
    pub exhaustion: f32,
    /// The speed, in blocks/s, at which a gliding player hit a wall in this input: for the
    /// server to hurt it (`game_mode::impact_damage`). A glider's landing is in `fallen`, as the
    /// height of the fall that ends at its speed.
    pub crashed: Option<f32>,
    /// The gravity the player had, when the crystals turned it to another in this input: for
    /// the client to turn its view, and to play the turn.
    pub regravitated: Option<Gravity>,
    /// The ether rune cast in this input, and the column it raised (`ether::cast_rune`): for the
    /// server to raise the column, and for the client to raise it at once.
    pub cast: Option<super::ether::Cast>,
    /// The spell cast in this input (`spells::simulate_spells`): for the server to make it
    /// happen, and for the client to raise its updraft at once.
    pub spell: Option<super::spells::Casting>,
    /// Whether a slam of the Anvil Heels landed in this input (`air_moves::land_slam`): for the
    /// server to push and hurt what is around (`SLAM_RADIUS`).
    pub slammed: bool,
    /// Where the player looked, a direction of the world, when it blew the Gust Bellows in this
    /// input (`air_moves::gust`): for the server to push what is before it (`GUST_RANGE`).
    pub gusted: Option<Vec3>,
    /// The blow struck in this input under crossing blades (`fencing::step_player`): for the
    /// client to swing at once.
    pub swing: Option<super::fencing::Swing>,
    /// Whether the player, thrown by a blow, techs its landing in this input
    /// (`fencing::Fencing::tech`): for the server to show it to the players near.
    pub teched: bool,
    /// Whether the player, thrown by a blow, splats against a wall in this input
    /// (`fencing::splats`): for the server to show it to the players near.
    pub splatted: bool,
    /// The blocks a plunge that landed in this input fell (`fencing::Fencing::land_plunge`): for
    /// the server to shake what is around (`fencing::PLUNGE_RADIUS`), a mace's crush harder from
    /// higher (`fencing::crush_factor`).
    pub plunged: Option<f32>,
    /// The mover that pushed the player into a block or into another mover in this input
    /// (`pushing::push_by_movers`): for the server to tell the mods.
    pub squeezed: Option<crate::world::MoverId>,
}

/// The timing windows of a walker's moves, counted in ms of input: what lets a jump leave an
/// edge just walked off (coyote time), keeps a jump pressed just before landing, and rolls out
/// of a hard landing. Part of the `MovementState`, so that the client predicts them. Not saved.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy, Default)]
pub struct Footwork {
    /// Left of the coyote time: `COYOTE_MS` while on the ground, running out in the air.
    pub coyote_ms: u32,
    /// Left of the last press of jump (`JUMP_BUFFER_MS`).
    pub jump_buffer_ms: u32,
    /// Left of the last press of the slide and roll key (`ROLL_WINDOW_MS`): a hard landing
    /// within it rolls.
    pub roll_buffer_ms: u32,
    /// The hard landing that a press of the slide and roll key may still turn into a roll.
    pub landing: Option<HardLanding>,
    /// Left of the roll the player shows (`ROLL_MS`).
    pub roll_ms: u32,
    /// Whether the player slides (`update_slide`): low, braked little by the ground, sped up
    /// down slopes.
    pub sliding: bool,
    /// The ledge the player climbs, while it mantles (`start_mantle`).
    pub mantle: Option<Mantle>,
    /// The wall-kicks made since the player last touched the ground (`WALL_KICKS`).
    pub kicks: u8,
    /// Left of the last wall-kick (`WALL_KICK_MS`).
    pub kick_ms: u32,
    /// Whether the press of jump still held opened the wings, kicked off a wall or was held into
    /// a catch of the magnetic boots: it is not kept for the landing (`JUMP_BUFFER_MS`).
    pub jump_spent: bool,
    /// The flaps of the wings spent since the player last stood on the ground (`FLAPS`).
    pub flaps: u8,
    /// How long the glider has ridden a thermal toward giving a flap back
    /// (`THERMAL_RECHARGE_MS`).
    pub thermal_ms: u32,
    /// How long the glider has looked steeply down (`DIVE_STEEP`): an ember dive.
    pub dive_ms: u32,
    /// Left of the burst of the last ember dive (`DIVE_BURST_MS`).
    pub burst_ms: u32,
    /// The chain of the grapple whose hook caught (`grapple`), until a press of jump lets it go.
    pub rope: Option<super::grapple::Rope>,
    /// How long the key of the accessory has been held, in ms of input: past `GRAPPLE_HOLD_MS`,
    /// the chain pulls.
    pub grapple_held_ms: u32,
    /// How long the chain has pulled, in ms of input: the pull gathers speed
    /// (`GRAPPLE_PULL_RAMP_MS`).
    pub pull_ms: u32,
    /// Whether the chain pulled the player in, in the last input: once it stops, it holds the
    /// player where it is (`grapple::hold_rope`).
    pub pulling: bool,
    /// Left of the last throw of the hook (`GRAPPLE_THROW_MS`), caught or missed: the client
    /// shows it fly.
    pub throw_ms: u32,
    /// The zipline the player hangs from (`zipline`), while it rides it.
    pub zip: Option<super::zipline::Zip>,
    /// Whether the press of use still held caught a cable: it catches none again until let go.
    pub zip_spent: bool,
    /// Left of the last bounce off a bounce mushroom (`BOUNCE_SHOW_MS`): the client shows it.
    pub bounce_ms: u32,
    /// Whether sneak was held in the last input: a press of it dashes on the Storm Wings.
    pub sneak_held: bool,
    /// Whether the slide and roll key (`NetworkAction::SlideOrRoll`) was held in the last
    /// input: a press of it slides or rolls.
    pub slide_key_held: bool,
    /// The charge of the Storm Wings worn, in ms of thunderstorm (`STORM_CHARGE_MS` is full).
    pub storm_charge_ms: u32,
    /// Left of the dash of the Storm Wings under way (`STORM_DASH_MS`).
    pub dash_ms: u32,
    /// The hover of the Veil Wings spent since the player last stood on the ground
    /// (`VEIL_HOVER_MS` in all).
    pub hover_ms: u32,
    /// Whether the glider hovers on the Veil Wings in this input: the client shows it.
    pub hovering: bool,
    /// The ether runes: their rests, the bridge open, the last blink (`ether`).
    pub ether: super::ether::Ether,
    /// The wall the player climbs with its ice axes (`ice_axes`), while it clings to it.
    pub cling: Option<super::ice_axes::Cling>,
    /// The stamina of the climb spent, in ms (`CLIMB_STAMINA_MS` in all): 0 is full. Only the
    /// ground gives it back.
    pub climb_spent_ms: u32,
    /// How many times the axes bit a wall, wrapping: the client hears and shows each bite.
    pub bites: u8,
    /// The air jumps of the Gust Anklet spent since the player last touched the ground, or
    /// what else gives them back (`AIR_JUMPS`, `air_moves`).
    pub air_jumps: u8,
    /// How many air jumps the player made, wrapping: the client hears and shows each one.
    pub air_jumped: u8,
    /// Whether the press of jump still held opened the wings: the Rocket Boots do not push a
    /// glider on it (`air_moves::glide_thrust`).
    pub opening_held: bool,
    /// The fuel of the Rocket Boots spent, in ms (`ROCKET_FUEL_MS` in all): 0 is full.
    pub rocket_spent_ms: u32,
    /// Whether the Rocket Boots thrust in this input: the client shows their flames.
    pub rocketing: bool,
    /// Whether the Down Cape holds the fall in this input: the client spreads it.
    pub caped: bool,
    /// The charge of the Spring Soles, in ms of sneak held on the ground (`SPRING_CHARGE_MS`
    /// is full): the client crouches the player lower, and creaks when it is full.
    pub spring_ms: u32,
    /// How many charged jumps the player made, wrapping: the client hears each one.
    pub sprung: u8,
    /// Whether the player slams with the Anvil Heels, until it lands (`air_moves::slam`).
    pub slamming: bool,
    /// How many slams landed, wrapping: the client hears and shows each one.
    pub slams: u8,
    /// Whether the key of the accessory (`NetworkAction::UseAccessory`) was held in the last
    /// input: a press of it blows the Gust Bellows or dashes with the Dash Bracer.
    pub accessory_key_held: bool,
    /// The charges of the Gust Bellows spent, in ms of ground to give them back
    /// (`GUST_RECHARGE_MS` a charge, `GUST_CHARGES` in all): 0 is full.
    pub gust_spent_ms: u32,
    /// How many gusts the player blew, wrapping: the client hears and shows each one.
    pub gusts: u8,
    /// Left of the dash of the Dash Bracer under way (`DASH_MS`), not the Storm Wings' one
    /// (`dash_ms`).
    pub bracer_ms: u32,
    /// The heading across of the last dash of the Dash Bracer, a unit vector of the frame.
    pub bracer_heading: Vec2,
    /// Left of the cooldown of the Dash Bracer (`DASH_COOLDOWN_MS`): the HUD shows it.
    pub bracer_cooldown_ms: u32,
    /// Whether the dash of the Dash Bracer was spent in the air since the player last touched
    /// the ground, or what else gives the air jump back.
    pub air_dashed: bool,
    /// How many dashes of the Dash Bracer the player made, wrapping: the client hears each one.
    pub bracer_dashes: u8,
    /// The fuel of the jetpack spent, in ms (`JETPACK_FUEL_MS` in all): 0 is full.
    pub jet_spent_ms: u32,
    /// The push of the jetpack in this input, a direction of the world as long as the share of
    /// its full thrust it pushed; zero when it does not push (`space_moves::jetpack`): the client
    /// shows its flames, the other way.
    pub jet_thrust: Vec3,
    /// Whether the player turned the dampeners of its jetpack off: it coasts on its momentum.
    pub dampeners_off: bool,
    /// Whether the key of the dampeners (`NetworkAction::ToggleDampeners`) was held in the last
    /// input: a press of it turns them on or off.
    pub dampeners_key_held: bool,
    /// Whether the magnetic boots hold the player to the face under its feet, its gravity theirs
    /// (`space_moves::magnetise`).
    pub magnetised: bool,
    /// How many times the magnetic boots caught, wrapping: the client hears each one.
    pub magnet_catches: u8,
}

/// A mantle: the player rises from `from` to the height of `to`, the top of a ledge, then goes
/// forward onto it, in `MANTLE_MS`, and comes out at `exit`, its horizontal velocity. `from` and
/// `to` are points of the world, the rise and `exit` are along the frame of the player's gravity
/// (`climb_ledge`), which does not turn during a mantle (`Player::set_gravity`).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
pub struct Mantle {
    pub from: Vec3,
    pub to: Vec3,
    /// How far through the mantle the player is, in ms of input.
    pub elapsed_ms: u32,
    pub exit: Vec2,
}

/// A landing whose fall hurts, held back for `ROLL_WINDOW_MS`: a press of the slide and roll
/// key within that time rolls and softens it; otherwise it hurts as it fell.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
pub struct HardLanding {
    /// The blocks fallen.
    pub fallen: f32,
    /// Left of the window, in ms of input.
    pub left_ms: u32,
}

/// Where a camera looks, as the client's camera controller keeps it: the yaw, in radians about
/// the vertical (0 looking north, -Z, growing to the left), and the pitch (positive looking
/// down), within `MAX_PITCH_DEGREES`. An upright camera, without roll.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Look {
    pub yaw: f32,
    pub pitch: f32,
}

impl Look {
    /// The upright look of a camera rotated by `rotation` gone through a portal pair by
    /// `through`. See `upright`: the pair turns the camera over when it takes the world's up
    /// down, out of a floor portal into a floor one or of a ceiling one into a ceiling one.
    pub fn through(through: &Affine3A, rotation: Quat) -> Self {
        let turned_over = through.transform_vector3(Vec3::Y).y < 0.0;
        Self::upright(Quat::from_mat3a(&through.matrix3) * rotation, turned_over)
    }

    /// The upright look closest to the camera rotated by `rotation`: the yaw of where it looks,
    /// or of its up when it looks straight up or down, and its pitch, clamped. A camera
    /// `turned_over` by a portal pair keeps the yaw of where it looks but within a hair of the
    /// vertical.
    pub fn upright(rotation: Quat, turned_over: bool) -> Self {
        let (forward, up) = (rotation * Vec3::NEG_Z, rotation * Vec3::Y);
        // Of an upright camera looking down by θ toward h, `forward.xz` is h·cos θ and `up.xz`
        // h·sin θ: this is h, from the look near the horizon and from the top of the view near
        // the vertical, where a rolled camera has it too. Near the vertical, a camera walked
        // into a wall portal and out of a floor one may lean a hair past it: the top of the view
        // stays, not the lean nobody sees. A pair that turns the camera over turns every look
        // so, at any pitch: the view's top turned over is the passing itself, and the player
        // goes on looking where it looked, its top of the view taken but when the look gives
        // no heading, within 0.06° of the vertical
        let heading = if turned_over && forward.xz().length() > 1e-3 {
            forward.xz()
        } else {
            forward.xz() * (1.0 - forward.y * forward.y).max(0.0).sqrt() - up.xz() * forward.y
        };
        let max_pitch = MAX_PITCH_DEGREES.to_radians();
        Self {
            yaw: (-heading.x).atan2(-heading.y),
            pitch: (-forward.y)
                .clamp(-1.0, 1.0)
                .asin()
                .clamp(-max_pitch, max_pitch),
        }
    }

    /// The rotation of a camera looking so, as the camera controller turns it.
    pub fn rotation(&self) -> Quat {
        Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(-self.pitch)
    }
}

/// Advances `player` by one input. The client (prediction) and the server (authority) both
/// run it, and they must agree on its result: keep it free of randomness and of wall-clock time.
///
/// The player moves in the frame of its gravity (`Player::gravity`), where up is +Y: its
/// position and its velocity are turned into it (`Turned::enter`) and back out of it at the end,
/// and the world is asked through a `Turned`. Swaps and sign flips only: under `Gravity::Down`
/// nothing changes, and under any gravity the algorithms are the same. A turned player neither
/// swims nor glides, and goes through no portal: their cells are walls for it. Its camera stays
/// in the world (`camera_transform`); only the directions of the keys are turned.
pub fn simulate_player_movement(
    player: &mut Player,
    world_map: &ChunkMap,
    action: &PlayerFrameInput,
) -> MovementOutcome {
    let start = start_move(player, world_map, action);
    finish_move(player, world_map, action, start)
}

/// What an input does before it moves the player (`start_move`).
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct MoveStart {
    /// `MovementOutcome::spell`.
    pub spell: Option<super::spells::Casting>,
    /// `MovementOutcome::swing`.
    pub swing: Option<super::fencing::Swing>,
}

/// The first part of `simulate_player_movement`, in one order on the client and the server
/// (`docs/rfcs/netcode-v2.md`, symmetric simulation): the spell of the input is cast, as a
/// shadow step moves the player, then the blows of the duel and the dash of a lunge are stepped
/// (`fencing::step_player`). The server lands the input's blow between it and the move
/// (`finish_move`), from where the player stood.
pub fn start_move(
    player: &mut Player,
    world_map: &ChunkMap,
    action: &PlayerFrameInput,
) -> MoveStart {
    let spell = super::spells::simulate_spells(player, world_map, action);
    let swing = super::fencing::step_player(player, action, world_map).swing;
    MoveStart { spell, swing }
}

/// The rest of `simulate_player_movement` after `start_move`: the move.
pub fn finish_move(
    player: &mut Player,
    world_map: &ChunkMap,
    action: &PlayerFrameInput,
    start: MoveStart,
) -> MovementOutcome {
    let outcome = crate::vehicles::aboard::move_on_decks(player, world_map, action, move_player);
    let delta = action.delta_ms.min(MAX_FRAME_DELTA_MS) as f32 / 1000.0;
    MovementOutcome {
        spell: start.spell,
        swing: start.swing,
        crossed: super::crossing::cross_frames(player, world_map, action, delta),
        ..outcome
    }
}

/// Lets go of what holds `player` to places of the frame it leaves (a chain, a cable, a wall, a
/// ledge, a seat).
pub(crate) fn let_go_of_places(player: &mut Player) {
    player.footwork.rope = None;
    player.footwork.zip = None;
    player.footwork.cling = None;
    player.footwork.mantle = None;
    player.sitting = None;
}

/// `simulate_player_movement` but the spells.
fn move_player(
    player: &mut Player,
    world_map: &ChunkMap,
    action: &PlayerFrameInput,
) -> MovementOutcome {
    // The Rocket Boots thrust, and the Down Cape holds, in this input only if they do again
    player.footwork.rocketing = false;
    player.footwork.caped = false;
    player.footwork.jet_thrust = Vec3::ZERO;
    // How fast the input moves the player, which a move in the frame tells
    player.pace = Vec2::ZERO;
    // A dead player waits for its respawn, its grapple let go
    if player.is_dead() {
        player.fencing.plunging = false;
        player.footwork.slamming = false;
        player.footwork.bracer_ms = 0;
        player.footwork.rope = None;
        player.footwork.zip = None;
        player.footwork.cling = None;
        player.footwork.magnetised = false;
        return MovementOutcome::default();
    }
    draw_bow(player, action);
    super::shield::raise_shield(player, action);
    // The wait before the next rift pearl runs with the inputs, so that a client replaying them
    // counts it as the server does
    let delta = action.delta_ms.min(MAX_FRAME_DELTA_MS) as u32;
    player.pearl_wait_ms = player.pearl_wait_ms.saturating_sub(delta);
    // The magnetic boots let go where they hold no more, before the weight that they make
    super::space_moves::keep_hold(player, world_map);
    // How strongly the gravity pulls it where it is, which tells whether it drifts
    player.weight = weight_at(player, world_map);
    // Hold the player still until its terrain has arrived
    if !is_player_terrain_loaded(player, world_map) {
        log::trace!(
            "The chunk at {} or the one it goes toward is not loaded, skipping movement simulation",
            player.position
        );
        return MovementOutcome::default();
    }
    // The movers push it out of their way and carry it, at the tick the input is simulated at
    let span = (delta * crate::REALTIME_TICKS_PER_SECOND as u32 + 500) / 1000;
    let push = match action.sim_tick {
        Some(tick) => super::pushing::push_by_movers(player, world_map, tick, u64::from(span)),
        None => super::pushing::Push::default(),
    };
    player.mover_pressed = push.pressed;
    let squeezed = push.squeezed;
    // A sleeper stays in its bed, a seated player on its chair, and a rider moves with its
    // mount; a hard landing held back for a roll hurts at once
    let seated = if player.sleeping.is_some() {
        Some(super::sleeping::simulate_sleeping(
            player, world_map, action,
        ))
    } else if player.sitting.is_some() {
        Some(super::sitting::simulate_sitting(player, world_map, action))
    } else if player.riding.is_some() {
        let delta_ms = action.delta_ms.min(MAX_FRAME_DELTA_MS);
        Some(super::riding::simulate_riding(
            player, world_map, action, delta_ms,
        ))
    } else {
        None
    };
    if let Some(mut outcome) = seated {
        player.footwork.sliding = false;
        player.footwork.slamming = false;
        player.fencing.plunging = false;
        player.footwork.bracer_ms = 0;
        player.footwork.mantle = None;
        player.footwork.rope = None;
        player.footwork.zip = None;
        player.footwork.cling = None;
        player.footwork.magnetised = false;
        let held_back = player.footwork.landing.take().map(|landing| landing.fallen);
        outcome.fallen = outcome.fallen.or(held_back);
        outcome.squeezed = squeezed;
        return outcome;
    }
    // The crystals around decide where the gravity pulls, but under the feet the magnetic boots
    // hold
    let held = player.footwork.magnetised;
    let regravitated = if held {
        None
    } else {
        regravitate(player, world_map)
    };
    if regravitated.is_some() {
        // A dash goes across the frame it started in
        player.footwork.bracer_ms = 0;
    }
    if regravitated.is_some() {
        player.weight = weight_at(player, world_map);
    }
    if regravitated.is_some() && !is_player_terrain_loaded(player, world_map) {
        return MovementOutcome {
            regravitated,
            squeezed,
            ..default()
        };
    }
    // A player hanging from a zipline slides along it, until it lets go
    if let Some(outcome) = super::zipline::ride_zipline(player, world_map, action) {
        player.footwork.cling = None;
        player.footwork.slamming = false;
        player.fencing.plunging = false;
        player.footwork.bracer_ms = 0;
        player.footwork.magnetised = false;
        give_air_jumps_back(player);
        return MovementOutcome {
            regravitated,
            squeezed,
            ..outcome
        };
    }
    let going = player.velocity;
    let outcome = move_in_frame(player, world_map, action);
    // What a body that weighs little meets, the magnetic boots catch, and the edge walked off
    // they let go
    let catches = player.footwork.magnet_catches;
    let caught = super::space_moves::magnetise(player, world_map, going, held);
    if caught.is_some() {
        player.weight = weight_at(player, world_map);
    }
    if player.footwork.magnet_catches != catches && action.is_pressed(NetworkAction::JumpOrFlyUp) {
        // Jump held into a catch, as the jetpack's up, does not jump off again at once, which
        // threw a body to and fro between two faces: it lets go on a new press
        player.footwork.jump_spent = true;
        player.footwork.jump_buffer_ms = 0;
    }
    MovementOutcome {
        regravitated: regravitated.or(caught),
        squeezed,
        ..outcome
    }
}

/// Moves `player` by one input in the frame of its gravity, which the crystals do not change.
pub(super) fn move_in_frame(
    player: &mut Player,
    world_map: &ChunkMap,
    action: &PlayerFrameInput,
) -> MovementOutcome {
    if action.is_pressed(NetworkAction::ToggleFlyMode) {
        player.is_flying = !player.is_flying;
    }
    player.is_flying &= player.game_mode.can_fly();
    // a spectator never lands
    player.is_flying |= player.game_mode.is_spectator();
    player.camera_transform = action.camera;
    // A press of sneak, which dashes on the Storm Wings: sneaking is off while gliding
    let sneak_held = action.is_pressed(NetworkAction::SneakOrFlyDown);
    let sneak_tapped = sneak_held && !player.footwork.sneak_held;
    player.footwork.sneak_held = sneak_held;
    // The slide and roll key, which sneak never stands for: sneaking stays safe at an edge
    let slide_key = action.is_pressed(NetworkAction::SlideOrRoll);
    // Stunned by a blow under crossing blades, the player dodges nothing, but thrown, a press
    // techs the landing to come (`fencing`)
    let slide_tapped = slide_key && !player.footwork.slide_key_held;
    let slide_pressed = slide_tapped && !player.fencing.stunned();
    if slide_tapped {
        player.fencing.press_tech();
    }
    player.footwork.slide_key_held = slide_key;
    // The key of the accessory, a press of which blows the bellows or dashes with the bracer
    let use_key = action.is_pressed(NetworkAction::UseAccessory);
    let use_tapped = use_key && !player.footwork.accessory_key_held;
    player.footwork.accessory_key_held = use_key;
    toggle_dampeners(player, action);
    count_down_dash(player, action.delta_ms.min(MAX_FRAME_DELTA_MS) as u32);
    // The hook is thrown from the eyes and caught in the world, before the player turns into
    // its frame, which takes the anchor of the chain with it; a press of jump that lets the chain
    // go is spent on it
    let let_go = update_grapple(player, world_map, action, use_tapped);
    let roped = player.footwork.rope.is_some();
    player.weight = weight_at(player, world_map);

    let world_map = &Turned::new(world_map, player.gravity).at_tick(action.sim_tick);
    world_map.enter(player);
    // A rune is cast in the frame: a blink goes along the look turned into it
    let cast = cast_rune(player, world_map, action);
    let start = player.position;
    player.portal_rest = world_map
        .portals()
        .still_resting(player.position, player.passer());

    let delta_ms = action.delta_ms.min(MAX_FRAME_DELTA_MS);
    let delta = delta_ms as f32 / 1000.0;

    // Liquids flow to the world's down: a turned player is not in them
    let in_liquid = !player.is_flying
        && player.gravity == Gravity::Down
        && world_map.in_liquid(&player.position, player);
    // Weighing next to nothing, the player drifts: no ground, no fall, no walk, no move that
    // needs a weight (`drift`)
    let drifting = player.drifts() && !in_liquid;
    if in_liquid || player.is_flying || drifting {
        player.fall_distance = 0.0;
    }
    // A slam, a plunge and a dash end in a liquid, in flight, on the chain and adrift
    if in_liquid || player.is_flying || roped || drifting {
        player.footwork.slamming = false;
        player.fencing.plunging = false;
        player.footwork.bracer_ms = 0;
    }
    // A slam takes the presses of jump, for its bounce, and a dash, which goes level, and a
    // plunge, which dives, and a player splatted against a wall stays down (`fencing`): no
    // wall-kick, air jump nor wings
    let jump_taken = let_go
        || player.footwork.slamming
        || player.fencing.plunging
        || player.footwork.bracer_ms > 0
        || player.fencing.splat_ms > 0;
    // A mantle climbs on whatever the keys say, until it is over
    if player.footwork.mantle.is_some() {
        if !in_liquid && !player.is_flying {
            count_footwork(player, action, false, delta_ms as u32);
            climb_ledge(player, world_map, delta_ms as u32);
            world_map.leave(player);
            return MovementOutcome { cast, ..default() };
        }
        player.footwork.mantle = None;
    }
    // With the ice axes worn, a player pressing into a wall climbs it: the climb is the whole
    // input, but a kick off the wall, which moves on as any other
    let axes = super::ice_axes::climb_wall(
        player,
        world_map,
        action,
        in_liquid || roped || drifting,
        delta_ms as u32,
    );
    if axes == Climb::Climbed {
        player.footwork.slamming = false;
        player.footwork.bracer_ms = 0;
        give_air_jumps_back(player);
        count_footwork(player, action, false, delta_ms as u32);
        world_map.leave(player);
        return MovementOutcome { cast, ..default() };
    }
    // A press of jump against a wall kicks off it rather than open the wings; a player on its
    // chain does neither
    let kick = if axes == Climb::Kicked {
        None
    } else {
        wall_kick_away(
            player,
            world_map,
            action,
            in_liquid || roped || jump_taken || drifting,
        )
    };
    if let Some(away) = kick {
        wall_kick(player, away);
        // A blow just after it gains momentum (`fencing::momentum`)
        if player.combat == CombatStyle::Crossed {
            player.fencing.kicked();
        }
    }
    if roped {
        give_air_jumps_back(player);
    }
    // Then a press in the air jumps again with the Gust Anklet, rather than open the wings
    let air_jumped = kick.is_none()
        && axes != Climb::Kicked
        && air_jump(
            player,
            world_map,
            action,
            in_liquid || roped || jump_taken || drifting,
        );
    update_glide(
        player,
        world_map,
        action,
        in_liquid || drifting,
        kick.is_some() || air_jumped || jump_taken,
    );
    let was_sprinting = player.is_sprinting;
    update_stance(player, action, in_liquid);
    // Adrift, nothing to run on
    player.is_sprinting &= !drifting;
    // Sneak held on the ground charges the Spring Soles
    charge_spring(player, delta_ms as u32);
    count_footwork(player, action, slide_pressed, delta_ms as u32);
    if player.fencing.splat_ms > 0 {
        // Splatted against a wall, the player stays down: no jump
        player.footwork.jump_buffer_ms = 0;
    }
    let mut direction = if drifting {
        // Adrift, the walking keys push on nothing
        Vec3::ZERO
    } else {
        wished_direction(player, action)
    };
    // The way the keys lead bends the throws the player takes (`Player::throw`)
    player.steer = direction.xz().normalize_or_zero();
    // A jump out of a slide is a long jump, its key let go with the press or not
    let was_sliding = player.footwork.sliding;
    update_slide(
        player,
        was_sprinting,
        slide_pressed,
        slide_key,
        in_liquid || drifting,
        direction,
    );
    // A press of the key of the accessory blows the Gust Bellows, along the look, or dashes
    // with the Dash Bracer, toward the keys
    let look = world_map.to_local(action.camera.forward().as_vec3());
    // A press of the slide and roll key that started no slide dodges, a weapon in hand
    dodge(
        player,
        action,
        slide_pressed,
        direction,
        look,
        in_liquid || roped || drifting,
    );
    let gusted = gust(player, look, use_tapped, in_liquid || roped)
        .then(|| action.camera.forward().as_vec3());
    let top = world_map.to_local(action.camera.up().as_vec3());
    let right = world_map.to_local(action.camera.right().as_vec3());
    start_dash(
        player,
        direction,
        look,
        top,
        use_tapped,
        in_liquid || roped || drifting,
    );
    if player.footwork.sliding {
        // A slide goes on by its speed, the keys do not walk
        direction *= Vec3::Y;
    } else if roped && !player.on_ground && !in_liquid {
        // Hanging, the keys do not walk: forward and the strafe keys push the swing along its
        // arc toward where they lead, back calms it
        let across = |v: Vec3| world_map.to_local(v).with_y(0.0).normalize_or_zero();
        let ahead = f32::from(action.is_pressed(NetworkAction::MoveForward));
        let side = f32::from(action.is_pressed(NetworkAction::MoveRight))
            - f32::from(action.is_pressed(NetworkAction::MoveLeft));
        let push = (across(action.camera.forward().as_vec3()) * ahead
            + across(action.camera.right().as_vec3()) * side)
            .normalize_or_zero();
        swing(
            player,
            push,
            action.is_pressed(NetworkAction::MoveBackward),
            delta,
        );
        direction *= Vec3::Y;
    } else if player.footwork.kick_ms > 0 {
        // Just kicked off a wall, the keys do not pull the player back to it
        let heading = player.velocity.xz().normalize_or_zero();
        let against = direction.xz().dot(heading).min(0.0);
        direction -= Vec3::new(heading.x, 0.0, heading.y) * against;
    }
    let mut jumped = false;
    let mut dashed = false;
    let gliding = player.is_gliding;
    // The rising columns lift gliders as thermals do, and carry walkers up
    let column = column_lift(player, world_map.map, action);
    let mut levitating = false;
    if in_liquid {
        swim(player, world_map, action, direction, delta);
        if player.dragged_ms > 0 {
            player.velocity.y = -DRAG_SPEED;
        }
    } else if gliding {
        // Only under `Gravity::Down` (`update_glide`): the frame is the world's
        let look = world_map.to_local(action.camera.forward().as_vec3());
        let kind = player.inventory.wings().unwrap_or(WingKind::Ember);
        storm_dash(player, look, sneak_tapped);
        if !dashing(player, delta_ms as u32) {
            glide(player, look, kind.glide(), delta);
            let held = action.is_pressed(NetworkAction::JumpOrFlyUp);
            hover(player, held, delta, delta_ms as u32);
            rise_in_thermal(player, world_map.map, column, delta, delta_ms as u32);
            if kind.flaps() {
                ember_dive(player, look, delta_ms as u32);
                // The Veil Wings hover on a held jump: the boots push only the others
                glide_thrust(player, look, held, delta, delta_ms as u32);
            }
            ride_wind(player, world_map.map, kind.glide(), delta);
        }
    } else if drifting {
        jumped = drift(player, world_map, look, delta);
        jetpack(player, action, look, right, roped, delta, delta_ms as u32);
    } else if dash(player, delta, delta_ms as u32) {
        // Level and straight: the keys do not walk, nor does the gravity pull
        dashed = true;
        direction = Vec3::ZERO;
    } else {
        jumped = apply_vertical_velocity(player, delta, was_sliding);
        climb(player, world_map, action, direction);
        let ladder = on_ladder(player, world_map);
        if !ladder {
            levitating = levitate(player, column, sneak_held, delta);
        }
        let blocked = roped || ladder || levitating;
        let held = action.is_pressed(NetworkAction::JumpOrFlyUp);
        // Where the player weighs little, the jetpack pushes it where its keys lead, or brakes
        // it; else a plunge dives; a press of sneak in the air slams with the Anvil Heels; held
        // jump thrusts with the Rocket Boots, then holds the fall with the Down Cape once they
        // do not
        if jetpack(player, action, look, right, blocked, delta, delta_ms as u32) {
            // The jetpack steers: the keys walk no more on top of it
            direction = Vec3::ZERO;
        } else if plunge(player, blocked) || slam(player, world_map, sneak_tapped, blocked) {
            // Straight down: the keys do not walk
            direction *= Vec3::Y;
        } else if !thrust(player, held, blocked, delta, delta_ms as u32)
            && cape(player, held, blocked, direction)
        {
            // The cape steers at a walk: the keys walk no more on top of it
            direction *= Vec3::Y;
        }
    }
    // The air of a tornado, the water of a wave: a push the land shelters from
    if player.gravity == Gravity::Down {
        crate::world::disasters::push_player(player, world_map.map, action.remote_tick, delta);
    }
    let pull = reel(player, world_map, action, delta, delta_ms as u32);
    hold_rope(player, delta, pull);
    if drifting {
        player.velocity = match world_map.map.solar() {
            Some(solar) => {
                let at = player.gravity.to_world(player.position);
                solar.eased(at, player.velocity, DRIFT_TOP_SPEED, delta)
            }
            None => player.velocity.clamp_length_max(DRIFT_TOP_SPEED),
        };
    }
    let impact = player.velocity.y;
    let mut landed = move_vertically(player, world_map, delta);
    if drifting {
        // What it bumps into along its up stops it there, but holds it up no more than a wall
        player.on_ground = false;
        landed = None;
    }
    player.dragged_ms = player.dragged_ms.saturating_sub(delta_ms as u32);
    if gliding {
        // A glider lands as hard as it goes into the ground, not as high as it came from
        landed = landed.map(|_| impact_height(impact.min(0.0)));
        player.is_gliding = !player.on_ground;
    } else if !in_liquid && !levitating && !dashed && !drifting {
        finish_gravity(player, delta);
    }
    if roped {
        // On the chain, a landing hurts as hard as the player goes into the ground, as a
        // glider's, not as high as it swung from
        landed = landed.map(|_| impact_height(impact.min(0.0)));
    }
    // The landing of a slam never hurts
    let slammed = landed.is_some() && player.footwork.slamming;
    if slammed {
        landed = Some(0.0);
    }
    // The landing of a plunge shakes the ground around (the server's)
    let plunged = landed.filter(|_| player.fencing.plunging);
    if plunged.is_some() {
        player.fencing.land_plunge();
    }
    // A bounce cap takes the fall, and throws a player that does not sneak back up, a glider
    // with its wings still open; a slam lands on it as a sneak
    if landed.is_some() && lands_on(player, world_map, BlockId::bounces) {
        if !player.is_sneaking && !slammed && !player.forbidden_moves.bouncing {
            bounce(player, landed.unwrap_or(0.0));
            player.is_gliding = gliding;
        }
        landed = Some(0.0);
    }
    if slammed {
        land_slam(player);
    }
    let walks = !in_liquid && !player.is_flying;
    player.footwork.coyote_ms = match (walks && !drifting, player.on_ground) {
        (true, true) => COYOTE_MS,
        (true, false) => player.footwork.coyote_ms,
        (false, _) => 0,
    };
    if player.on_ground || !walks {
        player.footwork.kicks = 0;
        give_air_jumps_back(player);
    }
    refuel(player, world_map.map, column, delta_ms as u32);
    refill_jetpack(player, delta_ms as u32);
    if player.on_ground {
        recharge_gusts(player, delta_ms as u32);
        player.footwork.flaps = 0;
        player.footwork.hover_ms = 0;
        let refill = delta_ms as u32 * CLIMB_REFILL;
        player.footwork.climb_spent_ms = player.footwork.climb_spent_ms.saturating_sub(refill);
    }
    if !player.is_gliding {
        player.footwork.thermal_ms = 0;
        player.footwork.dive_ms = 0;
        player.footwork.dash_ms = 0;
        player.footwork.hovering = false;
    }
    charge_in_storm(player, delta_ms as u32);
    // Where the player looks, in the frame of its gravity
    let forward = player.gravity.to_local(action.camera.forward().as_vec3());
    // Thrown by a blow, a landing techs when the key was pressed just before: up at once, in a
    // roll the way the keys lead, or else on along the throw
    let teched = landed.is_some()
        && !player.forbidden_moves.forbids(AccessoryMove::Roll)
        && player.fencing.tech();
    let landed = if teched {
        let heading = Vec3::new(player.steer.x, 0.0, player.steer.y);
        // Where a game lends the accessories, a landing is softened only by a roll it lends
        let softens = player.may(AccessoryMove::Roll) || !player.inventory.accessories_locked();
        landed.map(|fallen| {
            let softened = roll(player, fallen, heading);
            if softens {
                softened
            } else {
                fallen
            }
        })
    } else {
        settle_landing(player, landed, slide_pressed, forward, delta_ms as u32)
    };
    // The velocity a portal, a knock back, a glide or a roll gave is kept in the air, and
    // braked on the ground
    if !walks {
        player.velocity.x = 0.0;
        player.velocity.z = 0.0;
    } else if player.footwork.sliding {
        // Down a stair or off a slab, a slide still rubs on the ground just under it
        let feet = player.position.y - player.height / 2.0;
        let near = ground_top(world_map, player.position.xz(), feet, STEP_HEIGHT + 0.1);
        if player.on_ground || near.is_some() {
            slide_on_the_ground(player, world_map, delta);
        }
    } else if player.on_ground && !dashed {
        brake_on_the_ground(player, direction, delta);
    }
    // Into a floor or a ceiling portal already, the player goes on out of the twin, its
    // velocity whole
    let mut crashed = None;
    let mut splatted = false;
    let mut approach = Vec3::ZERO;
    if world_map
        .portals()
        .crossed_by(start, player.position, player.passer())
        .is_none()
    {
        let in_lava = in_liquid && world_map.touches_block(player, BlockId::Lava);
        let before = player.velocity;
        approach = before;
        apply_wished_direction(player, world_map, direction, in_liquid, in_lava, delta);
        // A wall stops what goes into it, and a player thrown into it fast enough splats
        let lost = (before - player.velocity).xz().length();
        if player.is_gliding && lost > 0.0 {
            crashed = Some(lost);
        }
        if player.fencing.thrown && super::fencing::splats(lost) {
            player.fencing.splat();
            player.velocity.x = 0.0;
            player.velocity.z = 0.0;
            splatted = true;
        }
        if dashed {
            end_dash(player, lost > 0.0);
        }
    } else if dashed {
        // Into a portal, the dash ends there
        end_dash(player, true);
    }
    // A throw ends once the player stands again, or swims or flies
    let stands = player.on_ground && player.velocity.xz().length() <= super::fencing::SPLAT_SPEED;
    if !walks || stands {
        player.fencing.thrown = false;
    }
    tighten_rope(player, world_map);
    // A pull that reached a ledge the hook holds sets the player down on it
    vault(player, world_map);
    // The way and the speed the input moved the player, which a blow carries (`fencing`)
    if delta > 0.0 {
        player.pace = (player.position - start).xz() / delta;
    }
    let exhaustion = exhaustion(player, player.position - start, in_liquid, jumped);
    world_map.leave(player);
    let turned = pass_through_portal(player, world_map, start);
    if turned.is_some() {
        // A chain does not go through a portal, nor a slam, a plunge or a dash
        player.footwork.rope = None;
        player.footwork.slamming = false;
        player.fencing.plunging = false;
        player.footwork.bracer_ms = 0;
    }
    if walks
        && !drifting
        && turned.is_none()
        && !player.on_ground
        && player.footwork.mantle.is_none()
        && !player.is_gliding
        && !player.footwork.slamming
        && !player.fencing.plunging
        && player.footwork.bracer_ms == 0
        && player.may(AccessoryMove::Mantle)
    {
        // Into the frame again, exactly: swaps and sign flips
        world_map.enter(player);
        start_mantle(player, world_map, direction, approach);
        world_map.leave(player);
    }
    if player.footwork.mantle.is_some() {
        // Climbing onto a ledge, the hand lets the chain go
        player.footwork.rope = None;
    }
    if player.footwork.rope.is_some() && !drifting {
        // A fall on the chain is the one its speed ends: let go, it goes on from there
        let falling = player.gravity.to_local(player.velocity).y.min(0.0);
        player.fall_distance = impact_height(falling);
    }
    MovementOutcome {
        fallen: landed,
        turned,
        crossed: None,
        exhaustion,
        crashed,
        regravitated: None,
        cast,
        spell: None,
        slammed,
        gusted,
        swing: None,
        teched,
        splatted,
        plunged,
        squeezed: None,
    }
}

/// The weight of `player` where it is (`Player::weight`): that of `crystals::select_pull` at its
/// centre under its gravity, and the world's whole in a liquid, whose rules a swimmer keeps (as
/// `gravity_at`). The client and the server compute it alike, from the map, at each input. Held
/// by its magnetic boots (`Footwork::magnetised`), the world's.
pub fn weight_at(player: &Player, world_map: &ChunkMap) -> f32 {
    // Held by its magnetic boots, it weighs the world's
    if player.footwork.magnetised {
        return 1.0;
    }
    let weight = crystals::select_pull(world_map, player.position, player.gravity).weight;
    if weight != 1.0 && world_map.touches_liquid(&Aabb3d::new(player.position, player.half_size()))
    {
        return 1.0;
    }
    weight
}

/// The gravity the crystals give `player` centred at `position` under `current`: none in a
/// liquid, which flows to the world's down (`crystals::select_gravity` else).
fn gravity_at(player: &Player, world_map: &ChunkMap, position: Vec3, current: Gravity) -> Gravity {
    let body = Aabb3d::new(position, current.half_size(player.width, player.height));
    if world_map.touches_liquid(&body) {
        Gravity::Down
    } else {
        crystals::select_gravity(world_map, position, current)
    }
}

/// Turns `player` to the gravity the crystals and the zones around give it, if it has room for
/// its body there (`crystals::reanchor_where`), and returns the gravity it had. A flyer turns
/// too, the liquids aside (it ignores them), and where it has no room, it turns round its
/// centre: it flies through blocks.
fn regravitate(player: &mut Player, world_map: &ChunkMap) -> Option<Gravity> {
    if player.is_flying {
        let from = player.gravity;
        let to = crystals::select_gravity(world_map, player.position, from);
        if to == from {
            return None;
        }
        let position = crystals::reanchor(
            world_map,
            player.position,
            from,
            to,
            player.width,
            player.height,
        )
        .unwrap_or(player.position);
        player.set_gravity(to, position);
        return Some(from);
    }
    let from = player.gravity;
    let to = gravity_at(player, world_map, player.position, from);
    if to == from {
        return None;
    }
    let (width, height) = (player.width, player.height);
    // Out of a liquid's reach once stood up, a body that touched it with its side would turn
    // back at once: a liquid takes it down wherever it fits
    let liquid = to == Gravity::Down
        && world_map.touches_liquid(&Aabb3d::new(player.position, player.half_size()));
    let position = crystals::reanchor_where(
        world_map,
        player.position,
        from,
        to,
        width,
        height,
        |place| {
            if liquid {
                Gravity::Down
            } else {
                gravity_at(player, world_map, place, to)
            }
        },
    )?;
    player.set_gravity(to, position);
    Some(from)
}

/// Opens or folds the wings the player wears on its back. A player in the air opens them with
/// the jump key (`NetworkAction::Glide`), unless it flies, is in a liquid or on a ladder; they
/// fold as soon as one of these holds, on the ground (`simulate_player_movement`), or once they
/// are taken off or forbidden by a rule (`Player::may`). An opened glide forgets the fall
/// so far: it lands by its speed. A press that `kicked` off a wall does not open them, and the
/// press that opens them is spent (`Footwork::jump_spent`). A press while they are open flaps
/// them (`flap`).
fn update_glide(
    player: &mut Player,
    world_map: &Turned,
    action: &PlayerFrameInput,
    in_liquid: bool,
    kicked: bool,
) {
    let was_gliding = player.is_gliding;
    let wants = was_gliding || action.is_pressed(NetworkAction::Glide) && !kicked;
    player.is_gliding = wants
        && player.footwork.rope.is_none()
        && !player.on_ground
        && !player.is_flying
        && !in_liquid
        && player.gravity == Gravity::Down
        && player.may(AccessoryMove::Glide)
        && !on_ladder(player, world_map);
    if player.is_gliding {
        player.fall_distance = 0.0;
    }
    // The press that opened the wings does not jump on the landing
    if player.is_gliding && !was_gliding {
        player.footwork.jump_spent = true;
        player.footwork.jump_buffer_ms = 0;
        player.footwork.opening_held = true;
    } else if player.is_gliding
        && action.is_pressed(NetworkAction::Glide)
        && !player.forbidden_moves.flapping
        && player.inventory.wings().is_some_and(WingKind::flaps)
    {
        flap(
            player,
            world_map.to_local(action.camera.forward().as_vec3()),
        );
    }
}

/// A flap of the wings of a glider looking along `look`, if it has one left (`FLAPS`): up by
/// `FLAP_UP` and forward along the look by `FLAP_FORWARD`. The press is spent.
fn flap(player: &mut Player, look: Vec3) {
    if player.footwork.flaps >= FLAPS {
        return;
    }
    let heading = look
        .xz()
        .normalize_or(player.velocity.xz().normalize_or_zero());
    player.velocity += Vec3::new(heading.x * FLAP_FORWARD, FLAP_UP, heading.y * FLAP_FORWARD);
    let footwork = &mut player.footwork;
    footwork.flaps += 1;
    footwork.jump_spent = true;
    footwork.jump_buffer_ms = 0;
}

/// The lift of the thermal under a glider (`thermal::thermal_under`), or of the rising column
/// it is in, of strength `column` (`ether::column_lift`), the stronger, by `delta` seconds: up to
/// `THERMAL_LIFT` times its strength, easing off as the glider rises near `THERMAL_RISE` times
/// it. A glider that rides one gets a flap back every `THERMAL_RECHARGE_MS`.
fn rise_in_thermal(
    player: &mut Player,
    world_map: &ChunkMap,
    column: f32,
    delta: f32,
    delta_ms: u32,
) {
    let feet = player.position - Vec3::Y * (player.height / 2.0);
    // A rising column is a thermal of its own strength
    let strength = thermal_under(world_map, feet)
        .map_or(0.0, |thermal| thermal.strength())
        .max(column);
    if strength <= 0.0 {
        player.footwork.thermal_ms = 0;
        return;
    }
    let ease = ((THERMAL_RISE * strength - player.velocity.y) / THERMAL_EASE).clamp(0.0, 1.0);
    player.velocity.y += THERMAL_LIFT * strength * ease * delta;
    let footwork = &mut player.footwork;
    // The Veil Wings' hover comes back as fast as it is spent
    footwork.hover_ms = footwork.hover_ms.saturating_sub(delta_ms);
    if footwork.flaps == 0 {
        footwork.thermal_ms = 0;
        return;
    }
    footwork.thermal_ms += delta_ms;
    if footwork.thermal_ms >= THERMAL_RECHARGE_MS {
        footwork.thermal_ms -= THERMAL_RECHARGE_MS;
        footwork.flaps -= 1;
    }
}

/// The ember dive of a glider looking along `look`: a look steeply down (`DIVE_STEEP`) counts
/// the dive; pulled back up (`DIVE_PULL_OUT`) after `DIVE_MIN_MS` of it, it bursts forward
/// along the look by `DIVE_BONUS` of the speed, at most `DIVE_MAX_GAIN`, once.
fn ember_dive(player: &mut Player, look: Vec3, delta_ms: u32) {
    let footwork = &mut player.footwork;
    if look.y < -DIVE_STEEP {
        footwork.dive_ms = footwork.dive_ms.saturating_add(delta_ms);
        return;
    }
    if look.y < -DIVE_PULL_OUT {
        return;
    }
    let dived = std::mem::take(&mut footwork.dive_ms);
    let heading = look.xz().normalize_or_zero();
    if dived < DIVE_MIN_MS || heading == Vec2::ZERO {
        return;
    }
    footwork.burst_ms = DIVE_BURST_MS;
    let gain = (player.velocity.length() * DIVE_BONUS).min(DIVE_MAX_GAIN);
    player.velocity.x += heading.x * gain;
    player.velocity.z += heading.y * gain;
}

/// One input of a glide, `delta` seconds, for a player looking along `look` on wings gliding as
/// `glide` (`WingKind::glide`), within their top speed and sink: the wings bear
/// the gravity the more as the look is level, a dive turns height into speed forward, a look
/// up turns speed into height until it runs out, and the velocity turns to where the player
/// looks. Nothing but arithmetic and square roots: the client and the server must compute the
/// same value.
fn glide(player: &mut Player, look: Vec3, glide: &Glide, delta: f32) {
    let weight = player.weight;
    let velocity = &mut player.velocity;
    let level = look.xz().length();
    let lift = level * level;
    let speed = velocity.xz().length();
    velocity.y += weight * GRAVITY * (1.0 - glide.lift * lift) * delta;
    if level > 1e-4 {
        let heading = look.xz() / level;
        if velocity.y < 0.0 {
            let dive = -velocity.y * glide.dive * lift * delta;
            velocity.y += dive;
            velocity.x += heading.x * dive;
            velocity.z += heading.y * dive;
        }
        if look.y > 0.0 {
            let climb = speed * look.y * glide.climb * delta;
            velocity.y += climb * glide.climb_gain;
            velocity.x -= heading.x * climb;
            velocity.z -= heading.y * climb;
        }
        let steer = (glide.steer * delta).min(1.0);
        velocity.x += (heading.x * speed - velocity.x) * steer;
        velocity.z += (heading.y * speed - velocity.z) * steer;
    }
    velocity.x *= 1.0 - glide.drag * delta;
    velocity.z *= 1.0 - glide.drag * delta;
    velocity.y *= 1.0 - glide.vertical_drag * delta;
    // The species' limits: the Veil Wings' slow glide
    let across = velocity.xz().length();
    if across > glide.top_speed {
        let kept = glide.top_speed / across;
        velocity.x *= kept;
        velocity.z *= kept;
    }
    velocity.y = velocity.y.max(-glide.max_sink);
}

/// How much a move by `moved` tires the player: a sprint on foot by the blocks run, a move in
/// a liquid by the blocks swum, a jump, more while sprinting. Flying does not tire.
fn exhaustion(player: &Player, moved: Vec3, in_liquid: bool, jumped: bool) -> f32 {
    if player.is_flying || player.is_gliding {
        return 0.0;
    }
    let distance = if in_liquid {
        moved.length() * SWIM_EXHAUSTION
    } else if player.is_sprinting {
        moved.xz().length() * SPRINT_EXHAUSTION
    } else {
        0.0
    };
    let jump = match (jumped, player.is_sprinting) {
        (false, _) => 0.0,
        (true, false) => JUMP_EXHAUSTION,
        (true, true) => SPRINT_JUMP_EXHAUSTION,
    };
    distance + jump
}

/// Takes the player through the open portal its centre went into on its way from `from`
/// (`Portals::pass`, which keeps its box within the twin's opening): its position, its
/// velocity and its camera go through the portal, and come out of the twin turned with it. The
/// camera keeps where it looks, set upright, and is returned. The eyes keep their height above
/// the centre.
fn pass_through_portal(player: &mut Player, world_map: &Turned, from: Vec3) -> Option<Look> {
    let Passage {
        through,
        position,
        velocity,
        resting,
    } = world_map
        .portals()
        .pass(from, player.position, player.passer(), player.velocity)?;
    let eyes = player.camera_transform.translation - player.position;
    player.position = position;
    player.velocity = velocity;
    player.portal_rest = resting;
    // The speed goes through, not the height: a fall into a floor portal does not hurt out of
    // a wall
    player.fall_distance = 0.0;
    // A jump the clients draw at once, as a teleport
    player.teleport_epoch = player.teleport_epoch.wrapping_add(1);

    let camera = &mut player.camera_transform;
    let level = through.transform_vector3(eyes.with_y(0.0)).with_y(0.0);
    camera.translation = player.position + level + Vec3::Y * eyes.y;
    let look = Look::through(&through, camera.rotation);
    camera.rotation = look.rotation();
    Some(look)
}

/// Whether the player sneaks, sprints and swims in this input. Sprinting starts with the sprint
/// key while moving forward, and lasts as long as the player moves forward, the key released,
/// until it sneaks or gets too hungry (`Player::may_sprint`). A sprint in a liquid is a swim. Sneak is the fly down key in flight and the
/// swim down key in a liquid: the player only sneaks on foot.
fn update_stance(player: &mut Player, action: &PlayerFrameInput, in_liquid: bool) {
    let forward = action.is_pressed(NetworkAction::MoveForward)
        && !action.is_pressed(NetworkAction::MoveBackward);
    player.is_sneaking =
        action.is_pressed(NetworkAction::SneakOrFlyDown) && !player.is_flying && !in_liquid;
    player.is_sneaking &= !player.is_gliding;
    player.is_sprinting = forward
        && !player.is_gliding
        && !player.is_sneaking
        && player.bow_draw_ms == 0
        && player.shield_ms == 0
        && player.fencing.guard_ms == 0
        && !player.fencing.stunned()
        && player.may_sprint()
        && (player.is_sprinting || action.is_pressed(NetworkAction::Sprint));
    player.is_swimming = in_liquid && player.is_sprinting;
}

/// Where the pressed keys ask to go, in the frame of the player's gravity: horizontally
/// relative to the camera, and straight up or down for the fly keys. The horizontal part has
/// length 1 or 0, so diagonals are not faster. A swimmer goes where the camera looks, up and
/// down included, and the keys add no height.
pub(super) fn wished_direction(player: &Player, action: &PlayerFrameInput) -> Vec3 {
    // A glider goes where it looks, not where the keys say
    if player.is_gliding {
        return Vec3::ZERO;
    }
    // Looking exactly up or down leaves no horizontal component: no horizontal movement then
    let turned = |direction: Dir3| player.gravity.to_local(direction.xyz());
    let horizontal = |direction: Dir3| turned(direction).with_y(0.0).normalize_or_zero();
    let forward = if player.is_swimming {
        turned(action.camera.forward())
    } else {
        horizontal(action.camera.forward())
    };
    let right = horizontal(action.camera.right());

    let mut direction = Vec3::ZERO;
    if action.is_pressed(NetworkAction::MoveBackward) {
        direction -= forward;
    }
    if action.is_pressed(NetworkAction::MoveForward) {
        direction += forward;
    }
    if action.is_pressed(NetworkAction::MoveLeft) {
        direction -= right;
    }
    if action.is_pressed(NetworkAction::MoveRight) {
        direction += right;
    }
    direction = direction.normalize_or_zero();
    if player.is_swimming {
        return direction;
    }

    if action.is_pressed(NetworkAction::JumpOrFlyUp) {
        direction += Vec3::Y;
    }
    if action.is_pressed(NetworkAction::SneakOrFlyDown) {
        direction -= Vec3::Y;
    }
    direction
}

/// Jump and the first half of the gravity of the frame. A jump pressed within
/// `JUMP_BUFFER_MS` leaves the ground, or an edge walked off within `COYOTE_MS`; out of a slide
/// (`sliding` at the start of the input) it is a long jump, `LONG_JUMP_BOOST` faster up to `LONG_JUMP_TOP_SPEED`. A flying
/// player has no vertical
/// velocity: it only moves up or down by its wished direction. The gravity pulls a player
/// standing on the ground too, which keeps it in contact with the ground, and tells at once
/// when there is none left under it.
///
/// The gravity is added half before the move and half after it, so that the move goes at the
/// mean velocity of the frame: the height of a jump then does not depend on the frame time.
/// It is the gravity the player feels (`Player::felt_gravity`): a jump leaves at the same
/// velocity at any weight, and rises the higher as the player weighs less.
/// Returns whether the player jumped.
fn apply_vertical_velocity(player: &mut Player, delta: f32, sliding: bool) -> bool {
    if player.is_flying {
        return false;
    }
    // Just off an edge, still falling, a jump leaves it as from the ground
    let footwork = &mut player.footwork;
    let coyote = footwork.coyote_ms > 0 && player.velocity.y <= 0.0;
    let jumps = (player.on_ground || coyote) && footwork.jump_buffer_ms > 0;
    if jumps {
        // A jump leaves the face the magnetic boots hold
        jump_off(player);
        // Charged, the Spring Soles leave higher
        player.velocity.y =
            spring_velocity(player).unwrap_or_else(|| jump_velocity(player.jump_boost));
        player.on_ground = false;
        let footwork = &mut player.footwork;
        footwork.coyote_ms = 0;
        footwork.jump_buffer_ms = 0;
        footwork.sliding = false;
        if sliding {
            let speed = player.velocity.xz().length();
            let long = (speed * (1.0 + LONG_JUMP_BOOST)).min(LONG_JUMP_TOP_SPEED.max(speed));
            if speed > 0.0 {
                player.velocity.x *= long / speed;
                player.velocity.z *= long / speed;
            }
        }
    }
    player.velocity.y += player.felt_gravity() * delta / 2.0;
    jumps
}

/// Counts the timing windows of the moves down by an input of `delta_ms`, and opens those of
/// the keys pressed in it: jump, held or not, keeps a jump for `JUMP_BUFFER_MS` (but a press
/// spent on the wings or a wall-kick, as long as it is held), and a press of the slide and roll
/// key opens a roll for `ROLL_WINDOW_MS`.
pub(super) fn count_footwork(
    player: &mut Player,
    action: &PlayerFrameInput,
    slide_pressed: bool,
    delta_ms: u32,
) {
    let footwork = &mut player.footwork;
    footwork.coyote_ms = footwork.coyote_ms.saturating_sub(delta_ms);
    footwork.roll_ms = footwork.roll_ms.saturating_sub(delta_ms);
    footwork.kick_ms = footwork.kick_ms.saturating_sub(delta_ms);
    footwork.burst_ms = footwork.burst_ms.saturating_sub(delta_ms);
    footwork.bounce_ms = footwork.bounce_ms.saturating_sub(delta_ms);
    let held = action.is_pressed(NetworkAction::JumpOrFlyUp);
    footwork.jump_spent &= held;
    footwork.opening_held &= held;
    footwork.jump_buffer_ms = if held && !footwork.jump_spent {
        JUMP_BUFFER_MS
    } else {
        footwork.jump_buffer_ms.saturating_sub(delta_ms)
    };
    footwork.roll_buffer_ms = if slide_pressed {
        ROLL_WINDOW_MS
    } else {
        footwork.roll_buffer_ms.saturating_sub(delta_ms)
    };
}

/// What hurts of a landing of `landed` blocks in this input, or of one held back before
/// (`HardLanding`). A hard landing rolls when the slide and roll key was pressed just before it
/// or is pressed just after, which softens it; otherwise it is held back for `ROLL_WINDOW_MS`,
/// and hurts whole at the end of that time, or as soon as the player leaves the ground. A soft
/// landing is told at once.
fn settle_landing(
    player: &mut Player,
    landed: Option<f32>,
    slide_pressed: bool,
    forward: Vec3,
    delta_ms: u32,
) -> Option<f32> {
    if let Some(mut held) = player.footwork.landing.take() {
        if slide_pressed && player.on_ground {
            return Some(roll(player, held.fallen, forward));
        }
        held.left_ms = held.left_ms.saturating_sub(delta_ms);
        if held.left_ms == 0 || !player.on_ground {
            return Some(held.fallen);
        }
        player.footwork.landing = Some(held);
        return landed;
    }
    let fallen = landed?;
    // Where the roll is not granted (`AccessoryMove::Roll`, the knee pads) or forbidden, a hard
    // landing hurts at once
    if landing_damage(fallen, player.jump_boost) == 0 || !player.may(AccessoryMove::Roll) {
        return Some(fallen);
    }
    if player.footwork.roll_buffer_ms > 0 {
        return Some(roll(player, fallen, forward));
    }
    player.footwork.landing = Some(HardLanding {
        fallen,
        left_ms: ROLL_WINDOW_MS,
    });
    None
}

/// Rolls out of a landing of `fallen` blocks toward where the player looks, `forward`: part of
/// the speed of the impact goes on forward, on top of the speed it had that way or of a sprint,
/// and the blocks fallen beyond the safe height count half. Returns the blocks fallen that
/// hurt.
fn roll(player: &mut Player, fallen: f32, forward: Vec3) -> f32 {
    player.footwork.roll_ms = ROLL_MS;
    player.footwork.roll_buffer_ms = 0;
    let heading = forward
        .with_y(0.0)
        .normalize_or(player.velocity.with_y(0.0).normalize_or_zero());
    if heading != Vec3::ZERO {
        let impact = (2.0 * -GRAVITY * fallen).sqrt();
        let along = player.velocity.dot(heading).max(walking_limit(player));
        let speed = along + (impact * ROLL_IMPACT_SHARE).min(ROLL_MAX_GAIN);
        player.velocity.x = heading.x * speed;
        player.velocity.z = heading.z * speed;
    }
    let safe = SAFE_FALL_DISTANCE + f32::from(player.jump_boost) * JUMP_BOOST_PER_LEVEL;
    fallen - (fallen - safe).max(0.0) * ROLL_ABSORBED
}

/// The fastest a player walks under its effects, sprinting: the horizontal velocity up to it is
/// walking, which the ground drops at once (`brake_on_the_ground`).
pub fn walking_limit(player: &Player) -> f32 {
    SPEED
        * SPRINT_SPEED_MULTIPLIER
        * super::effects::StatusEffects::speed_factor_of(player.slowness, player.swiftness)
}

/// Brakes the horizontal velocity of a player on the ground, by `delta` seconds, going in
/// `direction`. Up to the walking limit (`walking_limit`), it is dropped: the keys alone move a
/// walker, as crisp as ever. Above it, the speed beyond the limit bleeds (`GROUND_BLEED`), fast
/// when the keys pull against the velocity (`GROUND_BRAKE`), and the velocity turns to where
/// they lead (`GROUND_STEER`). Arithmetic only, without `exp`: the client and the server must
/// compute the same value.
fn brake_on_the_ground(player: &mut Player, direction: Vec3, delta: f32) {
    let velocity = player.velocity.xz();
    let speed = velocity.length();
    let limit = walking_limit(player);
    let over = speed - limit;
    if over <= 0.0 {
        player.velocity.x = 0.0;
        player.velocity.z = 0.0;
        return;
    }
    let mut heading = velocity / speed;
    let wished = direction.xz();
    let against = wished.dot(heading) < 0.0;
    // Pulled against, the speed goes toward a walk the other way, past the limit
    let braked = if against {
        GROUND_BRAKE * (over + limit)
    } else {
        GROUND_BLEED * over
    };
    let over = (over - (braked + GROUND_BLEED_FLOOR) * delta).max(0.0);
    if over == 0.0 {
        player.velocity.x = 0.0;
        player.velocity.z = 0.0;
        return;
    }
    if !against && wished != Vec2::ZERO {
        let steer = (GROUND_STEER * delta).min(1.0);
        heading = (heading + (wished - heading) * steer).normalize_or(heading);
    }
    let velocity = heading * (limit + over);
    player.velocity.x = velocity.x;
    player.velocity.z = velocity.y;
}

/// The speed a player walks at under its effects, not sprinting: a slide ends below it.
pub(super) fn walking_speed(player: &Player) -> f32 {
    SPEED * super::effects::StatusEffects::speed_factor_of(player.slowness, player.swiftness)
}

/// The dodge of an armed player under crossing blades (`fencing::Fencing::dodge`), on a press of
/// the slide and roll key (`pressed`) that started no slide: on foot on the ground, a melee
/// weapon in hand, where the rules let it slide (`WorldRules::sliding`, no accessory needed), not
/// `blocked` (in a liquid or on its chain), no hard landing waiting for its roll, not dashing, not
/// stunned, and the last dodge cooled down. It dashes `fencing::DODGE_MS` as a lunge does
/// (`Footwork::bracer_ms`; a dagger's shorter, `WeaponClass::dodge_ms`), the way the keys lead
/// (`direction`), or else back from the look (`look`), all in the frame. Returns whether it
/// dodged.
fn dodge(
    player: &mut Player,
    action: &PlayerFrameInput,
    pressed: bool,
    direction: Vec3,
    look: Vec3,
    blocked: bool,
) -> bool {
    if !pressed
        || blocked
        || player.combat != CombatStyle::Crossed
        || !player.on_ground
        || player.is_flying
        || player.is_gliding
        || player.footwork.sliding
        || player.footwork.landing.is_some()
        || player.footwork.bracer_ms > 0
        || player.forbidden_moves.forbids(AccessoryMove::Slide)
        || !player.fencing.may_dodge()
    {
        return false;
    }
    let class = super::melee::WeaponClass::of(super::blocks::held_item(player, action));
    if !class.melee() {
        return false;
    }
    let Some(heading) = direction
        .xz()
        .try_normalize()
        .or_else(|| (-look.xz()).try_normalize())
    else {
        return false;
    };
    let footwork = &mut player.footwork;
    footwork.bracer_ms = class.dodge_ms();
    footwork.bracer_heading = heading;
    player.fencing.dodge();
    true
}

/// One input of the dive of a plunge (`fencing::Fencing::plunging`), after the first half of the
/// gravity: straight down at `fencing::PLUNGE_SPEED`, its velocity across dropped, until it lands
/// (`fencing::Fencing::land_plunge`). On the ground already, gliding, flying or `blocked` (on its
/// chain, on a ladder or carried by a rising column), the dive is over. Returns whether it dives
/// in this input: the keys do not walk then.
fn plunge(player: &mut Player, blocked: bool) -> bool {
    if !player.fencing.plunging {
        return false;
    }
    if blocked || player.on_ground || player.is_flying || player.is_gliding {
        player.fencing.plunging = false;
        return false;
    }
    player.velocity = Vec3::new(0.0, -super::fencing::PLUNGE_SPEED, 0.0);
    true
}

/// Starts or ends the slide of a walker going in `direction`. The slide and roll key pressed
/// while it sprints on the ground starts one, at its speed or a little faster than a sprint
/// (`SLIDE_START_BOOST`), along its velocity or else where it goes. A slide ends as its key is
/// let go, as the player sneaks, in a liquid, in flight, on the wings, or below the walking
/// speed. A slider does not sprint: its sprint goes on in the input its slide ends.
fn update_slide(
    player: &mut Player,
    was_sprinting: bool,
    slide_pressed: bool,
    slide_held: bool,
    in_liquid: bool,
    direction: Vec3,
) {
    start_or_end_slide(
        player,
        was_sprinting,
        slide_pressed,
        slide_held,
        in_liquid,
        direction,
    );
    player.is_sprinting &= !player.footwork.sliding;
}

/// `update_slide` but for the sprint.
fn start_or_end_slide(
    player: &mut Player,
    was_sprinting: bool,
    slide_pressed: bool,
    slide_held: bool,
    in_liquid: bool,
    direction: Vec3,
) {
    let speed = player.velocity.xz().length();
    if player.footwork.sliding {
        player.footwork.sliding = slide_held
            && !player.is_sneaking
            && !in_liquid
            && !player.is_flying
            && !player.is_gliding
            && player.may(AccessoryMove::Slide)
            && speed >= walking_speed(player);
        return;
    }
    if !(slide_pressed && was_sprinting && player.on_ground && !in_liquid && !player.is_flying)
        || player.is_sneaking
        || !player.may(AccessoryMove::Slide)
    {
        return;
    }
    let Some(heading) = player
        .velocity
        .xz()
        .try_normalize()
        .or(direction.xz().try_normalize())
    else {
        return;
    };
    let speed = speed.max(walking_limit(player) * SLIDE_START_BOOST);
    player.velocity.x = heading.x * speed;
    player.velocity.z = heading.y * speed;
    player.footwork.sliding = true;
}

/// Brakes the slide of a player on the ground by `delta` seconds: a little
/// (`SLIDE_FRICTION`), and speeds it up down the slope ahead (`SLIDE_DOWNHILL`), up to
/// `SLIDE_TOP_SPEED`, or slows it up one.
fn slide_on_the_ground(player: &mut Player, world_map: &Turned, delta: f32) {
    let velocity = player.velocity.xz();
    let speed = velocity.length();
    if speed == 0.0 {
        return;
    }
    let heading = velocity / speed;
    let mut gain = SLIDE_DOWNHILL * slope_ahead(player, world_map, heading);
    if gain > 0.0 && speed >= SLIDE_TOP_SPEED {
        gain = 0.0;
    }
    let mut slid = speed + (gain - SLIDE_FRICTION * speed - SLIDE_FRICTION_FLOOR) * delta;
    if gain > 0.0 {
        slid = slid.min(SLIDE_TOP_SPEED.max(speed));
    }
    let slid = velocity * (slid.max(0.0) / speed);
    player.velocity.x = slid.x;
    player.velocity.z = slid.y;
}

/// How far the ground goes down along `heading` from under the feet of `player`, per block:
/// the drop from the top of the blocks under the middle of its feet to the top of those
/// `SLIDE_SLOPE_PROBE` ahead, stairs and slabs by their boxes, from -1 (up a block a block) to
/// 1. Level when nothing is under either within a block and a half.
fn slope_ahead(player: &Player, world_map: &Turned, heading: Vec2) -> f32 {
    let feet = player.position.y - player.height / 2.0;
    let top = |point: Vec2| ground_top(world_map, point, feet + 0.5, 1.5);
    let here = player.position.xz();
    match (top(here), top(here + heading * SLIDE_SLOPE_PROBE)) {
        (Some(here), Some(ahead)) => ((here - ahead) / SLIDE_SLOPE_PROBE).clamp(-1.0, 1.0),
        _ => 0.0,
    }
}

/// The height of the highest top of a block's box under `from` within `depth` blocks, in the
/// column of `point`, by sixteenths of a block (the tops of blocks are whole sixteenths). A
/// height inside a block gives `from` itself.
fn ground_top(world_map: &Turned, point: Vec2, from: f32, depth: f32) -> Option<f32> {
    const LAYER: f32 = 1.0 / 16.0;
    // The probe is a hair smaller than its layer, so that it does not touch the blocks
    // around it
    const HAIR: f32 = 1e-3;
    let start = (from / LAYER).floor();
    (0..=(depth / LAYER).ceil() as i32)
        .map(|layer| (start - layer as f32) * LAYER)
        .find(|top| {
            let probe = Aabb3d {
                min: Vec3A::new(point.x - HAIR, top - LAYER + HAIR, point.y - HAIR),
                max: Vec3A::new(point.x + HAIR, top - HAIR, point.y + HAIR),
            };
            world_map.check_collision_box(&probe)
        })
}

/// The ledge `player`, in the air, mantles, as it goes into it in `direction`, or else with the
/// velocity `approach` it had before a wall stopped it: one along an axis, its top 0 to
/// `MANTLE_MAX_RISE` above the feet, not a fence, with room for the player on it and above
/// it, and none of its moves into a portal. A player rising high enough to land on it goes on, as one falling
/// faster than `MANTLE_MAX_FALL_SPEED`, on a ladder or resting in a portal. It comes out at
/// `MANTLE_KEPT_SPEED` of its approach toward the ledge.
pub(super) fn start_mantle(
    player: &mut Player,
    world_map: &Turned,
    direction: Vec3,
    approach: Vec3,
) {
    let portals = world_map.portals();
    let passer = player.passer();
    if player.velocity.y < -MANTLE_MAX_FALL_SPEED
        || player.portal_rest.is_some()
        || !portals.passable_cells(player.position, passer).is_empty()
        || on_ladder(player, world_map)
    {
        return;
    }
    let Some(going) = direction
        .xz()
        .try_normalize()
        .or(approach.xz().try_normalize())
    else {
        return;
    };
    // Ledges run along the axes: the one the player goes most along
    let axis = if going.x.abs() >= going.y.abs() {
        Vec2::new(going.x.signum(), 0.0)
    } else {
        Vec2::new(0.0, going.y.signum())
    };
    let axis3 = Vec3::new(axis.x, 0.0, axis.y);
    if !world_map.collides(&(player.position + axis3 * WALL_REACH), player) {
        return;
    }
    let half_height = player.height / 2.0;
    let feet = player.position.y - half_height;
    // The column ahead, in the cell of the wall
    let front = player.position.xz() + axis * (player.width / 2.0 + WALL_REACH + 0.05);
    let Some(top) = ground_top(
        world_map,
        front,
        feet + MANTLE_MAX_RISE + CONTACT_GAP,
        MANTLE_MAX_RISE,
    ) else {
        return;
    };
    let rise = top - feet;
    if rise <= 0.0 || rise > MANTLE_MAX_RISE {
        return;
    }
    // A fence or a wall is not climbed: it is made to keep in
    let under = Vec3::new(front.x, top - 0.5, front.y).floor().as_ivec3();
    let tall = [under, under - IVec3::Y].into_iter().any(|cell| {
        world_map
            .get_block(cell)
            .is_some_and(|block| block.id.is_tall())
    });
    if tall {
        return;
    }
    let vertical = player.velocity.y.max(0.0);
    if feet + vertical * vertical / (2.0 * -player.felt_gravity()) >= top + STEP_HEIGHT / 4.0 {
        return;
    }
    // On the ledge, the back of the box just over the face of the wall
    let along = front.dot(axis.abs());
    let face = if axis.x + axis.y > 0.0 {
        along.floor()
    } else {
        along.floor() + 1.0
    };
    let raised = player.position.with_y(top + half_height + CONTACT_GAP);
    let onto = face + (axis.x + axis.y) * (player.width / 2.0 + CONTACT_GAP);
    let to = if axis.x != 0.0 {
        raised.with_x(onto)
    } else {
        raised.with_z(onto)
    };
    if world_map.collides(&raised, player)
        || world_map.collides(&to, player)
        || portals.goes_into(player.position, raised, passer)
        || portals.goes_into(raised, to, passer)
    {
        return;
    }
    let exit = axis * approach.xz().dot(axis).max(0.0) * MANTLE_KEPT_SPEED;
    player.footwork.mantle = Some(Mantle {
        from: world_map.to_world(player.position),
        to: world_map.to_world(to),
        elapsed_ms: 0,
        exit,
    });
    player.footwork.sliding = false;
    player.velocity = Vec3::ZERO;
    player.fall_distance = 0.0;
}

/// One input of `delta_ms` of a mantle: the player rises along the wall for
/// `MANTLE_RISE_SHARE` of `MANTLE_MS`, then goes onto the ledge, each eased, and stands on it
/// at the end, at the mantle's exit velocity.
fn climb_ledge(player: &mut Player, world_map: &Turned, delta_ms: u32) {
    let Some(mut mantle) = player.footwork.mantle else {
        return;
    };
    mantle.elapsed_ms = (mantle.elapsed_ms + delta_ms).min(MANTLE_MS);
    let t = mantle.elapsed_ms as f32 / MANTLE_MS as f32;
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (from, to) = (
        world_map.to_local(mantle.from),
        world_map.to_local(mantle.to),
    );
    let raised = from.with_y(to.y);
    player.position = if t < MANTLE_RISE_SHARE {
        from.lerp(raised, ease(t / MANTLE_RISE_SHARE))
    } else {
        raised.lerp(
            to,
            ease((t - MANTLE_RISE_SHARE) / (1.0 - MANTLE_RISE_SHARE)),
        )
    };
    player.velocity = Vec3::ZERO;
    player.fall_distance = 0.0;
    if mantle.elapsed_ms < MANTLE_MS {
        player.on_ground = false;
        player.footwork.mantle = Some(mantle);
        return;
    }
    player.footwork.mantle = None;
    player.on_ground = true;
    player.velocity.x = mantle.exit.x;
    player.velocity.z = mantle.exit.y;
    player.footwork.coyote_ms = COYOTE_MS;
    player.footwork.kicks = 0;
    give_air_jumps_back(player);
}

/// Where a press of jump kicks `player` off a wall, away from it: in the air, out of the coyote
/// time and with wall-kicks left (`WALL_KICKS`), on foot, neither on the wings nor on a ladder,
/// against a side of its box within `WALL_REACH`. Zero between two walls, where it kicks up.
fn wall_kick_away(
    player: &Player,
    world_map: &Turned,
    action: &PlayerFrameInput,
    in_liquid: bool,
) -> Option<Vec2> {
    // A jump from the ground, or just off an edge, takes the press
    let jumps = player.on_ground || player.footwork.coyote_ms > 0 && player.velocity.y <= 0.0;
    if !action.is_pressed(NetworkAction::Glide)
        || jumps
        || player.is_flying
        || player.is_gliding
        || in_liquid
        || !player.may(AccessoryMove::WallKick)
        || player.footwork.kicks >= WALL_KICKS
        || on_ladder(player, world_map)
    {
        return None;
    }
    let mut away = Vec2::ZERO;
    let mut touches = false;
    for axis in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
        let probe = player.position + axis * WALL_REACH;
        if world_map.collides(&probe, player) && !goes_into_portal(player, world_map, probe) {
            away -= axis.xz();
            touches = true;
        }
    }
    touches.then(|| away.normalize_or_zero())
}

/// Kicks `player` off a wall, `away` from it: up at `WALL_KICK_UP` and away at
/// `WALL_KICK_AWAY`, keeping its speed along the wall. The press is spent.
pub(super) fn wall_kick(player: &mut Player, away: Vec2) {
    let velocity = player.velocity.xz();
    let kicked = velocity - away * velocity.dot(away) + away * WALL_KICK_AWAY;
    player.velocity = Vec3::new(kicked.x, WALL_KICK_UP, kicked.y);
    player.fall_distance = 0.0;
    let footwork = &mut player.footwork;
    // A climber's kicks off its wall are not counted out: they may go on for ever
    footwork.kicks = footwork.kicks.saturating_add(1);
    footwork.kick_ms = WALL_KICK_MS;
    footwork.jump_buffer_ms = 0;
    footwork.jump_spent = true;
    footwork.sliding = false;
    give_air_jumps_back(player);
}

/// The velocity a jump leaves the ground at under a jump boost of `level`: each level raises
/// its height by `JUMP_BOOST_PER_LEVEL` blocks.
pub fn jump_velocity(level: u8) -> f32 {
    let extra = 2.0 * -GRAVITY * JUMP_BOOST_PER_LEVEL * f32::from(level);
    (JUMP_VELOCITY * JUMP_VELOCITY + extra).sqrt()
}

/// On a ladder, or any block that `climb`s, a player falls slowly, climbs by jumping or by
/// walking against a block, and holds on by sneaking.
fn climb(player: &mut Player, world_map: &Turned, action: &PlayerFrameInput, direction: Vec3) {
    if player.is_flying || !on_ladder(player, world_map) {
        return;
    }
    player.fall_distance = 0.0;
    give_air_jumps_back(player);
    let ahead = player.position + direction.with_y(0.0) * 0.1;
    let climbs = action.is_pressed(NetworkAction::JumpOrFlyUp)
        || direction != Vec3::ZERO && world_map.collides(&ahead, player);
    if climbs {
        player.velocity.y = LADDER_SPEED;
    } else if player.is_sneaking {
        player.velocity.y = 0.0;
    } else {
        player.velocity.y = player.velocity.y.max(-LADDER_SPEED);
    }
}

/// Whether the feet or the middle of the player are in a block that `climb`s.
pub(super) fn on_ladder(player: &Player, world_map: &Turned) -> bool {
    let feet = player.position - Vec3::Y * (player.height / 2.0 - 0.1);
    [feet, player.position].into_iter().any(|point| {
        world_map
            .get_block(point.floor().as_ivec3())
            .is_some_and(|block| block.id.is_climbable())
    })
}

/// One input of `delta` seconds of a drifter (`Player::drifts`) looking along `look`, in the
/// frame of its gravity: what little it weighs pulls it, whole before the move, and a press of
/// jump (within `JUMP_BUFFER_MS`) while its box touches a block on any side (within
/// `WALL_REACH`) pushes it off along the look at `PUSH_SPEED`, whatever its velocity was. The
/// press is spent. Returns whether it pushed off.
fn drift(player: &mut Player, world_map: &Turned, look: Vec3, delta: f32) -> bool {
    player.velocity.y += player.felt_gravity() * delta;
    if player.footwork.jump_buffer_ms == 0 || !touches_a_block(player, world_map) {
        return false;
    }
    let Some(look) = look.try_normalize() else {
        return false;
    };
    player.velocity = look * PUSH_SPEED;
    let footwork = &mut player.footwork;
    footwork.jump_buffer_ms = 0;
    footwork.jump_spent = true;
    true
}

/// Whether the box of `player` touches a block on one of its six sides, within `WALL_REACH`, in
/// the frame of its gravity: the open cells of a portal it would go into do not count.
fn touches_a_block(player: &Player, world_map: &Turned) -> bool {
    [
        Vec3::X,
        Vec3::NEG_X,
        Vec3::Y,
        Vec3::NEG_Y,
        Vec3::Z,
        Vec3::NEG_Z,
    ]
    .into_iter()
    .any(|axis| {
        let probe = player.position + axis * WALL_REACH;
        world_map.collides(&probe, player) && !goes_into_portal(player, world_map, probe)
    })
}

/// The second half of the gravity of the frame, for a player still in the air after its move,
/// which falls no faster than `TERMINAL_VELOCITY`.
fn finish_gravity(player: &mut Player, delta: f32) {
    if !player.is_flying && !player.on_ground {
        player.velocity.y =
            (player.velocity.y + player.felt_gravity() * delta / 2.0).max(-TERMINAL_VELOCITY);
    }
}

/// The vertical velocity of a player in a liquid: a weak gravity braked by a drag, jump held to
/// swim up and sneak held to swim down. A swimmer neither sinks nor floats: it rises or dives
/// where it looks. Pushing against a block while swimming up lifts the player out of the
/// water, so that it can climb onto the shore.
fn swim(
    player: &mut Player,
    world_map: &Turned,
    action: &PlayerFrameInput,
    direction: Vec3,
    delta: f32,
) {
    // Falling water carries the body down: it sinks toward `FALLS_CURRENT`, and a swim or a
    // jump up only slows it, with no push out of the water against a block
    let falls = world_map.in_falling_water(player);
    let (current, gravity) = if falls {
        (FALLS_CURRENT, FALLS_CURRENT * WATER_DRAG)
    } else {
        (0.0, WATER_GRAVITY)
    };
    if player.is_swimming {
        player.velocity.y = direction.y * SWIM_SPEED + current;
    } else {
        // A linear drag, without `exp`: the client and the server must compute the same value
        player.velocity.y += (gravity - WATER_DRAG * player.velocity.y) * delta;
        if action.is_pressed(NetworkAction::SneakOrFlyDown) {
            player.velocity.y = player.velocity.y.min(SWIM_DOWN_VELOCITY);
        }
    }
    if action.is_pressed(NetworkAction::JumpOrFlyUp) {
        let ahead = player.position + direction.with_y(0.0) * 0.1;
        let against_a_block = world_map.collides(&ahead, player);
        let up = if falls {
            SWIM_UP_VELOCITY + current
        } else if against_a_block {
            WATER_EXIT_VELOCITY
        } else {
            SWIM_UP_VELOCITY
        };
        player.velocity.y = player.velocity.y.max(up);
    }
}

/// Moves the player by its vertical velocity, and stops it against the block in the way: on
/// top of it when falling, which lands the player, right under it when rising, from where it
/// falls back. Returns the blocks fallen when the player lands, counted by its weight: those a
/// fall in the world's gravity ending at the same speed would last. It rises no faster than
/// `MAX_UPWARD_VELOCITY` and falls no faster than `TERMINAL_VELOCITY`, but adrift.
pub(super) fn move_vertically(player: &mut Player, world_map: &Turned, delta: f32) -> Option<f32> {
    // A drifter goes as fast any way, up to `DRIFT_TOP_SPEED` (`move_in_frame`)
    if !player.drifts() {
        player.velocity.y = player
            .velocity
            .y
            .clamp(-TERMINAL_VELOCITY, MAX_UPWARD_VELOCITY);
    }
    let distance = player.velocity.y * delta;

    if player.is_flying {
        player.velocity.y = 0.0;
        fly_vertically(player, world_map, distance);
        player.on_ground = false;
        return None;
    }

    let was_on_ground = player.on_ground;
    let steps = (distance.abs() / MAX_VERTICAL_STEP).ceil().max(1.0);
    let step = distance / steps;
    let half_height = player.height / 2.0;
    for _ in 0..steps as u32 {
        let new_y = player.position.y + step;
        let candidate = player.position.with_y(new_y);
        let into_portal = goes_into_portal(player, world_map, candidate);
        if into_portal || !world_map.collides(&candidate, player) {
            player.position.y = new_y;
            player.fall_distance += (-step).max(0.0) * player.weight;
            if into_portal {
                // The rest of the move is made out of the twin, in the next input
                player.on_ground = false;
                return None;
            }
            continue;
        }

        // The blocks are whole cells: the player is put against the one it ran into
        let falling = step < 0.0;
        let contact = if falling {
            (new_y - half_height).floor() + 1.0 + half_height + CONTACT_GAP
        } else {
            (new_y + half_height).floor() - half_height - CONTACT_GAP
        };
        let (low, high) = if falling {
            (new_y, player.position.y)
        } else {
            (player.position.y, new_y)
        };
        if (low..=high).contains(&contact)
            && !world_map.collides(&player.position.with_y(contact), player)
        {
            player.fall_distance += (player.position.y - contact).max(0.0) * player.weight;
            player.position.y = contact;
        } else if falling {
            // A block lower than its cell, such as a slab: its top is a whole sixteenth
            let feet = ((new_y - half_height) * 16.0).floor();
            let top = (1..=8)
                .map(|step| (feet + step as f32) / 16.0 + half_height + CONTACT_GAP)
                .take_while(|y| *y <= player.position.y)
                .find(|y| !world_map.collides(&player.position.with_y(*y), player));
            if let Some(top) = top {
                player.fall_distance += (player.position.y - top) * player.weight;
                player.position.y = top;
            }
        }
        if player.drifts() {
            // A drifter comes against what a cell does not fill whole too
            approach(player, world_map, Vec3::Y * (new_y - player.position.y));
        }
        player.velocity.y = 0.0;
        player.on_ground = falling;
        if !falling {
            return None;
        }
        let fallen = std::mem::take(&mut player.fall_distance);
        let fallen = if lands_on(player, world_map, BlockId::cushions) {
            0.0
        } else {
            fallen
        };
        return (!was_on_ground).then_some(fallen);
    }
    player.on_ground = false;
    None
}

/// Whether a block that is `kind` (`BlockId::cushions`, `BlockId::bounces`) is under the feet
/// of `player`: in any of the cells its box rests on.
fn lands_on(player: &Player, world_map: &Turned, kind: impl Fn(&BlockId) -> bool) -> bool {
    let below = (player.position.y - player.height / 2.0 - 0.05).floor() as i32;
    let half_width = player.width / 2.0;
    [-half_width, half_width]
        .into_iter()
        .flat_map(|dx| [-half_width, half_width].map(|dz| (dx, dz)))
        .chain([(0.0, 0.0)])
        .any(|(dx, dz)| {
            let x = (player.position.x + dx).floor() as i32;
            let z = (player.position.z + dz).floor() as i32;
            world_map
                .get_block(IVec3::new(x, below, z))
                .is_some_and(|block| kind(&block.id))
        })
}

/// Throws `player`, which landed on a bounce cap from `fallen` blocks, back up along its up:
/// `BOUNCE_HEIGHT` above the cap, `BOUNCE_GAIN` higher per block fallen, at most
/// `BOUNCE_MAX_HEIGHT`, and `SPRING_BOUNCE` times that with the Spring Soles. Its momentum across
/// is kept, as in the air.
fn bounce(player: &mut Player, fallen: f32) {
    let mut height = (BOUNCE_HEIGHT + fallen * BOUNCE_GAIN).min(BOUNCE_MAX_HEIGHT);
    // The Spring Soles throw higher
    if player.may(AccessoryMove::ChargedJump) {
        height *= SPRING_BOUNCE;
    }
    player.velocity.y = (2.0 * -GRAVITY * height).sqrt();
    player.on_ground = false;
    player.footwork.coyote_ms = 0;
    player.footwork.bounce_ms = BOUNCE_SHOW_MS;
    give_air_jumps_back(player);
}

/// Whether the centre of `player` goes, moving to `candidate`, into an open portal that lets it
/// through (`Portals::goes_into`).
pub(super) fn goes_into_portal(player: &Player, world_map: &Turned, candidate: Vec3) -> bool {
    world_map
        .portals()
        .goes_into(player.position, candidate, player.passer())
}

/// The horizontal speed `player` moves at out of the water, in blocks/s.
pub fn top_speed(player: &Player) -> f32 {
    speed(player, false, false)
}

/// The horizontal speed of the player, in blocks/s: less while it draws a bow.
pub(super) fn speed(player: &Player, in_liquid: bool, in_lava: bool) -> f32 {
    let held_back = if player.bow_draw_ms > 0 {
        DRAW_SPEED_MULTIPLIER
    } else if player.shield_ms > 0 {
        super::shield::RAISED_SPEED_MULTIPLIER
    } else {
        1.0
    };
    // and the guard, the stagger or the hitstun of the duel
    let held_back = held_back * super::fencing::speed_factor(player);
    // and a mover pressing it (`pushing`)
    let held_back = if player.mover_pressed {
        held_back * super::pushing::MOVER_BRAKE
    } else {
        held_back
    };
    let drawing = held_back
        * super::effects::StatusEffects::speed_factor_of(player.slowness, player.swiftness);
    let speed = if player.is_flying {
        let sprint = if player.is_sprinting {
            FLY_SPRINT_SPEED_MULTIPLIER
        } else {
            1.0
        };
        SPEED * FLY_SPEED_MULTIPLIER * sprint
    } else if in_lava {
        SPEED * LAVA_SPEED_MULTIPLIER
    } else if player.is_swimming {
        SWIM_SPEED
    } else if in_liquid {
        SPEED * WATER_SPEED_MULTIPLIER
    } else if player.is_sneaking {
        SPEED * SNEAK_SPEED_MULTIPLIER
    } else if player.is_sprinting {
        SPEED * SPRINT_SPEED_MULTIPLIER
    } else {
        SPEED
    };
    speed * drawing
}

/// Moves the player along `direction`, as far as its horizontal velocity does not already
/// carry it that way, and by that velocity, along x then along z,
/// by steps of `MAX_VERTICAL_STEP` at most, so that a fast player crosses no block. On foot,
/// an axis is moved until a block stops it, and its velocity dropped, so the player slides
/// along walls, and a player sneaking on the ground does not step off it; a step into an open
/// portal that lets the player through is made whatever lies behind its wall cells, and ends
/// the move (`goes_into_portal`). A flying player is stopped by the blocks as a walking one,
/// without stepping up; a spectator goes through them (`passes_through_blocks`).
pub(super) fn apply_wished_direction(
    player: &mut Player,
    world_map: &Turned,
    direction: Vec3,
    in_liquid: bool,
    in_lava: bool,
    delta: f32,
) {
    // A running conveyor carries a player standing on it (`logistics::conveyor_push`)
    let carried = if player.on_ground && !player.is_flying && !in_liquid {
        let feet = player.position - Vec3::Y * player.height / 2.0;
        world_map.conveyor_push(feet)
    } else {
        Vec3::ZERO
    };
    // The keys add what the velocity lacks of the speed along where they lead, no more: a
    // player carried faster than it walks is not sped up by walking
    let speed = speed(player, in_liquid, in_lava);
    let along = player.velocity.xz().dot(direction.xz()).max(0.0);
    let walk = (speed - along).max(0.0);
    let step = direction.with_y(0.0) * (walk * delta)
        + Vec3::Y * (direction.y * (speed * delta))
        + (player.velocity.with_y(0.0) + carried) * delta;
    // A sneak keeps to the ground; a slide, which sneaking ends, goes off it
    let keeps_to_the_ground = player.is_sneaking && player.on_ground;

    for axis in [Vec3::X, Vec3::Z] {
        let along = step.dot(axis);
        if passes_through_blocks(player) {
            player.position += axis * along;
            continue;
        }
        if along == 0.0 {
            continue;
        }
        let steps = (along.abs() / MAX_VERTICAL_STEP).ceil();
        for _ in 0..steps as u32 {
            let moved = player.position + axis * (along / steps);
            if goes_into_portal(player, world_map, moved) {
                player.position = moved;
                return;
            }
            if world_map.collides(&moved, player) {
                let up = moved + Vec3::Y * STEP_HEIGHT;
                let over = player.position + Vec3::Y * STEP_HEIGHT;
                if player.on_ground
                    && along != 0.0
                    && !world_map.collides(&over, player)
                    && !world_map.collides(&up, player)
                {
                    player.position = up;
                    continue;
                }
                if player.drifts() {
                    // A drifter comes against the wall, so that it touches it and may push off
                    approach(player, world_map, axis * (along / steps));
                }
                player.velocity *= Vec3::ONE - axis;
                break;
            }
            let below = moved - Vec3::Y * SNEAK_GROUND_PROBE;
            if keeps_to_the_ground && !world_map.collides(&below, player) {
                break;
            }
            player.position = moved;
        }
    }

    if player.is_flying {
        fly_vertically(player, world_map, step.y);
    }
}

/// Whether `player` moves through the blocks: a spectator, who always flies.
fn passes_through_blocks(player: &Player) -> bool {
    player.is_flying && player.game_mode.is_spectator()
}

/// Moves a flying `player` up or down by `distance`, by steps of `MAX_VERTICAL_STEP` at most,
/// against the block in the way, but through the blocks when it passes through them
/// (`passes_through_blocks`). A flyer does not land: it stays up against the floor.
fn fly_vertically(player: &mut Player, world_map: &Turned, distance: f32) {
    if distance == 0.0 {
        return;
    }
    if passes_through_blocks(player) {
        player.position.y += distance;
        return;
    }
    let steps = (distance.abs() / MAX_VERTICAL_STEP).ceil();
    let step = distance / steps;
    for _ in 0..steps as u32 {
        let moved = player.position + Vec3::Y * step;
        if world_map.collides(&moved, player) {
            approach(player, world_map, Vec3::Y * step);
            player.velocity.y = 0.0;
            return;
        }
        player.position = moved;
    }
}

/// Moves `player` as far toward `step` as it goes without colliding, by halves of it: within a
/// 256th of it.
fn approach(player: &mut Player, world_map: &Turned, step: Vec3) {
    let mut part = step;
    for _ in 0..8 {
        part /= 2.0;
        let moved = player.position + part;
        if !world_map.collides(&moved, player) {
            player.position = moved;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::players::accessories::wear_the_body;
    use crate::players::constants::{
        DRAG_MS, SNEAK_BODY_SCALE, STORM_CHARGE_MS, STORM_DASH_SPEED, VEIL_HOVER_MS,
        VEIL_HOVER_SINK,
    };
    use crate::players::wings::{EMBER_GLIDE, VEIL_GLIDE};
    use crate::players::MovementState;
    use crate::world::{ForbiddenMoves, WindRivers};
    use crate::{
        messages::PlayerId,
        players::{
            accessories::BACK_SLOT,
            armour::ArmourPiece,
            constants::{WATER_DRAG, WATER_GRAVITY, WATER_SPEED_MULTIPLIER},
            game_mode::{fall_damage, impact_damage, GameMode, MAX_HEALTH},
            PLAYER_HEIGHT, PLAYER_WIDTH,
        },
        world::{
            world_position_to_chunk_position, BlockHitbox, BlockId, Chunk, FaceDirection, ItemId,
            ItemStack, ItemType, Portal, PortalColor,
        },
    };
    use std::f32::consts::PI;

    #[test]
    fn each_level_of_jump_boost_raises_a_jump_by_half_a_block() {
        let height = |level| jump_velocity(level).powi(2) / (2.0 * -GRAVITY);
        assert_eq!(jump_velocity(0), JUMP_VELOCITY);
        for level in 1..=3 {
            let raised = height(level) - height(0);
            assert!((raised - 0.5 * f32::from(level)).abs() < 1e-3, "{raised}");
        }
    }

    #[test]
    fn a_player_falls_out_fifty_blocks_under_the_floor() {
        assert_eq!((fall_limit(-64), fall_limit(-256)), (-114.0, -306.0));
    }

    /// Top surface of the test floor.
    const FLOOR_TOP: f32 = 64.0;

    /// Loaded chunks from y = 64 up, with nothing in them.
    fn open_air() -> ChunkMap {
        ChunkMap::with_loaded_region(IVec3::new(-16, 64, -16), IVec3::new(15, 127, 15))
    }

    /// A stone floor from y = 60 to y = 63, in chunks loaded up to y = 95.
    fn flat_world() -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-40, 48, -40), IVec3::new(40, 95, 40));
        world.fill_box(
            IVec3::new(-40, 60, -40),
            IVec3::new(40, 63, 40),
            BlockId::Stone,
        );
        world
    }

    /// A player standing on the floor, wearing the accessories of the body: every move it
    /// makes is granted.
    fn standing_player() -> Player {
        let mut player = bare_player();
        wear_the_body(&mut player);
        player
    }

    /// A player standing on the floor, wearing no accessory.
    fn bare_player() -> Player {
        let id: PlayerId = 1;
        let mut player = Player::new(
            id,
            "tester".into(),
            Vec3::new(0.5, FLOOR_TOP + 0.9, 0.5),
            Transform::default(),
        );
        player.on_ground = true;
        player
    }

    /// A player in creative mode, flying at y = 100.
    fn flyer() -> Player {
        let mut player = standing_player();
        player.game_mode = GameMode::Creative;
        player.is_flying = true;
        player.on_ground = false;
        player.position.y = 100.0;
        player
    }

    /// A spectator, flying through the blocks at y = 100.
    fn spectator() -> Player {
        let mut player = flyer();
        player.game_mode = GameMode::Spectator;
        player
    }

    fn frame(actions: &[NetworkAction]) -> PlayerFrameInput {
        PlayerFrameInput {
            delta_ms: 16,
            inputs: actions.iter().cloned().collect(),
            ..default()
        }
    }

    fn simulate(player: &mut Player, world: &ChunkMap, actions: &[NetworkAction], frames: u32) {
        let input = frame(actions);
        for _ in 0..frames {
            simulate_player_movement(player, world, &input);
        }
    }

    #[test]
    fn a_knocked_back_player_slides_away_and_stops() {
        let world = flat_world();
        let mut player = standing_player();
        let start = player.position;
        player.knock_back(Vec3::X, 6.0);
        simulate(&mut player, &world, &[], 10);
        assert!(!player.on_ground, "the hop lifts it");
        assert!(player.position.y > start.y + 0.1);
        simulate(&mut player, &world, &[], 120);
        assert_eq!(player.velocity, Vec3::ZERO);
        assert!(player.on_ground);
        let pushed = player.position.x - start.x;
        assert!((1.0..4.0).contains(&pushed), "pushed {pushed} blocks");
        assert_eq!(player.position.z, start.z);
    }

    #[test]
    fn a_sneaking_player_is_knocked_back_half_as_hard() {
        let world = flat_world();
        let mut standing = standing_player();
        let mut sneaking = standing_player();
        sneaking.is_sneaking = true;
        standing.knock_back(Vec3::X, 8.0);
        sneaking.knock_back(Vec3::X, 8.0);
        assert_eq!(standing.velocity.x, 8.0);
        assert_eq!(sneaking.velocity.x, 4.0);
        assert_eq!(sneaking.velocity.y, standing.velocity.y, "the same hop");
        let start = standing.position.x;
        simulate(&mut standing, &world, &[], 120);
        simulate(&mut sneaking, &world, &[NetworkAction::SneakOrFlyDown], 120);
        let (far, near) = (standing.position.x - start, sneaking.position.x - start);
        assert!(near > 0.0 && near < far * 0.75, "{near} against {far}");
    }

    #[test]
    fn a_wall_stops_a_knock_back() {
        let mut world = flat_world();
        world.fill_box(IVec3::new(2, 64, -5), IVec3::new(2, 70, 5), BlockId::Stone);
        let mut player = standing_player();
        player.knock_back(Vec3::new(1.0, 0.0, 0.2), 20.0);
        simulate(&mut player, &world, &[], 120);
        assert!(player.position.x + player.width / 2.0 <= 2.0);
        assert!(player.position.z > 0.5, "it slides along the wall");
        assert_eq!(player.velocity, Vec3::ZERO);
    }

    /// A player standing on the floor thrown along +x at `speed` by a blow under crossing
    /// blades (`Player::throw`), stunned by it, and lifted `lift` blocks/s at least.
    fn thrown(mut player: Player, speed: f32, lift: f32) -> Player {
        player.throw(Vec3::X, speed);
        player.velocity.y = player.velocity.y.max(lift);
        player.fencing.thrown = true;
        player
            .fencing
            .stun(super::super::fencing::Blow::Light.hitstun_ms());
        player
    }

    #[test]
    fn a_blow_adds_its_push_a_light_one_throws_as_far_as_a_knock_back_and_a_finisher_farther() {
        let world = flat_world();
        let start = standing_player().position.x;
        // Still, a light blow's push is a knock back's: it goes as far
        let mut light = thrown(standing_player(), 5.0, 0.0);
        let mut knocked = standing_player();
        knocked.knock_back(Vec3::X, 5.0);
        assert_eq!(light.velocity, knocked.velocity);
        simulate(&mut light, &world, &[], 120);
        simulate(&mut knocked, &world, &[], 120);
        let near = light.position.x - start;
        assert!((near - (knocked.position.x - start)).abs() < 1e-4);
        assert!((1.0..2.0).contains(&near), "{near}");
        assert!(!light.fencing.thrown, "on its feet again");
        // A finisher, twice the push and higher: much farther
        let mut finisher = thrown(standing_player(), 10.0, 6.5);
        simulate(&mut finisher, &world, &[], 120);
        let far = finisher.position.x - start;
        assert!((7.0..12.0).contains(&far), "{far}");
        assert_eq!(finisher.velocity, Vec3::ZERO);

        // Moving already, the push adds to the velocity rather than take its place
        let mut sliding = standing_player();
        sliding.velocity = Vec3::new(-8.0, 0.0, 8.0);
        sliding.throw(Vec3::X, 5.0);
        assert_eq!((sliding.velocity.x, sliding.velocity.z), (-3.0, 8.0));
        // Blows adding up end at 16 blocks/s
        sliding.throw(Vec3::Z, 10.0);
        assert!((sliding.velocity.xz().length() - 16.0).abs() < 1e-4);
        // Sneaking does not lessen it
        let mut sneaking = standing_player();
        sneaking.is_sneaking = true;
        sneaking.throw(Vec3::X, 8.0);
        assert_eq!(sneaking.velocity.x, 8.0);
    }

    #[test]
    fn the_way_the_keys_of_the_last_input_lead_bends_a_throw() {
        let world = flat_world();
        // The camera looks north (-z): back is south (+z)
        let held = |keys: &[NetworkAction]| {
            let mut player = standing_player();
            simulate(&mut player, &world, keys, 1);
            player.velocity = Vec3::ZERO;
            player.throw(Vec3::Z, 5.0);
            player.velocity.xz()
        };
        assert_eq!(held(&[]), Vec2::new(0.0, 5.0));
        assert_eq!(held(&[NetworkAction::MoveBackward]), Vec2::new(0.0, 6.0));
        assert_eq!(held(&[NetworkAction::MoveForward]), Vec2::new(0.0, 4.0));
        let across = held(&[NetworkAction::MoveRight]);
        assert_eq!(across.y, 5.0);
        assert!((across.x - 1.0).abs() < 1e-5, "{across}");
    }

    /// Steps a thrown player until it lands, pressing the slide and roll key in the input
    /// `pressed_before` inputs of 16 ms before the one it lands in. Returns whether it teched,
    /// and the player.
    fn land_thrown(pressed_before: u32) -> (bool, Player) {
        let world = flat_world();
        let mut probe = thrown(bare_player(), 5.0, 0.0);
        let mut inputs = 0;
        while !simulate_player_movement(&mut probe, &world, &frame(&[]))
            .fallen
            .is_some()
        {
            inputs += 1;
            assert!(inputs < 100);
        }
        let mut player = thrown(bare_player(), 5.0, 0.0);
        for input in 0..=inputs {
            let keys: &[NetworkAction] = if input + pressed_before == inputs {
                &[NetworkAction::SlideOrRoll]
            } else {
                &[]
            };
            let outcome = simulate_player_movement(&mut player, &world, &frame(keys));
            if input == inputs {
                assert!(player.on_ground);
                return (outcome.teched, player);
            }
            assert!(!outcome.teched);
        }
        unreachable!()
    }

    #[test]
    fn a_thrown_player_pressing_the_roll_key_just_before_landing_techs_up_in_a_roll() {
        // Without the knee pads: a tech is no roll of the accessory
        let (teched, player) = land_thrown(13);
        assert!(teched, "208 ms before");
        assert!(player.footwork.roll_ms > 0, "up in a roll");
        assert!(!player.fencing.thrown && !player.fencing.stunned());
        assert!(player.fencing.untouchable_ms > 0);
        // The roll goes on along the throw, the keys leading nowhere
        assert!(player.velocity.x > 0.0);
        assert!(land_thrown(0).0, "pressed as it lands");
        // Too early, or never: it lands as thrown, still stunned
        let (teched, player) = land_thrown(14);
        assert!(!teched, "224 ms before");
        assert_eq!(player.footwork.roll_ms, 0);
        assert_eq!(player.fencing.untouchable_ms, 0);
    }

    #[test]
    fn a_tech_softens_no_fall_where_a_game_lends_no_roll() {
        let world = flat_world();
        // The blocks that hurt of a fall of 15, teched
        let teched = |loadout: Option<&[ItemId]>| {
            let mut player = bare_player();
            if let Some(loadout) = loadout {
                player.inventory.lock_accessories(loadout).unwrap();
            }
            player.position.y += 15.0;
            player.on_ground = false;
            player.fencing.thrown = true;
            for _ in 0..200 {
                // Pressed again and again: one press is always just before the landing
                let pressed = !player.footwork.slide_key_held;
                let keys: &[NetworkAction] = if pressed {
                    &[NetworkAction::SlideOrRoll]
                } else {
                    &[]
                };
                let outcome = simulate_player_movement(&mut player, &world, &frame(keys));
                if let Some(fallen) = outcome.fallen {
                    assert!(outcome.teched);
                    assert!(player.footwork.roll_ms > 0, "up in a roll all the same");
                    return fallen;
                }
            }
            panic!("never landed");
        };
        let whole = teched(Some(&[ItemId::SlideGreaves]));
        assert!((whole - 15.0).abs() < 0.1, "{whole}");
        assert!(teched(Some(&[ItemId::KneePads])) < whole);
        assert!(teched(None) < whole, "its own accessories: as ever");
    }

    #[test]
    fn a_player_thrown_fast_into_a_wall_splats_and_stays_down() {
        let mut world = flat_world();
        world.fill_box(IVec3::new(2, 64, -5), IVec3::new(2, 70, 5), BlockId::Stone);
        let splats = |mut player: Player| {
            let mut splatted = false;
            for _ in 0..30 {
                let outcome = simulate_player_movement(&mut player, &world, &frame(&[]));
                splatted |= outcome.splatted;
            }
            (splatted, player)
        };
        let (splatted, player) = splats(thrown(standing_player(), 10.0, 0.0));
        assert!(splatted);
        assert!(player.fencing.splat_ms > 0 && player.fencing.riposte_ms > 0);
        assert_eq!(player.velocity.xz(), Vec2::ZERO);
        assert!(!player.fencing.thrown);
        // Down, it neither walks nor jumps
        let mut down = player.clone();
        let at = down.position;
        simulate(
            &mut down,
            &world,
            &[NetworkAction::MoveBackward, NetworkAction::JumpOrFlyUp],
            10,
        );
        assert!(
            down.position.distance(at) < 1e-3,
            "{} {}",
            down.position,
            at
        );
        // Up again after 650 ms
        simulate(&mut down, &world, &[NetworkAction::MoveBackward], 40);
        assert!(down.position.z > at.z + 0.5);

        // Slower than 6.5 blocks/s, or not thrown by a blow, it only stops
        let (splatted, player) = splats(thrown(standing_player(), 6.0, 0.0));
        assert!(!splatted);
        assert_eq!(player.fencing.splat_ms, 0);
        let mut knocked = standing_player();
        knocked.knock_back(Vec3::X, 10.0);
        let (splatted, player) = splats(knocked);
        assert!(!splatted);
        assert_eq!(player.fencing.splat_ms, 0);
    }

    /// A player standing on the floor, holding an iron sword, wearing no accessory.
    fn armed_player() -> Player {
        let mut player = bare_player();
        let sword = ItemId::IronSword;
        player.inventory.inner.insert(
            0,
            ItemStack {
                item_id: sword,
                item_type: sword.get_default_type(),
                nb: 1,
            },
        );
        player
    }

    /// Where `player` ends a dodge pressed with `keys` held, from where it was: the move across.
    fn dodged(mut player: Player, keys: &[NetworkAction]) -> (Vec2, Player) {
        let world = flat_world();
        let start = player.position;
        let mut pressed = keys.to_vec();
        pressed.push(NetworkAction::SlideOrRoll);
        simulate(&mut player, &world, &pressed, 1);
        // The keys let go: only the dodge moves it
        simulate(&mut player, &world, &[], 60);
        ((player.position - start).xz(), player)
    }

    #[test]
    fn the_slide_key_with_a_weapon_dodges_three_blocks_back_or_the_way_held() {
        // The camera looks north (-z): back is south
        let (moved, player) = dodged(armed_player(), &[]);
        assert!((3.0..4.0).contains(&moved.y), "{moved}");
        assert!(moved.x.abs() < 1e-4);
        assert_eq!(player.fencing.dodges, 1);
        // Held to the right, to the right, not walked on top of it
        let (moved, _) = dodged(armed_player(), &[NetworkAction::MoveRight]);
        assert!((3.0..4.0).contains(&moved.x), "{moved}");
        // Untouchable from the press
        let world = flat_world();
        let mut player = armed_player();
        simulate(&mut player, &world, &[NetworkAction::SlideOrRoll], 1);
        assert_eq!(
            u32::from(player.fencing.untouchable_ms),
            super::super::fencing::DODGE_UNTOUCHABLE_MS
        );
        // No hand nor tool, the classic rules, or the rule against the slide: nothing
        let (moved, _) = dodged(bare_player(), &[]);
        assert_eq!(moved, Vec2::ZERO);
        let mut classic = armed_player();
        classic.combat = CombatStyle::Classic;
        let (moved, player) = dodged(classic, &[]);
        assert_eq!(moved, Vec2::ZERO);
        assert_eq!(player.fencing.dodges, 0);
        let mut ruled = armed_player();
        ruled.forbidden_moves = ForbiddenMoves {
            sliding: true,
            ..Default::default()
        };
        assert_eq!(dodged(ruled, &[]).0, Vec2::ZERO);
    }

    #[test]
    fn a_dodge_waits_650_ms_for_the_next_and_a_sprint_into_the_key_still_slides() {
        let world = flat_world();
        let mut player = armed_player();
        let press = [NetworkAction::SlideOrRoll];
        simulate(&mut player, &world, &press, 1);
        // Pressed again 400 ms later: nothing
        simulate(&mut player, &world, &[], 24);
        simulate(&mut player, &world, &press, 1);
        assert_eq!(player.fencing.dodges, 1);
        // 700 ms after the first: a second one
        simulate(&mut player, &world, &[], 18);
        simulate(&mut player, &world, &press, 1);
        assert_eq!(player.fencing.dodges, 2);

        // Sprinting with the greaves on, the key slides as before
        let mut player = armed_player();
        wear_the_body(&mut player);
        player.position.z = 30.5;
        simulate(&mut player, &world, &RUN, 30);
        simulate(&mut player, &world, &RUN_AND_SLIDE, 1);
        assert!(player.footwork.sliding);
        assert_eq!(player.fencing.dodges, 0);
    }

    #[test]
    fn sneak_and_a_press_high_in_the_air_plunge_down_at_24_blocks_a_second() {
        let world = flat_world();
        let plunge = [NetworkAction::SneakOrFlyDown, NetworkAction::LeftClick];
        // Five blocks over the floor
        let high = || {
            let mut player = armed_player();
            player.position.y += 5.0;
            player.on_ground = false;
            player
        };
        let mut player = high();
        simulate(&mut player, &world, &plunge, 1);
        assert!(player.fencing.plunging);
        assert!(player.velocity.y < -23.5, "{}", player.velocity);
        let mut inputs = 1;
        loop {
            let outcome = simulate_player_movement(&mut player, &world, &frame(&[]));
            inputs += 1;
            if outcome.plunged.is_some() {
                break;
            }
            assert!(inputs < 20, "lands at once");
        }
        assert!(player.on_ground && !player.fencing.plunging);
        assert!(player.fencing.recovery_ms > 0);
        assert_eq!(player.fencing.plunges, 1);
        // A fall from there takes more than twice as long
        let mut faller = high();
        let mut fell = 0;
        while !faller.on_ground {
            simulate(&mut faller, &world, &[], 1);
            fell += 1;
        }
        assert!(fell > 2 * inputs, "{fell} {inputs}");

        // From a jump off flat ground, never: not high enough
        let mut hop = armed_player();
        simulate(&mut hop, &world, &[NetworkAction::JumpOrFlyUp], 1);
        let mut plunged = false;
        while !hop.on_ground {
            simulate(&mut hop, &world, &plunge, 1);
            simulate(&mut hop, &world, &[], 1);
            plunged |= hop.fencing.plunging;
        }
        assert!(!plunged);
        // Nor under the classic rules
        let mut classic = high();
        classic.combat = CombatStyle::Classic;
        simulate(&mut classic, &world, &plunge, 1);
        assert!(!classic.fencing.plunging);
    }

    #[test]
    fn player_standing_on_the_floor_stays_on_it() {
        let world = flat_world();
        let mut player = standing_player();
        let start = player.position;
        simulate(&mut player, &world, &[], 200);
        assert!(
            (player.position.y - start.y).abs() < 0.05,
            "y drifted from {} to {}",
            start.y,
            player.position.y
        );
        assert_eq!(player.position.x, start.x);
        assert_eq!(player.position.z, start.z);
    }

    #[test]
    fn walking_forward_moves_along_the_camera_direction() {
        let world = flat_world();
        let mut player = standing_player();
        let start = player.position;
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 50);
        // Default camera looks toward -Z: 50 frames * 5 m/s * 0.016 s = 4 m.
        assert!((player.position.z - (start.z - 4.0)).abs() < 1e-3);
        assert!((player.position.x - start.x).abs() < 1e-4);
        assert!((player.position.y - start.y).abs() < 0.05);
    }

    #[test]
    fn frame_delta_is_clamped_to_the_maximum() {
        let world = flat_world();
        let walk = |delta_ms: u64| {
            let mut player = standing_player();
            let mut input = frame(&[NetworkAction::MoveForward]);
            input.delta_ms = delta_ms;
            simulate_player_movement(&mut player, &world, &input);
            player.position
        };
        let at_limit = walk(MAX_FRAME_DELTA_MS);
        assert_ne!(at_limit, standing_player().position);
        assert_eq!(walk(MAX_FRAME_DELTA_MS + 1), at_limit);
        assert_eq!(walk(u64::MAX), at_limit);
    }

    #[test]
    fn walking_follows_a_rotated_camera() {
        let world = flat_world();
        let mut player = standing_player();
        let start = player.position;
        let mut input = frame(&[NetworkAction::MoveForward]);
        // Quarter turn to the left: forward becomes -X.
        input.camera = Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        for _ in 0..50 {
            simulate_player_movement(&mut player, &world, &input);
        }
        assert!((player.position.x - (start.x - 4.0)).abs() < 1e-3);
        assert!((player.position.z - start.z).abs() < 1e-3);
    }

    #[test]
    fn sprinting_forward_is_faster_than_walking() {
        let world = flat_world();
        let mut player = standing_player();
        let start = player.position;
        simulate(
            &mut player,
            &world,
            &[NetworkAction::MoveForward, NetworkAction::Sprint],
            50,
        );
        let expected = 4.0 * SPRINT_SPEED_MULTIPLIER;
        assert!((start.z - player.position.z - expected).abs() < 1e-3);
    }

    #[test]
    fn sprinting_without_moving_forward_does_not_speed_up() {
        let world = flat_world();
        let mut player = standing_player();
        let start = player.position;
        simulate(
            &mut player,
            &world,
            &[NetworkAction::MoveBackward, NetworkAction::Sprint],
            50,
        );
        assert!((player.position.z - start.z - 4.0).abs() < 1e-3);
    }

    #[test]
    fn a_sprinting_flyer_goes_twice_as_fast() {
        let world = open_air();
        let mut player = flyer();
        let start = player.position;
        simulate(
            &mut player,
            &world,
            &[NetworkAction::MoveForward, NetworkAction::Sprint],
            20,
        );
        // 20 frames of 16 ms at 5 * 4 * 2 blocks/s, staying in the loaded chunks
        let expected = 0.32 * SPEED * FLY_SPEED_MULTIPLIER * FLY_SPRINT_SPEED_MULTIPLIER;
        let moved = start.z - player.position.z;
        assert!(
            (moved - expected).abs() < 1e-2,
            "{moved} instead of {expected}"
        );
    }

    /// The flat world with a room of stone walls round the origin, from the floor up to y = 70:
    /// x and z of -3 to 3 inside, open above.
    fn walled_room() -> ChunkMap {
        let mut world = flat_world();
        for (from, to) in [
            (IVec3::new(-4, 64, -4), IVec3::new(4, 70, -4)),
            (IVec3::new(-4, 64, 4), IVec3::new(4, 70, 4)),
            (IVec3::new(-4, 64, -4), IVec3::new(-4, 70, 4)),
            (IVec3::new(4, 64, -4), IVec3::new(4, 70, 4)),
        ] {
            world.fill_box(from, to, BlockId::Stone);
        }
        world
    }

    #[test]
    fn a_flyer_is_stopped_by_walls_and_floors_and_a_spectator_goes_through_them() {
        let world = walled_room();
        for (mode, through) in [(GameMode::Creative, false), (GameMode::Spectator, true)] {
            for keys in [
                &[NetworkAction::MoveForward][..],
                &[NetworkAction::MoveBackward],
                &[NetworkAction::MoveLeft],
                &[NetworkAction::MoveRight],
            ] {
                let mut player = flyer();
                player.game_mode = mode;
                player.position = Vec3::new(0.5, 67.0, 0.5);
                simulate(&mut player, &world, keys, 120);
                let inside = player.position.xz().abs().max_element() < 4.0;
                assert_eq!(inside, !through, "{mode:?} {keys:?}: {}", player.position);
                assert!(player.is_flying, "{mode:?} still flies");
            }
            let mut player = flyer();
            player.game_mode = mode;
            player.position = Vec3::new(0.5, 67.0, 0.5);
            simulate(&mut player, &world, &[NetworkAction::SneakOrFlyDown], 120);
            let above = player.position.y - player.height / 2.0 >= FLOOR_TOP - 1e-3;
            assert_eq!(above, !through, "{mode:?} down: {}", player.position);
        }
    }

    #[test]
    fn a_spectator_always_flies() {
        let world = flat_world();
        let mut player = standing_player();
        player.game_mode = GameMode::Spectator;
        simulate(&mut player, &world, &[NetworkAction::ToggleFlyMode], 1);
        assert!(player.is_flying);
    }

    #[test]
    fn walking_into_a_wall_stops_the_player() {
        let mut world = flat_world();
        world.fill_box(
            IVec3::new(-5, 64, -3),
            IVec3::new(5, 66, -3),
            BlockId::Stone,
        );
        let mut player = standing_player();
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 100);
        // Wall occupies z in [-3, -2); the player's half width is 0.4.
        assert!(
            player.position.z >= -2.0 + 0.4 - 1e-3,
            "z = {}",
            player.position.z
        );
    }

    #[test]
    fn flying_player_ignores_gravity() {
        let world = open_air();
        let mut player = flyer();
        simulate(&mut player, &world, &[], 100);
        assert_eq!(player.position.y, 100.0);
    }

    #[test]
    fn flying_player_moves_up_with_jump_input() {
        let world = open_air();
        let mut player = flyer();
        simulate(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 10);
        assert!(player.position.y > 100.0);
    }

    #[test]
    fn a_flyer_turns_with_the_gravity_of_its_zone_and_its_keys_go_along_its_frame() {
        let mut world = open_air();
        let zone = |gravity| crate::world::Zone {
            centre: bevy::math::IVec2::new(0, 0),
            radius: 12,
            bottom: 64,
            top: 127,
            gravity: Some(gravity),
            reach: false,
            look: None,
        };
        world.set_zones(crate::world::Zones::new(vec![zone(
            crate::world::ZoneGravity::Pull(Gravity::Up),
        )]));
        let mut player = flyer();
        simulate(&mut player, &world, &[], 1);
        assert_eq!(player.gravity, Gravity::Up);
        // flying, it stays where it is
        let y = player.position.y;
        simulate(&mut player, &world, &[], 20);
        assert_eq!(player.position.y, y);
        // the fly-up key goes along the up of its frame, the world's down
        simulate(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 10);
        assert!(player.position.y < y - 1.0, "{}", player.position);
        // in a zone pulling away from its axis, away from it
        world.set_zones(crate::world::Zones::new(vec![zone(
            crate::world::ZoneGravity::Outward,
        )]));
        player.position = Vec3::new(6.5, 100.0, 0.5);
        simulate(&mut player, &world, &[], 1);
        assert_eq!(player.gravity, Gravity::East);
        // and out of every zone, the world's down
        player.position = Vec3::new(-14.5, 100.0, 0.5);
        simulate(&mut player, &world, &[], 1);
        assert_eq!(player.gravity, Gravity::Down);
    }

    #[test]
    fn a_player_dropped_down_the_middle_of_a_hole_pulling_outward_lands_on_its_side() {
        // a slab 16 thick with a hole of radius 8 round the column (0, 0), whose zone pulls
        // away from its axis
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-32, 32, -32), IVec3::new(31, 95, 31));
        for x in -20..=20 {
            for z in -20..=20 {
                if x * x + z * z >= 64 {
                    world.fill_box(IVec3::new(x, 60, z), IVec3::new(x, 75, z), BlockId::Stone);
                }
            }
        }
        world.set_zones(crate::world::Zones::new(vec![crate::world::Zone {
            centre: bevy::math::IVec2::new(0, 0),
            radius: 8,
            bottom: 0,
            top: 75,
            gravity: Some(crate::world::ZoneGravity::Outward),
            reach: false,
            look: None,
        }]));
        for start in [Vec3::new(0.5, 78.0, 0.5), Vec3::new(2.5, 78.0, -3.5)] {
            let mut player = standing_player();
            player.on_ground = false;
            player.position = start;
            simulate(&mut player, &world, &[], 200);
            assert!(player.gravity.pull().y == 0, "{:?}", player.gravity);
            assert!(player.on_ground, "{}", player.position);
            // on the hole's side, over the slab's bottom (its fall goes on along the side, as
            // the world keeps its velocity)
            let off = player.position.xz() - Vec2::splat(0.5);
            assert!(off.length() > 5.5, "{}", player.position);
            assert!(player.position.y > 60.0, "{}", player.position);
        }
    }

    /// Apex height above the standing position reached by a jump at the given frame time.
    fn jump_apex(world: &ChunkMap, delta_ms: u64) -> f32 {
        let mut player = standing_player();
        let start_y = player.position.y;
        let mut jump = frame(&[NetworkAction::JumpOrFlyUp]);
        jump.delta_ms = delta_ms;
        let mut idle = frame(&[]);
        idle.delta_ms = delta_ms;
        simulate_player_movement(&mut player, world, &jump);
        let mut peak = player.position.y;
        for _ in 0..3000 {
            simulate_player_movement(&mut player, world, &idle);
            peak = peak.max(player.position.y);
        }
        assert!(
            (player.position.y - start_y).abs() < 0.25,
            "did not land again at {delta_ms} ms: y = {}",
            player.position.y
        );
        peak - start_y
    }

    #[test]
    fn jump_leaves_the_ground_and_lands_again() {
        let world = flat_world();
        let mut player = standing_player();
        let start_y = player.position.y;

        simulate_player_movement(&mut player, &world, &frame(&[NetworkAction::JumpOrFlyUp]));
        assert!(!player.on_ground);
        assert!(player.position.y > start_y);

        // As in Minecraft: v² / 2g = 8.66² / 60 = 1.25 blocks, enough to climb onto a block
        let apex = jump_apex(&world, 16);
        assert!((apex - 1.25).abs() < 0.02, "apex {apex}");
    }

    #[test]
    fn a_jump_climbs_onto_a_block_a_mantle_onto_two_but_nothing_onto_three() {
        for (height, climbed) in [(1, true), (2, true), (3, false)] {
            let mut world = flat_world();
            world.fill_box(
                IVec3::new(-5, 64, -10),
                IVec3::new(5, 63 + height, -3),
                BlockId::Stone,
            );
            let mut player = standing_player();
            simulate(
                &mut player,
                &world,
                &[NetworkAction::MoveForward, NetworkAction::JumpOrFlyUp],
                100,
            );
            assert_eq!(
                player.position.z < -3.0,
                climbed,
                "{height} block(s): z = {}",
                player.position.z
            );
        }
    }

    #[test]
    fn jump_height_does_not_depend_on_frame_time() {
        let world = flat_world();
        let reference = jump_apex(&world, 16);
        for delta_ms in [7, 33] {
            let apex = jump_apex(&world, delta_ms);
            assert!(
                (apex - reference).abs() < reference * 0.1,
                "{delta_ms} ms: {apex}, 16 ms: {reference}"
            );
        }
    }

    #[test]
    fn player_does_not_move_while_its_chunk_is_not_loaded() {
        // The floor is loaded up to y = 95: the chunk of a player at y = 100 is missing.
        let mut world = flat_world();
        let mut player = standing_player();
        player.position.y = 100.0;
        let chunk = world_position_to_chunk_position(player.position);
        assert!(!world.is_chunk_loaded(chunk));
        let start = player.position;
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 20);
        assert_eq!(player.position, start);

        world.insert_chunk(chunk, Chunk::new());
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 20);
        assert_ne!(player.position, start);
    }

    #[test]
    fn player_does_not_move_while_the_chunk_below_is_not_loaded() {
        let mut player = standing_player();
        player.position.y = 100.0;
        let chunk = world_position_to_chunk_position(player.position);
        let mut world = ChunkMap::with_loaded_region(IVec3::new(-16, 96, -16), IVec3::splat(111));
        assert!(world.is_chunk_loaded(chunk) && !world.is_chunk_loaded(chunk - IVec3::Y));
        let start = player.position;
        simulate(&mut player, &world, &[], 20);
        assert_eq!(player.position, start);

        world.insert_chunk(chunk - IVec3::Y, Chunk::new());
        simulate(&mut player, &world, &[], 20);
        assert!(player.position.y < start.y);
    }

    #[test]
    fn looking_straight_up_or_down_keeps_the_position_finite() {
        let world = flat_world();
        for direction in [Vec3::Y, Vec3::NEG_Y] {
            for up in [Vec3::Z, Vec3::NEG_Z, Vec3::X] {
                let mut player = standing_player();
                let mut input = frame(&[NetworkAction::MoveForward, NetworkAction::MoveLeft]);
                input.camera = Transform::default().looking_to(direction, up);
                simulate_player_movement(&mut player, &world, &input);
                assert!(
                    player.position.is_finite(),
                    "looking {direction:?} (up {up:?}): {:?}",
                    player.position
                );
            }
        }
    }

    /// Top of the water of `pool`.
    const WATER_TOP: f32 = 68.0;

    /// `flat_world` under four blocks of water, from y = 64 to y = 67.
    fn pool() -> ChunkMap {
        let mut world = flat_world();
        world.fill_box(
            IVec3::new(-40, 64, -40),
            IVec3::new(40, 67, 40),
            BlockId::Water,
        );
        world
    }

    /// A player whose whole body is under water, in the middle of `pool`.
    fn diver() -> Player {
        let mut player = standing_player();
        player.position.y = 66.0;
        player.on_ground = false;
        player
    }

    #[test]
    fn a_player_sinks_slowly_in_water() {
        let world = pool();
        let mut player = diver();
        // Half a second: a fall in the air would cover 3.75 blocks
        simulate(&mut player, &world, &[], 31);
        assert!(
            player.position.y > 65.0,
            "sank to {} in half a second",
            player.position.y
        );
        assert!(player.position.y < 66.0);
        // Never faster than where the drag balances the gravity
        assert!(player.velocity.y > WATER_GRAVITY / WATER_DRAG - 0.01);
    }

    #[test]
    fn falling_water_carries_a_swimmer_down() {
        // a column of falling water over the pool, against a wall: a swimmer in it, jumping and
        // swimming up as hard as it can, is carried down at least 1.5 blocks a second, and sinks
        // toward 6 a second when it lets go
        use crate::world::liquid::{FALLING_LEVEL, WATER};
        let mut world = pool();
        for y in 68..90 {
            world.set_block(IVec3::new(0, y, 0), WATER.at(FALLING_LEVEL));
            world.set_block(
                IVec3::new(0, y, -1),
                BlockData::new(BlockId::Stone, BlockDirection::Front),
            );
        }
        let mut player = diver();
        player.position = Vec3::new(0.5, 85.0, 0.5);
        let mut up = frame(&[
            NetworkAction::JumpOrFlyUp,
            NetworkAction::MoveForward,
            NetworkAction::Sprint,
        ]);
        up.camera = Transform::default().looking_to(Vec3::new(0.0, 1.0, -0.2), Vec3::Y);
        let start = player.position.y;
        for _ in 0..60 {
            simulate_player_movement(&mut player, &world, &up);
            player.position.x = 0.5;
            player.position.z = 0.5;
        }
        assert!(
            start - player.position.y > 1.4,
            "{} to {}",
            start,
            player.position.y
        );
        let mut still = diver();
        still.position = Vec3::new(0.5, 85.0, 0.5);
        simulate(&mut still, &world, &[], 120);
        assert!(
            (still.velocity.y - FALLS_CURRENT).abs() < 0.3,
            "{}",
            still.velocity.y
        );
    }

    #[test]
    fn holding_jump_in_water_swims_up_to_the_surface() {
        let world = pool();
        let mut player = standing_player();
        // From the bottom of the pool
        simulate(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 120);
        assert!(
            player.position.y - PLAYER_HEIGHT / 2.0 > WATER_TOP - 1.0,
            "feet at {}",
            player.position.y - PLAYER_HEIGHT / 2.0
        );
        // It bobs at the surface, it does not jump out of the water
        let mut highest: f32 = 0.0;
        for _ in 0..300 {
            simulate(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 1);
            highest = highest.max(player.position.y - PLAYER_HEIGHT / 2.0);
        }
        assert!(highest < WATER_TOP + 0.5, "feet up to {highest}");
    }

    #[test]
    fn a_dragged_player_sinks_a_block_a_second_and_cannot_swim_up_until_the_drag_ends() {
        let mut world = flat_world();
        world.fill_box(
            IVec3::new(-40, 64, -40),
            IVec3::new(40, 79, 40),
            BlockId::Water,
        );
        let mut player = diver();
        player.position.y = 75.0;
        player.drag();
        assert_eq!(player.dragged_ms, DRAG_MS);
        assert_eq!(player.movement_state().dragged_ms, DRAG_MS);
        let start = player.position.y;
        // Swimming up as hard as it can, looking up, for the two seconds of the drag
        let mut up = frame(&[
            NetworkAction::JumpOrFlyUp,
            NetworkAction::MoveForward,
            NetworkAction::Sprint,
        ]);
        up.camera = Transform::default().looking_to(Vec3::new(0.0, 1.0, -0.2), Vec3::Y);
        for _ in 0..DRAG_MS / 16 {
            simulate_player_movement(&mut player, &world, &up);
            assert!(
                player.velocity.y <= -DRAG_SPEED + 1e-6,
                "{}",
                player.velocity.y
            );
        }
        assert_eq!(player.dragged_ms, 0);
        let sunk = start - player.position.y;
        assert!((sunk - 2.0).abs() < 0.01, "sank {sunk}");
        // Then it rises again
        let low = player.position.y;
        for _ in 0..30 {
            simulate_player_movement(&mut player, &world, &up);
        }
        assert!(player.position.y > low + 0.5, "{}", player.position.y);
        // A respawn lets go
        player.drag();
        player.respawn(Vec3::ZERO);
        assert_eq!(player.dragged_ms, 0);
    }

    #[test]
    fn a_drag_on_land_only_runs_out() {
        let world = flat_world();
        let mut player = standing_player();
        player.drag();
        let mut free = standing_player();
        for _ in 0..10 {
            simulate_player_movement(&mut player, &world, &frame(&[NetworkAction::JumpOrFlyUp]));
            simulate_player_movement(&mut free, &world, &frame(&[NetworkAction::JumpOrFlyUp]));
        }
        assert_eq!(player.position, free.position);
        assert_eq!(player.dragged_ms, DRAG_MS - 160);
    }

    #[test]
    fn water_slows_down_a_fall() {
        let world = pool();
        let mut player = diver();
        player.position.y = WATER_TOP + 0.8;
        player.velocity.y = -30.0;
        simulate(&mut player, &world, &[], 15);
        assert!(player.velocity.y > -15.0, "still at {}", player.velocity.y);
    }

    #[test]
    fn a_player_walks_slower_in_water() {
        let world = pool();
        let mut player = standing_player();
        let start = player.position;
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 50);
        let expected = 4.0 * WATER_SPEED_MULTIPLIER;
        assert!((start.z - player.position.z - expected).abs() < 1e-3);
    }

    #[test]
    fn a_player_walks_slower_in_lava_than_in_water_and_cannot_swim_faster() {
        let mut world = flat_world();
        world.fill_box(
            IVec3::new(-40, 64, -40),
            IVec3::new(40, 67, 40),
            BlockId::Lava,
        );
        for inputs in [
            &[NetworkAction::MoveForward][..],
            &[NetworkAction::MoveForward, NetworkAction::Sprint],
        ] {
            let mut player = standing_player();
            let start = player.position;
            simulate(&mut player, &world, inputs, 50);
            let expected = 4.0 * LAVA_SPEED_MULTIPLIER;
            assert!(
                (walked(&player, start) - expected).abs() < 1e-3,
                "{inputs:?}: {}",
                walked(&player, start)
            );
        }
        const { assert!(LAVA_SPEED_MULTIPLIER < WATER_SPEED_MULTIPLIER) };
    }

    #[test]
    fn a_swimmer_climbs_onto_a_shore_one_block_above_the_water() {
        let mut world = pool();
        // The shore: from z = -10 toward -Z, its top one block above the water
        world.fill_box(
            IVec3::new(-40, 64, -40),
            IVec3::new(40, 68, -10),
            BlockId::Stone,
        );
        let mut player = diver();
        simulate(
            &mut player,
            &world,
            &[NetworkAction::MoveForward, NetworkAction::JumpOrFlyUp],
            300,
        );
        assert!(
            player.position.z < -10.0,
            "stuck at z = {}",
            player.position.z
        );
        // Jump held on the shore jumps: let the player land
        simulate(&mut player, &world, &[], 120);
        assert!(player.on_ground);
        assert!((player.position.y - PLAYER_HEIGHT / 2.0 - 69.0).abs() < 0.05);
    }

    #[test]
    fn a_flying_player_ignores_the_water() {
        let world = pool();
        let mut player = flyer();
        player.position = diver().position;
        let start = player.position;
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 50);
        assert_eq!(player.position.y, start.y);
        assert!((start.z - player.position.z - 4.0 * FLY_SPEED_MULTIPLIER).abs() < 1e-3);
    }

    /// Feet of a player standing on the floor of `flat_world`.
    fn feet(player: &Player) -> f32 {
        player.position.y - PLAYER_HEIGHT / 2.0
    }

    #[test]
    fn a_player_standing_on_the_floor_is_on_the_ground_at_every_frame() {
        let world = flat_world();
        let mut player = standing_player();
        for _ in 0..100 {
            assert_eq!(
                simulate_player_movement(&mut player, &world, &frame(&[])).fallen,
                None
            );
            assert!(player.on_ground);
            assert!((feet(&player) - FLOOR_TOP).abs() < 0.01);
        }
    }

    #[test]
    fn a_jump_reaches_the_top_of_one_block_but_not_of_two() {
        let mut world = flat_world();
        // A step of one block from z = -2 toward -Z, and a wall of three from z = -6, too high
        // for a mantle (`start_mantle`)
        world.fill_box(
            IVec3::new(-5, 64, -40),
            IVec3::new(5, 64, -2),
            BlockId::Stone,
        );
        world.fill_box(
            IVec3::new(-5, 65, -40),
            IVec3::new(5, 67, -6),
            BlockId::Stone,
        );
        let mut player = standing_player();
        let actions = [NetworkAction::MoveForward, NetworkAction::JumpOrFlyUp];
        simulate(&mut player, &world, &actions, 200);
        simulate(&mut player, &world, &[], 60);
        assert!(
            (feet(&player) - 65.0).abs() < 0.01,
            "feet at {}",
            feet(&player)
        );
        assert!(
            player.position.z > -5.0 + 0.4 - 1e-3,
            "climbed the wall: z = {}",
            player.position.z
        );
    }

    #[test]
    fn holding_jump_under_a_block_does_not_stick_the_player_to_it() {
        let mut world = flat_world();
        // A ceiling 1.2 blocks above the head, lower than a jump
        world.fill_box(IVec3::new(-5, 67, -5), IVec3::new(5, 67, 5), BlockId::Stone);
        let mut player = standing_player();
        let jump = frame(&[NetworkAction::JumpOrFlyUp]);
        let mut frames_on_the_floor = 0;
        let mut highest_head: f32 = 0.0;
        for _ in 0..300 {
            simulate_player_movement(&mut player, &world, &jump);
            highest_head = highest_head.max(player.position.y + PLAYER_HEIGHT / 2.0);
            if (feet(&player) - FLOOR_TOP).abs() < 0.01 {
                frames_on_the_floor += 1;
            }
        }
        assert!(highest_head < 67.0, "head in the ceiling: {highest_head}");
        assert!(highest_head > 66.9, "the jump did not reach the ceiling");
        // Each jump falls back down: before the fix, the player stayed under the ceiling
        assert!(
            frames_on_the_floor >= 5,
            "{frames_on_the_floor} frames on the floor"
        );
    }

    #[test]
    fn bumping_into_a_ceiling_is_not_landing() {
        let mut world = flat_world();
        world.fill_box(IVec3::new(-5, 67, -5), IVec3::new(5, 67, 5), BlockId::Stone);
        let mut player = standing_player();
        simulate(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 1);
        for _ in 0..30 {
            simulate(&mut player, &world, &[], 1);
            if player.velocity.y == 0.0 && feet(&player) > FLOOR_TOP + 0.5 {
                assert!(!player.on_ground, "on the ground under the ceiling");
            }
        }
    }

    #[test]
    fn a_fast_fall_does_not_cross_a_block() {
        let mut world = flat_world();
        world.fill_box(IVec3::new(-5, 80, -5), IVec3::new(5, 80, 5), BlockId::Stone);
        let mut player = standing_player();
        player.position.y = 90.0;
        player.on_ground = false;
        player.velocity.y = -60.0;
        let mut input = frame(&[]);
        input.delta_ms = MAX_FRAME_DELTA_MS;
        for _ in 0..20 {
            simulate_player_movement(&mut player, &world, &input);
        }
        assert!(
            (feet(&player) - 81.0).abs() < 0.01,
            "feet at {}",
            feet(&player)
        );
    }

    fn walked(player: &Player, start: Vec3) -> f32 {
        start.xz().distance(player.position.xz())
    }

    #[test]
    fn sprinting_is_faster_than_walking() {
        let world = flat_world();
        let mut player = standing_player();
        let start = player.position;
        simulate(
            &mut player,
            &world,
            &[NetworkAction::MoveForward, NetworkAction::Sprint],
            50,
        );
        assert!(player.is_sprinting);
        // 50 frames * 5 m/s * 0.016 s = 4 m on foot
        assert!((walked(&player, start) - 4.0 * SPRINT_SPEED_MULTIPLIER).abs() < 1e-3);
    }

    #[test]
    fn a_sprint_lasts_while_moving_forward_and_stops_with_it() {
        let world = flat_world();
        let mut player = standing_player();
        simulate(
            &mut player,
            &world,
            &[NetworkAction::MoveForward, NetworkAction::Sprint],
            1,
        );
        let start = player.position;
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 50);
        assert!(player.is_sprinting, "the sprint stopped with its key");
        assert!((walked(&player, start) - 4.0 * SPRINT_SPEED_MULTIPLIER).abs() < 1e-3);

        simulate(&mut player, &world, &[], 1);
        assert!(!player.is_sprinting);
        let start = player.position;
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 50);
        assert!((walked(&player, start) - 4.0).abs() < 1e-3);
    }

    #[test]
    fn a_player_sprints_only_forward_and_not_while_sneaking() {
        let world = flat_world();
        for actions in [
            [NetworkAction::MoveLeft, NetworkAction::Sprint],
            [NetworkAction::MoveBackward, NetworkAction::Sprint],
        ] {
            let mut player = standing_player();
            simulate(&mut player, &world, &actions, 10);
            assert!(!player.is_sprinting, "{actions:?}");
        }
        let mut player = standing_player();
        let actions = [
            NetworkAction::MoveForward,
            NetworkAction::Sprint,
            NetworkAction::SneakOrFlyDown,
        ];
        simulate(&mut player, &world, &actions, 10);
        assert!(!player.is_sprinting && player.is_sneaking);
    }

    #[test]
    fn a_hungry_survival_player_cannot_sprint() {
        let world = flat_world();
        let sprint = [NetworkAction::MoveForward, NetworkAction::Sprint];
        let sprints = |food, game_mode| {
            let mut player = Player {
                food,
                game_mode,
                ..standing_player()
            };
            simulate(&mut player, &world, &sprint, 10);
            player.is_sprinting
        };
        assert!(!sprints(6, GameMode::Survival));
        assert!(sprints(7, GameMode::Survival));
        assert!(sprints(0, GameMode::Creative));

        // A sprint stops once the food drops to 6
        let mut player = standing_player();
        simulate(&mut player, &world, &sprint, 10);
        player.food = 6;
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 1);
        assert!(!player.is_sprinting);
    }

    /// The exhaustion `frames` of `actions` measure, summed.
    fn exhaustion(
        player: &mut Player,
        world: &ChunkMap,
        actions: &[NetworkAction],
        frames: u32,
    ) -> f32 {
        let input = frame(actions);
        (0..frames)
            .map(|_| simulate_player_movement(player, world, &input).exhaustion)
            .sum()
    }

    #[test]
    fn sprinting_tires_a_tenth_a_block_and_walking_not_at_all() {
        let world = flat_world();
        let mut player = standing_player();
        let walk = exhaustion(&mut player, &world, &[NetworkAction::MoveForward], 50);
        assert_eq!(walk, 0.0);

        let mut player = standing_player();
        let start = player.position;
        let sprint = [NetworkAction::MoveForward, NetworkAction::Sprint];
        let tired = exhaustion(&mut player, &world, &sprint, 50);
        let expected = walked(&player, start) * SPRINT_EXHAUSTION;
        assert!(
            (tired - expected).abs() < 1e-4,
            "{tired}, {expected} expected"
        );
    }

    #[test]
    fn a_jump_tires_and_more_while_sprinting() {
        let world = flat_world();
        let mut player = standing_player();
        let jump = exhaustion(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 1);
        assert_eq!(jump, JUMP_EXHAUSTION);
        // Up in the air, holding jump does not jump again
        let held = exhaustion(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 5);
        assert_eq!(held, 0.0);

        let mut player = standing_player();
        simulate(
            &mut player,
            &world,
            &[NetworkAction::MoveForward, NetworkAction::Sprint],
            5,
        );
        let start = player.position;
        let actions = [NetworkAction::MoveForward, NetworkAction::JumpOrFlyUp];
        let tired = exhaustion(&mut player, &world, &actions, 1);
        let run = walked(&player, start) * SPRINT_EXHAUSTION;
        assert!(
            (tired - SPRINT_JUMP_EXHAUSTION - run).abs() < 1e-5,
            "{tired}"
        );
    }

    #[test]
    fn swimming_tires_a_hundredth_a_block_and_flying_not_at_all() {
        let world = pool();
        let mut player = diver();
        let input = frame(&[NetworkAction::MoveForward]);
        let (mut tired, mut expected) = (0.0, 0.0);
        for _ in 0..30 {
            let start = player.position;
            tired += simulate_player_movement(&mut player, &world, &input).exhaustion;
            expected += start.distance(player.position) * SWIM_EXHAUSTION;
        }
        assert!(tired > 0.0);
        assert!(
            (tired - expected).abs() < 1e-4,
            "{tired}, {expected} expected"
        );

        let world = open_air();
        let mut player = flyer();
        let sprint = [NetworkAction::MoveForward, NetworkAction::Sprint];
        assert_eq!(exhaustion(&mut player, &world, &sprint, 30), 0.0);
    }

    #[test]
    fn sprinting_in_flight_flies_faster() {
        let world = open_air();
        let mut player = flyer();
        let start = player.position;
        simulate(
            &mut player,
            &world,
            &[NetworkAction::MoveForward, NetworkAction::Sprint],
            20,
        );
        // 20 frames * 5 m/s * 0.016 s = 1.6 m on foot; the loaded chunks end at z = -16
        let expected = 1.6 * FLY_SPEED_MULTIPLIER * FLY_SPRINT_SPEED_MULTIPLIER;
        assert!((walked(&player, start) - expected).abs() < 1e-2);
        assert_eq!(player.position.y, start.y);
    }

    #[test]
    fn sneaking_is_slower_than_walking() {
        let world = flat_world();
        let mut player = standing_player();
        let start = player.position;
        simulate(
            &mut player,
            &world,
            &[NetworkAction::MoveForward, NetworkAction::SneakOrFlyDown],
            50,
        );
        assert!(player.is_sneaking);
        assert!((walked(&player, start) - 4.0 * SNEAK_SPEED_MULTIPLIER).abs() < 1e-3);
        assert!((feet(&player) - FLOOR_TOP).abs() < 0.01);
    }

    /// `flat_world` with the floor cut off 2 blocks ahead of the player: from z = -2 toward
    /// -Z, there is nothing.
    fn cliff() -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-40, 48, -40), IVec3::new(40, 95, 40));
        world.fill_box(
            IVec3::new(-40, 60, -2),
            IVec3::new(40, 63, 40),
            BlockId::Stone,
        );
        world
    }

    #[test]
    fn a_sneaking_player_does_not_walk_off_an_edge() {
        let world = cliff();
        let mut player = standing_player();
        simulate(
            &mut player,
            &world,
            &[NetworkAction::MoveForward, NetworkAction::SneakOrFlyDown],
            500,
        );
        assert!(player.on_ground);
        assert!((feet(&player) - FLOOR_TOP).abs() < 0.01);
        // The box still overhangs the edge, by up to its half width
        assert!(player.position.z < -2.0 && player.position.z > -2.4 - 0.1);

        // Along the edge, it still walks
        let start = player.position;
        let along = [NetworkAction::MoveLeft, NetworkAction::SneakOrFlyDown];
        simulate(&mut player, &world, &along, 50);
        assert!((walked(&player, start) - 4.0 * SNEAK_SPEED_MULTIPLIER).abs() < 1e-3);

        // Walking, it falls, until the chunks loaded end
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 50);
        assert!(!player.on_ground && feet(&player) < FLOOR_TOP - 0.5);
    }

    #[test]
    fn a_swimmer_dives_and_rises_where_it_looks() {
        let world = pool();
        let swim = [NetworkAction::MoveForward, NetworkAction::Sprint];
        for (pitch, sign) in [(-0.6_f32, -1.0), (0.6, 1.0)] {
            let mut player = diver();
            player.position.y = 66.0;
            let start = player.position;
            let mut input = frame(&swim);
            input.camera = Transform::from_rotation(Quat::from_rotation_x(pitch));
            for _ in 0..20 {
                simulate_player_movement(&mut player, &world, &input);
            }
            assert!(player.is_swimming);
            let moved = player.position - start;
            // 20 frames at the swimming speed
            let expected = SWIM_SPEED * 0.016 * 20.0;
            assert!((moved.length() - expected).abs() < 0.05, "moved {moved}");
            assert!(
                (moved.y - sign * expected * pitch.abs().sin()).abs() < 0.05,
                "pitch {pitch}: moved {moved}"
            );
        }
    }

    #[test]
    fn a_swimmer_looking_ahead_neither_sinks_nor_floats() {
        let world = pool();
        let mut player = diver();
        let start = player.position;
        simulate(
            &mut player,
            &world,
            &[NetworkAction::MoveForward, NetworkAction::Sprint],
            100,
        );
        assert!(player.is_swimming);
        assert!((player.position.y - start.y).abs() < 1e-3);
        assert!((walked(&player, start) - SWIM_SPEED * 1.6).abs() < 1e-3);
    }

    #[test]
    fn holding_sneak_in_water_sinks_faster() {
        let world = pool();
        let mut sinker = diver();
        let mut diver_ = diver();
        simulate(&mut sinker, &world, &[NetworkAction::SneakOrFlyDown], 20);
        simulate(&mut diver_, &world, &[], 20);
        assert!(sinker.position.y < diver_.position.y - 0.5);
        assert!(!sinker.is_sneaking, "sneak is the swim down key in water");
    }

    #[test]
    fn a_survival_player_cannot_fly() {
        let world = flat_world();
        let mut player = standing_player();
        simulate(&mut player, &world, &[NetworkAction::ToggleFlyMode], 1);
        assert!(!player.is_flying);

        // One flying when it is switched to survival falls
        let mut player = flyer();
        player.position.y = 80.0;
        player.game_mode = GameMode::Survival;
        simulate(&mut player, &world, &[], 1);
        assert!(!player.is_flying);
        simulate(&mut player, &world, &[], 200);
        assert!(player.on_ground);
    }

    #[test]
    fn landing_tells_how_far_the_player_fell() {
        let world = flat_world();
        let mut player = standing_player();
        player.position.y += 10.0;
        player.on_ground = false;
        let mut landed = None;
        for _ in 0..200 {
            if let Some(fallen) = simulate_player_movement(&mut player, &world, &frame(&[])).fallen
            {
                assert_eq!(landed, None, "landed twice");
                landed = Some(fallen);
            }
        }
        let fallen = landed.expect("never landed");
        assert!((fallen - 10.0).abs() < 0.01, "fell {fallen}");
        assert_eq!(player.fall_distance, 0.0);

        // A jump falls back from its height only
        simulate(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 1);
        let mut landed = None;
        for _ in 0..100 {
            landed = landed.or(simulate_player_movement(&mut player, &world, &frame(&[])).fallen);
        }
        let fallen = landed.expect("never landed");
        assert!((fallen - 1.25).abs() < 0.05, "fell {fallen}");
    }

    #[test]
    fn a_fall_into_water_ends_in_the_water() {
        let world = pool();
        let mut player = diver();
        player.position.y = WATER_TOP + 20.0;
        let mut landed = None;
        for _ in 0..400 {
            landed = landed.or(simulate_player_movement(&mut player, &world, &frame(&[])).fallen);
        }
        // It reaches the bottom of the pool, slowed down by the water
        assert!(player.on_ground);
        assert!(landed.unwrap_or(0.0) < 1.0, "fell {landed:?}");
    }

    /// The flat world with two stone walls, 5 high: one facing +Z at z = -4, x from -3 to 4,
    /// with the blue portal of player 7 at x in 0..2 (plane z = -3); one facing -X at x = 10, z
    /// from -6 to 6, with the orange portal at z in 0..2 (plane x = 10). Through the blue one,
    /// north (-Z) turns into west (-X): a quarter turn to the left.
    fn portal_world() -> ChunkMap {
        let mut world = flat_world();
        world.fill_box(
            IVec3::new(-3, 64, -4),
            IVec3::new(4, 68, -4),
            BlockId::Stone,
        );
        world.fill_box(
            IVec3::new(10, 64, -6),
            IVec3::new(10, 68, 6),
            BlockId::Stone,
        );
        let portals = world.portals_mut();
        portals.insert(Portal {
            owner: 7,
            color: PortalColor::Blue,
            anchor: IVec3::new(0, 64, -4),
            face: FaceDirection::PlusZ,
            up: FaceDirection::PlusY,
        });
        portals.insert(Portal {
            owner: 7,
            color: PortalColor::Orange,
            anchor: IVec3::new(10, 64, 0),
            face: FaceDirection::MinusX,
            up: FaceDirection::PlusY,
        });
        world
    }

    /// Simulates `frames` inputs, of the actions `actions` gives for each, the camera looking
    /// along `looking` from the eyes of the player and turned by what each input reports, as
    /// the client turns it. Returns, for each input, where the player is after it and the turn
    /// it reported.
    fn walk(
        player: &mut Player,
        world: &ChunkMap,
        looking: Vec3,
        frames: u32,
        actions: impl Fn(u32) -> Vec<NetworkAction>,
    ) -> Vec<(Vec3, Option<Look>)> {
        let mut camera = Transform::from_translation(player.position).looking_to(looking, Vec3::Y);
        (0..frames)
            .map(|index| {
                let mut input = frame(&actions(index));
                camera.translation = player.position + Vec3::Y * 0.8;
                input.camera = camera;
                let turned = simulate_player_movement(player, world, &input).turned;
                if let Some(look) = turned {
                    camera.rotation = look.rotation();
                }
                (player.position, turned)
            })
            .collect()
    }

    /// The yaws turned to while walking forward along `looking` for `frames` inputs.
    fn walk_forward(player: &mut Player, world: &ChunkMap, looking: Vec3, frames: u32) -> Vec<f32> {
        walk(player, world, looking, frames, |_| {
            vec![NetworkAction::MoveForward]
        })
        .into_iter()
        .filter_map(|(_, turned)| turned.map(|look| look.yaw))
        .collect()
    }

    /// Checks that the player walked into a wall and stopped there, its centre at `z`: within
    /// a step of it, as a move into a block is not made at all.
    #[track_caller]
    fn assert_stopped_at(player: &Player, z: f32) {
        assert!(
            (player.position.z - z).abs() < 0.1,
            "stopped at {}, not {z}",
            player.position
        );
    }

    #[test]
    fn walking_into_an_open_portal_takes_the_player_out_of_its_twin() {
        let world = portal_world();
        let mut player = standing_player();
        player.position.x = 1.0;
        let turns = walk_forward(&mut player, &world, Vec3::NEG_Z, 120);

        assert_eq!(turns.len(), 1, "{turns:?}");
        assert!(
            (turns[0] - std::f32::consts::FRAC_PI_2).abs() < 1e-5,
            "{turns:?}"
        );
        // Out of the orange portal, in front of it, walking west on the floor
        let end = player.position;
        assert!(end.x < 6.0 && (end.z - 1.0).abs() < 0.05, "{end}");
        assert!((feet(&player) - FLOOR_TOP).abs() < 0.01);
        // The camera the player came in with went through with it
        let forward = player.camera_transform.forward();
        assert!(forward.distance(Vec3::NEG_X) < 1e-4, "{forward:?}");
        // A jump drawn at once, as a teleport, on the client and the server alike
        assert_eq!(player.teleport_epoch, 1);
    }

    #[test]
    fn the_camera_goes_through_the_portal_with_the_player() {
        let world = portal_world();
        let mut player = standing_player();
        player.position = Vec3::new(1.0, FLOOR_TOP + 0.9, -2.95);
        let mut input = frame(&[NetworkAction::MoveForward]);
        // Looking down a little, to the right
        input.camera = Transform::from_translation(player.position + Vec3::Y * 0.8)
            .looking_to(Vec3::new(0.2, -0.3, -1.0), Vec3::Y);
        let through = world
            .portals()
            .through(
                world
                    .portals()
                    .iter()
                    .find(|p| p.color == PortalColor::Blue)
                    .unwrap(),
            )
            .unwrap();

        let outcome = simulate_player_movement(&mut player, &world, &input);

        assert!(outcome.turned.is_some());
        let camera = player.camera_transform;
        let expected = through.transform_point3(input.camera.translation);
        assert!(camera.translation.distance(expected) < 1e-4);
        let forward = through.transform_vector3(input.camera.forward().into());
        assert!(camera.forward().distance(forward) < 1e-4);
        // The pitch is kept
        assert!((camera.forward().y - input.camera.forward().y).abs() < 1e-5);
    }

    #[test]
    fn the_wall_beside_the_opening_still_stops_the_player() {
        let world = portal_world();
        // Left of the opening; and in it, but too near its edge for the box to fit
        for x in [-1.0, 1.7] {
            let mut player = standing_player();
            player.position.x = x;
            let turns = walk_forward(&mut player, &world, Vec3::NEG_Z, 120);
            assert!(turns.is_empty(), "{x}");
            assert_stopped_at(&player, -3.0 + PLAYER_WIDTH / 2.0);
        }
    }

    #[test]
    fn a_flyer_crossing_the_plane_outside_the_frame_stays_on_its_side() {
        let world = portal_world();
        let mut player = spectator();
        // Above the opening, through the wall: a spectator goes through blocks
        player.position = Vec3::new(1.0, 68.0, 0.5);
        let turns = walk_forward(&mut player, &world, Vec3::NEG_Z, 120);
        assert!(turns.is_empty());
        assert!(player.position.z < -6.0, "{}", player.position);
        // In the opening, it goes through the portal
        let mut player = spectator();
        player.position = Vec3::new(1.0, 65.5, 0.5);
        let turns = walk_forward(&mut player, &world, Vec3::NEG_Z, 120);
        assert_eq!(turns.len(), 1);
        assert!(
            player.position.x < 10.0 && player.position.z > -1.0,
            "{}",
            player.position
        );
    }

    #[test]
    fn a_portal_seen_from_behind_is_a_wall() {
        let world = portal_world();
        // Behind the wall, walking south into it
        let mut player = standing_player();
        player.position = Vec3::new(1.0, FLOOR_TOP + 0.9, -7.0);
        let turns = walk_forward(&mut player, &world, Vec3::Z, 120);
        assert!(turns.is_empty());
        assert_stopped_at(&player, -4.0 - PLAYER_WIDTH / 2.0);
        // A spectator goes through the wall from behind, and not through the portal
        let mut player = spectator();
        player.position = Vec3::new(1.0, 65.5, -7.0);
        let turns = walk_forward(&mut player, &world, Vec3::Z, 60);
        assert!(turns.is_empty());
        assert!(player.position.z > -3.0, "{}", player.position);
        assert!(
            (player.position.x - 1.0).abs() < 1e-4,
            "{}",
            player.position
        );
    }

    #[test]
    fn a_closed_portal_is_a_wall() {
        let mut world = portal_world();
        world.portals_mut().remove(7, PortalColor::Orange);
        let mut player = standing_player();
        player.position.x = 1.0;
        let turns = walk_forward(&mut player, &world, Vec3::NEG_Z, 120);
        assert!(turns.is_empty());
        assert_stopped_at(&player, -3.0 + PLAYER_WIDTH / 2.0);
    }

    /// Whether the box of `player` overlaps a block where it is.
    fn inside_blocks(player: &Player, world: &ChunkMap) -> bool {
        let half_size = Vec3::new(player.width, player.height, player.width) / 2.0;
        world.check_collision_box(&bevy::math::bounding::Aabb3d::new(
            player.position,
            half_size,
        ))
    }

    #[test]
    fn a_player_left_in_the_wall_of_a_portal_that_closed_or_moved_walks_back_out() {
        for change in ["closed", "moved"] {
            let mut world = portal_world();
            let portals = world.portals_mut();
            match change {
                "closed" => {
                    portals.remove(7, PortalColor::Orange);
                }
                _ => portals.insert(Portal {
                    owner: 7,
                    color: PortalColor::Blue,
                    anchor: IVec3::new(10, 64, 3),
                    face: FaceDirection::MinusX,
                    up: FaceDirection::PlusY,
                }),
            }
            // Its box 0.2 block into the wall of the blue portal
            let mut player = standing_player();
            player.position = Vec3::new(1.0, FLOOR_TOP + 0.9, -2.8);
            assert!(inside_blocks(&player, &world));

            // Not deeper, nor down
            walk_forward(&mut player, &world, Vec3::NEG_Z, 30);
            assert!(
                (player.position.z - -2.8).abs() < 1e-4,
                "{change}: {}",
                player.position
            );
            assert!((feet(&player) - FLOOR_TOP).abs() < 0.01, "{change}");

            // But back out, and then the wall is a wall again
            walk(&mut player, &world, Vec3::NEG_Z, 30, |_| {
                vec![NetworkAction::MoveBackward]
            });
            assert!(player.position.z > -2.0, "{change}: {}", player.position);
            assert!(!inside_blocks(&player, &world));
            walk_forward(&mut player, &world, Vec3::NEG_Z, 60);
            assert_stopped_at(&player, -3.0 + PLAYER_WIDTH / 2.0);
        }
    }

    #[test]
    fn a_player_inside_blocks_reaches_no_new_one() {
        // Stuck in a pillar 1 block wide, by the side of a wall
        let mut world = flat_world();
        world.fill_box(IVec3::new(0, 64, 0), IVec3::new(0, 65, 0), BlockId::Stone);
        world.fill_box(
            IVec3::new(-3, 64, -2),
            IVec3::new(3, 66, -2),
            BlockId::Stone,
        );
        let mut player = standing_player();
        player.position = Vec3::new(0.5, FLOOR_TOP + 0.9, 0.5);
        // North, toward the wall: out of the pillar, but not into the wall
        walk_forward(&mut player, &world, Vec3::NEG_Z, 60);
        assert!(!inside_blocks(&player, &world));
        assert_stopped_at(&player, -1.0 + PLAYER_WIDTH / 2.0);
    }

    #[test]
    fn the_speed_goes_through_the_portal_turned_with_it() {
        let world = portal_world();
        let mut player = standing_player();
        player.position = Vec3::new(1.0, FLOOR_TOP + 0.9, -2.95);
        // Whatever moves the player horizontally by its velocity, north here, goes west after;
        // faster than a walk, which the ground drops, and braked a little by the ground first
        player.velocity = Vec3::new(0.0, 0.0, -10.0);
        let turns = walk_forward(&mut player, &world, Vec3::NEG_Z, 1);
        assert_eq!(turns.len(), 1);
        let velocity = player.velocity.xz();
        assert!(
            velocity.y.abs() < 1e-4 && (-10.0..-9.5).contains(&velocity.x),
            "{}",
            player.velocity
        );

        // Walking speed: the steps after the crossing are as long as before, westward
        let mut player = standing_player();
        player.position.x = 1.0;
        let start = player.position;
        let trace = walk(&mut player, &world, Vec3::NEG_Z, 120, |_| {
            vec![NetworkAction::MoveForward]
        });
        let crossing = trace
            .iter()
            .position(|(_, turned)| turned.is_some())
            .unwrap();
        let before = trace[1].0 - trace[0].0;
        let after = trace[crossing + 2].0 - trace[crossing + 1].0;
        assert!(trace[0].0 != start);
        assert!(
            (before.length() - after.length()).abs() < 1e-4,
            "{before} {after}"
        );
        assert!(after.normalize().distance(Vec3::NEG_X) < 1e-4, "{after}");
    }

    #[test]
    fn a_jump_through_a_portal_keeps_its_height() {
        // The same jump, half a block before the blue portal, and in the open
        let jump = |world: &ChunkMap| {
            let mut player = standing_player();
            player.position = Vec3::new(1.0, FLOOR_TOP + 0.9, -2.5);
            walk(&mut player, world, Vec3::NEG_Z, 40, |index| {
                let mut actions = vec![NetworkAction::MoveForward];
                if index == 0 {
                    actions.push(NetworkAction::JumpOrFlyUp);
                }
                actions
            })
        };
        let through = jump(&portal_world());
        let open = jump(&flat_world());
        let crossing = through
            .iter()
            .position(|(_, turned)| turned.is_some())
            .unwrap();
        // In the air when it crosses
        assert!(
            through[crossing].0.y > FLOOR_TOP + 1.2,
            "{:?}",
            through[crossing]
        );
        let heights =
            |trace: &[(Vec3, Option<Look>)]| trace.iter().map(|(p, _)| p.y).collect::<Vec<_>>();
        for (through, open) in heights(&through).into_iter().zip(heights(&open)) {
            assert!((through - open).abs() < 1e-4, "{through} {open}");
        }
    }

    /// The flat world with the blue portal of player 7 on the floor, its opening x in 0..2 and
    /// z in -3..0, its up north, and `twin` as the orange one, if any, with a stone wall facing
    /// +Z at z = -20 (x 8..=15, y 64..=69) and a stone ceiling at y = 80 (x 16..=26, z -6..=6)
    /// for it to stand on.
    fn floor_portal_world(twin: Option<Portal>) -> ChunkMap {
        let mut world = flat_world();
        world.fill_box(
            IVec3::new(8, 64, -20),
            IVec3::new(15, 69, -20),
            BlockId::Stone,
        );
        world.fill_box(
            IVec3::new(16, 80, -6),
            IVec3::new(26, 80, 6),
            BlockId::Stone,
        );
        let portals = world.portals_mut();
        portals.insert(Portal {
            owner: 7,
            color: PortalColor::Blue,
            anchor: IVec3::new(0, 63, -1),
            face: FaceDirection::PlusY,
            up: FaceDirection::MinusZ,
        });
        if let Some(twin) = twin {
            portals.insert(twin);
        }
        world
    }

    /// The orange portal on the wall of `floor_portal_world`, its opening x in 11..13, y in
    /// 64..67, facing south.
    fn wall_twin() -> Portal {
        Portal {
            owner: 7,
            color: PortalColor::Orange,
            anchor: IVec3::new(11, 64, -20),
            face: FaceDirection::PlusZ,
            up: FaceDirection::PlusY,
        }
    }

    /// The orange portal on the ceiling of `floor_portal_world`, its up east, facing down.
    fn ceiling_twin() -> Portal {
        Portal {
            owner: 7,
            color: PortalColor::Orange,
            anchor: IVec3::new(20, 80, 0),
            face: FaceDirection::MinusY,
            up: FaceDirection::PlusX,
        }
    }

    /// A player falling from `position`, looking along `looking`.
    fn faller(position: Vec3, looking: Vec3) -> Player {
        let mut player = standing_player();
        player.position = position;
        player.on_ground = false;
        player.camera_transform =
            Transform::from_translation(position + Vec3::Y * 0.8).looking_to(looking, Vec3::Y);
        player
    }

    /// Simulates inputs without a key, the camera turned as the simulation leaves it, at the
    /// eyes of the player, until the player goes through a portal. Returns its velocity before that input, and what that
    /// input reported. No landing is reported on the way.
    fn fall_through(player: &mut Player, world: &ChunkMap) -> (Vec3, MovementOutcome) {
        for _ in 0..200 {
            let before = player.velocity;
            let mut input = frame(&[]);
            input.camera = player.camera_transform;
            input.camera.translation = player.position + Vec3::Y * 0.8;
            let outcome = simulate_player_movement(player, world, &input);
            assert_eq!(outcome.fallen, None, "landed at {}", player.position);
            if outcome.turned.is_some() {
                return (before, outcome);
            }
        }
        panic!("never went through, at {}", player.position);
    }

    /// The vertical velocity a faller at `before` has after an input of 16 ms.
    fn after_a_frame(before: Vec3) -> f32 {
        before.y + GRAVITY * 0.016
    }

    #[test]
    fn falling_into_a_floor_portal_comes_out_of_a_wall_at_the_same_speed() {
        let world = floor_portal_world(Some(wall_twin()));
        let mut player = faller(Vec3::new(1.0, 70.0, -1.5), Vec3::NEG_Z);
        let (before, _) = fall_through(&mut player, &world);

        // Out of the wall, southward, as fast as it fell; the floor is four blocks thick, and
        // the fall went on through all of them
        let speed = -after_a_frame(before);
        assert!(speed > 10.0, "{speed}");
        let velocity = player.velocity;
        assert!(
            velocity.distance(Vec3::new(0.0, 0.0, speed)) < 1e-3,
            "{velocity}, falling at {speed}"
        );
        let out = player.position;
        assert!(out.z > -19.0 && (out.x - 12.0).abs() < 1e-3, "{out}");
        // And it flies on at that speed, falling again
        simulate(&mut player, &world, &[], 1);
        let step = player.position - out;
        assert!((step.z - speed * 0.016).abs() < 1e-3, "{step}");
        assert!(step.y < 0.0, "{step}");
        // Until it lands, where it stops
        simulate(&mut player, &world, &[], 120);
        assert!(player.on_ground);
        assert!((feet(&player) - FLOOR_TOP).abs() < 0.01);
        assert_eq!(player.velocity, Vec3::ZERO);
        let landed = player.position;
        simulate(&mut player, &world, &[], 10);
        assert_eq!(player.position, landed);
    }

    #[test]
    fn a_player_falling_near_the_end_of_a_floor_portal_fits_the_wall_portal_it_comes_out_of() {
        let world = floor_portal_world(Some(wall_twin()));
        // 1.05 blocks south of the centre, along the floor portal's up: 1.05 below the centre of
        // the wall portal, its box would reach below the opening
        let mut player = faller(Vec3::new(1.0, 70.0, -0.45), Vec3::NEG_Z);
        fall_through(&mut player, &world);
        let out = player.position;
        assert!(out.y - PLAYER_HEIGHT / 2.0 >= 64.0 - 1e-3, "{out}");
        assert!(out.y + PLAYER_HEIGHT / 2.0 <= 67.0 + 1e-3, "{out}");
    }

    #[test]
    fn falling_into_a_floor_portal_comes_out_of_a_ceiling_still_falling() {
        let world = floor_portal_world(Some(ceiling_twin()));
        let mut player = faller(Vec3::new(1.0, 70.0, -1.5), Vec3::NEG_Z);
        let (before, _) = fall_through(&mut player, &world);
        let velocity = player.velocity;
        assert!(
            velocity.distance(Vec3::new(0.0, after_a_frame(before), 0.0)) < 1e-3,
            "{velocity}"
        );
        assert!(player.position.y < 80.0, "{}", player.position);
        let ceiling = world.portals().get(7, PortalColor::Orange).unwrap();
        assert!(ceiling.signed_distance(player.position) > 0.0);
    }

    /// Where the eye of `player` is drawn from (`Portals::eye_through`): the eye itself, or,
    /// gone through a portal ahead of the centre, through it back.
    fn drawn_eye(world: &ChunkMap, player: &Player) -> Vec3 {
        let eye = player.position + Vec3::Y * 0.8;
        world
            .portals()
            .eye_through(player.position, eye)
            .map_or(eye, |through| through.transform_point3(eye))
    }

    fn solid_at(world: &ChunkMap, point: Vec3) -> bool {
        world
            .get_block(point.floor().as_ivec3())
            .is_some_and(|block| matches!(block.id.get_hitbox(), BlockHitbox::FullBlock))
    }

    /// Simulates `frames` inputs of `actions` from `player`, the camera at its eyes, and checks
    /// each frame that the eye as drawn is in no block, and moves on as the player does, its
    /// path followed through the portal `seen` (taken from the twin's side back to the first's).
    /// Returns for how many frames the eye itself was inside a block.
    fn eye_inside_blocks(
        player: &mut Player,
        world: &ChunkMap,
        actions: &[NetworkAction],
        frames: u32,
        seen: &Portal,
    ) -> u32 {
        let back = world.portals().through(seen).unwrap().inverse();
        let twin = *world.portals().twin(seen).unwrap();
        let near = |portal: &Portal, point: Vec3| point.distance(portal.frame().translation.into());
        let side = |point: Vec3| near(seen, point) < near(&twin, point);
        let on_first_side = |point: Vec3| {
            if side(point) {
                point
            } else {
                back.transform_point3(point)
            }
        };
        let mut previous = on_first_side(drawn_eye(world, player));
        let mut inside = 0;
        for n in 0..frames {
            let mut input = frame(if n == 0 { actions } else { &[] });
            input.camera = player.camera_transform;
            input.camera.translation = player.position + Vec3::Y * 0.8;
            let speed = player.velocity.length();
            simulate_player_movement(player, world, &input);
            let speed = speed.max(player.velocity.length());
            if solid_at(world, player.position + Vec3::Y * 0.8) {
                inside += 1;
            }
            let drawn = drawn_eye(world, player);
            assert!(
                !solid_at(world, drawn),
                "frame {n}: the eye drawn from {drawn} is in a block, the player at {}",
                player.position
            );
            let followed = on_first_side(drawn);
            assert!(
                followed.distance(previous) < speed * 0.016 + 0.01,
                "frame {n}: the eye drawn jumped from {previous} to {followed}"
            );
            previous = followed;
        }
        inside
    }

    #[test]
    fn falling_out_of_a_ceiling_twin_the_eye_is_drawn_from_above_the_floor_portal_until_out() {
        let world = floor_portal_world(Some(ceiling_twin()));
        let mut player = faller(Vec3::new(1.0, 70.0, -1.5), Vec3::NEG_Z);
        let floor = *world.portals().get(7, PortalColor::Blue).unwrap();
        let inside = eye_inside_blocks(&mut player, &world, &[], 90, &floor);
        // The eye itself was in the ceiling for a few frames after the crossing
        assert!(inside >= 3, "{inside}");
        let ceiling = world.portals().get(7, PortalColor::Orange).unwrap();
        assert!(ceiling.signed_distance(player.position) > 1.0);
    }

    #[test]
    fn jumping_into_a_low_ceiling_portal_the_eye_is_drawn_from_above_its_twin() {
        let mut world = flat_world();
        // A ceiling whose bottom is two blocks over the floor, the blue portal in it, and the
        // orange one on the floor further east
        world.fill_box(IVec3::new(-3, 66, -5), IVec3::new(4, 66, 3), BlockId::Stone);
        let ceiling = Portal {
            owner: 7,
            color: PortalColor::Blue,
            anchor: IVec3::new(0, 66, -1),
            face: FaceDirection::MinusY,
            up: FaceDirection::MinusZ,
        };
        world.portals_mut().insert(ceiling);
        world.portals_mut().insert(Portal {
            owner: 7,
            color: PortalColor::Orange,
            anchor: IVec3::new(20, 63, -1),
            face: FaceDirection::PlusY,
            up: FaceDirection::MinusZ,
        });
        // Under the middle of the opening
        let middle = Vec3::from(ceiling.frame().translation);
        let mut player = standing_player();
        player.position = middle.with_y(FLOOR_TOP + 0.9);
        player.camera_transform = Transform::from_translation(player.position + Vec3::Y * 0.8);
        let inside = eye_inside_blocks(
            &mut player,
            &world,
            &[NetworkAction::JumpOrFlyUp],
            40,
            &ceiling,
        );
        // The eye was in the ceiling before the centre went into it
        assert!(inside >= 3, "{inside}");
    }

    /// The flat world with two floor portals of player 7: the blue one with its opening x in
    /// 0..2 and z in -3..0, the orange one x in 20..22, the same z, their ups north.
    fn floor_pair_world() -> ChunkMap {
        let mut world = floor_portal_world(None);
        world.portals_mut().insert(Portal {
            owner: 7,
            color: PortalColor::Orange,
            anchor: IVec3::new(20, 63, -1),
            face: FaceDirection::PlusY,
            up: FaceDirection::MinusZ,
        });
        world
    }

    /// Simulates `frames` inputs of `actions` on `player`, the camera at its eyes, and returns
    /// how many times it went through a portal.
    fn passes(
        player: &mut Player,
        world: &ChunkMap,
        actions: &[NetworkAction],
        frames: u32,
    ) -> u32 {
        let mut passes = 0;
        for _ in 0..frames {
            let mut input = frame(actions);
            input.camera = player.camera_transform;
            input.camera.translation = player.position + Vec3::Y * 0.8;
            if simulate_player_movement(player, world, &input)
                .turned
                .is_some()
            {
                passes += 1;
            }
        }
        passes
    }

    #[test]
    fn a_player_standing_on_a_floor_portal_with_a_floor_twin_goes_through_once_and_stands() {
        let world = floor_pair_world();
        let mut player = standing_player();
        player.position = Vec3::new(1.0, FLOOR_TOP + 0.9, -1.5);
        assert_eq!(passes(&mut player, &world, &[], 120), 1);
        assert!(player.on_ground, "{}", player.position);
        assert!(
            (feet(&player) - FLOOR_TOP).abs() < 0.01,
            "{}",
            player.position
        );
        assert!(
            (player.position.x - 21.0).abs() < 0.01,
            "{}",
            player.position
        );
        // It stays there
        assert_eq!(passes(&mut player, &world, &[], 120), 0);
        // A jump takes it out of the orange portal's front: it falls back into it
        assert_eq!(
            passes(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 1),
            0
        );
        assert!(
            passes(&mut player, &world, &[], 90) >= 1,
            "{}",
            player.position
        );
    }

    #[test]
    fn a_player_resting_on_a_floor_portal_that_steps_off_and_back_falls_into_it() {
        let world = floor_pair_world();
        let mut player = standing_player();
        player.position = Vec3::new(1.0, FLOOR_TOP + 0.9, -1.5);
        passes(&mut player, &world, &[], 120);
        // Facing east, it walks off the orange portal's opening and back
        player.camera_transform = player.camera_transform.looking_to(Vec3::X, Vec3::Y);
        let mut steps = 0;
        while player.position.x < 23.0 {
            assert_eq!(
                passes(&mut player, &world, &[NetworkAction::MoveForward], 1),
                0
            );
            steps += 1;
            assert!(steps < 100, "{}", player.position);
        }
        let mut back = 0;
        while back == 0 && steps < 300 {
            back += passes(&mut player, &world, &[NetworkAction::MoveBackward], 1);
            steps += 1;
        }
        assert_eq!(back, 1, "{}", player.position);
    }

    #[test]
    fn a_player_falling_into_a_floor_portal_with_a_floor_twin_bounces_back_into_it() {
        let world = floor_pair_world();
        let mut player = faller(Vec3::new(1.0, 70.0, -1.5), Vec3::NEG_Z);
        assert!(passes(&mut player, &world, &[], 240) >= 2);
    }

    #[test]
    fn a_player_standing_on_an_open_floor_portal_falls_into_it() {
        let world = floor_portal_world(Some(wall_twin()));
        let mut player = standing_player();
        player.position = Vec3::new(1.0, FLOOR_TOP + 0.9, -1.5);
        let (_, outcome) = fall_through(&mut player, &world);
        assert!(outcome.turned.is_some());
        // Its feet over the edge of the opening, its centre beyond the opening shrunk by half
        // its width: it stands
        for x in [-0.1, 1.7] {
            let mut player = standing_player();
            player.position = Vec3::new(x, FLOOR_TOP + 0.9, -1.5);
            simulate(&mut player, &world, &[], 60);
            assert!((feet(&player) - FLOOR_TOP).abs() < 0.01, "{x}");
        }
    }

    #[test]
    fn a_player_left_in_a_floor_portal_that_closed_jumps_back_out() {
        let world = floor_portal_world(None);
        let mut player = standing_player();
        // Its box 0.6 block into the floor of the blue portal
        player.position = Vec3::new(1.0, FLOOR_TOP + 0.3, -1.5);
        assert!(inside_blocks(&player, &world));
        simulate(&mut player, &world, &[], 30);
        assert!(
            (player.position.y - (FLOOR_TOP + 0.3)).abs() < 1e-4,
            "sank to {}",
            player.position
        );
        simulate(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 1);
        simulate(&mut player, &world, &[], 60);
        assert!(!inside_blocks(&player, &world));
        assert!(
            (feet(&player) - FLOOR_TOP).abs() < 0.01,
            "{}",
            player.position
        );
    }

    #[test]
    fn the_camera_comes_out_upright_looking_where_it_looked_through_the_portal() {
        let world = floor_portal_world(Some(wall_twin()));
        // Looking north and 80 degrees down, into the floor portal
        let down = 80f32.to_radians();
        let looking = Vec3::new(0.0, -down.sin(), -down.cos());
        let mut player = faller(Vec3::new(1.0, 70.0, -1.5), looking);
        let (_, outcome) = fall_through(&mut player, &world);

        // Out of the wall: south, 10 degrees up
        let look = outcome.turned.unwrap();
        assert!(
            (look.pitch - -(10f32.to_radians())).abs() < 1e-4,
            "{look:?}"
        );
        assert!(look.yaw.cos() < -0.9999, "{look:?}");
        let camera = player.camera_transform;
        assert!(camera.rotation.angle_between(look.rotation()) < 1e-4);
        assert!(camera.right().y.abs() < 1e-5, "{:?}", camera.right());
        // The eyes above the centre, where the input's camera had them before its fall
        let eyes = camera.translation - player.position;
        assert!(eyes.xz().length() < 1e-4, "{eyes}");
        let fall = player.velocity.length() * 0.016;
        assert!(eyes.y > 0.8 && eyes.y < 0.8 + fall + 1e-3, "{eyes}");
    }

    #[test]
    fn out_of_a_floor_into_a_floor_or_of_a_ceiling_into_a_ceiling_the_look_goes_on() {
        // Upside down out of the twin: the look keeps its horizontal direction and its slope
        let floor_twin = Portal {
            owner: 7,
            color: PortalColor::Orange,
            anchor: IVec3::new(20, 63, 0),
            face: FaceDirection::PlusY,
            up: FaceDirection::PlusX,
        };
        let mut ceilings = floor_portal_world(Some(ceiling_twin()));
        ceilings.portals_mut().insert(Portal {
            owner: 7,
            color: PortalColor::Blue,
            anchor: IVec3::new(17, 80, -4),
            face: FaceDirection::MinusY,
            up: FaceDirection::PlusZ,
        });
        for world in [floor_portal_world(Some(floor_twin)), ceilings] {
            let portals = world.portals();
            let through = portals
                .through(portals.get(7, PortalColor::Blue).unwrap())
                .unwrap();
            for degrees in [30.0f32, 45.0, 60.0, 89.0, -30.0, -45.0, -60.0, -89.0] {
                let camera = Look {
                    yaw: 0.3,
                    pitch: degrees.to_radians(),
                }
                .rotation();
                let turned = Quat::from_mat3a(&through.matrix3) * camera;
                let look = Look::through(&through, camera);
                let (wanted, got) = (turned * Vec3::NEG_Z, look.rotation() * Vec3::NEG_Z);
                assert!(
                    wanted.xz().normalize().dot(got.xz().normalize()) > 0.999,
                    "{degrees}: {look:?}"
                );
                assert!((wanted.y - got.y).abs() < 1e-3, "{degrees}: {look:?}");
            }
        }
    }

    #[test]
    fn walking_out_of_a_floor_portal_looking_nearly_up_keeps_the_top_of_the_view() {
        // Into the wall portal facing south, out of the floor portal, its up north
        let world = floor_portal_world(Some(wall_twin()));
        let portals = world.portals();
        let through = portals
            .through(portals.get(7, PortalColor::Orange).unwrap())
            .unwrap();
        for degrees in [-1.0f32, 1.0, -0.01, 0.01] {
            let pitch = degrees.to_radians();
            let camera = Look { yaw: 0.0, pitch }.rotation();
            let turned = Quat::from_mat3a(&through.matrix3) * camera;
            let look = Look::through(&through, camera);
            // The top of the view stays where the portal took it, to the north: not flipped
            let up = look.rotation() * Vec3::Y;
            assert!(up.dot(turned * Vec3::Y) > 0.99, "{degrees}: {look:?}");
            let forward = look.rotation() * Vec3::NEG_Z;
            assert!(
                forward.dot(turned * Vec3::NEG_Z) > 0.99,
                "{degrees}: {look:?}"
            );
        }
    }

    /// A player flung east at `speed` blocks a second in the air, at (0.5, 75, 0.5).
    fn flung(speed: f32) -> Player {
        let mut player = standing_player();
        player.position = Vec3::new(0.5, 75.0, 0.5);
        player.on_ground = false;
        player.velocity = Vec3::new(speed, 0.0, 0.0);
        player
    }

    /// An input of 100 ms, the longest, without a key.
    fn slow_frame() -> PlayerFrameInput {
        PlayerFrameInput {
            delta_ms: MAX_FRAME_DELTA_MS,
            ..default()
        }
    }

    #[test]
    fn a_fast_fling_into_a_wall_one_block_thick_stops_against_it() {
        let mut world = flat_world();
        world.fill_box(IVec3::new(5, 64, -5), IVec3::new(5, 90, 5), BlockId::Stone);
        let mut player = flung(30.0);
        for _ in 0..5 {
            simulate_player_movement(&mut player, &world, &slow_frame());
        }
        assert!(
            (player.position.x - (5.0 - PLAYER_WIDTH / 2.0)).abs() < 0.1,
            "{}",
            player.position
        );
        assert_eq!(player.velocity.x, 0.0);
    }

    #[test]
    fn a_fast_fling_into_a_wall_portal_on_a_thick_wall_goes_through() {
        // A wall 3 blocks thick, x in 10..=12, with the blue portal on its west face, its
        // opening z in 0..2 and y in 65..68; the orange one on the wall to the north
        let mut world = floor_portal_world(Some(wall_twin()));
        world.fill_box(
            IVec3::new(10, 64, -3),
            IVec3::new(12, 70, 3),
            BlockId::Stone,
        );
        world.portals_mut().insert(Portal {
            owner: 7,
            color: PortalColor::Blue,
            anchor: IVec3::new(10, 65, 0),
            face: FaceDirection::MinusX,
            up: FaceDirection::PlusY,
        });
        let mut player = flung(20.0);
        player.position = Vec3::new(7.0, 66.5, 1.0);
        let turned = (0..3)
            .find_map(|_| simulate_player_movement(&mut player, &world, &slow_frame()).turned);
        assert!(turned.is_some(), "stopped at {}", player.position);
        assert!(
            (player.velocity.xz().length() - 20.0).abs() < 1e-3,
            "{}",
            player.velocity
        );
    }

    #[test]
    fn a_fall_through_a_portal_does_not_hurt_on_the_landing_after_it() {
        let world = floor_portal_world(Some(wall_twin()));
        // 0.9 block south of the floor portal's middle: out of the wall portal at its bottom,
        // the feet on the floor
        let mut player = faller(Vec3::new(1.0, 85.0, -0.6), Vec3::NEG_Z);
        player.game_mode = GameMode::Survival;
        fall_through(&mut player, &world);
        assert_eq!(player.fall_distance, 0.0);
        let landed =
            (0..20).find_map(|_| simulate_player_movement(&mut player, &world, &frame(&[])).fallen);
        let fallen = landed.expect("never landed");
        assert!(fallen < 0.5, "fell {fallen}");
    }

    #[test]
    fn a_diagonal_fall_into_a_floor_portal_keeps_its_horizontal_speed() {
        let world = floor_portal_world(Some(wall_twin()));
        // A hair above the floor portal, near its east edge, falling and flung east: the
        // fall's input moves the box east into the floor beside the opening
        let mut player = faller(Vec3::new(1.55, 64.05, -1.5), Vec3::NEG_Z);
        player.velocity = Vec3::new(5.0, -10.0, 0.0);
        let outcome = simulate_player_movement(&mut player, &world, &frame(&[]));
        assert!(outcome.turned.is_some(), "{}", player.position);
        // East on the floor is west out of the wall facing south
        assert!(
            (player.velocity.x - -5.0).abs() < 1e-3,
            "{}",
            player.velocity
        );
    }

    #[test]
    fn an_upright_look_keeps_the_heading_of_a_rolled_camera_or_of_one_looking_straight_down() {
        let west = std::f32::consts::FRAC_PI_2;
        // Looking west, rolled a quarter turn: its up to the north
        let rolled = Transform::default().looking_to(Vec3::NEG_X, Vec3::NEG_Z);
        let look = Look::upright(rolled.rotation, false);
        assert!(
            (look.yaw - west).abs() < 1e-5 && look.pitch.abs() < 1e-5,
            "{look:?}"
        );
        // Looking a little down to the west, rolled likewise: the pitch kept, the heading
        // leaning as far toward the top of the view, north, as the look leans down
        let down = Vec3::new(-1.0, -0.2, 0.0);
        let rolled = Transform::default().looking_to(down, Vec3::NEG_Z);
        let look = Look::upright(rolled.rotation, false);
        let lean = down.normalize().y.abs().asin();
        assert!((look.yaw - (west - lean)).abs() < 0.02, "{look:?}");
        assert!(
            (look.pitch - down.normalize().y.abs().asin()).abs() < 1e-5,
            "{look:?}"
        );
        // Straight down, the top of the view to the west: the heading is the top's
        let looking_down = Transform::default().looking_to(Vec3::NEG_Y, Vec3::NEG_X);
        let look = Look::upright(looking_down.rotation, false);
        assert!((look.yaw - west).abs() < 1e-5, "{look:?}");
        assert!(
            (look.pitch - MAX_PITCH_DEGREES.to_radians()).abs() < 1e-5,
            "{look:?}"
        );
    }

    #[test]
    fn walking_into_a_wall_portal_comes_up_out_of_a_floor_looking_up_as_far_as_allowed() {
        let world = floor_portal_world(Some(wall_twin()));
        let mut player = standing_player();
        player.position = Vec3::new(12.0, FLOOR_TOP + 0.9, -17.0);
        let trace = walk(&mut player, &world, Vec3::NEG_Z, 120, |_| {
            vec![NetworkAction::MoveForward]
        });
        let (out, look) = trace
            .iter()
            .find_map(|(position, look)| look.map(|look| (*position, look)))
            .unwrap();
        // Up out of the floor portal, looking straight up but for the clamp, the top of the
        // view to the north, as the wall's up goes through to the floor's
        let blue = world.portals().get(7, PortalColor::Blue).unwrap();
        assert!(
            blue.signed_distance(out) > 0.0 && blue.local(out).x.abs() < 1.0,
            "{out}"
        );
        let max = MAX_PITCH_DEGREES.to_radians();
        assert!((look.pitch + max).abs() < 1e-5, "{look:?}");
        assert!((look.rotation() * Vec3::Y).z < -0.99, "{look:?}");
    }

    /// A walk into a wall portal whose twin is a floor comes up out of the floor too slowly to
    /// rise clear of it: the player is lifted just out of it and stands on it, rather than fall
    /// back in and out of the wall the way it came.
    #[test]
    fn walking_into_a_wall_portal_with_a_floor_twin_comes_up_and_stands_on_the_floor() {
        let world = floor_portal_world(Some(wall_twin()));
        let mut player = standing_player();
        player.position = Vec3::new(12.0, FLOOR_TOP + 0.9, -17.0);
        player.camera_transform = Transform::default().looking_to(Vec3::NEG_Z, Vec3::Y);
        let mut frames = 0;
        while passes(&mut player, &world, &[NetworkAction::MoveForward], 1) == 0 {
            frames += 1;
            assert!(frames < 200, "never went through, at {}", player.position);
        }
        assert_eq!(
            passes(&mut player, &world, &[], 120),
            0,
            "{}",
            player.position
        );
        let blue = world.portals().get(7, PortalColor::Blue).unwrap();
        assert!(player.on_ground, "{}", player.position);
        assert!(player.portal_rest.is_some(), "{}", player.position);
        assert!(
            (blue.signed_distance(player.position) - 0.9).abs() < 0.01
                && blue.local(player.position).x.abs() < 1.0
                && blue.local(player.position).y.abs() < 1.5,
            "{}",
            player.position
        );
    }

    #[test]
    fn a_dead_player_does_not_move() {
        let world = flat_world();
        let mut player = standing_player();
        player.position.y += 5.0;
        player.health = 0;
        let start = player.position;
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 50);
        assert_eq!(player.position, start);
    }

    #[test]
    fn a_player_steps_up_stairs_and_is_stopped_by_a_fence() {
        use crate::world::{BlockData, BlockDirection};
        for (id, height) in [(BlockId::OakStairs, 1.0), (BlockId::OakSlab, 0.5)] {
            let mut world = flat_world();
            let mut player = standing_player();
            let front = player.position.floor().as_ivec3().with_y(FLOOR_TOP as i32);
            // The back of the stair, its high side, is away from the player, who walks to -Z
            for dz in 1..4 {
                let pos = front - IVec3::Z * dz;
                world.set_block(pos, BlockData::new(id, BlockDirection::Back));
            }
            simulate(&mut player, &world, &[NetworkAction::MoveForward], 20);
            let rise = player.position.y - player.height / 2.0 - FLOOR_TOP;
            assert!((rise - height).abs() < 0.05, "{id:?}: {rise}");
        }
        let mut world = flat_world();
        let mut player = standing_player();
        let front = player.position.floor().as_ivec3().with_y(FLOOR_TOP as i32);
        for dx in -15..15 {
            let pos = front + IVec3::new(dx, 0, -2);
            world.set_block(pos, BlockData::new(BlockId::Fence, BlockDirection::Front));
        }
        let keys = [NetworkAction::MoveForward, NetworkAction::JumpOrFlyUp];
        simulate(&mut player, &world, &keys, 200);
        assert!(
            player.position.z > (front.z - 1) as f32,
            "{}",
            player.position
        );
    }

    #[test]
    fn a_player_walks_through_an_open_door_without_lining_up_with_it() {
        use crate::world::{BlockData, BlockDirection};
        let mut world = flat_world();
        // A wall across the way at z = -3, but for a doorway at x = 0
        world.fill_box(
            IVec3::new(-5, 64, -3),
            IVec3::new(5, 66, -3),
            BlockId::OakPlanks,
        );
        for (y, id) in [(64, BlockId::OpenDoor), (65, BlockId::OpenDoorTop)] {
            world.set_block(
                IVec3::new(0, y, -3),
                BlockData::new(id, BlockDirection::Back),
            );
        }
        world.set_block(
            IVec3::new(0, 66, -3),
            BlockData::new(BlockId::OakPlanks, BlockDirection::Front),
        );
        // Off the middle of the doorway, to either side
        for x in [0.42, 0.58] {
            let mut player = standing_player();
            player.position.x = x;
            walk_forward(&mut player, &world, Vec3::NEG_Z, 120);
            assert!(
                player.position.z < -4.0,
                "from x = {x}: {}",
                player.position
            );
        }
    }

    #[test]
    fn an_ordinary_fall_speeds_up_as_before_the_terminal_speed() {
        let world = open_air();
        let mut player = faller(Vec3::new(0.5, 126.0, 0.5), Vec3::NEG_Z);
        // 1.5 s: 45 blocks/s, 34 blocks down, in the air all along
        simulate(&mut player, &world, &[], 1500 / 16);
        let fallen = 1500 / 16 * 16;
        let speed = -GRAVITY * fallen as f32 / 1000.0;
        assert!(speed < TERMINAL_VELOCITY);
        assert!(
            (player.velocity.y + speed).abs() < 1e-3,
            "{}",
            player.velocity
        );
    }

    #[test]
    fn a_fall_between_a_floor_and_a_ceiling_portal_keeps_to_the_terminal_speed() {
        // The orange portal on a stone ceiling 4 blocks above the floor portal, over it
        let mut world = floor_portal_world(Some(Portal {
            owner: 7,
            color: PortalColor::Orange,
            anchor: IVec3::new(1, 68, -1),
            face: FaceDirection::MinusY,
            up: FaceDirection::MinusZ,
        }));
        world.fill_box(IVec3::new(-3, 68, -6), IVec3::new(4, 68, 3), BlockId::Stone);
        let mut player = faller(Vec3::new(1.0, 66.0, -1.5), Vec3::NEG_Z);
        let mut passes = 0;
        // 30 s: without a cap, 900 blocks/s
        for _ in 0..30_000 / 16 {
            let mut input = frame(&[]);
            input.camera = player.camera_transform;
            input.camera.translation = player.position + Vec3::Y * 0.8;
            let outcome = simulate_player_movement(&mut player, &world, &input);
            assert_eq!(outcome.fallen, None, "landed at {}", player.position);
            passes += outcome.turned.is_some() as u32;
            assert!(
                player.velocity.length() <= TERMINAL_VELOCITY + 1e-3,
                "{}",
                player.velocity
            );
        }
        assert!(passes > 100, "{passes}");
        assert!(
            (player.velocity.y + TERMINAL_VELOCITY).abs() < 1e-3,
            "{}",
            player.velocity
        );
    }

    /// A player falling in the open air at y = 100, the Ember Wings on its back, with the old
    /// `wear` of a save, which no longer counts.
    fn glider(wear: u32) -> Player {
        let mut player = standing_player();
        player.on_ground = false;
        player.position.y = 100.0;
        let elytra = ItemStack {
            item_id: ItemId::Elytra,
            item_type: ItemType::Tool { wear },
            nb: 1,
        };
        player.inventory.inner.insert(BACK_SLOT, elytra);
        player
    }

    /// A frame looking `degrees` above the horizon, toward -Z.
    fn looking(degrees: f32, actions: &[NetworkAction]) -> PlayerFrameInput {
        let mut input = frame(actions);
        input.camera = Transform::from_rotation(Quat::from_rotation_x(degrees.to_radians()));
        input
    }

    #[test]
    fn jump_pressed_in_the_air_opens_the_elytra_and_the_glide_sinks_slowly() {
        let world = open_air();
        let mut player = glider(0);
        simulate(&mut player, &world, &[], 10);
        assert!(!player.is_gliding, "the wings wait for the jump key");
        let outcome =
            simulate_player_movement(&mut player, &world, &frame(&[NetworkAction::Glide]));
        assert!(player.is_gliding);
        assert!(outcome.fallen.is_none());
        // A glide forgets the fall before it: only this frame's sink is counted
        assert!(player.fall_distance < 0.2, "{}", player.fall_distance);
        // The keys no longer steer: the glider goes where it looks
        let input = looking(0.0, &[NetworkAction::MoveRight, NetworkAction::Sprint]);
        let worn = player.inventory.inner[&BACK_SLOT];
        for _ in 0..60 {
            simulate_player_movement(&mut player, &world, &input);
        }
        assert!(player.is_gliding && !player.is_sprinting);
        assert!(player.velocity.x.abs() < 1e-3 && player.velocity.z < -1.0);
        assert!(player.velocity.y > -10.0, "{}", player.velocity);
        // A second of glide wears nothing
        assert_eq!(player.inventory.inner[&BACK_SLOT], worn);

        // Without an elytra, on the ground, the same key only jumps
        let mut wingless = glider(0);
        wingless.inventory.inner.clear();
        simulate(&mut wingless, &world, &[NetworkAction::Glide], 1);
        assert!(!wingless.is_gliding);
        let mut standing = glider(0);
        standing.position = standing_player().position;
        standing.on_ground = true;
        let jump = [NetworkAction::Glide, NetworkAction::JumpOrFlyUp];
        simulate(&mut standing, &flat_world(), &jump, 1);
        assert!(!standing.is_gliding && standing.velocity.y > 0.0);
    }

    #[test]
    fn the_wings_do_not_open_in_a_liquid_in_flight_from_the_chest_slot_or_where_forbidden() {
        let world = open_air();
        let glide = [NetworkAction::Glide];
        // An old save's wear, at their last point, no longer folds them
        let mut worn_out = glider(431);
        simulate(&mut worn_out, &world, &glide, 1);
        assert!(worn_out.is_gliding);
        // In the chest slot they open nothing
        let mut chest = glider(0);
        let wings = chest.inventory.inner.remove(&BACK_SLOT).unwrap();
        chest
            .inventory
            .inner
            .insert(ArmourPiece::Chestplate.slot(), wings);
        simulate(&mut chest, &world, &glide, 1);
        assert!(!chest.is_gliding);
        let mut forbidden = glider(0);
        forbidden.forbidden_moves.gliding = true;
        simulate(&mut forbidden, &world, &glide, 1);
        assert!(!forbidden.is_gliding);
        let mut flying = glider(0);
        flying.game_mode = GameMode::Creative;
        flying.is_flying = true;
        simulate(&mut flying, &world, &glide, 1);
        assert!(!flying.is_gliding);
        let mut swimmer = diver();
        swimmer.on_ground = false;
        swimmer.inventory.inner = glider(0).inventory.inner;
        simulate(&mut swimmer, &pool(), &glide, 1);
        assert!(!swimmer.is_gliding);

        // A glide folds once forbidden, or once the wings are taken off the back
        let mut player = glider(0);
        simulate(&mut player, &world, &glide, 1);
        assert!(player.is_gliding);
        player.forbidden_moves.gliding = true;
        simulate(&mut player, &world, &[], 1);
        assert!(!player.is_gliding);
        let mut player = glider(0);
        simulate(&mut player, &world, &glide, 1);
        player.inventory.inner.remove(&BACK_SLOT);
        simulate(&mut player, &world, &[], 1);
        assert!(!player.is_gliding);
    }

    /// Glides `seconds` looking `degrees` above the horizon from a sink of 5 blocks/s, by frames
    /// of `delta` seconds; returns the distance gone forward and down over the last half, and
    /// the velocity at the end.
    fn glide_for(degrees: f32, seconds: f32, delta: f32) -> (f32, f32, Vec3) {
        let mut player = glider(0);
        player.velocity = Vec3::new(0.0, -5.0, 0.0);
        let look = Quat::from_rotation_x(degrees.to_radians()) * Vec3::NEG_Z;
        let frames = (seconds / delta) as u32;
        let (mut forward, mut down) = (0.0, 0.0);
        for i in 0..frames {
            glide(&mut player, look, &EMBER_GLIDE, delta);
            if i >= frames / 2 {
                forward -= player.velocity.z * delta;
                down -= player.velocity.y * delta;
            }
        }
        (forward, down, player.velocity)
    }

    #[test]
    fn a_glide_at_the_horizon_goes_ten_blocks_forward_for_one_down() {
        for delta in [0.008, 0.016, 0.05, 0.1] {
            let (forward, down, velocity) = glide_for(0.0, 60.0, delta);
            let ratio = forward / down;
            assert!((9.0..11.5).contains(&ratio), "{delta}: {ratio}");
            assert!((20.0..35.0).contains(&-velocity.z), "{delta}: {velocity}");
        }
        // Looking down trades height for speed, looking up speed for height, until it stalls
        let (.., dive) = glide_for(-40.0, 20.0, 0.016);
        let (.., level) = glide_for(0.0, 20.0, 0.016);
        let (.., stall) = glide_for(40.0, 20.0, 0.016);
        assert!(dive.length() > 1.5 * level.length(), "{dive} {level}");
        assert!(
            stall.xz().length() < 0.5 * level.xz().length(),
            "{stall} {level}"
        );
        let mut climber = glider(0);
        climber.velocity = Vec3::new(0.0, 0.0, -30.0);
        let up = Quat::from_rotation_x(0.5) * Vec3::NEG_Z;
        for _ in 0..30 {
            glide(&mut climber, up, &EMBER_GLIDE, 0.016);
        }
        assert!(
            climber.velocity.y > 0.0,
            "speed turns into height: {}",
            climber.velocity
        );
    }

    #[test]
    fn a_glider_lands_by_its_speed_not_by_its_height_and_folds_its_wings() {
        let world = flat_world();
        let landing = |sink: f32| {
            let mut player = glider(0);
            player.is_gliding = true;
            player.position.y = FLOOR_TOP + PLAYER_HEIGHT / 2.0 + 0.2;
            player.velocity = Vec3::new(0.0, -sink, -10.0);
            player.fall_distance = 60.0;
            let input = looking(-5.0, &[]);
            for _ in 0..30 {
                let outcome = simulate_player_movement(&mut player, &world, &input);
                if let Some(fallen) = outcome.fallen {
                    assert!(player.on_ground && !player.is_gliding);
                    return fall_damage(fallen);
                }
            }
            panic!("never landed: {}", player.position);
        };
        assert_eq!(landing(3.0), 0, "a gentle landing does not hurt");
        let hard = landing(35.0);
        // By the speed it hits the ground at: the frame's gravity added to its sink
        assert!(hard.abs_diff(impact_damage(35.0)) <= 1, "{hard}");
        assert!(hard > 10, "{hard}");
    }

    #[test]
    fn a_glider_that_flies_into_a_wall_is_hurt_by_its_speed() {
        let mut world = flat_world();
        world.fill_box(
            IVec3::new(-5, 64, -6),
            IVec3::new(5, 80, -6),
            BlockId::Stone,
        );
        let crash = |speed: f32| {
            let mut player = glider(0);
            player.is_gliding = true;
            player.position = Vec3::new(0.5, 72.0, 0.5);
            player.velocity = Vec3::new(0.0, -1.0, -speed);
            let input = looking(0.0, &[]);
            for _ in 0..60 {
                let outcome = simulate_player_movement(&mut player, &world, &input);
                if let Some(crashed) = outcome.crashed {
                    assert!(player.position.z > -5.0 + PLAYER_WIDTH / 2.0 - 0.01);
                    return crashed;
                }
            }
            panic!("never hit the wall: {}", player.position);
        };
        let fast = crash(40.0);
        assert!((35.0..41.0).contains(&fast), "{fast}");
        assert!(
            impact_damage(fast) >= MAX_HEALTH / 2,
            "{}",
            impact_damage(fast)
        );
        let slow = crash(5.0);
        assert_eq!(impact_damage(slow), 0, "{slow}");
    }

    // The frames of the gravities: the same scenes, built in the frame of each gravity, where
    // up is +Y, and run there. The cells of a scene are those of the frame, which
    // `turned_world` puts where they are in the world; its floor is the layer under local y = 0.

    use crate::world::{BlockData, BlockDirection};

    /// Chunks loaded around the origin, the cells of the frame of `gravity` within 12 blocks of
    /// it holding the blocks `scene` gives them.
    fn turned_world(gravity: Gravity, scene: impl Fn(IVec3) -> Option<BlockData>) -> ChunkMap {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31));
        for x in -12..=12 {
            for y in -12..=12 {
                for z in -12..=12 {
                    let cell = IVec3::new(x, y, z);
                    if let Some(block) = scene(cell) {
                        world.set_block(gravity.cell_to_world(cell), block);
                    }
                }
            }
        }
        world
    }

    fn stone() -> Option<BlockData> {
        Some(BlockData::new(BlockId::Stone, BlockDirection::Front))
    }

    /// A player under `gravity` whose centre is at `local` in its frame, standing.
    fn turned_player(gravity: Gravity, local: Vec3) -> Player {
        let mut player = standing_player();
        player.gravity = gravity;
        player.position = gravity.to_world(local);
        player
    }

    /// Where the centre of `player` is in the frame of its gravity.
    fn local(player: &Player) -> Vec3 {
        player.gravity.to_local(player.position)
    }

    /// An input of `actions` whose camera looks forward in the frame of `gravity`: toward
    /// local -Z, its top toward the local up.
    fn turned_frame(gravity: Gravity, actions: &[NetworkAction]) -> PlayerFrameInput {
        let mut input = frame(actions);
        input.camera = Transform::from_rotation(gravity.rotation());
        input
    }

    fn simulate_turned(
        player: &mut Player,
        world: &ChunkMap,
        actions: &[NetworkAction],
        frames: u32,
    ) {
        let input = turned_frame(player.gravity, actions);
        for _ in 0..frames {
            move_in_frame(player, world, &input);
        }
    }

    /// The centre of a player standing on the floor of the frame, at local y = 0.
    const ON_THE_FLOOR: f32 = PLAYER_HEIGHT / 2.0 + CONTACT_GAP;

    #[test]
    fn under_every_gravity_a_player_falls_onto_the_face_it_is_pulled_to_and_stands_there() {
        for gravity in Gravity::ALL {
            let world = turned_world(gravity, |cell| if cell.y < 0 { stone() } else { None });
            let mut player = turned_player(gravity, Vec3::new(0.5, 3.0, 0.5));
            player.on_ground = false;
            let mut fallen = None;
            for _ in 0..60 {
                let input = turned_frame(gravity, &[]);
                fallen = fallen.or(move_in_frame(&mut player, &world, &input).fallen);
            }
            assert!(player.on_ground, "{gravity:?}");
            let at = local(&player);
            assert!((at.y - ON_THE_FLOOR).abs() < 1e-4, "{gravity:?}: {at}");
            assert_eq!(at.xz(), Vec2::splat(0.5), "{gravity:?}");
            // The fall counts along the gravity
            let fallen = fallen.expect("landed");
            assert!(
                (fallen - (3.0 - ON_THE_FLOOR)).abs() < 1e-3,
                "{gravity:?}: {fallen}"
            );
            // In the world, the box lies along the pull, its side toward it against the face,
            // the plane through the origin across the pull
            let pull = gravity.pull().as_vec3();
            assert_eq!(player.half_size().dot(pull.abs()), PLAYER_HEIGHT / 2.0);
            let toward = player.position + player.half_size() * pull;
            assert!(
                (toward.dot(pull) + CONTACT_GAP).abs() < 1e-4,
                "{gravity:?}: {toward}"
            );
        }
    }

    #[test]
    fn under_every_gravity_a_jump_rises_along_the_frame_as_high_as_under_down_and_lands_back() {
        let apex = |gravity: Gravity| {
            let world = turned_world(gravity, |cell| if cell.y < 0 { stone() } else { None });
            let mut player = turned_player(gravity, Vec3::new(0.5, ON_THE_FLOOR, 0.5));
            simulate_turned(&mut player, &world, &[], 5);
            let start = local(&player);
            simulate_turned(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 1);
            assert!(!player.on_ground, "{gravity:?}");
            let mut peak = local(&player).y;
            for _ in 0..120 {
                simulate_turned(&mut player, &world, &[], 1);
                peak = peak.max(local(&player).y);
                assert_eq!(local(&player).xz(), start.xz(), "{gravity:?}");
            }
            assert!(player.on_ground, "{gravity:?}");
            assert!((local(&player) - start).length() < 1e-4, "{gravity:?}");
            peak - start.y
        };
        let down = apex(Gravity::Down);
        assert!((down - 1.25).abs() < 0.05, "{down}");
        for gravity in Gravity::ALL {
            let height = apex(gravity);
            assert!(
                (height - down).abs() < 1e-4,
                "{gravity:?}: {height} against {down}"
            );
        }
    }

    /// A block of the frame of `gravity` whose box lies against the floor of its cell, lower
    /// than a step, and its height: a slab under `Down`, a shut door laid on the face under a
    /// gravity across. None under `Up`: no block lies against the top of its cell so thin.
    fn low_step(gravity: Gravity) -> Option<(BlockData, f32)> {
        let (id, directions) = match gravity {
            Gravity::Down => (BlockId::OakSlab, [BlockDirection::Front].as_slice()),
            Gravity::Up => return None,
            _ => (
                BlockId::Door,
                [
                    BlockDirection::Front,
                    BlockDirection::Right,
                    BlockDirection::Back,
                    BlockDirection::Left,
                ]
                .as_slice(),
            ),
        };
        directions.iter().find_map(|&direction| {
            let block = BlockData::new(id, direction);
            let BlockHitbox::Aabb(hitbox) = block.get_hitbox() else {
                return None;
            };
            // Its box in the frame, within its cell
            let turned = |corner: Vec3| gravity.to_local(corner - 0.5) + 0.5;
            let (a, b) = (turned(hitbox.min.into()), turned(hitbox.max.into()));
            let (min, max) = (a.min(b), a.max(b));
            (min.y == 0.0 && max.y <= 0.5).then_some((block, max.y))
        })
    }

    #[test]
    fn under_every_gravity_a_wall_stops_a_walker_and_a_step_lower_than_half_a_block_does_not() {
        for gravity in Gravity::ALL {
            // A wall two blocks high, from local z = -3 on
            let world = turned_world(gravity, |cell| {
                let wall = cell.z <= -3 && cell.y <= 1;
                if cell.y < 0 || wall {
                    stone()
                } else {
                    None
                }
            });
            let mut player = turned_player(gravity, Vec3::new(0.5, ON_THE_FLOOR, 0.5));
            simulate_turned(&mut player, &world, &[NetworkAction::MoveForward], 100);
            let at = local(&player);
            let against = -2.0 + PLAYER_WIDTH / 2.0;
            assert!(
                at.z >= against && at.z < against + 0.08,
                "{gravity:?}: {at}"
            );
            assert!((at.y - ON_THE_FLOOR).abs() < 1e-4, "{gravity:?}: {at}");
            assert!((at.x - 0.5).abs() < 1e-4, "{gravity:?}: {at}");

            // A step lower than half a block, from local z = -3 on, is walked onto
            let Some((step, height)) = low_step(gravity) else {
                continue;
            };
            let world = turned_world(gravity, |cell| {
                if cell.y < 0 {
                    stone()
                } else if cell.y == 0 && cell.z <= -3 {
                    Some(step)
                } else {
                    None
                }
            });
            let mut player = turned_player(gravity, Vec3::new(0.5, ON_THE_FLOOR, 0.5));
            simulate_turned(&mut player, &world, &[NetworkAction::MoveForward], 100);
            simulate_turned(&mut player, &world, &[], 20);
            let at = local(&player);
            assert!(player.on_ground, "{gravity:?}");
            assert!(at.z < -4.0, "{gravity:?}: {at}");
            assert!(
                (at.y - ON_THE_FLOOR - height).abs() < 1e-3,
                "{gravity:?}: {at}"
            );
        }
    }

    #[test]
    fn under_every_gravity_a_player_drops_into_a_hole_a_block_wide() {
        for gravity in Gravity::ALL {
            let hole = IVec3::new(0, -1, 0);
            let world = turned_world(gravity, |cell| {
                if cell.y < 0 && cell != hole {
                    stone()
                } else {
                    None
                }
            });
            let mut player = turned_player(gravity, Vec3::new(0.5, ON_THE_FLOOR, 0.5));
            let mut fallen = None;
            for _ in 0..60 {
                let input = turned_frame(gravity, &[]);
                fallen = fallen.or(move_in_frame(&mut player, &world, &input).fallen);
            }
            assert!(player.on_ground, "{gravity:?}");
            let at = local(&player);
            assert!(
                (at.y - (ON_THE_FLOOR - 1.0)).abs() < 1e-4,
                "{gravity:?}: {at}"
            );
            let fallen = fallen.expect("landed");
            assert!((fallen - 1.0).abs() < 1e-3, "{gravity:?}: {fallen}");
        }
    }

    #[test]
    fn under_every_gravity_a_sneaking_player_does_not_walk_off_an_edge() {
        for gravity in Gravity::ALL {
            // The floor ends at local z = -2
            let world = turned_world(gravity, |cell| {
                if cell.y < 0 && cell.z >= -2 {
                    stone()
                } else {
                    None
                }
            });
            let mut player = turned_player(gravity, Vec3::new(0.5, ON_THE_FLOOR, 0.5));
            let sneak = [NetworkAction::MoveForward, NetworkAction::SneakOrFlyDown];
            simulate_turned(&mut player, &world, &sneak, 300);
            let at = local(&player);
            assert!(player.on_ground, "{gravity:?}");
            assert!((at.y - ON_THE_FLOOR).abs() < 1e-4, "{gravity:?}: {at}");
            assert!(at.z < -2.0 && at.z > -2.5, "{gravity:?}: {at}");
            // Without sneaking, it walks off
            simulate_turned(&mut player, &world, &[NetworkAction::MoveForward], 30);
            assert!(!player.on_ground && local(&player).y < 0.0, "{gravity:?}");
        }
    }

    #[test]
    fn under_every_gravity_the_fly_keys_go_along_the_up_of_the_frame() {
        for gravity in Gravity::ALL {
            let world = turned_world(gravity, |_| None);
            let mut player = turned_player(gravity, Vec3::new(0.5, 2.0, 0.5));
            player.game_mode = GameMode::Creative;
            player.is_flying = true;
            player.on_ground = false;
            simulate_turned(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 10);
            let at = local(&player);
            assert!(at.y > 3.0, "{gravity:?}: {at}");
            assert_eq!(at.xz(), Vec2::splat(0.5), "{gravity:?}");
            simulate_turned(&mut player, &world, &[NetworkAction::SneakOrFlyDown], 10);
            assert!((local(&player).y - 2.0).abs() < 1e-4, "{gravity:?}");
        }
    }

    #[test]
    fn a_player_is_held_still_until_the_chunk_its_gravity_pulls_it_toward_is_loaded() {
        // The chunks at the origin and under it only
        let world = ChunkMap::with_loaded_region(IVec3::new(0, -16, 0), IVec3::splat(15));
        let centre = Vec3::splat(8.0);
        assert!(is_terrain_loaded_toward(centre, Gravity::Down, &world));
        assert!(is_terrain_loaded(centre, &world));
        assert!(!is_terrain_loaded_toward(centre, Gravity::East, &world));
        assert!(!is_terrain_loaded_toward(centre, Gravity::Up, &world));

        let mut player = standing_player();
        player.position = centre;
        player.gravity = Gravity::East;
        player.on_ground = false;
        simulate(&mut player, &world, &[], 10);
        assert_eq!(player.position, centre);
    }

    #[test]
    fn a_turned_player_neither_glides_nor_sits_down() {
        let world = open_air();
        // West: the chunks it falls toward are loaded
        let mut player = glider(0);
        player.gravity = Gravity::West;
        let start = player.position;
        move_in_frame(&mut player, &world, &frame(&[NetworkAction::Glide]));
        assert!(!player.is_gliding);
        assert!(player.position.x < start.x, "it falls west");

        let mut sitter = standing_player();
        sitter.gravity = Gravity::East;
        assert!(!super::super::sitting::sit(
            &mut sitter,
            IVec3::ZERO,
            BlockDirection::Front
        ));
        assert!(sitter.sitting.is_none());
    }

    #[test]
    fn set_gravity_turns_the_player_where_it_is_told_and_keeps_its_velocity() {
        let mut player = standing_player();
        player.velocity = Vec3::new(1.0, 2.0, 3.0);
        player.fall_distance = 4.0;
        player.set_gravity(Gravity::North, Vec3::new(0.5, 70.0, 0.5));
        assert_eq!(player.gravity, Gravity::North);
        assert_eq!(player.position, Vec3::new(0.5, 70.0, 0.5));
        assert_eq!(player.velocity, Vec3::new(1.0, 2.0, 3.0));
        assert!(!player.on_ground);
        assert_eq!(player.fall_distance, 0.0);
        assert_eq!(player.half_size(), Vec3::new(0.4, 0.4, 0.9));
        assert_eq!(player.movement_state().gravity, Gravity::North);
    }

    // The crystals: the gravity they give a player, chosen at the start of each input

    /// A lit gravity crystal held by the block a `pull` away from it.
    fn crystal(pull: Gravity) -> BlockData {
        use crate::world::signal::state;
        let (direction, level) = match pull {
            Gravity::Down => (BlockDirection::Front, state::DOWN),
            Gravity::Up => (BlockDirection::Front, state::UP),
            _ => (BlockDirection::toward(pull.pull()).unwrap(), 0),
        };
        BlockData {
            level,
            ..BlockData::new(BlockId::GravityCrystal, direction)
        }
    }

    /// The flat world with a stone wall at x = 3..=4 up to y = 75, and a crystal on its west
    /// face at (2, 70, 0) pulling east: its field holds x -1..=2, y 66..=74, z -4..=4.
    fn wall_world() -> ChunkMap {
        let mut world = flat_world();
        world.fill_box(IVec3::new(3, 64, -6), IVec3::new(4, 75, 6), BlockId::Stone);
        world.set_block(IVec3::new(2, 70, 0), crystal(Gravity::East));
        world
    }

    /// The x of the centre of a player standing on the wall of `wall_world`.
    const ON_THE_WALL: f32 = 3.0 - PLAYER_HEIGHT / 2.0 - CONTACT_GAP;

    #[test]
    fn a_player_in_the_field_of_a_crystal_falls_onto_the_face_that_holds_it() {
        let world = wall_world();
        let mut player = standing_player();
        player.on_ground = false;
        player.position = Vec3::new(0.5, 70.0, 0.5);
        let outcome = simulate_player_movement(&mut player, &world, &frame(&[]));
        assert_eq!(outcome.regravitated, Some(Gravity::Down));
        assert_eq!(player.gravity, Gravity::East);
        // a quarter turn keeps the feet where they were
        assert!(
            (player.position.y - 69.1).abs() < 1e-4,
            "{}",
            player.position
        );
        simulate(&mut player, &world, &[], 120);
        assert_eq!(player.gravity, Gravity::East);
        assert!(player.on_ground);
        assert!(
            (player.position.x - ON_THE_WALL).abs() < 1e-4,
            "{}",
            player.position
        );
        let landed = simulate_player_movement(&mut player, &world, &frame(&[]));
        assert_eq!(landed.regravitated, None, "the gravity holds");
    }

    #[test]
    fn a_player_out_of_the_field_of_its_crystal_falls_back_to_the_floor() {
        let world = wall_world();
        let mut player = standing_player();
        player.gravity = Gravity::East;
        // walked along the wall out of the side of the field, at z = 5
        player.position = Vec3::new(ON_THE_WALL, 70.0, 5.5);
        let outcome = simulate_player_movement(&mut player, &world, &frame(&[]));
        assert_eq!(outcome.regravitated, Some(Gravity::East));
        assert_eq!(player.gravity, Gravity::Down);
        simulate(&mut player, &world, &[], 200);
        assert!(player.on_ground);
        assert!((player.position.y - (FLOOR_TOP + ON_THE_FLOOR)).abs() < 1e-4);
        assert!(
            player.position.x + player.width / 2.0 < 3.0,
            "beside the wall"
        );
    }

    #[test]
    fn a_player_in_water_falls_down_even_in_the_field_of_a_crystal() {
        let mut world = wall_world();
        world.fill_box(IVec3::new(-1, 66, -2), IVec3::new(2, 74, 2), BlockId::Water);
        world.set_block(IVec3::new(2, 70, 0), crystal(Gravity::East));
        let mut player = standing_player();
        player.gravity = Gravity::East;
        player.on_ground = false;
        player.position = Vec3::new(0.5, 70.0, 0.5);
        simulate_player_movement(&mut player, &world, &frame(&[]));
        assert_eq!(player.gravity, Gravity::Down);
    }

    #[test]
    fn a_player_on_a_wall_whose_head_dips_into_water_is_taken_down() {
        // standing, its body would be dry, and the wall's field would turn it back at once: the
        // liquid takes it down all the same
        let mut world = wall_world();
        world.set_block(
            IVec3::new(1, 70, 0),
            BlockData::new(BlockId::Water, BlockDirection::Front),
        );
        let mut player = standing_player();
        player.gravity = Gravity::East;
        player.position = Vec3::new(ON_THE_WALL, 70.5, 0.5);
        let outcome = simulate_player_movement(&mut player, &world, &frame(&[]));
        assert_eq!(outcome.regravitated, Some(Gravity::East));
        assert_eq!(player.gravity, Gravity::Down);
    }

    #[test]
    fn a_flyer_turns_in_the_field_of_a_crystal_and_stays_where_it_flies() {
        let world = wall_world();
        let mut player = flyer();
        player.position = Vec3::new(0.5, 70.0, 0.5);
        simulate(&mut player, &world, &[], 1);
        assert_eq!(player.gravity, Gravity::East);
        assert!(player.is_flying);
        // flying, the crystal pulls it nowhere
        let at = player.position;
        simulate(&mut player, &world, &[], 10);
        assert_eq!(player.position, at);
    }

    #[test]
    fn a_crystal_turns_no_player_without_room_for_its_body() {
        // a tunnel two blocks high and one wide along x, a crystal on its north wall: lying
        // along z, the body would not fit
        let mut world = flat_world();
        world.fill_box(IVec3::new(-6, 64, -6), IVec3::new(6, 67, 6), BlockId::Stone);
        for x in -6..=6 {
            for y in 64..=65 {
                world.remove_block(IVec3::new(x, y, 0));
            }
        }
        world.set_block(IVec3::new(0, 64, 0), crystal(Gravity::North));
        let mut player = standing_player();
        player.position.x = 2.5;
        let before = player.position;
        let outcome = simulate_player_movement(&mut player, &world, &frame(&[]));
        assert_eq!(outcome.regravitated, None);
        assert_eq!(player.gravity, Gravity::Down);
        assert!((player.position - before).length() < 0.05);
    }

    /// The client replays the inputs the server has not acknowledged from the state the server
    /// sent (`MovementState`): across the border of a crystal's field, the replay turns the
    /// gravity at the same input as the server, and ends bit for bit where it does.
    #[test]
    fn a_replay_from_a_state_crosses_a_field_border_exactly_as_the_server() {
        // A wall at x = 3..=4 along the walk, a crystal on its west face at (2, 65, 0) pulling
        // east: its field holds x -1..=2, y 61..=69, z -4..=4
        let mut world = flat_world();
        world.fill_box(
            IVec3::new(3, 64, -20),
            IVec3::new(4, 75, 20),
            BlockId::Stone,
        );
        world.set_block(IVec3::new(2, 65, 0), crystal(Gravity::East));
        // Walking north from z = 8.5, uneven frames, a jump on the way
        let inputs: Vec<_> = (0..240)
            .map(|i| {
                let mut actions = vec![NetworkAction::MoveForward];
                if (30..36).contains(&i) {
                    actions.push(NetworkAction::JumpOrFlyUp);
                }
                PlayerFrameInput {
                    delta_ms: [16, 17, 15, 21][i % 4],
                    ..frame(&actions)
                }
            })
            .collect();
        let mut server = standing_player();
        server.position.z = 8.5;
        let states: Vec<_> = inputs
            .iter()
            .map(|input| {
                simulate_player_movement(&mut server, &world, input);
                server.movement_state()
            })
            .collect();
        let turn = states
            .iter()
            .position(|state| state.gravity == Gravity::East)
            .expect("the walk turns east in the field");
        assert!(turn > 10, "{turn}");

        // The client resumes from a state of the server a few inputs before the border, or
        // just after it, standing elsewhere under the world's gravity
        for from in [turn - 6, turn + 3] {
            let mut client = standing_player();
            client.position = Vec3::new(-7.0, 80.0, 3.0);
            client.set_movement_state(states[from]);
            assert_eq!(client.gravity, states[from].gravity);
            for (input, server_state) in inputs.iter().zip(&states).skip(from + 1) {
                simulate_player_movement(&mut client, &world, input);
                let state = client.movement_state();
                assert_eq!(state.gravity, server_state.gravity, "from {from}");
                assert_eq!(
                    state.position.to_array().map(f32::to_bits),
                    server_state.position.to_array().map(f32::to_bits)
                );
                assert_eq!(
                    state.velocity.to_array().map(f32::to_bits),
                    server_state.velocity.to_array().map(f32::to_bits)
                );
                assert_eq!(state, *server_state);
            }
        }
        // The walk went on along the wall
        assert!(states[turn..]
            .iter()
            .any(|state| state.gravity == Gravity::East && state.on_ground));
    }

    // Momentum, coyote time, jump buffer and roll (`brake_on_the_ground`, `Footwork`)

    /// A player 0.2 block above the flat world's floor, falling slowly, flung at `velocity`.
    fn about_to_land(velocity: Vec3) -> Player {
        let mut player = standing_player();
        player.position.y += 0.2;
        player.on_ground = false;
        player.velocity = velocity.with_y(-1.0);
        player
    }

    #[test]
    fn a_landing_keeps_the_speed_it_comes_with() {
        let world = flat_world();
        let mut player = about_to_land(Vec3::new(0.0, 0.0, -15.0));
        while !player.on_ground {
            simulate(&mut player, &world, &[], 1);
        }
        // A frame of the ground's braking at most: before, the landing stopped it dead
        let speed = player.velocity.xz().length();
        assert!(speed > 14.0, "{speed}");
        let start = player.position;
        simulate(&mut player, &world, &[], 1);
        assert!(start.z - player.position.z > 14.0 * 0.016 * 0.95);
    }

    #[test]
    fn the_speed_beyond_a_sprint_bleeds_back_to_it_within_a_second() {
        let world = flat_world();
        let run = [NetworkAction::MoveForward, NetworkAction::Sprint];
        let sprint = SPEED * SPRINT_SPEED_MULTIPLIER;
        let mut player = standing_player();
        player.velocity = Vec3::new(0.0, 0.0, -2.0 * sprint);
        let mut speeds = Vec::new();
        for _ in 0..90 {
            let start = player.position;
            simulate(&mut player, &world, &run, 1);
            speeds.push((start - player.position).xz().length() / 0.016);
        }
        // Still well above a sprint after a third of a second, a sprint again within a second,
        // with no step down below it on the way
        assert!(speeds[20] > sprint * 1.3, "{speeds:?}");
        let back = speeds
            .iter()
            .position(|speed| *speed < sprint + 1e-3)
            .unwrap();
        assert!(
            (40..60).contains(&back),
            "a sprint after {back} frames: {speeds:?}"
        );
        assert!(
            speeds.iter().all(|speed| *speed > sprint - 1e-3),
            "{speeds:?}"
        );
        assert_eq!(player.velocity.xz(), Vec2::ZERO);

        // Let go of the keys, it slides as long, then stops dead
        let mut player = standing_player();
        player.velocity = Vec3::new(0.0, 0.0, -2.0 * sprint);
        simulate(&mut player, &world, &[], 60);
        let stopped = player.position;
        simulate(&mut player, &world, &[], 1);
        assert_eq!(player.position, stopped);

        // Pulling back brakes it within a fifth of a second
        let mut player = standing_player();
        player.velocity = Vec3::new(0.0, 0.0, -2.0 * sprint);
        simulate(&mut player, &world, &[NetworkAction::MoveBackward], 12);
        assert_eq!(player.velocity.xz(), Vec2::ZERO);
    }

    #[test]
    fn walking_starts_and_stops_at_once_as_before() {
        let world = flat_world();
        for keys in [
            vec![NetworkAction::MoveForward],
            vec![NetworkAction::MoveForward, NetworkAction::Sprint],
        ] {
            let mut player = standing_player();
            let speed = if keys.len() == 2 {
                SPEED * SPRINT_SPEED_MULTIPLIER
            } else {
                SPEED
            };
            // The first frame goes at full speed
            let start = player.position;
            simulate(&mut player, &world, &keys, 1);
            assert!(((start.z - player.position.z) - speed * 0.016).abs() < 1e-4);
            simulate(&mut player, &world, &keys, 30);
            // The first frame without the keys does not move
            let stopped = player.position;
            simulate(&mut player, &world, &[], 1);
            assert_eq!(player.position, stopped, "{keys:?}");
            assert_eq!(player.velocity.xz(), Vec2::ZERO);
            // Turning about goes back at full speed at once
            simulate(&mut player, &world, &keys, 30);
            let start = player.position;
            simulate(&mut player, &world, &[NetworkAction::MoveBackward], 1);
            assert!(((player.position.z - start.z) - SPEED * 0.016).abs() < 1e-4);
        }
    }

    #[test]
    fn a_knock_back_does_not_add_to_walking_away_from_it() {
        let world = flat_world();
        let mut player = standing_player();
        player.knock_back(Vec3::NEG_Z, 5.0);
        let start = player.position;
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 1);
        assert!(((start.z - player.position.z) - 5.0 * 0.016).abs() < 1e-4);
        // Against it, the walk takes from it
        let mut player = standing_player();
        player.knock_back(Vec3::Z, 5.0);
        let start = player.position;
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 1);
        assert!((player.position.z - start.z).abs() < 1e-4);
    }

    #[test]
    fn a_jump_still_leaves_an_edge_just_walked_off() {
        let world = cliff();
        // Frames of falling off the edge before the jump is pressed
        let jumps_after = |frames: u32| {
            let mut player = standing_player();
            while player.on_ground {
                simulate(&mut player, &world, &[NetworkAction::MoveForward], 1);
            }
            simulate(&mut player, &world, &[NetworkAction::MoveForward], frames);
            let keys = [NetworkAction::MoveForward, NetworkAction::JumpOrFlyUp];
            simulate(&mut player, &world, &keys, 1);
            player.velocity.y > 0.0
        };
        assert!(jumps_after(0));
        assert!(jumps_after(4), "64 ms off the edge");
        assert!(!jumps_after(8), "128 ms off the edge");
    }

    #[test]
    fn a_jump_off_an_edge_takes_the_coyote_time_with_it() {
        let world = cliff();
        let mut player = standing_player();
        while player.on_ground {
            simulate(&mut player, &world, &[NetworkAction::MoveForward], 1);
        }
        simulate(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 1);
        // Held, it does not jump again in the air
        for _ in 0..30 {
            let before = player.velocity.y;
            simulate(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 1);
            assert!(player.velocity.y < before);
        }
    }

    #[test]
    fn a_jump_pressed_just_before_landing_jumps_on_landing() {
        let world = flat_world();
        // Frames between the press of jump, in one frame, and the landing
        let jumps = |early: u32| {
            let mut player = standing_player();
            player.position.y += 2.0;
            player.on_ground = false;
            let mut frames = Vec::new();
            // The frames it falls, counted first
            let mut probe = player.clone();
            while !probe.on_ground {
                simulate(&mut probe, &world, &[], 1);
                frames.push(());
            }
            let press = frames.len() as u32 - 1 - early;
            for index in 0..frames.len() as u32 + 3 {
                let keys = if index == press {
                    vec![NetworkAction::JumpOrFlyUp]
                } else {
                    vec![]
                };
                simulate(&mut player, &world, &keys, 1);
                if player.velocity.y > 0.0 {
                    return true;
                }
            }
            false
        };
        assert!(jumps(0));
        // Pressed 6 inputs before the one that lands, it jumps in the input after that: 112 ms
        assert!(jumps(5), "96 ms before the landing");
        assert!(!jumps(9), "160 ms before the landing");
    }

    /// The flat world's player dropped from `height` blocks, the slide and roll key pressed (from
    /// not held) at the input `press_at` counted from the landing (negative before it), looking
    /// north. Returns the blocks fallen the landing hurts by, and the player a third of a second
    /// after the landing.
    fn drop_and_roll(height: f32, press_at: Option<i32>) -> (f32, Player) {
        drop_and_press(
            standing_player(),
            height,
            press_at,
            NetworkAction::SlideOrRoll,
        )
    }

    /// `drop_and_press` with the slide and roll key.
    fn drop_and_roll_as(player: Player, height: f32, press_at: Option<i32>) -> (f32, Player) {
        drop_and_press(player, height, press_at, NetworkAction::SlideOrRoll)
    }

    /// Drops `player` from `height` blocks over the floor, pressing `key` `press_at` frames
    /// after its landing (before it if negative). Returns the blocks fallen that hurt, and the
    /// player 20 frames after the landing.
    fn drop_and_press(
        player: Player,
        height: f32,
        press_at: Option<i32>,
        key: NetworkAction,
    ) -> (f32, Player) {
        let world = flat_world();
        let mut probe = player;
        probe.position.y += height;
        probe.on_ground = false;
        let mut player = probe.clone();
        let mut frames = 0;
        while !probe.on_ground {
            simulate(&mut probe, &world, &[], 1);
            frames += 1;
        }
        let landing = frames - 1;
        let mut fallen = None;
        for index in 0..landing + 20 {
            let keys = match press_at {
                Some(at) if index >= landing + at => vec![key.clone()],
                _ => vec![],
            };
            let outcome = simulate_player_movement(&mut player, &world, &frame(&keys));
            if let Some(blocks) = outcome.fallen {
                assert_eq!(fallen, None, "landed twice");
                fallen = Some(blocks);
            }
        }
        (fallen.expect("never landed"), player)
    }

    #[test]
    fn a_roll_out_of_a_hard_landing_halves_its_damage_and_runs_on() {
        let (fallen, player) = drop_and_roll(10.0, None);
        assert_eq!(fall_damage(fallen), 7);
        assert_eq!(player.velocity.xz(), Vec2::ZERO);
        assert_eq!(player.footwork.roll_ms, 0);
        // The key pressed before the landing, at it, or after it within the window
        for at in [-8, -3, 0, 3, 8] {
            let (fallen, player) = drop_and_roll(10.0, Some(at));
            assert!((3..=4).contains(&fall_damage(fallen)), "{at}: {fallen}");
            // On north, faster than a sprint, rolling
            let velocity = player.velocity.xz();
            assert!(
                velocity.y < -SPEED * SPRINT_SPEED_MULTIPLIER,
                "{at}: {velocity}"
            );
            assert!(velocity.x.abs() < 1e-4);
            assert!(player.footwork.roll_ms > 0, "{at}");
        }
        // Too early or too late, it does not roll
        for at in [-12, 12] {
            let (fallen, player) = drop_and_roll(10.0, Some(at));
            assert_eq!(fall_damage(fallen), 7, "{at}");
            assert_eq!(player.footwork.roll_ms, 0, "{at}");
        }
        // A landing that does not hurt does not roll, and is told at once
        let (fallen, player) = drop_and_roll(3.0, Some(0));
        assert_eq!(fall_damage(fallen), 0);
        assert_eq!(player.footwork.roll_ms, 0);
        assert_eq!(player.velocity.xz(), Vec2::ZERO);
        // Sneak never rolls: it hurts whole and does not throw the player forward
        for at in [-3, 0, 3] {
            let sneak = NetworkAction::SneakOrFlyDown;
            let (fallen, player) = drop_and_press(standing_player(), 10.0, Some(at), sneak);
            assert_eq!(fall_damage(fallen), 7, "{at}");
            assert_eq!(player.footwork.roll_ms, 0, "{at}");
            assert_eq!(player.velocity.xz(), Vec2::ZERO, "{at}");
        }
    }

    #[test]
    fn a_hard_landing_held_back_for_a_roll_hurts_when_the_player_jumps_or_sits() {
        let world = flat_world();
        let mut player = standing_player();
        player.position.y += 10.0;
        player.on_ground = false;
        while !player.on_ground {
            let outcome = simulate_player_movement(&mut player, &world, &frame(&[]));
            assert_eq!(outcome.fallen, None);
        }
        assert!(player.footwork.landing.is_some());
        let outcome =
            simulate_player_movement(&mut player, &world, &frame(&[NetworkAction::JumpOrFlyUp]));
        assert!(outcome.fallen.is_some_and(|fallen| fallen > 9.9));
        assert_eq!(player.footwork.landing, None);
    }

    /// A glider landing at 25 blocks/s, then let go for `seconds`, simulated by inputs of
    /// `delta_ms`. Returns the player.
    fn slide(delta_ms: u64, seconds: f32) -> Player {
        let world = flat_world();
        let mut player = about_to_land(Vec3::new(5.0, 0.0, -24.0));
        let input = PlayerFrameInput {
            delta_ms,
            inputs: [NetworkAction::MoveForward].into(),
            ..default()
        };
        for _ in 0..(seconds * 1000.0 / delta_ms as f32) as u32 {
            simulate_player_movement(&mut player, &world, &input);
        }
        player
    }

    #[test]
    fn momentum_is_deterministic_and_does_not_depend_much_on_the_frame_rate() {
        assert_eq!(
            slide(16, 1.5).movement_state(),
            slide(16, 1.5).movement_state()
        );
        let (fast, slow) = (slide(8, 1.2), slide(16, 1.2));
        assert!(
            fast.position.distance(slow.position) < 0.3,
            "{} {}",
            fast.position,
            slow.position
        );
        // The slide went far beyond a walk's
        assert!(-fast.position.z > 10.0, "{}", fast.position);
    }

    // The body: slide and long jump, mantle, wall-kick (`update_slide`, `start_mantle`,
    // `wall_kick`)

    const RUN: [NetworkAction; 2] = [NetworkAction::MoveForward, NetworkAction::Sprint];
    const RUN_AND_SLIDE: [NetworkAction; 3] = [
        NetworkAction::MoveForward,
        NetworkAction::Sprint,
        NetworkAction::SlideOrRoll,
    ];
    const RUN_AND_SNEAK: [NetworkAction; 3] = [
        NetworkAction::MoveForward,
        NetworkAction::Sprint,
        NetworkAction::SneakOrFlyDown,
    ];

    /// A player sprinting north on `world` for half a second, then pressing the slide key.
    fn slider(world: &ChunkMap) -> Player {
        let mut player = standing_player();
        player.position.z = 30.5;
        simulate(&mut player, world, &RUN, 30);
        assert!(player.is_sprinting);
        simulate(&mut player, world, &RUN_AND_SLIDE, 1);
        player
    }

    #[test]
    fn a_slide_starts_from_a_sprint_only() {
        let world = flat_world();
        let player = slider(&world);
        assert!(player.footwork.sliding && !player.is_sneaking);
        let speed = player.velocity.xz().length();
        let start = SPEED * SPRINT_SPEED_MULTIPLIER * SLIDE_START_BOOST;
        assert!((speed - start).abs() < 0.1, "{speed}");
        assert!(player.velocity.z < 0.0 && player.velocity.x.abs() < 1e-4);
        // Lower than a sneak, the eyes with it
        let feet = player.position.y - PLAYER_HEIGHT / 2.0;
        let sneaking = feet + PLAYER_HEIGHT * SNEAK_BODY_SCALE;
        assert!(player.eye_position().y < sneaking - 0.2);

        // Walking, or standing, the key does nothing
        for keys in [vec![NetworkAction::MoveForward], vec![]] {
            let mut player = standing_player();
            simulate(&mut player, &world, &keys, 30);
            let mut slide = keys.clone();
            slide.push(NetworkAction::SlideOrRoll);
            simulate(&mut player, &world, &slide, 5);
            assert!(!player.footwork.sliding && !player.is_sneaking, "{keys:?}");
            assert_eq!(player.velocity.xz(), Vec2::ZERO);
        }
        // Sneak pressed while sprinting only sneaks, nor does the key slide a sneaking player
        let mut player = standing_player();
        simulate(&mut player, &world, &RUN, 30);
        simulate(&mut player, &world, &RUN_AND_SNEAK, 5);
        assert!(!player.footwork.sliding && player.is_sneaking);
        assert_eq!(player.velocity.xz(), Vec2::ZERO);
        let mut both = RUN_AND_SNEAK.to_vec();
        both.push(NetworkAction::SlideOrRoll);
        simulate(&mut player, &world, &both, 5);
        assert!(!player.footwork.sliding && player.is_sneaking);
        // Nor in the air
        let mut player = standing_player();
        simulate(&mut player, &world, &RUN, 30);
        simulate(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 3);
        simulate(&mut player, &world, &RUN_AND_SLIDE, 1);
        assert!(!player.footwork.sliding);
    }

    #[test]
    fn a_slide_slows_down_to_a_walk_and_ends_there_or_when_its_key_is_let_go_or_on_a_sneak() {
        let world = flat_world();
        let mut player = slider(&world);
        let start = player.position;
        let mut frames = 0;
        while player.footwork.sliding {
            simulate(&mut player, &world, &RUN_AND_SLIDE, 1);
            frames += 1;
            assert!(frames < 200);
        }
        // About a second, 5 to 7 blocks, then a sprint again, the key still held
        assert!((45..75).contains(&frames), "{frames} frames");
        let slid = start.z - player.position.z;
        assert!((5.0..7.0).contains(&slid), "{slid}");
        assert!(player.velocity.xz().length() < SPEED);
        simulate(&mut player, &world, &RUN_AND_SLIDE, 1);
        assert_eq!(player.velocity.xz(), Vec2::ZERO);
        assert!(!player.footwork.sliding && player.is_sprinting && !player.is_sneaking);

        // Let go of the key, it runs on, the speed above a sprint bleeding
        let mut player = slider(&world);
        simulate(&mut player, &world, &RUN_AND_SLIDE, 10);
        simulate(&mut player, &world, &RUN, 1);
        assert!(!player.footwork.sliding && !player.is_sneaking);

        // A sneak ends it
        let mut player = slider(&world);
        simulate(&mut player, &world, &RUN_AND_SLIDE, 10);
        let mut sneak = RUN_AND_SLIDE.to_vec();
        sneak.push(NetworkAction::SneakOrFlyDown);
        simulate(&mut player, &world, &sneak, 1);
        assert!(!player.footwork.sliding && player.is_sneaking);
    }

    /// Loaded chunks with a slope of slabs going down north from z = 30, half a block a block,
    /// from y = 80, flat south of it: the top of the column `z` north of 30 is at
    /// `80 - (30 - z) / 2`.
    fn slope_down() -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-8, 32, -40), IVec3::new(8, 95, 40));
        for i in -10..60 {
            let z = 30 - i;
            let top = 80.0 - 0.5 * i.max(0) as f32;
            let full = top.floor() as i32;
            world.fill_box(
                IVec3::new(-8, 40, z),
                IVec3::new(8, full - 1, z),
                BlockId::Stone,
            );
            if top.fract() != 0.0 {
                world.fill_box(
                    IVec3::new(-8, full, z),
                    IVec3::new(8, full, z),
                    BlockId::HewnStoneSlab,
                );
            }
        }
        world
    }

    #[test]
    fn a_slide_speeds_up_downhill() {
        let flat = flat_world();
        let slope = slope_down();
        let mut on_flat = slider(&flat);
        let mut downhill = standing_player();
        downhill.position = Vec3::new(0.5, 80.0 + PLAYER_HEIGHT / 2.0 + 0.01, 34.5);
        simulate(&mut downhill, &slope, &RUN, 30);
        simulate(&mut downhill, &slope, &RUN_AND_SLIDE, 1);
        assert!(downhill.footwork.sliding);
        let start = downhill.velocity.xz().length();
        simulate(&mut on_flat, &flat, &RUN_AND_SLIDE, 30);
        simulate(&mut downhill, &slope, &RUN_AND_SLIDE, 30);
        let (flat_speed, slope_speed) = (
            on_flat.velocity.xz().length(),
            downhill.velocity.xz().length(),
        );
        assert!(flat_speed < start, "{flat_speed}");
        assert!(
            slope_speed > start + 1.0,
            "{start} -> {slope_speed}, on the flat {flat_speed}"
        );
        assert!(downhill.footwork.sliding);
        assert!(slope_speed <= SLIDE_TOP_SPEED);

        // Up it, the slide ends sooner than on the flat
        let mut uphill = standing_player();
        uphill.position = Vec3::new(0.5, 60.0 + PLAYER_HEIGHT / 2.0 + 0.01, -9.5);
        let backward = Transform::from_rotation(Quat::from_rotation_y(PI));
        let mut input = frame(&RUN);
        input.camera = backward;
        for _ in 0..30 {
            simulate_player_movement(&mut uphill, &slope, &input);
        }
        let mut slide = frame(&RUN_AND_SLIDE);
        slide.camera = backward;
        let mut frames = 0;
        simulate_player_movement(&mut uphill, &slope, &slide);
        while uphill.footwork.sliding {
            simulate_player_movement(&mut uphill, &slope, &slide);
            frames += 1;
        }
        assert!(frames < 30, "{frames} frames up the slope");
    }

    #[test]
    fn a_jump_out_of_a_slide_is_a_long_jump() {
        let world = flat_world();
        let mut player = slider(&world);
        simulate(&mut player, &world, &RUN_AND_SLIDE, 5);
        let before = player.velocity.xz().length();
        let jump = [
            NetworkAction::MoveForward,
            NetworkAction::SlideOrRoll,
            NetworkAction::JumpOrFlyUp,
        ];
        simulate(&mut player, &world, &jump, 1);
        let after = player.velocity.xz().length();
        assert!(player.velocity.y > 0.0 && !player.footwork.sliding);
        assert!((after / before - 1.1).abs() < 1e-3, "{before} -> {after}");
        // The speed is kept through the air
        while !player.on_ground {
            simulate(&mut player, &world, &[NetworkAction::MoveForward], 1);
        }
        assert!(player.velocity.xz().length() > before);

        // A sprint jump has no slide to lengthen
        let mut player = standing_player();
        simulate(&mut player, &world, &RUN, 30);
        simulate(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 1);
        assert_eq!(player.velocity.xz(), Vec2::ZERO);

        // Fast already, a long jump adds nothing past `LONG_JUMP_TOP_SPEED`
        let mut player = slider(&world);
        player.velocity = Vec3::new(0.0, 0.0, -20.0);
        simulate(&mut player, &world, &jump, 1);
        assert!((player.velocity.xz().length() - 20.0).abs() < 1e-4);
    }

    #[test]
    fn a_slide_goes_off_an_edge_but_a_sneak_at_the_edge_stays_even_from_a_sprint() {
        let world = cliff();
        let mut player = standing_player();
        player.position.z = 4.5;
        simulate(&mut player, &world, &RUN, 30);
        simulate(&mut player, &world, &RUN_AND_SLIDE, 60);
        assert!(
            feet(&player) < FLOOR_TOP - 0.5,
            "slid off: {}",
            player.position
        );

        // Sneak pressed in a sprint toward the edge stops at it
        let mut player = standing_player();
        player.position.z = 4.5;
        simulate(&mut player, &world, &RUN, 30);
        simulate(&mut player, &world, &RUN_AND_SNEAK, 60);
        assert!(!player.footwork.sliding && player.on_ground);
        assert!((feet(&player) - FLOOR_TOP).abs() < 0.01);

        // At the edge, sneak and the slide key do not slide off it
        let mut player = standing_player();
        simulate(
            &mut player,
            &world,
            &[NetworkAction::MoveForward, NetworkAction::SneakOrFlyDown],
            300,
        );
        let mut both = RUN_AND_SNEAK.to_vec();
        both.push(NetworkAction::SlideOrRoll);
        simulate(&mut player, &world, &both, 60);
        simulate(&mut player, &world, &[NetworkAction::SneakOrFlyDown], 2);
        simulate(&mut player, &world, &both, 60);
        assert!(!player.footwork.sliding && player.on_ground);
        assert!((feet(&player) - FLOOR_TOP).abs() < 0.01);
    }

    /// The flat world with a wall `height` blocks high north of z = -3, its top covered by a
    /// slab of stone 1 block above when `roofed`.
    fn ledge(height: i32, roofed: bool) -> ChunkMap {
        let mut world = flat_world();
        world.fill_box(
            IVec3::new(-5, 64, -10),
            IVec3::new(5, 63 + height, -3),
            BlockId::Stone,
        );
        if roofed {
            let roof = 64 + height + 1;
            world.fill_box(
                IVec3::new(-5, roof, -10),
                IVec3::new(5, roof, -2),
                BlockId::Stone,
            );
        }
        world
    }

    /// Runs north and jumps at the wall of `world`, for 2 seconds. Returns the player and
    /// whether it mantled on the way.
    fn run_and_jump_at(world: &ChunkMap) -> (Player, bool) {
        run_and_jump_as(standing_player(), world)
    }

    /// Runs `player` north and jumps it at the wall of `world`, as `run_and_jump_at`.
    fn run_and_jump_as(mut player: Player, world: &ChunkMap) -> (Player, bool) {
        let mut mantled = false;
        let keys = [
            NetworkAction::MoveForward,
            NetworkAction::Sprint,
            NetworkAction::JumpOrFlyUp,
        ];
        for _ in 0..120 {
            simulate(&mut player, world, &keys, 1);
            mantled |= player.footwork.mantle.is_some();
        }
        (player, mantled)
    }

    #[test]
    fn a_mantle_climbs_a_ledge_of_two_blocks_but_not_three() {
        // A jump climbs one block on its own
        let (player, mantled) = run_and_jump_at(&ledge(1, false));
        assert!(player.position.z < -3.0 && !mantled, "{}", player.position);
        let (player, mantled) = run_and_jump_at(&ledge(2, false));
        assert!(mantled && player.position.z < -3.0, "{}", player.position);
        let (player, mantled) = run_and_jump_at(&ledge(3, false));
        assert!(!mantled && player.position.z > -2.0, "{}", player.position);
        // Without room on the ledge, or a ceiling over the player, it does not
        let (player, mantled) = run_and_jump_at(&ledge(2, true));
        assert!(!mantled && player.position.z > -2.0, "{}", player.position);
    }

    /// A player in the air south of the wall of `world`, its feet half a block up, going north
    /// at `speed`.
    fn at_the_wall(speed: f32) -> Player {
        let mut player = standing_player();
        player.position.z = -1.5;
        player.position.y += 0.5;
        player.on_ground = false;
        player.velocity = Vec3::new(0.0, 0.0, -speed);
        player
    }

    #[test]
    fn a_mantle_takes_a_fifth_of_a_second_and_keeps_some_speed() {
        let world = ledge(1, false);
        let mut player = at_the_wall(12.0);
        let mut frames = 0;
        let mut started = false;
        for _ in 0..60 {
            simulate(&mut player, &world, &[], 1);
            if player.footwork.mantle.is_some() {
                started = true;
                frames += 1;
            } else if started {
                break;
            }
        }
        assert!(started);
        assert!((11..=13).contains(&frames), "{frames} frames");
        // On the ledge, on north at three quarters of the speed
        assert!(player.on_ground);
        assert!((feet(&player) - 65.0).abs() < 0.01, "{}", player.position);
        assert!(player.position.z < -2.0 - PLAYER_WIDTH / 2.0 + 1e-3);
        let speed = -player.velocity.z;
        assert!((speed - 12.0 * MANTLE_KEPT_SPEED).abs() < 0.1, "{speed}");
        let start = player.position;
        simulate(&mut player, &world, &[], 1);
        assert!(start.z - player.position.z > 8.0 * 0.016);

        // A ledge of two climbs as well, slow or fast
        let world = ledge(2, false);
        for speed in [2.0, 12.0] {
            let mut player = at_the_wall(speed);
            simulate(&mut player, &world, &[NetworkAction::MoveForward], 30);
            assert!((feet(&player) - 66.0).abs() < 0.01, "{}", player.position);
        }
    }

    #[test]
    fn a_mantle_does_not_climb_in_flight_on_the_wings_or_into_a_ceiling() {
        let world = ledge(2, true);
        let mut player = at_the_wall(5.0);
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 30);
        assert!(player.position.z > -2.0, "{}", player.position);
        // A ceiling over the player's head
        let mut world = ledge(2, false);
        world.fill_box(IVec3::new(-5, 67, -2), IVec3::new(5, 67, 2), BlockId::Stone);
        let mut player = at_the_wall(5.0);
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 30);
        assert!(player.position.z > -2.0, "{}", player.position);

        let world = ledge(2, false);
        let mut flying = at_the_wall(0.0);
        flying.game_mode = GameMode::Creative;
        flying.is_flying = true;
        simulate(&mut flying, &world, &[NetworkAction::MoveForward], 1);
        assert_eq!(flying.footwork.mantle, None);
        let mut gliding = glider(0);
        gliding.position = at_the_wall(0.0).position;
        gliding.is_gliding = true;
        gliding.velocity = Vec3::new(0.0, -1.0, -5.0);
        simulate(&mut gliding, &world, &[], 3);
        assert_eq!(gliding.footwork.mantle, None);
    }

    #[test]
    fn a_mantle_does_not_climb_into_a_portal() {
        // The wall of `portal_world` is 5 blocks high with a portal in it: a ledge of 2 next to
        // it, its top on the portal's side
        let mut world = portal_world();
        world.fill_box(
            IVec3::new(-3, 64, -3),
            IVec3::new(4, 65, -3),
            BlockId::Stone,
        );
        let mut player = at_the_wall(5.0);
        player.position.x = 0.5;
        player.position.z = -1.5;
        // Ledge right below the portal: the top of the step is at 66 and the portal opens at
        // 64 in the wall behind, so the climb would end inside the portal's cells
        let before = player.clone();
        simulate(&mut player, &world, &[NetworkAction::MoveForward], 30);
        let portals = world.portals();
        assert!(
            portals
                .crossed_by(before.position, player.position, player.passer())
                .is_none(),
            "{}",
            player.position
        );
    }

    /// A player in the air against a wall north of it, `kicks` wall-kicks made, falling.
    fn against_a_wall(kicks: u8) -> Player {
        let mut player = standing_player();
        player.position = Vec3::new(0.5, 70.0, -1.7 + PLAYER_WIDTH / 2.0);
        player.on_ground = false;
        player.velocity.y = -3.0;
        player.footwork.kicks = kicks;
        player
    }

    const PRESS: [NetworkAction; 2] = [NetworkAction::Glide, NetworkAction::JumpOrFlyUp];

    #[test]
    fn a_jump_pressed_against_a_wall_in_the_air_kicks_off_it_twice() {
        let world = ledge(12, false);
        for kicks in 0..WALL_KICKS {
            let mut player = against_a_wall(kicks);
            simulate(&mut player, &world, &PRESS, 1);
            assert_eq!(player.footwork.kicks, kicks + 1);
            // Up and away from the wall, south
            assert!(player.velocity.y > 8.0, "{}", player.velocity);
            assert!((player.velocity.z - WALL_KICK_AWAY).abs() < 1e-3);
            // Away even if the keys push to the wall
            let start = player.position;
            simulate(&mut player, &world, &[NetworkAction::MoveForward], 10);
            assert!(player.position.z - start.z > 1.0, "{}", player.position);
        }
        let mut player = against_a_wall(WALL_KICKS);
        simulate(&mut player, &world, &PRESS, 1);
        assert_eq!(player.footwork.kicks, WALL_KICKS);
        assert!(player.velocity.y < 0.0);
        // The ground gives them back
        simulate(&mut player, &world, &[], 120);
        assert!(player.on_ground);
        assert_eq!(player.footwork.kicks, 0);
        // Away from walls, a press does nothing in the air
        let mut player = against_a_wall(0);
        player.position.z += 1.0;
        simulate(&mut player, &world, &PRESS, 1);
        assert_eq!(player.footwork.kicks, 0);
    }

    #[test]
    fn a_wall_kick_comes_before_the_wings_but_not_before_a_jump() {
        let world = ledge(12, false);
        let mut player = against_a_wall(0);
        player.inventory.inner = glider(0).inventory.inner;
        simulate(&mut player, &world, &PRESS, 1);
        assert!(!player.is_gliding && player.footwork.kicks == 1);
        // A jump from the ground beside the wall is a jump
        let mut player = standing_player();
        player.position.z = against_a_wall(0).position.z;
        simulate(&mut player, &world, &PRESS, 1);
        assert_eq!(player.footwork.kicks, 0);
        assert!((player.velocity.y - JUMP_VELOCITY).abs() < 1.0);
        // Just off an edge, beside a wall, the coyote time takes the press
        let mut world = cliff();
        world.fill_box(
            IVec3::new(1, 64, -10),
            IVec3::new(1, 75, 10),
            BlockId::Stone,
        );
        let mut player = standing_player();
        player.position.x = 1.0 - PLAYER_WIDTH / 2.0 - 0.01;
        while player.on_ground {
            simulate(&mut player, &world, &[NetworkAction::MoveForward], 1);
        }
        simulate(&mut player, &world, &PRESS, 1);
        assert_eq!(player.footwork.kicks, 0);
        assert!(player.velocity.y > 0.0);
        // Held, the press of the jump does not kick in the next inputs
        simulate(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 5);
        assert_eq!(player.footwork.kicks, 0);
    }

    #[test]
    fn a_press_that_opens_the_wings_does_not_jump_on_the_landing() {
        let world = flat_world();
        for hold in [false, true] {
            let mut player = glider(0);
            player.position.y = FLOOR_TOP + PLAYER_HEIGHT / 2.0 + 0.6;
            player.velocity.y = -6.0;
            simulate(&mut player, &world, &PRESS, 1);
            assert!(player.is_gliding);
            let keys = if hold {
                vec![NetworkAction::JumpOrFlyUp]
            } else {
                vec![]
            };
            let mut frames = 0;
            while !player.on_ground {
                simulate(&mut player, &world, &keys, 1);
                frames += 1;
                assert!(frames < 30);
            }
            assert!(frames * 16 < JUMP_BUFFER_MS, "{frames} frames");
            for _ in 0..10 {
                simulate(&mut player, &world, &keys, 1);
                assert!(player.velocity.y <= 0.0, "held: {hold}");
            }
            // A new press jumps
            simulate(&mut player, &world, &[], 1);
            simulate(&mut player, &world, &PRESS, 1);
            assert!(player.velocity.y > 0.0, "held: {hold}");
        }
        // Without wings, the press is kept for the landing as before
        let mut player = standing_player();
        player.position.y += 0.6;
        player.on_ground = false;
        player.velocity.y = -6.0;
        simulate(&mut player, &world, &PRESS, 1);
        let mut jumped = false;
        for _ in 0..10 {
            simulate(&mut player, &world, &[], 1);
            jumped |= player.velocity.y > 0.0;
        }
        assert!(jumped);
    }

    /// Runs north, slides, long-jumps, mantles a ledge of two, runs off it to a high wall and
    /// kicks off it, by inputs of `delta_ms`: the movement state after each input. From the
    /// input `handover` on, a player rebuilt from the movement state goes on in its place, as a
    /// client resumes from the server's state.
    fn the_body_moves(delta_ms: u64, handover: Option<usize>) -> Vec<MovementState> {
        let mut world = ledge(2, false);
        world.fill_box(
            IVec3::new(-5, 64, -16),
            IVec3::new(5, 80, -16),
            BlockId::Stone,
        );
        let mut player = standing_player();
        player.position.z = 9.5;
        let leap = [
            NetworkAction::MoveForward,
            NetworkAction::Sprint,
            NetworkAction::JumpOrFlyUp,
        ];
        let script: [(u64, &[NetworkAction]); 9] = [
            (300, &RUN),
            (250, &RUN_AND_SLIDE),
            (
                16,
                &[NetworkAction::MoveForward, NetworkAction::JumpOrFlyUp],
            ),
            (1500, &leap),
            (2200, &RUN),
            (16, &PRESS),
            (160, &[NetworkAction::JumpOrFlyUp]),
            (16, &PRESS),
            (1000, &[]),
        ];
        let mut states = Vec::new();
        for (ms, keys) in script {
            let mut input = frame(keys);
            input.delta_ms = delta_ms;
            for _ in 0..ms.div_ceil(delta_ms) {
                if handover == Some(states.len()) {
                    let mut copy = standing_player();
                    copy.set_movement_state(player.movement_state());
                    player = copy;
                }
                simulate_player_movement(&mut player, &world, &input);
                states.push(player.movement_state());
            }
        }
        states
    }

    #[test]
    fn the_moves_of_the_body_are_deterministic_and_resume_from_the_movement_state() {
        let states = the_body_moves(16, None);
        assert_eq!(states, the_body_moves(16, None));
        let first = |during: fn(&MovementState) -> bool| {
            states
                .iter()
                .position(during)
                .expect("the moves did not all happen")
        };
        let sliding = first(|state| state.footwork.sliding);
        let mantling = first(|state| state.footwork.mantle.is_some());
        let kicking = first(|state| state.footwork.kick_ms > 0);
        // Handed over in the slide, in the mantle, just after the kick: the same moves
        for handover in [sliding + 3, mantling + 2, kicking + 1] {
            assert_eq!(states, the_body_moves(16, Some(handover)), "{handover}");
        }
        // Up on the ledge, then down to the high wall, and away from it
        let climbed = states[mantling..]
            .iter()
            .position(|state| state.footwork.mantle.is_none())
            .unwrap();
        let mantled = &states[mantling + climbed];
        assert!((mantled.position.y - PLAYER_HEIGHT / 2.0 - 66.0).abs() < 0.01);
        assert!(states[kicking].velocity.z > 0.0);
        let (fast, slow) = (the_body_moves(8, None), the_body_moves(16, None));
        let (fast, slow) = (fast.last().unwrap(), slow.last().unwrap());
        assert!(
            fast.position.distance(slow.position) < 1.0,
            "{} {}",
            fast.position,
            slow.position
        );
    }

    /// Open sky from y = 64 up, 32 blocks wide and 176 long toward -Z, for long glides.
    fn sky() -> ChunkMap {
        ChunkMap::with_loaded_region(IVec3::new(-16, 64, -160), IVec3::new(15, 127, 15))
    }

    /// A glider of `glider` gliding at `velocity`.
    fn gliding_at(position: Vec3, velocity: Vec3) -> Player {
        let mut player = glider(0);
        player.position = position;
        player.velocity = velocity;
        player.is_gliding = true;
        player
    }

    #[test]
    fn a_glider_flaps_three_times_and_gets_them_back_on_the_ground() {
        let world = flat_world();
        let mut player = gliding_at(Vec3::new(0.5, 85.0, 0.5), Vec3::new(0.0, -3.0, -5.0));
        for flaps in 1..=FLAPS + 1 {
            let before = player.velocity.y;
            simulate(&mut player, &world, &PRESS, 1);
            assert_eq!(player.footwork.flaps, flaps.min(FLAPS));
            let lifted = player.velocity.y - before;
            if flaps <= FLAPS {
                assert!(lifted > FLAP_UP - 1.0, "{flaps}: {lifted}");
            } else {
                assert!(lifted < 1.0, "no flap left: {lifted}");
            }
            // Held, the press does not flap again
            simulate(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 10);
            assert_eq!(player.footwork.flaps, flaps.min(FLAPS));
        }
        // Landing gives them back
        player.position = Vec3::new(0.5, FLOOR_TOP + PLAYER_HEIGHT / 2.0 + 0.5, 0.5);
        player.velocity = Vec3::new(0.0, -4.0, -3.0);
        simulate(&mut player, &world, &[], 20);
        assert!(player.on_ground && !player.is_gliding);
        assert_eq!(player.footwork.flaps, 0);
        // A press while falling without wings neither flaps nor counts
        let mut faller = standing_player();
        faller.on_ground = false;
        faller.position.y = 80.0;
        simulate(&mut faller, &world, &PRESS, 1);
        assert_eq!(faller.footwork.flaps, 0);
    }

    #[test]
    fn a_flap_lifts_a_glider_up_and_forward() {
        let world = sky();
        let glide = |flap: bool| {
            let mut player = gliding_at(Vec3::new(0.5, 100.0, 0.5), Vec3::new(0.0, -3.0, -25.0));
            let level = looking(0.0, &[]);
            for _ in 0..30 {
                simulate_player_movement(&mut player, &world, &level);
            }
            let first = if flap {
                looking(0.0, &PRESS)
            } else {
                level.clone()
            };
            simulate_player_movement(&mut player, &world, &first);
            for _ in 0..120 {
                simulate_player_movement(&mut player, &world, &level);
            }
            assert!(player.is_gliding);
            player.position
        };
        let (flapped, glided) = (glide(true), glide(false));
        let gained = flapped.y - glided.y;
        assert!((2.0..6.0).contains(&gained), "{gained}");
        assert!(flapped.z < glided.z, "{flapped} {glided}");
    }

    /// A lake of lava, its top at y = 64, 80 blocks wide and 112 long toward -Z, in stone.
    fn lava_lake() -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-48, 48, -112), IVec3::new(47, 127, 15));
        world.fill_box(
            IVec3::new(-48, 60, -112),
            IVec3::new(47, 63, 15),
            BlockId::Stone,
        );
        world.fill_box(
            IVec3::new(-40, 63, -104),
            IVec3::new(39, 63, 8),
            BlockId::Lava,
        );
        world
    }

    #[test]
    fn a_thermal_lifts_a_glider_and_gives_its_flaps_back() {
        let ride = |world: &ChunkMap| {
            let mut player = gliding_at(Vec3::new(0.5, 76.0, 0.5), Vec3::new(0.0, -3.0, -6.0));
            player.footwork.flaps = FLAPS;
            let level = looking(0.0, &[]);
            let mut flaps = Vec::new();
            for _ in 0..150 {
                simulate_player_movement(&mut player, world, &level);
                flaps.push(player.footwork.flaps);
            }
            (player, flaps)
        };
        let (risen, flaps) = ride(&lava_lake());
        assert!(risen.position.y > 80.0, "{}", risen.position);
        assert!(risen.velocity.y > 3.0, "{}", risen.velocity);
        // A flap back each 800 ms: after 50 inputs of 16 ms, then 100, then 150
        assert_eq!((flaps[48], flaps[49]), (FLAPS, FLAPS - 1));
        assert_eq!((flaps[98], flaps[99]), (FLAPS - 1, FLAPS - 2));
        assert_eq!(flaps[149], 0);
        // Over stone, the same glide sinks and gets nothing back
        let mut stone = lava_lake();
        stone.fill_box(
            IVec3::new(-40, 63, -104),
            IVec3::new(39, 63, 8),
            BlockId::Stone,
        );
        let (sunk, flaps) = ride(&stone);
        assert!(sunk.position.y < 76.0 && sunk.velocity.y < 0.0);
        assert_eq!(flaps[149], FLAPS);
    }

    #[test]
    fn a_thermal_lifts_less_the_higher_the_glider() {
        let world = lava_lake();
        let lift = |y: f32| {
            let mut player = gliding_at(Vec3::new(0.5, y, 0.5), Vec3::new(0.0, -3.0, -6.0));
            rise_in_thermal(&mut player, &world, 0.0, 0.1, 100);
            player.velocity.y + 3.0
        };
        let (low, mid, high, out) = (lift(76.0), lift(88.0), lift(94.0), lift(100.0));
        assert!((low - THERMAL_LIFT * 0.1).abs() < 1e-4, "{low}");
        assert!(low > mid && mid > high && high > 0.0, "{low} {mid} {high}");
        assert_eq!(out, 0.0);
    }

    #[test]
    fn walkers_and_fallers_feel_no_thermal() {
        let mut stone = lava_lake();
        stone.fill_box(
            IVec3::new(-40, 63, -104),
            IVec3::new(39, 63, 8),
            BlockId::Stone,
        );
        let fall = |world: &ChunkMap| {
            let mut player = standing_player();
            player.inventory.inner = glider(0).inventory.inner;
            player.on_ground = false;
            player.position.y = 80.0;
            let mut states = Vec::new();
            for _ in 0..40 {
                simulate(&mut player, world, &RUN, 1);
                states.push(player.movement_state());
            }
            states
        };
        assert_eq!(fall(&lava_lake()), fall(&stone));
    }

    #[test]
    fn an_ember_dive_bursts_forward_once_when_pulled_out_and_is_capped() {
        let steep = Quat::from_rotation_x(-70f32.to_radians()) * Vec3::NEG_Z;
        let half = Quat::from_rotation_x(-45f32.to_radians()) * Vec3::NEG_Z;
        let level = Vec3::NEG_Z;
        let dive = |player: &mut Player, inputs: u32| {
            for _ in 0..inputs {
                ember_dive(player, steep, 16);
            }
        };
        let mut player = gliding_at(Vec3::ZERO, Vec3::new(0.0, -20.0, -10.0));
        // Too short a dive gives nothing
        dive(&mut player, 20);
        ember_dive(&mut player, level, 16);
        assert_eq!(player.velocity, Vec3::new(0.0, -20.0, -10.0));
        assert_eq!(player.footwork.burst_ms, 0);
        // A dive held between 30° and 60° holds, then bursts once on the pull-out
        dive(&mut player, 20);
        ember_dive(&mut player, half, 16);
        dive(&mut player, 20);
        assert_eq!(player.footwork.dive_ms, 640);
        let speed = player.velocity.length();
        ember_dive(&mut player, level, 16);
        assert!((player.velocity.z + 10.0 + speed * DIVE_BONUS).abs() < 1e-4);
        assert_eq!(player.velocity.y, -20.0);
        assert_eq!(player.footwork.burst_ms, DIVE_BURST_MS);
        let burst = player.velocity;
        ember_dive(&mut player, level, 16);
        assert_eq!(player.velocity, burst, "once");
        // However fast the dive, the burst gives at most `DIVE_MAX_GAIN`
        let mut fast = gliding_at(Vec3::ZERO, Vec3::new(0.0, -70.0, -10.0));
        dive(&mut fast, 40);
        ember_dive(&mut fast, level, 16);
        assert!((fast.velocity.z + 10.0 + DIVE_MAX_GAIN).abs() < 1e-4);
    }

    /// Opens the wings high over a lake of lava, flaps, rides the thermal, dives and pulls out,
    /// by inputs of `delta_ms`: the movement state after each input. From the input
    /// `handover` on, a player rebuilt from the movement state goes on in its place.
    fn the_wings_fly(delta_ms: u64, handover: Option<usize>) -> Vec<MovementState> {
        let world = lava_lake();
        let mut player = glider(0);
        player.position = Vec3::new(0.5, 92.0, 0.5);
        let script: [(u64, f32, &[NetworkAction]); 9] = [
            (16, 0.0, &PRESS),
            (300, 0.0, &[]),
            (16, 0.0, &PRESS),
            (400, 0.0, &[]),
            (16, 0.0, &PRESS),
            (1600, 0.0, &[]),
            (800, -75.0, &[]),
            (300, -10.0, &[]),
            (1000, -20.0, &[]),
        ];
        let mut states = Vec::new();
        for (ms, degrees, keys) in script {
            let mut input = looking(degrees, keys);
            input.delta_ms = delta_ms;
            for _ in 0..ms.div_ceil(delta_ms) {
                if handover == Some(states.len()) {
                    let mut copy = glider(0);
                    copy.set_movement_state(player.movement_state());
                    player = copy;
                }
                simulate_player_movement(&mut player, &world, &input);
                states.push(player.movement_state());
            }
        }
        states
    }

    #[test]
    fn the_wings_are_deterministic_and_resume_from_the_movement_state() {
        let states = the_wings_fly(16, None);
        assert_eq!(states, the_wings_fly(16, None));
        let first = |during: &dyn Fn(&MovementState) -> bool| {
            states
                .iter()
                .position(during)
                .expect("the moves did not all happen")
        };
        let flapped = first(&|state| state.footwork.flaps == 1);
        let twice = first(&|state| state.footwork.flaps == 2);
        let recharging = first(&|state| state.footwork.thermal_ms > 0);
        let diving = first(&|state| state.footwork.dive_ms > 0);
        let burst = first(&|state| state.footwork.burst_ms > 0);
        // Flapping over the lava, the thermal counts at once
        assert_eq!(flapped, recharging);
        assert!(twice < diving && diving < burst);
        // The thermal gave a flap back before the dive
        assert!(states[twice..diving]
            .iter()
            .any(|state| state.footwork.flaps == 1));
        for handover in [flapped + 1, recharging + 3, diving + 5, burst + 1] {
            assert_eq!(states, the_wings_fly(16, Some(handover)), "{handover}");
        }
    }

    // Momentum under the gravity crystals: the same moves, in the frame of each gravity

    #[test]
    fn under_every_gravity_a_landing_keeps_its_speed_and_the_ground_bleeds_it_in_the_frame() {
        for gravity in Gravity::ALL {
            let world = turned_world(gravity, |cell| if cell.y < 0 { stone() } else { None });
            let mut player = turned_player(gravity, Vec3::new(0.5, ON_THE_FLOOR + 0.2, 0.5));
            player.on_ground = false;
            player.velocity = gravity.to_world(Vec3::new(0.0, -1.0, -15.0));
            while !player.on_ground {
                simulate_turned(&mut player, &world, &[], 1);
            }
            let velocity = gravity.to_local(player.velocity);
            assert!(velocity.z < -14.0, "{gravity:?}: {velocity}");
            assert!(velocity.x.abs() < 1e-4, "{gravity:?}: {velocity}");
            // On the floor of the frame, back to a stop within a second and a half
            simulate_turned(&mut player, &world, &[], 90);
            let at = local(&player);
            assert_eq!(
                gravity.to_local(player.velocity).xz(),
                Vec2::ZERO,
                "{gravity:?}"
            );
            assert!((at.y - ON_THE_FLOOR).abs() < 1e-4, "{gravity:?}: {at}");
            assert!(at.z < -8.0, "{gravity:?}: {at}");
        }
    }

    #[test]
    fn under_every_gravity_a_roll_runs_on_where_the_player_looks_in_its_frame() {
        for gravity in Gravity::ALL {
            let world = turned_world(gravity, |cell| if cell.y < 0 { stone() } else { None });
            let mut player = turned_player(gravity, Vec3::new(0.5, 10.0, 0.5));
            player.on_ground = false;
            let mut fallen = None;
            for _ in 0..200 {
                let actions: &[NetworkAction] = if player.on_ground {
                    &[NetworkAction::SlideOrRoll]
                } else {
                    &[]
                };
                let outcome = move_in_frame(&mut player, &world, &turned_frame(gravity, actions));
                fallen = fallen.or(outcome.fallen);
                if fallen.is_some() {
                    break;
                }
            }
            let fallen = fallen.expect("landed");
            assert!(
                (3..=4).contains(&fall_damage(fallen)),
                "{gravity:?}: {fallen}"
            );
            assert!(player.footwork.roll_ms > 0, "{gravity:?}");
            // Forward in the frame is local -Z, where the camera looks
            let velocity = gravity.to_local(player.velocity);
            assert!(
                velocity.z < -SPEED * SPRINT_SPEED_MULTIPLIER && velocity.x.abs() < 1e-4,
                "{gravity:?}: {velocity}"
            );
        }
    }

    #[test]
    fn under_every_gravity_a_sprint_slides_and_a_jump_out_of_it_is_long() {
        for gravity in Gravity::ALL {
            let world = turned_world(gravity, |cell| if cell.y < 0 { stone() } else { None });
            let mut player = turned_player(gravity, Vec3::new(0.5, ON_THE_FLOOR, 10.5));
            simulate_turned(&mut player, &world, &RUN, 30);
            simulate_turned(&mut player, &world, &RUN_AND_SLIDE, 1);
            assert!(player.footwork.sliding, "{gravity:?}");
            let velocity = gravity.to_local(player.velocity);
            assert!(
                -velocity.z > SPEED * SPRINT_SPEED_MULTIPLIER && velocity.x.abs() < 1e-4,
                "{gravity:?}: {velocity}"
            );
            let mut jump = RUN_AND_SLIDE.to_vec();
            jump.push(NetworkAction::JumpOrFlyUp);
            simulate_turned(&mut player, &world, &jump, 1);
            let velocity = gravity.to_local(player.velocity);
            assert!(
                !player.on_ground && velocity.y > 0.0,
                "{gravity:?}: {velocity}"
            );
            assert!(
                -velocity.z > SPEED * SPRINT_SPEED_MULTIPLIER * 1.1,
                "{gravity:?}"
            );
            assert!((local(&player).x - 0.5).abs() < 1e-4, "{gravity:?}");
        }
    }

    #[test]
    fn under_every_gravity_a_mantle_climbs_a_ledge_of_two_blocks_of_the_frame() {
        for gravity in Gravity::ALL {
            // A ledge two blocks high from local z = -3 on
            let world = turned_world(gravity, |cell| {
                if cell.y < 0 || cell.z <= -3 && cell.y <= 1 {
                    stone()
                } else {
                    None
                }
            });
            let mut player = turned_player(gravity, Vec3::new(0.5, ON_THE_FLOOR + 0.5, -1.5));
            player.on_ground = false;
            player.velocity = gravity.to_world(Vec3::new(0.0, 0.0, -5.0));
            let mut mantled = false;
            for _ in 0..30 {
                simulate_turned(&mut player, &world, &[NetworkAction::MoveForward], 1);
                mantled |= player.footwork.mantle.is_some();
            }
            let at = local(&player);
            assert!(mantled && player.on_ground, "{gravity:?}: {at}");
            assert!(
                (at.y - 2.0 - ON_THE_FLOOR).abs() < 0.01,
                "{gravity:?}: {at}"
            );
            assert!(at.z < -2.0 - PLAYER_WIDTH / 2.0 + 1e-3, "{gravity:?}: {at}");
            assert!((at.x - 0.5).abs() < 1e-4, "{gravity:?}: {at}");
        }
    }

    #[test]
    fn under_every_gravity_a_jump_pressed_against_a_wall_of_the_frame_kicks_off_it() {
        for gravity in Gravity::ALL {
            // A wall from local z = -3 on, taller than the scene
            let world = turned_world(gravity, |cell| {
                if cell.y < 0 || cell.z <= -3 {
                    stone()
                } else {
                    None
                }
            });
            let mut player = turned_player(gravity, Vec3::new(0.5, 6.0, -1.7 + PLAYER_WIDTH / 2.0));
            player.on_ground = false;
            player.velocity = gravity.to_world(Vec3::NEG_Y * 3.0);
            simulate_turned(&mut player, &world, &PRESS, 1);
            assert_eq!(player.footwork.kicks, 1, "{gravity:?}");
            // Up the frame and away from the wall, toward local +Z
            let velocity = gravity.to_local(player.velocity);
            assert!(velocity.y > 8.0, "{gravity:?}: {velocity}");
            assert!(
                (velocity.z - WALL_KICK_AWAY).abs() < 1e-3,
                "{gravity:?}: {velocity}"
            );
        }
    }

    #[test]
    fn under_a_turned_gravity_the_wings_fold_and_a_press_neither_opens_them_nor_flaps() {
        for gravity in Gravity::ALL.into_iter().filter(|g| *g != Gravity::Down) {
            let world = turned_world(gravity, |_| None);
            let mut player = glider(0);
            player.gravity = gravity;
            player.position = gravity.to_world(Vec3::new(0.5, 6.0, 0.5));
            // Open when its gravity turned: they fold at once
            player.is_gliding = true;
            simulate_turned(&mut player, &world, &[], 1);
            assert!(!player.is_gliding, "{gravity:?}");
            simulate_turned(&mut player, &world, &PRESS, 1);
            assert!(!player.is_gliding, "{gravity:?}");
            assert_eq!(player.footwork.flaps, 0, "{gravity:?}");
            assert_eq!(player.footwork.dive_ms, 0, "{gravity:?}");
            // It falls along its gravity
            assert!(gravity.to_local(player.velocity).y < 0.0, "{gravity:?}");
        }
    }

    /// The centres of a player under `gravity`, in its frame, that hooks the ceiling of the frame
    /// 6 blocks above it and 4 to its side, and hangs on for a second and a half.
    fn swing_under(gravity: Gravity) -> Vec<Vec3> {
        let world = turned_world(gravity, |cell| {
            if cell.y < -4 || cell.y == 10 {
                stone()
            } else {
                None
            }
        });
        let mut player = turned_player(gravity, Vec3::new(0.5, 4.0, 0.5));
        player.on_ground = false;
        let grapple = ItemId::ChainGrapple;
        player.inventory.inner.insert(
            crate::players::accessories::ACTIVE_SLOT,
            ItemStack {
                item_id: grapple,
                item_type: grapple.get_default_type(),
                nb: 1,
            },
        );
        let hook = gravity.to_world(Vec3::new(4.5, 10.0, 0.5));
        // A press throws the hook, which holds on its own
        let mut press = frame(&[NetworkAction::UseAccessory]);
        press.camera = Transform::default().looking_to(hook - player.eye_position(), gravity.up());
        let hang = PlayerFrameInput {
            inputs: Default::default(),
            ..press.clone()
        };
        let mut path = Vec::new();
        for i in 0..90 {
            move_in_frame(&mut player, &world, if i == 0 { &press } else { &hang });
            let rope = player.footwork.rope.expect("hooked");
            // The anchor of the chain stays in the world
            assert!(rope.anchor.distance(hook) < 1e-3, "{gravity:?}: {rope:?}");
            path.push(local(&player));
        }
        path
    }

    #[test]
    fn under_every_gravity_the_chain_swings_the_player_under_its_hook_along_its_down() {
        let down = swing_under(Gravity::Down);
        let anchor = Vec3::new(4.5, 10.0, 0.5);
        let length = anchor.distance(Vec3::new(0.5, 4.0, 0.5));
        // It swings toward under the hook and beyond, within the chain
        assert!(down.iter().any(|at| at.x > 4.5), "{down:?}");
        assert!(down
            .iter()
            .all(|at| at.distance(anchor) < length + 0.05 && at.y < anchor.y));
        for gravity in Gravity::ALL {
            let path = swing_under(gravity);
            for (at, expected) in path.iter().zip(&down) {
                assert!(
                    at.distance(*expected) < 1e-3,
                    "{gravity:?}: {at} {expected}"
                );
            }
        }
    }

    /// A stone floor from y = 60 to 62 under a layer of bounce caps at y = 63, its top at
    /// `FLOOR_TOP`, over x and z in -40..=40, loaded up to y = 143.
    fn mushroom_world() -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-40, 48, -40), IVec3::new(40, 143, 40));
        world.fill_box(
            IVec3::new(-40, 60, -40),
            IVec3::new(40, 62, 40),
            BlockId::Stone,
        );
        world.fill_box(
            IVec3::new(-40, 63, -40),
            IVec3::new(40, 63, 40),
            BlockId::BounceMushroomCap,
        );
        world
    }

    /// Drops `player` onto the caps with `actions` held, and follows it until it falls again or
    /// a second and a half passed: the highest its feet rose above the caps after the landing,
    /// and what each input said it fell.
    fn bounce_off(
        mut player: Player,
        world: &ChunkMap,
        actions: &[NetworkAction],
    ) -> (f32, Vec<f32>, Player) {
        let input = frame(actions);
        let mut fallen = Vec::new();
        let mut landed = false;
        let mut peak: f32 = 0.0;
        for _ in 0..1000 {
            let was_rising = player.velocity.y > 0.0;
            let outcome = simulate_player_movement(&mut player, world, &input);
            fallen.extend(outcome.fallen);
            landed |= outcome.fallen.is_some();
            if landed {
                peak = peak.max(feet(&player) - FLOOR_TOP);
                if was_rising && player.velocity.y <= 0.0 || player.on_ground {
                    break;
                }
            }
        }
        assert!(landed, "never landed");
        (peak, fallen, player)
    }

    /// A player falling onto the caps from `height` blocks above them.
    fn dropped_from(height: f32) -> Player {
        let mut player = standing_player();
        player.on_ground = false;
        player.position.y += height;
        player
    }

    #[test]
    fn a_landing_on_a_bounce_cap_throws_about_14_blocks_up_higher_from_higher_capped() {
        let world = mushroom_world();
        let peak = |height| bounce_off(dropped_from(height), &world, &[]).0;
        // A jump's worth of fall, then a long one, then one past the cap
        let from_a_jump = peak(1.25);
        let expected = BOUNCE_HEIGHT + 1.25 * BOUNCE_GAIN;
        assert!((from_a_jump - expected).abs() < 0.3, "{from_a_jump}");
        let from_ten = peak(10.0);
        assert!((from_ten - 19.0).abs() < 0.4, "{from_ten}");
        assert!(from_ten > from_a_jump);
        let from_sixty = peak(60.0);
        assert!((from_sixty - BOUNCE_MAX_HEIGHT).abs() < 0.4, "{from_sixty}");
        // A jump on a cap bounces too
        let mut jumper = standing_player();
        simulate(&mut jumper, &world, &[], 2);
        assert!(jumper.on_ground, "standing on a cap bounces nothing");
        let (peak, ..) = bounce_off(jumper, &world, &[NetworkAction::JumpOrFlyUp]);
        assert!(peak > BOUNCE_HEIGHT, "{peak}");
    }

    #[test]
    fn a_bounce_takes_the_fall_and_keeps_the_momentum() {
        let world = mushroom_world();
        let mut player = dropped_from(40.0);
        player.velocity.x = 9.0;
        let (_, fallen, player) = bounce_off(player, &world, &[]);
        assert!(
            fallen.iter().all(|blocks| fall_damage(*blocks) == 0),
            "{fallen:?}"
        );
        assert!(
            (player.velocity.x - 9.0).abs() < 1e-3,
            "{}",
            player.velocity
        );
        assert!(player.footwork.bounce_ms > 0 || player.velocity.y <= 0.0);
    }

    #[test]
    fn sneaking_lands_on_a_bounce_cap_without_bouncing_or_hurting() {
        let world = mushroom_world();
        let (peak, fallen, player) =
            bounce_off(dropped_from(40.0), &world, &[NetworkAction::SneakOrFlyDown]);
        assert!(player.on_ground);
        assert!(peak < 0.1, "{peak}");
        assert_eq!(fallen, vec![0.0]);
        assert_eq!(player.footwork.bounce_ms, 0);
    }

    #[test]
    fn a_glider_bounces_off_a_cap_with_its_wings_open() {
        let world = mushroom_world();
        let mut player = glider(0);
        player.position.y = FLOOR_TOP + 6.0;
        simulate_player_movement(&mut player, &world, &frame(&[NetworkAction::Glide]));
        assert!(player.is_gliding);
        let input = looking(-60.0, &[]);
        let mut bounced = false;
        for _ in 0..200 {
            let outcome = simulate_player_movement(&mut player, &world, &input);
            if let Some(fallen) = outcome.fallen {
                assert_eq!(fallen, 0.0);
                bounced = true;
                break;
            }
        }
        assert!(bounced, "never touched the caps");
        assert!(player.is_gliding && !player.on_ground);
        assert!(player.velocity.y > 20.0, "{}", player.velocity);
    }

    #[test]
    fn under_every_gravity_a_bounce_throws_along_the_up_of_the_player() {
        let cap = || {
            Some(BlockData::new(
                BlockId::BounceMushroomCap,
                BlockDirection::Front,
            ))
        };
        let mut peaks = Vec::new();
        for gravity in Gravity::ALL {
            // Caps under local y = 0, the player falling onto them from 3 blocks up
            let world = turned_world(gravity, |cell| (cell.y == -1).then(cap).flatten());
            let mut player = turned_player(gravity, Vec3::new(0.5, 3.9, 0.5));
            player.on_ground = false;
            let input = turned_frame(gravity, &[]);
            let mut landed = false;
            let mut peak: f32 = 0.0;
            for _ in 0..300 {
                let fallen = move_in_frame(&mut player, &world, &input).fallen;
                if let Some(fallen) = fallen {
                    assert_eq!(fallen, 0.0, "{gravity:?}");
                    landed = true;
                }
                if landed {
                    peak = peak.max(local(&player).y - 0.9);
                }
            }
            assert!(landed, "{gravity:?}");
            // Thrown up its own up, past the 12 blocks of the scene
            assert!(peak > 10.0, "{gravity:?}: {peak}");
            peaks.push(peak);
        }
        assert!(
            peaks
                .windows(2)
                .all(|pair| (pair[0] - pair[1]).abs() < 1e-3),
            "{peaks:?}"
        );
    }

    /// A player gliding at `velocity` from `position` on the wings `kind`.
    fn gliding_on(kind: WingKind, position: Vec3, velocity: Vec3) -> Player {
        let mut player = gliding_at(position, velocity);
        player.inventory.inner.get_mut(&BACK_SLOT).unwrap().item_id = kind.item();
        player
    }

    /// Glides `player` on `world` looking `degrees` above the horizon with `actions` held, for
    /// `frames` inputs.
    fn glide_on_for(
        player: &mut Player,
        world: &ChunkMap,
        degrees: f32,
        actions: &[NetworkAction],
        frames: u32,
    ) {
        let input = looking(degrees, actions);
        for _ in 0..frames {
            simulate_player_movement(player, world, &input);
        }
    }

    #[test]
    fn the_veil_wings_sink_slower_and_go_slower_than_the_ember_wings() {
        let world = sky();
        let start = Vec3::new(0.5, 120.0, 0.5);
        let mut ember = gliding_on(WingKind::Ember, start, Vec3::new(0.0, -3.0, -10.0));
        let mut veil = gliding_on(WingKind::Veil, start, Vec3::new(0.0, -3.0, -10.0));
        // Four seconds level, toward -Z
        glide_on_for(&mut ember, &world, 0.0, &[], 250);
        glide_on_for(&mut veil, &world, 0.0, &[], 250);
        assert!(ember.is_gliding && veil.is_gliding);
        assert!(
            veil.velocity.y > ember.velocity.y + 1.0,
            "{} against {}",
            veil.velocity,
            ember.velocity
        );
        assert!(
            veil.velocity.y < 0.0 && veil.velocity.y > -2.0,
            "{}",
            veil.velocity
        );
        let (ember_speed, veil_speed) = (ember.velocity.xz().length(), veil.velocity.xz().length());
        assert!(ember_speed > 20.0, "{ember_speed}");
        assert!(
            veil_speed > 6.0 && veil_speed <= VEIL_GLIDE.top_speed,
            "{veil_speed}"
        );
        // Looking straight down: the Ember Wings dive, the Veil Wings sink no faster than 6
        let mut ember = gliding_on(WingKind::Ember, start, Vec3::NEG_Y);
        let mut veil = gliding_on(WingKind::Veil, start, Vec3::NEG_Y);
        glide_on_for(&mut ember, &world, -89.0, &[], 60);
        glide_on_for(&mut veil, &world, -89.0, &[], 60);
        assert!(ember.velocity.y < -15.0, "{}", ember.velocity);
        assert!(
            (veil.velocity.y + VEIL_GLIDE.max_sink).abs() < 1e-3,
            "{}",
            veil.velocity
        );
        // The Storm Wings glide as the Ember Wings
        let mut storm = gliding_on(WingKind::Storm, start, Vec3::new(0.0, -3.0, -10.0));
        let mut ember = gliding_on(WingKind::Ember, start, Vec3::new(0.0, -3.0, -10.0));
        glide_on_for(&mut storm, &world, 0.0, &[], 120);
        glide_on_for(&mut ember, &world, 0.0, &[], 120);
        assert_eq!(storm.movement_state(), ember.movement_state());
    }

    #[test]
    fn a_thunderstorm_charges_the_storm_wings_whose_dash_spends_the_whole_charge() {
        let world = sky();
        let start = Vec3::new(0.5, 120.0, 0.5);
        let mut player = gliding_on(WingKind::Storm, start, Vec3::new(0.0, -2.0, -20.0));
        let sneak = [NetworkAction::SneakOrFlyDown];
        // Out of a storm, no charge, no dash
        glide_on_for(&mut player, &world, 0.0, &[], 60);
        assert_eq!(player.footwork.storm_charge_ms, 0);
        glide_on_for(&mut player, &world, 0.0, &sneak, 1);
        assert_eq!(player.footwork.dash_ms, 0);
        // In one, full in eight seconds, and a half charge does not dash
        player.in_storm = true;
        glide_on_for(&mut player, &world, 0.0, &[], 250);
        assert_eq!(player.footwork.storm_charge_ms, 4000);
        glide_on_for(&mut player, &world, 0.0, &sneak, 1);
        assert_eq!(player.footwork.dash_ms, 0);
        player.footwork.storm_charge_ms = STORM_CHARGE_MS - 16;
        glide_on_for(&mut player, &world, 0.0, &[], 1);
        assert_eq!(player.footwork.storm_charge_ms, STORM_CHARGE_MS);
        // A press of sneak dashes straight along the look, the gravity held off
        player.in_storm = false;
        glide_on_for(&mut player, &world, 20.0, &sneak, 1);
        assert_eq!(player.footwork.storm_charge_ms, 0);
        assert!(player.footwork.dash_ms > 0);
        let look = Quat::from_rotation_x(20f32.to_radians()) * Vec3::NEG_Z;
        let speed = player.velocity.length();
        assert!(speed >= STORM_DASH_SPEED - 1e-3, "{speed}");
        assert!(
            player.velocity.normalize().dot(look) > 0.999,
            "{}",
            player.velocity
        );
        let during = player.velocity;
        glide_on_for(&mut player, &world, 20.0, &sneak, 10);
        assert_eq!(player.velocity, during);
        // Once per charge: held, pressed again, nothing more
        glide_on_for(&mut player, &world, 0.0, &[], 20);
        assert_eq!(player.footwork.dash_ms, 0);
        let after = player.velocity.length();
        glide_on_for(&mut player, &world, 0.0, &sneak, 1);
        assert_eq!(player.footwork.dash_ms, 0);
        assert!(player.velocity.length() <= after + 0.5);
        // Other wings never charge
        let mut ember = gliding_on(WingKind::Ember, start, Vec3::new(0.0, -2.0, -20.0));
        ember.in_storm = true;
        glide_on_for(&mut ember, &world, 0.0, &[], 60);
        assert_eq!(ember.footwork.storm_charge_ms, 0);
    }

    #[test]
    fn the_veil_wings_hover_for_three_seconds_and_do_not_flap() {
        let world = sky();
        let mut player = gliding_on(
            WingKind::Veil,
            Vec3::new(0.5, 120.0, 0.5),
            Vec3::new(0.0, -5.0, -12.0),
        );
        // A press neither flaps nor hovers while it is the one that opened them
        player.footwork.jump_spent = true;
        glide_on_for(&mut player, &world, 0.0, &PRESS, 1);
        assert_eq!(player.footwork.flaps, 0);
        glide_on_for(&mut player, &world, 0.0, &[NetworkAction::JumpOrFlyUp], 10);
        assert!(!player.footwork.hovering);
        // Let go and held again, it hovers: the sink near 0.5, the speed across braked
        glide_on_for(&mut player, &world, 0.0, &[], 1);
        glide_on_for(&mut player, &world, 0.0, &PRESS, 1);
        assert_eq!(player.footwork.flaps, 0, "the Veil Wings do not flap");
        glide_on_for(&mut player, &world, 0.0, &[NetworkAction::JumpOrFlyUp], 60);
        assert!(player.footwork.hovering);
        assert!(
            (player.velocity.y + VEIL_HOVER_SINK).abs() < 0.3,
            "{}",
            player.velocity
        );
        assert!(player.velocity.xz().length() < 5.0, "{}", player.velocity);
        // For three seconds in all, then it sinks again
        glide_on_for(&mut player, &world, 0.0, &[NetworkAction::JumpOrFlyUp], 150);
        assert_eq!(player.footwork.hover_ms, VEIL_HOVER_MS);
        assert!(!player.footwork.hovering);
        let sink = player.velocity.y;
        glide_on_for(&mut player, &world, 0.0, &[NetworkAction::JumpOrFlyUp], 30);
        assert!(player.velocity.y < sink, "{} {}", player.velocity.y, sink);
        // Other wings do not hover
        let mut ember = gliding_on(
            WingKind::Ember,
            Vec3::new(0.5, 120.0, 0.5),
            Vec3::new(0.0, -5.0, -12.0),
        );
        glide_on_for(&mut ember, &world, 0.0, &[NetworkAction::JumpOrFlyUp], 60);
        assert!(!ember.footwork.hovering && ember.footwork.hover_ms == 0);
    }

    /// The sky around the middle of the first river of the seed's region 0, loaded 48 blocks
    /// around it, its rivers set; and that point and the river's axis there.
    fn river_sky() -> (ChunkMap, Vec3, Vec3) {
        let rivers = WindRivers::of(5);
        let river = rivers.in_region(IVec2::ZERO)[0].unwrap();
        let (from, to) = (river.points[2], river.points[3]);
        let middle = (from + to) / 2.0;
        let cell = middle.floor().as_ivec3();
        let mut world = ChunkMap::with_loaded_region(cell - 48, cell + 48);
        world.set_wind_rivers(Some(rivers));
        (world, middle, (to - from).normalize())
    }

    #[test]
    fn a_wind_river_carries_a_glider_along_its_axis_and_not_a_faller() {
        let (world, middle, axis) = river_sky();
        // Looking across the river, slowly, a glider is carried along it
        let across = axis.cross(Vec3::Y).normalize();
        let yaw = (-across.x).atan2(-across.z);
        let mut player = gliding_on(WingKind::Ember, middle, across * 8.0);
        let mut input = frame(&[]);
        input.camera = Transform::from_rotation(Quat::from_rotation_y(yaw));
        for _ in 0..30 {
            simulate_player_movement(&mut player, &world, &input);
        }
        let along = player.velocity.dot(axis);
        assert!(along > 6.0, "{along}");
        // A faller is not pushed
        let mut faller = standing_player();
        faller.position = middle;
        faller.on_ground = false;
        simulate(&mut faller, &world, &[], 30);
        assert!(faller.velocity.xz().length() < 1e-4, "{}", faller.velocity);
        // Without rivers, the glider goes where it looks
        let mut calm = world.clone();
        calm.set_wind_rivers(None);
        let mut player = gliding_on(WingKind::Ember, middle, across * 8.0);
        for _ in 0..30 {
            simulate_player_movement(&mut player, &calm, &input);
        }
        assert!(player.velocity.dot(axis).abs() < 1.0, "{}", player.velocity);
    }

    #[test]
    fn a_glider_rides_a_wind_river_toward_its_speed_and_stays_in_it() {
        let (world, middle, axis) = river_sky();
        let yaw = (-axis.x).atan2(-axis.z);
        let mut player = gliding_on(WingKind::Ember, middle, axis * 5.0);
        let mut input = frame(&[]);
        input.camera = Transform::from_rotation(Quat::from_rotation_y(yaw));
        let rivers = world.wind_rivers().unwrap();
        for _ in 0..90 {
            simulate_player_movement(&mut player, &world, &input);
            assert!(
                rivers.draught_at(player.position).is_some(),
                "{}",
                player.position
            );
        }
        let along = player.velocity.dot(axis);
        assert!(along > 12.0, "{along}");
    }

    /// `player` wearing `items` in its passive slots, from the first, and nothing else there,
    /// with no buckle: two slots open.
    fn wearing(mut player: Player, items: &[ItemId]) -> Player {
        let inventory = &mut player.inventory;
        inventory.buckles.clear();
        let slots = crate::players::accessories::passive_slots();
        inventory.inner.retain(|slot, _| !slots.contains(slot));
        for (slot, &item) in slots.zip(items) {
            let stack = ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb: 1,
            };
            inventory.inner.insert(slot, stack);
        }
        player
    }

    #[test]
    fn each_move_of_the_body_is_granted_by_its_accessory_alone() {
        use crate::players::accessories::BODY;
        let world = flat_world();
        let slides = |player: Player| {
            let mut player = player;
            player.position.z = 30.5;
            simulate(&mut player, &world, &RUN, 30);
            simulate(&mut player, &world, &RUN_AND_SLIDE, 1);
            player.footwork.sliding
        };
        // The key pressed just before landing: a roll, or a landing that hurts at once
        let rolls = |player: Player| {
            let (fallen, player) = drop_and_roll_as(player, 10.0, Some(-3));
            let rolled = player.footwork.roll_ms > 0 || player.velocity.xz() != Vec2::ZERO;
            assert_eq!(fall_damage(fallen) < 7, rolled, "{fallen}");
            rolled
        };
        let two = ledge(2, false);
        let mantles = |player: Player| run_and_jump_as(player, &two).1;
        let wall = ledge(12, false);
        let kicks = |player: Player| {
            let mut player = player;
            player.position = Vec3::new(0.5, 70.0, -1.7 + PLAYER_WIDTH / 2.0);
            player.on_ground = false;
            player.velocity.y = -3.0;
            simulate(&mut player, &wall, &PRESS, 1);
            player.footwork.kicks == 1
        };
        type Makes<'a> = &'a dyn Fn(Player) -> bool;
        let moves: [(ItemId, Makes, fn(&mut ForbiddenMoves)); 4] = [
            (ItemId::KneePads, &rolls, |f| f.sliding = true),
            (ItemId::GripGloves, &mantles, |f| f.mantling = true),
            (ItemId::SlideGreaves, &slides, |f| f.sliding = true),
            (ItemId::CramponSoles, &kicks, |f| f.wall_kicking = true),
        ];
        for (item, makes, forbid) in moves {
            assert!(makes(wearing(bare_player(), &[item])), "{item:?}");
            assert!(!makes(bare_player()), "{item:?}");
            // The other three do not grant it
            let others: Vec<ItemId> = BODY.into_iter().filter(|&other| other != item).collect();
            assert!(!makes(wearing(bare_player(), &others[..2])), "{item:?}");
            // Nor does it in a closed slot, but for a buckle or in Creative
            let mut closed = wearing(bare_player(), &[others[0], others[1], item]);
            assert!(!makes(closed.clone()), "{item:?}");
            closed.inventory.buckles.push(ItemId::IronBuckle);
            assert!(makes(closed), "{item:?}");
            // Worn, but forbidden by the rules
            let mut forbidden = wearing(bare_player(), &[item]);
            forbid(&mut forbidden.forbidden_moves);
            assert!(!makes(forbidden), "{item:?}");
        }
        // The long jump comes out of a slide: no greaves, a plain jump
        let jump = |player: Player| {
            let mut player = player;
            player.position.z = 30.5;
            simulate(&mut player, &world, &RUN, 30);
            simulate(&mut player, &world, &RUN_AND_SLIDE, 5);
            let keys = [NetworkAction::MoveForward, NetworkAction::JumpOrFlyUp];
            simulate(&mut player, &world, &keys, 1);
            player.velocity.xz().length()
        };
        let long = jump(wearing(bare_player(), &[ItemId::SlideGreaves]));
        let plain = jump(bare_player());
        assert!(
            long > walking_limit(&bare_player()) && plain < long,
            "{plain} {long}"
        );
    }

    #[test]
    fn each_rule_of_the_moves_forbids_its_move() {
        let forbid = |player: &mut Player, set: fn(&mut ForbiddenMoves)| {
            set(&mut player.forbidden_moves);
        };
        // Sliding: no slide, and so no long jump, and no roll
        let world = flat_world();
        let mut player = standing_player();
        player.position.z = 30.5;
        forbid(&mut player, |f| f.sliding = true);
        simulate(&mut player, &world, &RUN, 30);
        simulate(&mut player, &world, &RUN_AND_SLIDE, 5);
        assert!(!player.footwork.sliding);
        let (rolled, _) = drop_and_roll(10.0, Some(-2));
        let mut probe = standing_player();
        probe.position.y += 10.0;
        probe.on_ground = false;
        forbid(&mut probe, |f| f.sliding = true);
        let mut fallen = None;
        for _ in 0..200 {
            let keys = [NetworkAction::SlideOrRoll];
            let outcome = simulate_player_movement(&mut probe, &world, &frame(&keys));
            fallen = fallen.or(outcome.fallen);
        }
        assert!(fallen.unwrap() > rolled, "{fallen:?} against {rolled}");
        assert_eq!(probe.footwork.roll_ms, 0);
        // Mantling
        let ledge_world = |height| ledge(height, false);
        let ledge = ledge_world(2);
        let mut player = standing_player();
        forbid(&mut player, |f| f.mantling = true);
        let keys = [
            NetworkAction::MoveForward,
            NetworkAction::Sprint,
            NetworkAction::JumpOrFlyUp,
        ];
        for _ in 0..120 {
            simulate(&mut player, &ledge, &keys, 1);
            assert!(player.footwork.mantle.is_none());
        }
        assert!(player.position.z > -2.0, "{}", player.position);
        // Wall-kicking
        let wall = ledge_world(12);
        let mut player = against_a_wall(0);
        forbid(&mut player, |f| f.wall_kicking = true);
        simulate(&mut player, &wall, &PRESS, 1);
        assert_eq!(player.footwork.kicks, 0);
        // Flapping: no flap, no dash, no hover; the wings still glide
        let sky = sky();
        let start = Vec3::new(0.5, 120.0, 0.5);
        let mut ember = gliding_on(WingKind::Ember, start, Vec3::new(0.0, -3.0, -5.0));
        forbid(&mut ember, |f| f.flapping = true);
        glide_on_for(&mut ember, &sky, 0.0, &PRESS, 1);
        assert_eq!(ember.footwork.flaps, 0);
        assert!(ember.is_gliding);
        let mut storm = gliding_on(WingKind::Storm, start, Vec3::new(0.0, -3.0, -5.0));
        forbid(&mut storm, |f| f.flapping = true);
        storm.footwork.storm_charge_ms = STORM_CHARGE_MS;
        glide_on_for(&mut storm, &sky, 0.0, &[NetworkAction::SneakOrFlyDown], 1);
        assert_eq!(storm.footwork.dash_ms, 0);
        let mut veil = gliding_on(WingKind::Veil, start, Vec3::new(0.0, -3.0, -5.0));
        forbid(&mut veil, |f| f.flapping = true);
        glide_on_for(&mut veil, &sky, 0.0, &[NetworkAction::JumpOrFlyUp], 30);
        assert!(!veil.footwork.hovering && veil.footwork.hover_ms == 0);
        // Gliding
        let mut player = glider(0);
        forbid(&mut player, |f| f.gliding = true);
        simulate(&mut player, &sky, &PRESS, 1);
        assert!(!player.is_gliding);
        // Bouncing: the cap takes the fall, and throws nobody
        let caps = mushroom_world();
        let mut player = dropped_from(6.0);
        forbid(&mut player, |f| f.bouncing = true);
        let (peak, fallen, player) = bounce_off(player, &caps, &[]);
        assert!(peak < 0.1 && player.on_ground, "{peak}");
        assert_eq!(fallen, vec![0.0]);
    }

    /// Glides on the Storm Wings through a storm, dashes, then on the Veil Wings hovers, by
    /// inputs of 16 ms: the movement state after each. From the input `handover` on, a player
    /// rebuilt from the movement state goes on in its place, as a client resumes.
    fn the_species_fly(handover: Option<usize>) -> Vec<MovementState> {
        let (world, middle, _) = river_sky();
        let mut states = Vec::new();
        for kind in [WingKind::Storm, WingKind::Veil] {
            let mut player = gliding_on(kind, middle, Vec3::new(0.0, -2.0, -10.0));
            player.in_storm = true;
            player.footwork.storm_charge_ms = STORM_CHARGE_MS - 500;
            let script: [(u32, &[NetworkAction]); 5] = [
                (40, &[]),
                (1, &[NetworkAction::SneakOrFlyDown]),
                (30, &[]),
                (1, &PRESS),
                (60, &[NetworkAction::JumpOrFlyUp]),
            ];
            for (frames, keys) in script {
                let input = looking(10.0, keys);
                for _ in 0..frames {
                    if handover == Some(states.len()) {
                        let mut copy = gliding_on(kind, Vec3::ZERO, Vec3::ZERO);
                        copy.set_movement_state(player.movement_state());
                        player = copy;
                    }
                    simulate_player_movement(&mut player, &world, &input);
                    states.push(player.movement_state());
                }
            }
        }
        states
    }

    #[test]
    fn the_wings_resume_from_the_movement_state() {
        let states = the_species_fly(None);
        assert!(states.iter().any(|state| state.footwork.dash_ms > 0));
        assert!(states.iter().any(|state| state.footwork.hovering));
        for handover in [10, 41, 45, 150, 200, 240] {
            assert_eq!(the_species_fly(Some(handover)), states, "{handover}");
        }
    }

    // Weight: drifting where nothing weighs, under every gravity

    /// `turned_world` in a weightless zone holding all of it.
    fn weightless_world(gravity: Gravity, scene: impl Fn(IVec3) -> Option<BlockData>) -> ChunkMap {
        let mut world = turned_world(gravity, scene);
        world.set_zones(crate::world::Zones::new(vec![weightless_zone()]));
        world
    }

    /// A zone of no weight round the origin, 64 blocks every way.
    fn weightless_zone() -> crate::world::Zone {
        crate::world::Zone {
            centre: bevy::math::IVec2::ZERO,
            radius: 64,
            bottom: -64,
            top: 64,
            gravity: Some(crate::world::ZoneGravity::Weightless),
            reach: false,
            look: None,
        }
    }

    /// A player in the air under `gravity`, its centre at `local` in its frame, going at
    /// `velocity` along the frame.
    fn drifter(gravity: Gravity, local: Vec3, velocity: Vec3) -> Player {
        let mut player = turned_player(gravity, local);
        player.on_ground = false;
        player.velocity = gravity.to_world(velocity);
        player
    }

    /// An input of `actions` whose camera looks along `look`, a direction of the frame of
    /// `gravity`.
    fn looking_along(gravity: Gravity, look: Vec3, actions: &[NetworkAction]) -> PlayerFrameInput {
        let mut input = frame(actions);
        input.camera = Transform::default().looking_to(gravity.to_world(look), gravity.up());
        input
    }

    #[test]
    fn under_every_gravity_a_weightless_player_keeps_its_velocity_whatever_its_keys() {
        for gravity in Gravity::ALL {
            let world = weightless_world(gravity, |cell| (cell.y < -11).then_some(stone()?));
            let going = Vec3::new(1.0, 2.0, -3.0);
            let mut player = drifter(gravity, Vec3::new(0.5, 0.0, 0.5), going);
            let start = player.position;
            let mut frames = 0;
            let keys: [&[NetworkAction]; 4] = [
                &[],
                &[
                    NetworkAction::MoveForward,
                    NetworkAction::MoveLeft,
                    NetworkAction::Sprint,
                ],
                &[NetworkAction::SneakOrFlyDown],
                // touching nothing, a press of jump pushes off nothing
                &[NetworkAction::JumpOrFlyUp],
            ];
            for keys in keys {
                for _ in 0..15 {
                    let outcome = move_in_frame(&mut player, &world, &turned_frame(gravity, keys));
                    assert_eq!(outcome.fallen, None, "{gravity:?}");
                    frames += 1;
                }
            }
            assert!(player.drifts(), "{gravity:?}");
            assert!(!player.on_ground && !player.is_gliding, "{gravity:?}");
            assert_eq!(player.gravity, gravity);
            let velocity = gravity.to_local(player.velocity);
            assert!(
                (velocity - going).length() < 1e-4,
                "{gravity:?}: {velocity}"
            );
            let moved = gravity.to_local(player.position - start);
            let expected = going * frames as f32 * 0.016;
            assert!(
                (moved - expected).length() < 1e-3,
                "{gravity:?}: {moved} against {expected}"
            );
        }
    }

    #[test]
    fn under_every_gravity_a_weightless_player_meets_the_floor_without_landing_nor_hurt() {
        for gravity in Gravity::ALL {
            let world = weightless_world(gravity, |cell| if cell.y < 0 { stone() } else { None });
            // into the floor as fast as a long fall, and along it
            let mut player = drifter(
                gravity,
                Vec3::new(0.5, 8.0, 0.5),
                Vec3::new(1.0, -40.0, 0.0),
            );
            for _ in 0..60 {
                let outcome = move_in_frame(&mut player, &world, &turned_frame(gravity, &[]));
                assert_eq!(outcome.fallen, None, "{gravity:?}");
                assert!(!player.on_ground, "{gravity:?}");
                assert_eq!(player.footwork.coyote_ms, 0, "{gravity:?}");
                assert_eq!(player.fall_distance, 0.0, "{gravity:?}");
                assert!(player.footwork.landing.is_none(), "{gravity:?}");
            }
            // against it, what went into it lost, what went along it kept
            let at = local(&player);
            assert!((at.y - ON_THE_FLOOR).abs() < 1e-3, "{gravity:?}: {at}");
            let velocity = gravity.to_local(player.velocity);
            assert_eq!(velocity.y, 0.0, "{gravity:?}");
            assert!((velocity.x - 1.0).abs() < 1e-4, "{gravity:?}: {velocity}");
        }
    }

    #[test]
    fn under_every_gravity_a_drifter_stops_against_a_wall_and_pushes_off_it_along_its_look() {
        for gravity in Gravity::ALL {
            // a wall across local +x, from x = 3
            let world = weightless_world(gravity, |cell| if cell.x >= 3 { stone() } else { None });
            let mut player = drifter(gravity, Vec3::new(0.5, 0.0, 0.5), Vec3::new(20.0, 0.0, 0.0));
            for _ in 0..30 {
                move_in_frame(&mut player, &world, &turned_frame(gravity, &[]));
            }
            assert_eq!(gravity.to_local(player.velocity), Vec3::ZERO, "{gravity:?}");
            // against the wall, not short of it
            let side = local(&player).x + PLAYER_WIDTH / 2.0;
            assert!((3.0 - 0.01..=3.0).contains(&side), "{gravity:?}: {side}");
            // a press of jump pushes it off along the look, away from the wall and up its frame
            let look = Vec3::new(-2.0, 1.0, 0.5).normalize();
            let push = looking_along(gravity, look, &[NetworkAction::JumpOrFlyUp]);
            move_in_frame(&mut player, &world, &push);
            let pushed = gravity.to_local(player.velocity);
            assert!(
                pushed.normalize().dot(look) > 1.0 - 1e-5,
                "{gravity:?}: {pushed} along {look}"
            );
            assert!((pushed.length() - PUSH_SPEED).abs() < 1e-3, "{gravity:?}");
            // held, the press is spent: it drifts on so
            for _ in 0..10 {
                move_in_frame(&mut player, &world, &push);
            }
            let velocity = gravity.to_local(player.velocity);
            assert!(
                (velocity - pushed).length() < 1e-4,
                "{gravity:?}: {velocity}"
            );
            assert!(local(&player).x < 3.0 - PLAYER_WIDTH, "{gravity:?}");
        }
    }

    #[test]
    fn under_every_gravity_a_drifter_goes_no_faster_than_its_top_speed_and_as_fast_any_way() {
        for gravity in Gravity::ALL {
            let world = weightless_world(gravity, |_| None);
            let start = Vec3::new(0.5, 0.0, 0.5);
            let mut fast = drifter(gravity, start, Vec3::new(3.0, 4.0, -2.0) * DRIFT_TOP_SPEED);
            move_in_frame(&mut fast, &world, &turned_frame(gravity, &[]));
            let speed = fast.velocity.length();
            assert!(speed <= DRIFT_TOP_SPEED + 1e-3, "{gravity:?}: {speed}");
            assert!(speed >= DRIFT_TOP_SPEED - 1e-3, "{gravity:?}: {speed}");
            // up its frame as fast as across it
            let speed_along = |way: Vec3| {
                let mut player = drifter(gravity, start, way * DRIFT_TOP_SPEED);
                move_in_frame(&mut player, &world, &turned_frame(gravity, &[]));
                gravity
                    .to_local(player.position - gravity.to_world(start))
                    .length()
            };
            let (up, across) = (speed_along(Vec3::Y), speed_along(Vec3::X));
            assert!(
                (up - across).abs() < 1e-4,
                "{gravity:?}: {up} against {across}"
            );
        }
    }

    #[test]
    fn a_drifter_moves_alike_whatever_weight_its_last_input_left() {
        // the client resumes from the server's state, which has no weight: the weight must come
        // from the map at each input, not from the one before
        for gravity in [Gravity::Down, Gravity::East] {
            let world = weightless_world(gravity, |cell| if cell.y < 0 { stone() } else { None });
            let mut player = drifter(
                gravity,
                Vec3::new(0.5, ON_THE_FLOOR, 0.5),
                Vec3::new(2.0, 0.0, 1.0),
            );
            simulate_player_movement(&mut player, &world, &turned_frame(gravity, &[]));
            let mut resumed = player.clone();
            resumed.weight = 1.0;
            resumed.set_movement_state(player.movement_state());
            for actions in [&[][..], &[NetworkAction::JumpOrFlyUp], &[]] {
                let input = looking_along(gravity, Vec3::new(0.0, 1.0, -1.0), actions);
                simulate_player_movement(&mut player, &world, &input);
                simulate_player_movement(&mut resumed, &world, &input);
                assert!(
                    player.movement_state().approx_eq(&resumed.movement_state()),
                    "{gravity:?}"
                );
            }
            assert!(player.drifts() && resumed.drifts(), "{gravity:?}");
        }
    }

    #[test]
    fn a_drifter_waits_for_the_chunk_it_goes_toward_not_the_one_under_its_feet() {
        // one chunk loaded, nothing around it
        let mut world = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        world.set_zones(crate::world::Zones::new(vec![weightless_zone()]));
        let mut player = standing_player();
        player.on_ground = false;
        player.position = Vec3::splat(8.0);
        // weighing the world's, it waits for the chunk under it
        assert!(!is_player_terrain_loaded(&player, &world));
        player.weight = weight_at(&player, &world);
        assert!(player.drifts());
        assert!(is_player_terrain_loaded(&player, &world));
        // going mostly down, it waits for the chunk below again
        player.velocity = Vec3::new(0.0, -3.0, 1.0);
        assert!(!is_player_terrain_loaded(&player, &world));
        simulate(&mut player, &world, &[], 5);
        assert_eq!(player.position, Vec3::splat(8.0));
        // still, it drifts in its chunk alone
        player.velocity = Vec3::ZERO;
        simulate(&mut player, &world, &[NetworkAction::JumpOrFlyUp], 5);
        assert!(player.drifts() && !player.on_ground);
    }

    #[test]
    fn a_weightless_player_neither_glides_slams_rockets_air_jumps_nor_dashes() {
        let world = weightless_world(Gravity::Down, |_| None);
        let mut player = drifter(Gravity::Down, Vec3::new(0.5, 0.0, 0.5), Vec3::ZERO);
        let wear = |player: &mut Player, slot: u32, name: &str| {
            let item = ItemId::from_name(name).expect("the content defines it");
            let stack = ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb: 1,
            };
            player.inventory.inner.insert(slot, stack);
        };
        wear(&mut player, BACK_SLOT, "elytra");
        wear(
            &mut player,
            crate::players::accessories::ACTIVE_SLOT,
            "dash_bracer",
        );
        let passive = crate::players::accessories::PASSIVE_SLOT_START;
        for (slot, name) in (passive..).zip(["rocket_boots", "gust_anklet", "anvil_heels"]) {
            wear(&mut player, slot, name);
        }
        for actions in [
            &[NetworkAction::Glide, NetworkAction::JumpOrFlyUp][..],
            &[],
            &[NetworkAction::JumpOrFlyUp],
            &[NetworkAction::SneakOrFlyDown],
            &[NetworkAction::UseAccessory],
        ] {
            for _ in 0..5 {
                move_in_frame(&mut player, &world, &turned_frame(Gravity::Down, actions));
            }
            assert!(!player.is_gliding, "{actions:?}");
            assert!(!player.footwork.slamming && !player.footwork.rocketing);
            assert_eq!(player.footwork.air_jumped, 0, "{actions:?}");
            assert_eq!(player.footwork.bracer_ms, 0, "{actions:?}");
            assert_eq!(player.velocity, Vec3::ZERO, "{actions:?}");
        }
    }

    // Bodies: the rounded cubes of the sky, walked on all six faces

    /// A body of stone of half size 8 round the cell (0, 100, 0), in loaded chunks around its
    /// field, with nothing else.
    fn islet_world() -> (ChunkMap, crate::world::Body) {
        let body = crate::world::Body {
            centre: IVec3::new(0, 100, 0),
            half: 8.0,
            strength: crate::world::bodies::STRENGTH,
            round: false,
        };
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-32, 80, -32), IVec3::new(31, 127, 31));
        let (low, high) = body.cell_bounds();
        for x in low.x..=high.x {
            for y in low.y..=high.y {
                for z in low.z..=high.z {
                    let cell = IVec3::new(x, y, z);
                    if body.holds_cell(cell) {
                        world
                            .set_block(cell, BlockData::new(BlockId::Stone, BlockDirection::Front));
                    }
                }
            }
        }
        world.set_bodies(crate::world::Bodies::new(vec![body]));
        (world, body)
    }

    /// A player standing on the top face of the body of `islet_world`, over the column `x`.
    fn on_the_islet(world: &ChunkMap, body: &crate::world::Body, x: i32) -> Player {
        let mut player = standing_player();
        let top = (body.centre.y..)
            .find(|&y| world.get_block(IVec3::new(x, y, 0)).is_none())
            .unwrap();
        player.position = Vec3::new(x as f32 + 0.5, top as f32 + 0.9 + CONTACT_GAP, 0.5);
        player.on_ground = true;
        player
    }

    #[test]
    fn walking_over_the_edge_of_a_body_turns_the_walker_onto_the_next_face_and_keeps_it_there() {
        let (world, body) = islet_world();
        let mut player = on_the_islet(&world, &body, 2);
        // walking east, looking ahead, the camera turning with the body over each edge as the
        // client turns it (`camera::carry`)
        let mut camera = Transform::default().looking_to(Vec3::X, Vec3::Y);
        let mut faces = vec![player.gravity];
        for _ in 0..360 {
            let mut input = frame(&[NetworkAction::MoveForward]);
            input.camera = camera;
            let from = player.gravity;
            simulate_player_movement(&mut player, &world, &input);
            if player.gravity != from {
                camera.rotation =
                    Quat::from_rotation_arc(from.up(), player.gravity.up()) * camera.rotation;
                faces.push(player.gravity);
            }
            // it never leaves the surface for the sky
            assert!(
                body.norm(player.position) < body.half + 3.0,
                "{} {:?}",
                player.position,
                player.gravity
            );
        }
        // over the east edge, onto the east face, then on
        assert_eq!(faces[..2], [Gravity::Down, Gravity::West], "{faces:?}");
        // standing still, it stands on its face
        simulate(&mut player, &world, &[], 60);
        assert!(player.on_ground, "{} {:?}", player.position, player.gravity);
    }

    #[test]
    fn a_flip_out_to_where_the_body_would_not_hold_it_is_refused() {
        let (world, body) = islet_world();
        // on the east side, near the reach: the body turns it west, but with its feet kept,
        // its centre would go out of the field, where the world turns it down again
        let at = body.middle() + Vec3::new(body.reach() - 0.3, 0.0, 0.0);
        assert_eq!(
            crystals::select_gravity(&world, at, Gravity::Down),
            Gravity::West
        );
        let placed = crystals::reanchor(&world, at, Gravity::Down, Gravity::West, 0.6, 1.8);
        assert_eq!(placed, None);
        let mut player = standing_player();
        player.on_ground = false;
        player.position = at;
        let outcome = simulate_player_movement(&mut player, &world, &frame(&[]));
        assert_eq!(outcome.regravitated, None);
        assert_eq!(player.gravity, Gravity::Down);
    }

    /// How high a jump from standing rises above where it started, along the up.
    fn jump_rise(player: &mut Player, world: &ChunkMap) -> f32 {
        let up = player.gravity.up();
        let start = player.position.dot(up);
        let mut highest = start;
        simulate(player, world, &[NetworkAction::JumpOrFlyUp], 1);
        for _ in 0..240 {
            simulate(player, world, &[], 1);
            highest = highest.max(player.position.dot(up));
        }
        assert!(player.on_ground, "landed again");
        highest - start
    }

    #[test]
    fn a_jump_on_a_body_rises_higher_than_in_the_world() {
        let (islet, body) = islet_world();
        let mut on_islet = on_the_islet(&islet, &body, 0);
        let mut in_world = standing_player();
        let world = flat_world();
        simulate(&mut on_islet, &islet, &[], 2);
        simulate(&mut in_world, &world, &[], 2);
        assert!(on_islet.weight < in_world.weight);
        let (light, heavy) = (
            jump_rise(&mut on_islet, &islet),
            jump_rise(&mut in_world, &world),
        );
        assert!(light > heavy * 1.5, "{light} against {heavy}");
        assert_eq!(on_islet.gravity, Gravity::Down);
    }

    // The vault: the world's weight fading with height (`docs/rfcs/space-rising.md`)

    /// A vault of the height of the design's, fading from 400 to 1500.
    fn vault() -> crate::world::Vault {
        crate::world::Vault::new(400, 1500).expect("a sound vault")
    }

    /// Loaded chunks with nothing in them round the column of the origin, from `bottom` to
    /// `top`, under `vault`.
    fn vault_sky(bottom: i32, top: i32, vault: Option<crate::world::Vault>) -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-32, bottom, -32), IVec3::new(31, top, 31));
        world.set_vault(vault);
        world
    }

    #[test]
    fn the_world_weighs_less_as_one_climbs_the_vault_and_whole_without_one() {
        let vault = vault();
        let (lightened, plain) = (vault_sky(0, 15, Some(vault)), vault_sky(0, 15, None));
        let mut player = standing_player();
        player.on_ground = false;
        let mut last = 1.0;
        for y in (vault.fade_bottom - 200..vault.void_bottom + 200).step_by(7) {
            player.position.y = y as f32;
            let weight = weight_at(&player, &lightened);
            assert!(weight <= last, "{weight} at {y} over {last}");
            last = weight;
            if y <= vault.fade_bottom {
                assert_eq!(weight, 1.0, "{y}");
            }
            if y >= vault.void_bottom {
                assert_eq!(weight, 0.0, "{y}");
            }
            assert_eq!(weight_at(&player, &plain), 1.0, "{y}");
        }
    }

    #[test]
    fn a_flyer_who_stops_flying_above_the_void_drifts_and_falls_without_a_vault() {
        let vault = vault();
        let high = vault.void_bottom + 100;
        for (world, drifts) in [
            (vault_sky(high - 32, high + 31, Some(vault)), true),
            (vault_sky(high - 32, high + 31, None), false),
        ] {
            let mut player = flyer();
            player.position = Vec3::new(0.5, high as f32 + 0.5, 0.5);
            simulate(&mut player, &world, &[], 5);
            simulate(&mut player, &world, &[NetworkAction::ToggleFlyMode], 1);
            assert!(!player.is_flying);
            let at = player.position;
            simulate(&mut player, &world, &[], 120);
            assert_eq!(player.drifts(), drifts);
            let fell = at.y - player.position.y;
            if drifts {
                assert!(fell.abs() < 1e-3, "{fell}");
                assert!(!player.on_ground && player.fall_distance == 0.0);
            } else {
                assert!(fell > 2.0, "{fell}");
            }
        }
    }

    #[test]
    fn a_client_resumed_from_the_servers_state_in_the_vault_weighs_as_the_server() {
        // the client resumes from the server's state, which has no weight: it must weigh the
        // vault at its height, not what its last input left
        let vault = vault();
        let middle = (vault.fade_bottom + vault.void_bottom) / 2;
        let world = vault_sky(middle - 64, middle + 31, Some(vault));
        let mut player = standing_player();
        player.on_ground = false;
        player.position = Vec3::new(0.5, middle as f32, 0.5);
        simulate_player_movement(&mut player, &world, &frame(&[]));
        assert!(player.weight < 1.0 && !player.drifts(), "{}", player.weight);
        let mut resumed = player.clone();
        resumed.weight = 1.0;
        resumed.set_movement_state(player.movement_state());
        for actions in [
            &[NetworkAction::MoveForward][..],
            &[NetworkAction::JumpOrFlyUp],
            &[],
            &[NetworkAction::MoveLeft],
        ] {
            simulate_player_movement(&mut player, &world, &frame(actions));
            simulate_player_movement(&mut resumed, &world, &frame(actions));
            assert!(
                player.movement_state().approx_eq(&resumed.movement_state()),
                "{actions:?}"
            );
            assert_eq!(player.weight, resumed.weight);
        }
    }

    // Declared bodies: those a worldgen pack declares, beside the islets

    /// Loaded chunks from `min` to `max` holding the stone of `body` there, which a pack
    /// declares, under `vault`.
    fn declared_world(
        body: crate::world::Body,
        min: IVec3,
        max: IVec3,
        vault: Option<crate::world::Vault>,
    ) -> ChunkMap {
        let mut world = ChunkMap::with_loaded_region(min, max);
        for x in min.x..=max.x {
            for y in min.y..=max.y {
                for z in min.z..=max.z {
                    let cell = IVec3::new(x, y, z);
                    if body.holds_cell(cell) {
                        world
                            .set_block(cell, BlockData::new(BlockId::Stone, BlockDirection::Front));
                    }
                }
            }
        }
        let declared = crate::world::DeclaredBody {
            body,
            look: BlockId::Stone,
        };
        world.set_bodies(crate::world::Bodies::default().with_declared(vec![declared]));
        world.set_vault(vault);
        world
    }

    #[test]
    fn a_body_a_pack_declares_pulls_a_player_onto_its_face() {
        let body = crate::world::Body {
            centre: IVec3::new(0, 100, 0),
            half: 8.0,
            strength: 0.4,
            round: false,
        };
        let world = declared_world(
            body,
            IVec3::new(-32, 80, -32),
            IVec3::new(31, 127, 31),
            None,
        );
        // west of its west face, at the height of its middle
        let mut player = standing_player();
        player.on_ground = false;
        player.position = body.middle() - Vec3::X * (body.half + 2.0);
        simulate(&mut player, &world, &[], 240);
        assert!(player.on_ground, "{}", player.position);
        assert_eq!(player.gravity, Gravity::East);
        assert!(
            body.norm(player.position) < body.half + 2.0,
            "{}",
            player.position
        );
    }

    #[test]
    fn a_flyer_who_stops_flying_in_a_big_bodys_field_falls_onto_the_face_under_it() {
        // a moon of the design's size, high in the Void, whose field holds the flyer
        let body = crate::world::Body {
            centre: IVec3::new(0, 4200, 0),
            half: 192.0,
            strength: 0.4,
            round: false,
        };
        let middle = body.centre;
        let world = declared_world(
            body,
            middle + IVec3::new(176, -24, -24),
            middle + IVec3::new(239, 23, 23),
            Some(vault()),
        );
        for (from, face) in [
            (Gravity::Down, Gravity::West),
            (Gravity::West, Gravity::West),
        ] {
            // flying beside its east face
            let mut player = flyer();
            player.gravity = from;
            player.position = body.middle() + Vec3::X * (body.half + 20.0);
            simulate(&mut player, &world, &[], 5);
            simulate(&mut player, &world, &[NetworkAction::ToggleFlyMode], 1);
            assert!(!player.is_flying);
            simulate(&mut player, &world, &[], 600);
            assert!(player.on_ground, "{from:?}: {}", player.position);
            assert_eq!(player.gravity, face, "{from:?}");
            assert!(
                body.norm(player.position) < body.half + 2.0,
                "{from:?}: {}",
                player.position
            );
        }
    }
}
