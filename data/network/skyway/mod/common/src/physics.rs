//! The physics of the moves, as `shared::players` has them (`docs/design/mobility.md`, "As
//! built"), and how far each one takes a runner, with the margins the modules are built with: what
//! the tests check each module's moves against, and the numbers the reference runs of lot 3 start
//! from. A copy, since the pack does not import the game: when the game's numbers change, these
//! follow.

/// The gravity, in blocks/s², and the velocity a jump starts with: a jump rises 1.25 blocks.
pub const GRAVITY: f32 = 30.0;
pub const JUMP_VELOCITY: f32 = 8.66;
/// A sprint, in blocks/s.
pub const SPRINT: f32 = 5.0 * 1.3;
/// The height of the eyes over the feet: the body's centre (0.9) and `EYE_HEIGHT` (0.8).
pub const EYES: f32 = 1.7;
/// The width of a body.
pub const BODY_WIDTH: f32 = 0.8;

/// The slide (`SLIDE_*`): its start over a sprint, its friction, its speed-up down a slope of a
/// block a block, and the long jump out of it (`LONG_JUMP_*`).
pub const SLIDE_START_BOOST: f32 = 1.05;
pub const SLIDE_FRICTION: f32 = 0.25;
pub const SLIDE_FRICTION_FLOOR: f32 = 0.3;
pub const SLIDE_DOWNHILL: f32 = 14.0;
pub const SLIDE_TOP_SPEED: f32 = 16.0;
pub const LONG_JUMP_BOOST: f32 = 0.1;
pub const LONG_JUMP_TOP_SPEED: f32 = 13.0;
/// The highest a mantle climbs over the feet.
pub const MANTLE_MAX_RISE: f32 = 1.6;
/// A wall kick's speed up, and the kicks a touch of the ground gives.
pub const WALL_KICK_UP: f32 = 9.0;
pub const WALL_KICKS: i32 = 2;
/// The safe fall, in blocks: a landing from higher hurts, and rolls.
pub const SAFE_FALL: f32 = 3.0;
/// How far the ice axes climb on a whole stamina (`CLIMB_STAMINA_MS` 10 s at `CLIMB_UP_SPEED` 2).
pub const CLIMB_STAMINA: f32 = 20.0;
/// The grapple's reach from the eyes.
pub const GRAPPLE_REACH: f32 = 18.0;
/// A bounce: its height, what each block fallen adds, and the most.
pub const BOUNCE_HEIGHT: f32 = 14.0;
pub const BOUNCE_GAIN: f32 = 0.5;
pub const BOUNCE_MAX_HEIGHT: f32 = 24.0;
/// The zipline's reach, from tie to tie, and the height of the tie up its post.
pub const ZIPLINE_REACH: f32 = 48.0;
pub const ZIPLINE_TIE: f32 = 0.9;
/// A press of use catches the cable within `ZIP_GRAB` of the hands, `ZIP_HANDS_ABOVE_HEAD` over
/// the head, away from the posts by `ZIP_END_CLEAR`; the body is `BODY_HEIGHT` tall.
pub const ZIP_GRAB: f32 = 1.6;
pub const ZIP_HANDS_ABOVE_HEAD: f32 = 0.3;
pub const ZIP_END_CLEAR: f32 = 0.8;
pub const BODY_HEIGHT: f32 = 1.8;
/// The flaps of the Ember Wings, recharged on the ground and in a thermal.
pub const FLAPS: u8 = 3;
/// How high a campfire's heat rises, and over how many blocks under its top it fades.
pub const CAMPFIRE_HEAT: f32 = 24.0;

// The margins the modules are built with.

/// The part of a jump's reach a course asks at most, as The Maze: room for a jump not made at
/// the very edge.
pub const JUMP_SLACK: f32 = 0.8;
/// The share of a slope's speed-up a chute counts on.
pub const DOWNHILL_SHARE: f32 = 0.75;
/// What a wall a mantle climbs leaves of the mantle's reach over a jump's top.
pub const MANTLE_MARGIN: f32 = 0.5;
/// What a chimney's step leaves of two kicks and a mantle.
pub const KICK_MARGIN: f32 = 0.5;
/// The longest face of the normal lines (a ledge to rest on above it), and of the expert lines:
/// three fifths and nine tenths of the stamina.
pub const SAFE_CLIMB: i32 = 12;
pub const EXPERT_CLIMB: i32 = 18;
/// How far from the eyes an anchor is at most.
pub const ANCHOR_REACH: f32 = 15.0;
/// How far over a landing a bounce's top leaves the feet at least.
pub const BOUNCE_MARGIN: f32 = 1.5;
/// The blocks a glide goes for a block it sinks, against the wings' ten looking at the horizon,
/// and the height a flap is counted for, against its four.
pub const GLIDE_RATIO: f32 = 6.0;
pub const FLAP_HEIGHT: f32 = 3.0;
/// How high over a brazier a glide passes, at least and at most: within the full strength of
/// its thermal and a little over (`CAMPFIRE_HEAT` 24, fading over the top 16).
pub const THERMAL_LOW: f32 = 2.0;
pub const THERMAL_HIGH: f32 = 20.0;
const _: () = assert!(THERMAL_HIGH < CAMPFIRE_HEAT);

