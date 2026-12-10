//! The physics of the moves La Ligne Rouge is built on, as `shared::players` has them
//! (`constants.rs`, `air_moves.rs`), and how far each takes a runner: what the tests check every
//! gap of every circuit against. A copy, since the pack does not import the game: when the game's
//! numbers change, these follow.
//!
//! The heart of the game is the **chain**: a gap too wide for every move a runner has, which it
//! crosses only by striking targets down in the air, each kill giving its air jump and its dash
//! back (`players.recharge-moves`). [`fly`] flies a plan of moves through the air, kills
//! included; [`chain`] lays the targets of a chain where its reference flight dashes through
//! them, and [`reach_without_kills`] bounds what the best flight with no kill reaches.

/// The gravity, in blocks/s², and the velocity a jump starts with: a jump rises 1.25 blocks.
pub const GRAVITY: f32 = 30.0;
pub const JUMP_VELOCITY: f32 = 8.66;
/// A sprint, in blocks/s.
pub const SPRINT: f32 = 5.0 * 1.3;
/// The width of a body, and its height.
pub const BODY_WIDTH: f32 = 0.8;
pub const BODY_HEIGHT: f32 = 1.8;

/// The slide's start over a sprint, and the long jump out of it (`LONG_JUMP_*`).
pub const SLIDE_START_BOOST: f32 = 1.05;
pub const LONG_JUMP_BOOST: f32 = 0.1;
pub const LONG_JUMP_TOP_SPEED: f32 = 13.0;
/// The highest a mantle climbs over the feet.
pub const MANTLE_MAX_RISE: f32 = 1.6;
/// A wall kick's speed up, and the kicks a touch of the ground gives.
pub const WALL_KICK_UP: f32 = 9.0;
pub const WALL_KICKS: i32 = 2;
/// The air jumps of the Gust Anklet a touch of the ground gives.
pub const AIR_JUMPS: u32 = 1;
/// The Dash Bracer: its speed, how long it lasts, the speed it leaves the runner at, and its
/// cooldown. A dash in the air holds the runner level.
pub const DASH_SPEED: f32 = 25.0;
pub const DASH_MS: u32 = 200;
pub const DASH_EXIT: f32 = 9.0;
pub const DASH_COOLDOWN_MS: u32 = 1200;
/// How long after leaving an edge a jump is still taken.
pub const COYOTE_MS: u32 = 100;

// The margins the circuits are built with.

/// The part of a jump's reach a circuit asks at most, as The Maze: room for a jump not made at
/// the very edge.
pub const JUMP_SLACK: f32 = 0.8;
/// The part of the speed of a runner in the air the reference flight of a chain counts on,
/// outside its dashes (which go their five blocks whatever the runner does).
pub const CHAIN_SLACK: f32 = 0.85;
/// How long the reference flight of a chain waits after a kill before it jumps again: the tick
/// the server sees the kill in, and the runner's reaction.
pub const REACTION_S: f32 = 0.2;
/// What a chain's landing leaves of the reference flight's reach, in blocks.
pub const CHAIN_MARGIN: f32 = 1.0;
/// What a chimney's step leaves of two kicks and a mantle.
pub const KICK_MARGIN: f32 = 0.5;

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

/// The time a jump takes to its top.
pub fn to_apex() -> f32 {
    JUMP_VELOCITY / GRAVITY
}

/// The rise of a wall kick from where its speed up is spent: 1.35 blocks.
pub fn kick_rise() -> f32 {
    WALL_KICK_UP * WALL_KICK_UP / (2.0 * GRAVITY)
}

/// The widest gap of empty columns a plain jump at `speed` clears to a floor `rise` blocks
/// higher (at most 1), with the slack: the body may hang over both edges by almost half its
/// width.
pub fn clears(speed: f32, rise: i32) -> i32 {
    airtime(rise as f32).map_or(0, |time| {
        ((speed * time * JUMP_SLACK + BODY_WIDTH - 0.2).floor()) as i32
    })
}

/// The speed a slide's long jump leaves the flat at.
pub fn long_jump_speed() -> f32 {
    let speed = SPRINT * SLIDE_START_BOOST;
    (speed * (1.0 + LONG_JUMP_BOOST)).min(LONG_JUMP_TOP_SPEED.max(speed))
}

/// The widest gap a sprinting jump clears on the level, and the widest a slide's long jump
/// clears.
pub fn sprint_gap() -> i32 {
    clears(SPRINT, 0)
}

pub fn long_jump_gap() -> i32 {
    clears(long_jump_speed(), 0)
}

/// The tallest step of a chimney: a jump, two kicks and a mantle, less the margin (5.05).
pub fn chimney_step() -> f32 {
    jump_apex() + WALL_KICKS as f32 * kick_rise() + MANTLE_MAX_RISE - KICK_MARGIN
}

/// Whether a wall `rise` blocks high stands in the way of a runner: a jump and a mantle climb
/// it.
pub fn mantles(rise: i32) -> bool {
    jump_apex() + MANTLE_MAX_RISE >= rise as f32 + 0.5
}

/// A move of a flight, at a time since the jump that starts it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// The Gust Anklet's jump in the air, if one is left.
    AirJump,
    /// The Dash Bracer, level along the way, if it is ready and its air dash is left.
    Dash,
    /// A target struck down: the air jump and the dash given back, the cooldown over.
    Kill,
}

/// A point of a flight: its time since the jump, how far along the way and how high over the
/// floor it left its feet are, and whether it is dashing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub t: f32,
    pub x: f32,
    pub y: f32,
    pub dashing: bool,
}

/// Flies a sprinting jump off a floor, `plan` its moves in the air by time, until its feet come
/// down to `floor` blocks over where they left on the way down, or after four seconds: the
/// points of the flight, a millisecond apart. Outside its dashes the runner keeps its speed, at
/// least a sprint (what its keys give in the air), each at `slack` of the game's: the dashes
/// go their five blocks whatever the runner does.
pub fn fly(slack: f32, plan: &[(f32, Act)], floor: f32) -> Vec<Point> {
    let dt = 0.001;
    let keep = SPRINT * slack;
    let (mut x, mut y, mut vy, mut vx) = (0.0f32, 0.0f32, JUMP_VELOCITY, keep);
    let mut air_jumps = AIR_JUMPS;
    let mut dash_ready = true;
    let mut dash_left = 0.0f32;
    let mut points = Vec::new();
    let mut next = 0;
    let mut t = 0.0f32;
    while t < 4.0 {
        while next < plan.len() && plan[next].0 <= t {
            match plan[next].1 {
                Act::AirJump if air_jumps > 0 && dash_left <= 0.0 => {
                    air_jumps -= 1;
                    vy = JUMP_VELOCITY;
                }
                Act::Dash if dash_ready && dash_left <= 0.0 => {
                    dash_ready = false;
                    dash_left = DASH_MS as f32 / 1000.0;
                }
                Act::Kill => {
                    air_jumps = AIR_JUMPS;
                    dash_ready = true;
                }
                _ => {}
            }
            next += 1;
        }
        if dash_left > 0.0 {
            x += DASH_SPEED * dt;
            vy = 0.0;
            dash_left -= dt;
            if dash_left <= 0.0 {
                vx = (DASH_EXIT * slack).max(keep);
            }
        } else {
            vy -= GRAVITY * dt;
            y += vy * dt;
            x += vx.max(keep) * dt;
        }
        t += dt;
        points.push(Point {
            t,
            x,
            y,
            dashing: dash_left > 0.0,
        });
        if vy < 0.0 && y <= floor && dash_left <= 0.0 {
            break;
        }
    }
    points
}

/// Where a flight lands: how far along the way its feet come down to the floor, none when it
/// falls under it before (it ran out of time).
pub fn landing(points: &[Point], floor: f32) -> Option<f32> {
    let last = points.last()?;
    (last.y <= floor + 0.01).then_some(last.x)
}

/// The reference plan of a chain of `kills` targets: a jump, the air jump at its top, the dash at
/// the top of that; then for each target, struck down halfway through a dash, a moment to react
/// (`REACTION_S`) after the dash, the air jump given back, and the dash at its top. Returns the
/// plan, and the time each target is struck at.
pub fn chain_plan(kills: usize) -> (Vec<(f32, Act)>, Vec<f32>) {
    let apex = to_apex();
    let dash = DASH_MS as f32 / 1000.0;
    let mut plan = vec![(apex, Act::AirJump), (2.0 * apex, Act::Dash)];
    let mut strikes = Vec::new();
    let mut dash_at = 2.0 * apex;
    for _ in 0..kills {
        let strike = dash_at + dash / 2.0;
        strikes.push(strike);
        plan.push((strike, Act::Kill));
        let jump = dash_at + dash + REACTION_S;
        plan.push((jump, Act::AirJump));
        dash_at = jump + apex;
        plan.push((dash_at, Act::Dash));
    }
    (plan, strikes)
}

/// A chain laid along the way: the empty columns of its gap, and where its targets hang, each
/// as how far past the edge and how high over its floor the feet of the runner who strikes it
/// are.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    pub gap: i32,
    pub targets: Vec<(f32, f32)>,
}

/// Lays a chain of `kills` targets, level: the reference flight (`chain_plan`) at
/// `CHAIN_SLACK` of a sprint, its targets where it strikes them, and its gap what it clears
/// with `CHAIN_MARGIN` to spare.
pub fn chain(kills: usize) -> Chain {
    let (plan, strikes) = chain_plan(kills);
    let points = fly(CHAIN_SLACK, &plan, 0.0);
    let reach = landing(&points, 0.0).expect("the reference flight of a chain lands");
    let targets = strikes
        .iter()
        .map(|&strike| {
            let at = points
                .iter()
                .find(|point| point.t >= strike)
                .expect("a strike within the flight");
            (at.x, at.y)
        })
        .collect();
    Chain {
        gap: (reach - CHAIN_MARGIN).floor() as i32,
        targets,
    }
}

/// The farthest a runner goes along the way over the void with no kill, from a floor to the
/// same level, bounded from above: every move it has at once, each at its best. Two dashes of
/// five blocks (one on the ground off the edge, and the air dash its cooldown lets it make
/// before it falls too low); outside them never faster than a dash's exit, nor than a long jump;
/// in the air at most as long as a jump in the coyote time, its air jump at the top, and the
/// fall from there to as low as a mantle still catches the far edge; and its body over both
/// edges.
pub fn reach_without_kills() -> f32 {
    let dash = DASH_SPEED * DASH_MS as f32 / 1000.0;
    let fastest = DASH_EXIT.max(long_jump_speed()).max(SPRINT);
    let fall = 2.0 * jump_apex() + MANTLE_MAX_RISE;
    let air = COYOTE_MS as f32 / 1000.0 + 2.0 * to_apex() + (2.0 * fall / GRAVITY).sqrt();
    2.0 * dash + fastest * air + BODY_WIDTH
}