/// How long a jump is in the air before its feet come down `rise` blocks over where they left
/// (under them for a negative one); none when it does not rise that high.
pub fn airtime(rise: f32) -> Option<f32> {
    let under = JUMP_VELOCITY * JUMP_VELOCITY - 2.0 * GRAVITY * rise;
    (under >= 0.0).then(|| (JUMP_VELOCITY + under.sqrt()) / GRAVITY)
}

/// The top of a jump over where it left: 1.25 blocks.
pub fn jump_apex() -> f32 {
    JUMP_VELOCITY * JUMP_VELOCITY / (2.0 * GRAVITY)
}

/// The rise of a wall kick from where its speed up is spent: 1.35 blocks.
pub fn kick_rise() -> f32 {
    WALL_KICK_UP * WALL_KICK_UP / (2.0 * GRAVITY)
}

/// The widest gap of empty columns a jump at `speed` clears to a floor `rise` blocks higher (at
/// most 1), with the slack: the body may hang over both edges by almost half its width.
pub fn clears(speed: f32, rise: i32) -> i32 {
    airtime(rise as f32).map_or(0, |time| {
        ((speed * time * JUMP_SLACK + BODY_WIDTH - 0.2).floor()) as i32
    })
}

/// The speed a slide's long jump leaves at, out of a slide at `speed`.
pub fn long_jump(speed: f32) -> f32 {
    (speed * (1.0 + LONG_JUMP_BOOST)).min(LONG_JUMP_TOP_SPEED.max(speed))
}

/// The speed of a slide started from a sprint at the top of a chute of `run` columns going down
/// `drop` blocks, at its foot: the slope's speed-up counted at `DOWNHILL_SHARE`, against the
/// friction.
pub fn downhill(run: i32, drop: i32) -> f32 {
    let slope = drop as f32 / run as f32;
    let gain = SLIDE_DOWNHILL * slope * DOWNHILL_SHARE;
    let mut speed = SPRINT * SLIDE_START_BOOST;
    let step = 0.01;
    let mut along = 0.0;
    while along < run as f32 {
        let pull = gain - SLIDE_FRICTION * speed - SLIDE_FRICTION_FLOOR;
        speed = (speed + pull / speed * step).min(SLIDE_TOP_SPEED);
        along += step;
    }
    speed
}

/// The speed a jump of `kind` leaves the ground at.
pub fn jump_speed(kind: crate::Jump) -> f32 {
    match kind {
        crate::Jump::Sprint => SPRINT,
        crate::Jump::Long => long_jump(SPRINT * SLIDE_START_BOOST),
        crate::Jump::Downhill { run, drop } => long_jump(downhill(run, drop)),
    }
}

/// The widest gap a sprinting jump clears on the level, and the widest a slide's long jump
/// clears.
pub fn sprint_gap() -> i32 {
    clears(SPRINT, 0)
}

pub fn long_jump_gap() -> i32 {
    clears(jump_speed(crate::Jump::Long), 0)
}

/// Whether a jump at `speed` across `gap` columns reaches a wall `rise` blocks higher (2) low
/// enough for a mantle to climb it: the body's front at the wall while the feet are within the
/// mantle's reach of its top, with a margin of 0.2.
pub fn jumps_into_mantle(speed: f32, gap: i32, rise: i32) -> bool {
    let to_wall = gap as f32 - BODY_WIDTH / 2.0;
    let time = to_wall / (speed * JUMP_SLACK);
    let feet = JUMP_VELOCITY * time - GRAVITY / 2.0 * time * time;
    feet >= rise as f32 - MANTLE_MAX_RISE + 0.2
}

/// The highest a bounce throws feet that fell `fallen` blocks onto a cap.
pub fn bounce(fallen: f32) -> f32 {
    (BOUNCE_HEIGHT + BOUNCE_GAIN * fallen.max(0.0)).min(BOUNCE_MAX_HEIGHT)
}

/// The tallest step of a chimney: a jump, two kicks and a mantle, less the margin (5.05).
pub fn chimney_step() -> f32 {
    jump_apex() + WALL_KICKS as f32 * kick_rise() + MANTLE_MAX_RISE - KICK_MARGIN
}
