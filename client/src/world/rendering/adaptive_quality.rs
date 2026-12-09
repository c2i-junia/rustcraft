//! The target frame rate (`GraphicsSettings::target_fps`): while the player plays, the game
//! lowers what it draws a step at a time until the frames hold the target, and raises it back
//! toward the player's settings once there is room again.
//!
//! The settings the player chose are the ceiling (`VideoCeiling`): the Video tab shows and
//! changes them, the keys of the render distance change them, and they are what `video.ron`
//! holds. `GraphicsSettings`, `RenderDistance` and `CloudStyle` are what is drawn: the ceiling,
//! lowered by the steps the controller took (`apply_video_quality_system`). Every system of the
//! game reads those, and only that system writes them. A change of the ceiling that touches what
//! the controller lowers (`VideoQuality::same_adapted`) drops every step: what the player chose
//! shows at once, and the controller adapts again from there.
//!
//! The steps make a ladder (`ladder`), from the ceiling down to the least the controller draws,
//! in the order of `LADDER`: first what costs nothing to change and is seen the least, last what
//! the player sees the most or what is slow to change back. Each rung (`Rung`) lowers one setting
//! by a notch, and says how long the game takes to settle after it and how long the frames must
//! have room before it is undone (`Rung::timing`). The ladder is a function of the ceiling: going
//! down a step and up a step are each other's mirror.
//!
//! The controller (`Controller`) is pure: it is given the time of each frame and says when to
//! move. It measures the mean frame time of the last second, the hitches left out, and lowers a
//! step once it has been over the target by 12 % for 2 seconds (1 second when 45 % over); it
//! raises a step once it has been under the target by 18 % for the rung's time. With the vertical
//! sync at a rate the target reaches, the frames never show their room: then a step up is tried
//! after a long steady while, and taken back at once if the frames slow down in the seconds after,
//! each failure doubling the wait of the next try.

use std::collections::VecDeque;

use bevy::prelude::*;
use bevy::render::renderer::RenderAdapterInfo;
use bevy::window::{Monitor, OnMonitor, PrimaryMonitor, PrimaryWindow};
use serde::{Deserialize, Serialize};
use shared::{GameFolderPaths, MIN_RENDER_DISTANCE};

use crate::state::GameState;
use crate::ui::hud::UIMode;
use crate::world::clouds::mesh::CloudStyle;

use super::graphics::{
    apply_graphics_settings_system, GraphicsSettings, Multisampling, ShaderQuality, VerticalSync,
    MIN_RENDER_SCALE,
};
use super::render_distance::{write_video_settings, RenderDistance, ServerRenderDistanceLimit};
use crate::world::BiomeBlend;

/// The frame rate the player wants held, a video setting saved in `video.ron`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TargetFps {
    /// The game draws what the player chose, however slow.
    #[default]
    Off,
    Fps30,
    Fps45,
    Fps60,
    Fps90,
    Fps120,
}

impl TargetFps {
    /// Every choice, in the order of the control.
    pub const ALL: [TargetFps; 6] = [
        TargetFps::Off,
        TargetFps::Fps30,
        TargetFps::Fps45,
        TargetFps::Fps60,
        TargetFps::Fps90,
        TargetFps::Fps120,
    ];

    /// The frames a second held, or `None` when off.
    pub fn fps(self) -> Option<u32> {
        match self {
            TargetFps::Off => None,
            TargetFps::Fps30 => Some(30),
            TargetFps::Fps45 => Some(45),
            TargetFps::Fps60 => Some(60),
            TargetFps::Fps90 => Some(90),
            TargetFps::Fps120 => Some(120),
        }
    }
}

/// What the controller lowers, and the rest of the video settings: the player's ceiling, or what
/// is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VideoQuality {
    pub graphics: GraphicsSettings,
    pub render_distance: RenderDistance,
    pub clouds: CloudStyle,
}

impl VideoQuality {
    /// Whether `self` and `other` are the same in all the controller lowers, and in what it is
    /// steered by (the target and the vertical sync).
    pub fn same_adapted(&self, other: &VideoQuality) -> bool {
        let (a, b) = (&self.graphics, &other.graphics);
        a.msaa == b.msaa
            && a.render_scale == b.render_scale
            && a.effects == b.effects
            && a.shaders == b.shaders
            && a.shadows == b.shadows
            && a.target_fps == b.target_fps
            && a.vsync == b.vsync
            && self.render_distance == other.render_distance
            && self.clouds == other.clouds
    }
}

/// The video settings the player chose, saved in `video.ron`: the most the game draws. Read and
/// written by the Video tab and the keys of the render distance; what is drawn is
/// `GraphicsSettings`, `RenderDistance` and `CloudStyle`, this lowered by the target frame rate.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Deref, DerefMut)]
pub struct VideoCeiling(pub VideoQuality);

impl VideoCeiling {
    pub fn new(
        graphics: GraphicsSettings,
        render_distance: RenderDistance,
        clouds: CloudStyle,
    ) -> Self {
        Self(VideoQuality {
            graphics,
            render_distance,
            clouds,
        })
    }

    /// Writes the ceiling and the biome blend to `video.ron` (`write_video_settings`).
    pub fn save(&self, blend: &BiomeBlend, paths: &GameFolderPaths) {
        write_video_settings(
            &self.render_distance,
            self.clouds,
            blend,
            &self.graphics,
            paths,
        );
    }
}

/// The least render scale the controller goes to, in percent.
pub const MIN_ADAPTIVE_RENDER_SCALE: u32 = MIN_RENDER_SCALE;

/// The notch of a render scale step, in percent: 100, 90, 80...
pub const RENDER_SCALE_NOTCH: u32 = 10;

/// The render scale a step down of the shaders brings back, at most the player's: the frames the
/// shaders spare are spent on a sharper picture, which the next steps lower again if need be.
pub const SHADER_STEP_RENDER_SCALE: u32 = 85;

/// The least render distance the controller goes to, in chunks.
pub const MIN_ADAPTIVE_RENDER_DISTANCE: u32 = 4;

/// The chunks a render distance step takes off.
pub const RENDER_DISTANCE_NOTCH: u32 = 2;

/// A setting the controller lowers by a notch at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rung {
    /// The smoothing of the edges off, where it smooths: with the shaders off.
    Msaa,
    /// The render scale, `RENDER_SCALE_NOTCH` lower, down to `MIN_ADAPTIVE_RENDER_SCALE`.
    RenderScale,
    /// The clouds, from fancy to fast to none.
    Clouds,
    /// The swaying plants and the rippling water off.
    Effects,
    /// The shaders a quality lower, and the render scale brought back up to
    /// `SHADER_STEP_RENDER_SCALE`.
    Shaders,
    /// The render distance `RENDER_DISTANCE_NOTCH` chunks shorter, down to
    /// `MIN_ADAPTIVE_RENDER_DISTANCE`.
    RenderDistance,
    /// The shadows off: turned on again, they draw every chunk into new entities.
    Shadows,
}

/// The order the controller lowers in: at each step, the first rung that can lower. So the
/// render scale goes down before the clouds, and again after each step of the shaders, which
/// brings it back up. The smooth lighting is never lowered: it meshes every chunk again.
pub const LADDER: [Rung; 7] = [
    Rung::Msaa,
    Rung::RenderScale,
    Rung::Clouds,
    Rung::Effects,
    Rung::Shaders,
    Rung::RenderDistance,
    Rung::Shadows,
];

/// How long the game takes to settle after a rung moves, and how long the frames must have room
/// before it is undone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RungTiming {
    /// The seconds after a step of this rung, either way, whose frames are not measured: the
    /// hitch of the change itself (the pipelines of the shaders, the chunks loaded or drawn
    /// again).
    pub settle: f32,
    /// The seconds the frames must have room before a step of this rung is undone.
    pub restore_after: f32,
}

impl Rung {
    pub const fn timing(self) -> RungTiming {
        let (settle, restore_after) = match self {
            Rung::Msaa => (1.0, 6.0),
            Rung::RenderScale => (0.5, 4.0),
            Rung::Clouds | Rung::Effects => (1.0, 8.0),
            Rung::Shaders => (2.5, 20.0),
            Rung::RenderDistance => (3.0, 15.0),
            Rung::Shadows => (3.0, 30.0),
        };
        RungTiming {
            settle,
            restore_after,
        }
    }

    /// The name of the rung in the debug overlay.
    pub fn name(self) -> &'static str {
        match self {
            Rung::Msaa => "MSAA",
            Rung::RenderScale => "render scale",
            Rung::Clouds => "clouds",
            Rung::Effects => "effects",
            Rung::Shaders => "shaders",
            Rung::RenderDistance => "render distance",
            Rung::Shadows => "shadows",
        }
    }

    /// `quality` a notch lower on this rung, or `None` when it is as low as the rung goes.
    fn lower(
        self,
        quality: &VideoQuality,
        ceiling: &VideoQuality,
        context: LadderContext,
    ) -> Option<VideoQuality> {
        let mut lower = *quality;
        let graphics = &mut lower.graphics;
        match self {
            Rung::Msaa => {
                // With the shaders, the edges are smoothed otherwise: the setting changes nothing
                if graphics.shaders != ShaderQuality::Off
                    || !graphics.msaa.enabled(context.integrated)
                {
                    return None;
                }
                graphics.msaa = Multisampling::Off;
            }
            Rung::RenderScale => {
                if graphics.render_scale <= MIN_ADAPTIVE_RENDER_SCALE {
                    return None;
                }
                let notch = (graphics.render_scale - 1) / RENDER_SCALE_NOTCH * RENDER_SCALE_NOTCH;
                graphics.render_scale = notch.max(MIN_ADAPTIVE_RENDER_SCALE);
            }
            Rung::Clouds => {
                lower.clouds = match lower.clouds {
                    CloudStyle::Fancy => CloudStyle::Fast,
                    CloudStyle::Fast => CloudStyle::Off,
                    CloudStyle::Off => return None,
                };
            }
            Rung::Effects => {
                if !graphics.effects {
                    return None;
                }
                graphics.effects = false;
            }
            Rung::Shaders => {
                let index = ShaderQuality::ALL
                    .iter()
                    .position(|&shaders| shaders == graphics.shaders)?;
                graphics.shaders = *ShaderQuality::ALL.get(index.checked_sub(1)?)?;
                let restored = SHADER_STEP_RENDER_SCALE.min(ceiling.graphics.render_scale);
                graphics.render_scale = graphics.render_scale.max(restored);
            }
            Rung::RenderDistance => {
                let floor = MIN_ADAPTIVE_RENDER_DISTANCE.max(MIN_RENDER_DISTANCE);
                // From what the server grants: a step under its limit would change nothing
                let granted = lower
                    .render_distance
                    .distance
                    .min(context.server_limit.unwrap_or(u32::MAX));
                if granted <= floor {
                    return None;
                }
                lower.render_distance.distance =
                    granted.saturating_sub(RENDER_DISTANCE_NOTCH).max(floor);
            }
            Rung::Shadows => {
                if !graphics.shadows {
                    return None;
                }
                graphics.shadows = false;
            }
        }
        Some(lower)
    }
}

/// What the ladder depends on besides the ceiling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LadderContext {
    /// Whether the GPU is integrated, where `Multisampling::Auto` is already off.
    pub integrated: bool,
    /// The largest render distance the server grants (`ServerRenderDistanceLimit`).
    pub server_limit: Option<u32>,
}

/// A step of the ladder: what is drawn there, and the rung that lowered the step above to it
/// (`None` for the ceiling, the first step).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub rung: Option<Rung>,
    pub quality: VideoQuality,
}

/// Every step from `ceiling` down: at each, the first rung of `LADDER` that can lower.
pub fn ladder(ceiling: &VideoQuality, context: LadderContext) -> Vec<Step> {
    let mut steps = vec![Step {
        rung: None,
        quality: *ceiling,
    }];
    // Each rung lowers a finite way, and only the shaders' steps raise the render scale: a bound
    // only against a mistake
    for _ in 0..256 {
        let last = steps[steps.len() - 1].quality;
        let Some(step) = LADDER.iter().find_map(|&rung| {
            rung.lower(&last, ceiling, context).map(|quality| Step {
                rung: Some(rung),
                quality,
            })
        }) else {
            break;
        };
        steps.push(step);
    }
    steps
}

/// The frames are slow over the target by this much...
pub const DOWN_RATIO: f32 = 1.12;
/// ...for this long, and a step is taken down.
pub const SLOW_SECS: f32 = 2.0;
/// Over the target by this much...
pub const SEVERE_RATIO: f32 = 1.45;
/// ...a step is taken down sooner.
pub const SEVERE_SECS: f32 = 1.0;
/// Under the target by this much for the rung's `restore_after`, and a step is taken up.
pub const UP_RATIO: f32 = 0.82;
/// The seconds of frames measured, their mean the smoothed frame time.
pub const WINDOW_SECS: f32 = 1.0;
/// The seconds of frames needed before the mean is read.
pub const MIN_WINDOW_SECS: f32 = 0.5;
/// A frame longer than this many times the median is a hitch, left out of the mean.
pub const OUTLIER_RATIO: f32 = 3.0;
/// The most a frame counts for in the durations, so that one freeze weighs as a short frame.
const MAX_COUNTED_FRAME: f32 = 0.1;
/// When the frames cannot show their room (the vertical sync at the target), the seconds of
/// steady frames after which a step up is tried.
pub const PROBE_AFTER_SECS: f32 = 12.0;
/// The seconds after a step up in which slow frames take it back at once.
pub const PROBATION_SECS: f32 = 8.0;
/// The seconds of slow frames that take back a step up in its probation.
pub const PROBATION_FAIL_SECS: f32 = 0.75;
/// The most the wait before a step up is multiplied by after failures.
pub const MAX_BACKOFF: f32 = 16.0;
/// The seconds not measured after entering a world, while the first chunks load and mesh.
pub const WARMUP_SECS: f32 = 5.0;
/// The seconds not measured after a pause, a menu or the window out of focus.
pub const RESUME_SECS: f32 = 1.0;
/// The seconds not measured after the player changed a setting the controller lowers.
pub const CHANGE_SECS: f32 = 2.0;

/// The frame time the controller holds the frames to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    /// The target frame time, in milliseconds.
    pub target_ms: f32,
    /// Whether the frames cannot show their room, the vertical sync holding them at the target:
    /// a step up is then tried after a steady while (`PROBE_AFTER_SECS`).
    pub probe: bool,
}

impl Budget {
    /// The budget of `fps` frames a second. With the vertical sync on a screen of `refresh_ms`
    /// a frame, no frame is faster than the screen: a target over its rate is its rate, and when
    /// the screen's frame is not under `UP_RATIO` of the target, the room is probed. A screen of
    /// an unknown rate is probed.
    pub fn new(fps: u32, vsync: bool, refresh_ms: Option<f32>) -> Self {
        let mut target_ms = 1000.0 / fps.max(1) as f32;
        let refresh_ms = refresh_ms.filter(|ms| ms.is_finite() && *ms > 0.0);
        if vsync {
            if let Some(refresh_ms) = refresh_ms {
                target_ms = target_ms.max(refresh_ms);
            }
        }
        let probe = vsync && refresh_ms.is_none_or(|refresh| refresh >= target_ms * UP_RATIO);
        Self { target_ms, probe }
    }
}

/// A move of the controller on the ladder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Down,
    Up,
}

/// Where the controller stands on the ladder, and what it measured of the last frames.
#[derive(Clone, Debug)]
pub struct Controller {
    /// The step of the ladder drawn, 0 the ceiling.
    level: usize,
    /// The times of the last frames, in seconds, `WINDOW_SECS` of them.
    frames: VecDeque<f32>,
    /// Their sum.
    window: f32,
    /// The seconds left before the frames are measured.
    settle: f32,
    /// How long the smoothed frame time has been over `DOWN_RATIO`, over `SEVERE_RATIO`, under
    /// `UP_RATIO` and at most `DOWN_RATIO` of the target.
    slow_for: f32,
    severe_for: f32,
    fast_for: f32,
    steady_for: f32,
    /// The seconds left of the probation of the last step up.
    probation: f32,
    /// What the wait before a step up is multiplied by, doubled by each step up taken back.
    backoff: f32,
}

impl Default for Controller {
    fn default() -> Self {
        Self {
            level: 0,
            frames: VecDeque::new(),
            window: 0.0,
            settle: 0.0,
            slow_for: 0.0,
            severe_for: 0.0,
            fast_for: 0.0,
            steady_for: 0.0,
            probation: 0.0,
            backoff: 1.0,
        }
    }
}

impl Controller {
    /// The step of the ladder drawn, 0 the ceiling.
    pub fn level(&self) -> usize {
        self.level
    }

    /// Whether a step up is on trial.
    pub fn on_probation(&self) -> bool {
        self.probation > 0.0
    }

    /// What the wait before a step up is multiplied by.
    pub fn backoff(&self) -> f32 {
        self.backoff
    }

    /// Back to the ceiling, the frames not measured for `grace` seconds.
    pub fn reset(&mut self, grace: f32) {
        *self = Self {
            settle: grace,
            ..Self::default()
        };
    }

    /// Keeps the step, and forgets the frames: the next are measured after `grace` seconds.
    pub fn hold(&mut self, grace: f32) {
        self.forget_frames();
        self.probation = 0.0;
        self.settle = self.settle.max(grace);
    }

    /// Keeps the level within a ladder of `steps` steps.
    pub fn clamp(&mut self, steps: usize) {
        self.level = self.level.min(steps.saturating_sub(1));
    }

    fn forget_frames(&mut self) {
        self.frames.clear();
        self.window = 0.0;
        self.slow_for = 0.0;
        self.severe_for = 0.0;
        self.fast_for = 0.0;
        self.steady_for = 0.0;
    }

    /// The mean time of the frames measured, in milliseconds, the hitches left out, once
    /// `MIN_WINDOW_SECS` of them were.
    pub fn smoothed_ms(&self) -> Option<f32> {
        if self.window < MIN_WINDOW_SECS || self.frames.is_empty() {
            return None;
        }
        let mut sorted: Vec<f32> = self.frames.iter().copied().collect();
        sorted.sort_by(f32::total_cmp);
        let limit = sorted[sorted.len() / 2] * OUTLIER_RATIO;
        let (sum, count) = sorted
            .iter()
            .filter(|&&frame| frame <= limit)
            .fold((0.0, 0), |(sum, count), frame| (sum + frame, count + 1));
        (count > 0).then(|| sum / count as f32 * 1000.0)
    }

    /// Counts a frame of `dt` seconds against `budget`, on `ladder`, and moves a step when the
    /// frames say so.
    pub fn tick(&mut self, dt: f32, budget: Budget, ladder: &[Step]) -> Option<Move> {
        self.clamp(ladder.len());
        if !dt.is_finite() || dt <= 0.0 {
            return None;
        }
        if self.settle > 0.0 {
            self.settle -= dt;
            return None;
        }
        self.frames.push_back(dt);
        self.window += dt;
        while self.frames.len() > 1 && self.window - self.frames[0] >= WINDOW_SECS {
            self.window -= self.frames.pop_front().unwrap_or_default();
        }
        let ms = self.smoothed_ms()?;
        let counted = dt.min(MAX_COUNTED_FRAME);
        let grow = |time: &mut f32, condition: bool| {
            *time = if condition { *time + counted } else { 0.0 };
        };
        grow(&mut self.slow_for, ms > budget.target_ms * DOWN_RATIO);
        grow(&mut self.severe_for, ms > budget.target_ms * SEVERE_RATIO);
        grow(&mut self.fast_for, ms < budget.target_ms * UP_RATIO);
        grow(&mut self.steady_for, ms <= budget.target_ms * DOWN_RATIO);
        let probation = self.probation > 0.0;
        if probation {
            self.probation -= counted;
            if self.probation <= 0.0 {
                // The step up held
                self.backoff = (self.backoff / 2.0).max(1.0);
            }
        }

        let bottom = ladder.len().saturating_sub(1);
        let failed = probation && self.slow_for >= PROBATION_FAIL_SECS;
        if self.level < bottom
            && (failed || self.slow_for >= SLOW_SECS || self.severe_for >= SEVERE_SECS)
        {
            if failed {
                self.backoff = (self.backoff * 2.0).min(MAX_BACKOFF);
            }
            // When frame time is more than double the target, cross two consecutive render-scale
            // notches in one step so starting far below target converges promptly.
            let jump_scale = !failed
                && ms > budget.target_ms * 2.0
                && self.level + 2 <= bottom
                && ladder[self.level + 1].rung == Some(Rung::RenderScale)
                && ladder[self.level + 2].rung == Some(Rung::RenderScale);
            self.level += if jump_scale { 2 } else { 1 };
            self.moved(ladder[self.level].rung);
            self.probation = 0.0;
            return Some(Move::Down);
        }

        if self.level > 0 && !probation {
            let rung = ladder[self.level].rung;
            let timing = rung.map_or(RungTiming::default_up(), Rung::timing);
            let wait = timing.restore_after * self.backoff;
            let probe_wait = timing.restore_after.max(PROBE_AFTER_SECS) * self.backoff;
            if self.fast_for >= wait || (budget.probe && self.steady_for >= probe_wait) {
                self.level -= 1;
                self.moved(rung);
                self.probation = PROBATION_SECS;
                return Some(Move::Up);
            }
        }
        None
    }

    /// After a step of `rung`: the frames are measured again once it settled.
    fn moved(&mut self, rung: Option<Rung>) {
        self.forget_frames();
        self.settle = rung.map_or(0.0, |rung| rung.timing().settle);
    }
}

impl RungTiming {
    /// A step of no rung, which the ladder never has past the first.
    const fn default_up() -> Self {
        Self {
            settle: 0.0,
            restore_after: 0.0,
        }
    }
}

/// The controller of the target frame rate and the ladder it stands on.
#[derive(Resource, Default)]
pub struct AdaptiveQuality {
    pub controller: Controller,
    ladder: Vec<Step>,
    /// The ceiling and the context the ladder was made of.
    made_of: Option<(VideoQuality, LadderContext)>,
    /// The budget of the last frame measured, for the debug overlay.
    pub budget: Option<Budget>,
    /// The last move, and the rung it moved.
    pub last_move: Option<(Move, Rung)>,
}

impl AdaptiveQuality {
    /// The step drawn, 0 the ceiling.
    pub fn level(&self) -> usize {
        self.controller.level()
    }

    /// The steps under the ceiling.
    pub fn depth(&self) -> usize {
        self.ladder.len().saturating_sub(1)
    }

    /// What is drawn at the step the controller stands on, once a ladder was made.
    pub fn quality(&self) -> Option<&VideoQuality> {
        self.ladder
            .get(self.controller.level())
            .map(|step| &step.quality)
    }

    /// Whether the ladder must be made again for `ceiling` in `context`.
    fn stale(&self, ceiling: &VideoQuality, context: LadderContext) -> bool {
        self.made_of != Some((*ceiling, context))
    }

    /// Makes the ladder of `ceiling` in `context` again if it changed. A change of what the
    /// controller lowers takes it back to the ceiling: what the player chose shows at once.
    pub fn refresh(&mut self, ceiling: &VideoQuality, context: LadderContext) {
        if !self.stale(ceiling, context) {
            return;
        }
        if let Some((before, _)) = &self.made_of {
            if !before.same_adapted(ceiling) {
                self.controller.reset(CHANGE_SECS);
                self.last_move = None;
            }
        }
        if ceiling.graphics.target_fps == TargetFps::Off {
            self.controller.reset(0.0);
            self.last_move = None;
        }
        self.ladder = ladder(ceiling, context);
        self.made_of = Some((*ceiling, context));
        self.controller.clamp(self.ladder.len());
    }

    /// Counts a frame of `dt` seconds against `budget`.
    pub fn tick(&mut self, dt: f32, budget: Budget) -> Option<Move> {
        self.budget = Some(budget);
        let moved = self.controller.tick(dt, budget, &self.ladder)?;
        // Down, the rung of the step reached; up, the rung of the step left
        let rung = match moved {
            Move::Down => self.ladder[self.level()].rung,
            Move::Up => self.ladder[self.level() + 1].rung,
        };
        if let Some(rung) = rung {
            self.last_move = Some((moved, rung));
        }
        Some(moved)
    }
}

pub fn adaptive_quality_plugin(app: &mut App) {
    // The ceiling is loaded from `video.ron` by `add_client`
    app.init_resource::<VideoCeiling>()
        .init_resource::<AdaptiveQuality>()
        .add_systems(
            Update,
            (
                adapt_quality_system.run_if(in_state(GameState::Game)),
                apply_video_quality_system,
            )
                .chain()
                .before(apply_graphics_settings_system),
        )
        // The first chunks load and mesh: not measured
        .add_systems(
            OnEnter(GameState::Game),
            |mut adaptive: ResMut<AdaptiveQuality>| {
                adaptive.controller.reset(WARMUP_SECS);
                adaptive.last_move = None;
            },
        )
        // The menus and the next world start from the ceiling
        .add_systems(
            OnExit(GameState::Game),
            |mut adaptive: ResMut<AdaptiveQuality>| {
                adaptive.controller.reset(0.0);
                adaptive.last_move = None;
            },
        );
}

/// The context of the ladder: the GPU and the server of the session.
fn ladder_context(
    adapter: Option<&RenderAdapterInfo>,
    limit: Option<&ServerRenderDistanceLimit>,
) -> LadderContext {
    LadderContext {
        integrated: adapter
            .is_some_and(|adapter| adapter.device_type == wgpu::DeviceType::IntegratedGpu),
        server_limit: limit.map(|limit| limit.0),
    }
}

/// The time of a frame of the screen the window is on, in milliseconds, or of the primary
/// screen when the window's is not known.
fn refresh_ms(
    window: Option<&OnMonitor>,
    monitors: &Query<(&Monitor, Has<PrimaryMonitor>)>,
) -> Option<f32> {
    let of = |monitor: &Monitor| {
        monitor
            .refresh_rate_millihertz
            .filter(|&rate| rate > 0)
            .map(|rate| 1_000_000.0 / rate as f32)
    };
    window
        .and_then(|on| monitors.get(on.0).ok())
        .and_then(|(monitor, _)| of(monitor))
        .or_else(|| {
            monitors
                .iter()
                .find(|(_, primary)| *primary)
                .and_then(|(monitor, _)| of(monitor))
        })
}

/// Measures the frame while the player plays, and moves the controller a step when the frames
/// say so. Not in a menu, a dialog or with the window out of focus: the frames are then not the
/// game's.
#[allow(clippy::too_many_arguments)]
pub fn adapt_quality_system(
    time: Res<Time<Real>>,
    ceiling: Res<VideoCeiling>,
    ui_mode: Option<Res<UIMode>>,
    windows: Query<(&Window, Option<&OnMonitor>), With<PrimaryWindow>>,
    monitors: Query<(&Monitor, Has<PrimaryMonitor>)>,
    (adapter, limit): (
        Option<Res<RenderAdapterInfo>>,
        Option<Res<ServerRenderDistanceLimit>>,
    ),
    mut adaptive: ResMut<AdaptiveQuality>,
) {
    let Some(fps) = ceiling.graphics.target_fps.fps() else {
        return;
    };
    adaptive.refresh(
        &ceiling,
        ladder_context(adapter.as_deref(), limit.as_deref()),
    );
    let window = windows.single().ok();
    let focused = window.is_none_or(|(window, _)| window.focused);
    let playing = ui_mode.is_none_or(|mode| *mode == UIMode::Closed);
    if !(focused && playing) {
        adaptive.controller.hold(RESUME_SECS);
        return;
    }
    let refresh = refresh_ms(window.and_then(|(_, on)| on), &monitors);
    let budget = Budget::new(fps, ceiling.graphics.vsync == VerticalSync::On, refresh);
    if let Some(moved) = adaptive.tick(time.delta_secs(), budget) {
        let level = adaptive.level();
        let depth = adaptive.depth();
        let rung = adaptive.last_move.map_or("", |(_, rung)| rung.name());
        info!("Target {fps} FPS: a step {moved:?} ({rung}), now {level} of {depth} under the settings");
    }
}

/// Draws the ceiling lowered by the steps of the controller: writes into `GraphicsSettings`,
/// `RenderDistance` and `CloudStyle` what changed of it since the last frame, whether the ceiling
/// or the step. Only what changed: a setting written there by other means (a test) stays until
/// the ceiling or the step changes it.
#[allow(clippy::too_many_arguments)]
pub fn apply_video_quality_system(
    ceiling: Res<VideoCeiling>,
    (adapter, limit): (
        Option<Res<RenderAdapterInfo>>,
        Option<Res<ServerRenderDistanceLimit>>,
    ),
    mut adaptive: ResMut<AdaptiveQuality>,
    mut applied: Local<Option<VideoQuality>>,
    mut graphics: ResMut<GraphicsSettings>,
    mut render_distance: ResMut<RenderDistance>,
    mut clouds: ResMut<CloudStyle>,
) {
    let context = ladder_context(adapter.as_deref(), limit.as_deref());
    if adaptive.stale(&ceiling, context) {
        adaptive.refresh(&ceiling, context);
    }
    let now = adaptive.quality().copied().unwrap_or(ceiling.0);
    let Some(before) = applied.replace(now) else {
        // What was loaded with the ceiling is drawn at the start
        return;
    };
    if before == now {
        return;
    }
    let mut drawn = VideoQuality {
        graphics: *graphics,
        render_distance: *render_distance,
        clouds: *clouds,
    };
    carry_changes(&before, &now, &mut drawn);
    graphics.set_if_neq(drawn.graphics);
    render_distance.set_if_neq(drawn.render_distance);
    clouds.set_if_neq(drawn.clouds);
}

/// Writes into `drawn` each setting that changed from `before` to `now`.
pub fn carry_changes(before: &VideoQuality, now: &VideoQuality, drawn: &mut VideoQuality) {
    macro_rules! carry {
        ($($field:ident),* $(,)?) => {{
            // Every field, or this does not compile: a new setting must be carried too
            let GraphicsSettings { $($field: _),* } = now.graphics;
            $(
                if before.graphics.$field != now.graphics.$field {
                    drawn.graphics.$field = now.graphics.$field;
                }
            )*
        }};
    }
    carry!(
        smooth_lighting,
        brightness,
        shadows,
        effects,
        shaders,
        vsync,
        perf_report,
        telemetry,
        preload,
        msaa,
        render_scale,
        target_fps,
    );
    if before.render_distance != now.render_distance {
        drawn.render_distance = now.render_distance;
    }
    if before.clouds != now.clouds {
        drawn.clouds = now.clouds;
    }
}

/// What is drawn lower than the ceiling, in words, for the debug overlay: "scale 70%, clouds
/// Fast, shaders Medium".
pub fn lowered_words(ceiling: &VideoQuality, drawn: &VideoQuality) -> String {
    let (c, d) = (&ceiling.graphics, &drawn.graphics);
    let mut words = Vec::new();
    if c.msaa != d.msaa {
        words.push("MSAA off".to_string());
    }
    if c.render_scale != d.render_scale {
        words.push(format!("scale {}%", d.render_scale));
    }
    if ceiling.clouds != drawn.clouds {
        words.push(format!("clouds {:?}", drawn.clouds));
    }
    if c.effects != d.effects {
        words.push("effects off".to_string());
    }
    if c.shaders != d.shaders {
        words.push(format!("shaders {:?}", d.shaders));
    }
    if ceiling.render_distance != drawn.render_distance {
        words.push(format!("distance {}", drawn.render_distance.distance));
    }
    if c.shadows != d.shadows {
        words.push("shadows off".to_string());
    }
    words.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The most the player can choose: every rung has steps to take.
    fn high() -> VideoQuality {
        VideoQuality {
            graphics: GraphicsSettings {
                shaders: ShaderQuality::Ultra,
                target_fps: TargetFps::Fps60,
                vsync: VerticalSync::Off,
                ..default()
            },
            render_distance: RenderDistance { distance: 12 },
            clouds: CloudStyle::Fancy,
        }
    }

    const NO_CONTEXT: LadderContext = LadderContext {
        integrated: false,
        server_limit: None,
    };

    /// Whether `quality` draws nothing more than `ceiling` in any setting the controller lowers.
    fn within(quality: &VideoQuality, ceiling: &VideoQuality) -> bool {
        let rank = |shaders| ShaderQuality::ALL.iter().position(|&q| q == shaders);
        let clouds = |style| {
            [CloudStyle::Off, CloudStyle::Fast, CloudStyle::Fancy]
                .iter()
                .position(|&s| s == style)
        };
        let (q, c) = (&quality.graphics, &ceiling.graphics);
        q.render_scale <= c.render_scale
            && rank(q.shaders) <= rank(c.shaders)
            && clouds(quality.clouds) <= clouds(ceiling.clouds)
            && (c.effects || !q.effects)
            && (c.shadows || !q.shadows)
            && (q.msaa == c.msaa || q.msaa == Multisampling::Off)
            && quality.render_distance.distance <= ceiling.render_distance.distance
            && q.smooth_lighting == c.smooth_lighting
            && q.brightness == c.brightness
            && q.target_fps == c.target_fps
    }

    #[test]
    fn the_ladder_lowers_in_its_order_and_never_over_the_ceiling() {
        let ceiling = high();
        let steps = ladder(&ceiling, NO_CONTEXT);
        assert_eq!(steps[0].rung, None);
        assert_eq!(steps[0].quality, ceiling);
        for pair in steps.windows(2) {
            assert!(within(&pair[1].quality, &ceiling), "{:?}", pair[1]);
            assert_ne!(
                pair[0].quality, pair[1].quality,
                "each step changes something"
            );
        }
        let rungs: Vec<Rung> = steps.iter().filter_map(|step| step.rung).collect();
        use Rung::*;
        let scale_down = [RenderScale; 5];
        let mut expected = Vec::new();
        expected.extend(scale_down);
        expected.extend([Clouds, Clouds, Effects]);
        // Each step of the shaders brings the scale back to 85 %: 80, 70, 60, 50 again
        for _ in 0..3 {
            expected.push(Shaders);
            expected.extend([RenderScale; 4]);
        }
        // Down to off: the smoothing of the edges counts again
        expected.extend([Shaders, Msaa]);
        expected.extend([RenderScale; 4]);
        expected.extend([RenderDistance; 4]);
        expected.push(Shadows);
        assert_eq!(rungs, expected);

        let bottom = steps.last().unwrap().quality.graphics;
        assert_eq!(bottom.shaders, ShaderQuality::Off);
        assert_eq!(bottom.render_scale, MIN_ADAPTIVE_RENDER_SCALE);
        assert_eq!(bottom.msaa, Multisampling::Off);
        assert!(!bottom.shadows && !bottom.effects);
        // The smooth lighting is never touched: it meshes every chunk again
        assert!(bottom.smooth_lighting);
        let bottom = steps.last().unwrap().quality;
        assert_eq!(
            bottom.render_distance.distance,
            MIN_ADAPTIVE_RENDER_DISTANCE
        );
        assert_eq!(bottom.clouds, CloudStyle::Off);
    }

    #[test]
    fn a_step_down_of_the_shaders_brings_the_render_scale_back_up_to_at_most_the_ceiling() {
        let steps = ladder(&high(), NO_CONTEXT);
        let first = steps
            .iter()
            .position(|step| step.rung == Some(Rung::Shaders))
            .unwrap();
        assert_eq!(steps[first - 1].quality.graphics.render_scale, 50);
        let after = steps[first].quality.graphics;
        assert_eq!(
            (after.shaders, after.render_scale),
            (ShaderQuality::High, SHADER_STEP_RENDER_SCALE)
        );
        // A player at 70 % gets 70 % back, not more
        let mut ceiling = high();
        ceiling.graphics.render_scale = 70;
        let steps = ladder(&ceiling, NO_CONTEXT);
        let shaders = steps
            .iter()
            .find(|step| step.rung == Some(Rung::Shaders))
            .unwrap();
        assert_eq!(shaders.quality.graphics.render_scale, 70);
    }

    #[test]
    fn the_ladder_skips_what_the_player_already_turned_down() {
        let ceiling = VideoQuality {
            graphics: GraphicsSettings {
                shaders: ShaderQuality::Off,
                msaa: Multisampling::Off,
                render_scale: 50,
                effects: false,
                shadows: false,
                target_fps: TargetFps::Fps60,
                ..default()
            },
            render_distance: RenderDistance { distance: 4 },
            clouds: CloudStyle::Off,
        };
        assert_eq!(ladder(&ceiling, NO_CONTEXT).len(), 1);
        // Auto is already off on an integrated GPU
        let ceiling = VideoQuality {
            graphics: GraphicsSettings {
                msaa: Multisampling::Auto,
                ..ceiling.graphics
            },
            ..ceiling
        };
        let integrated = LadderContext {
            integrated: true,
            ..NO_CONTEXT
        };
        assert_eq!(ladder(&ceiling, integrated).len(), 1);
        let steps = ladder(&ceiling, NO_CONTEXT);
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[1].rung, Some(Rung::Msaa));
    }

    #[test]
    fn the_render_distance_steps_from_what_the_server_grants() {
        let mut ceiling = high();
        ceiling.render_distance.distance = 16;
        let context = LadderContext {
            server_limit: Some(8),
            ..NO_CONTEXT
        };
        let distances: Vec<u32> = ladder(&ceiling, context)
            .iter()
            .filter(|step| step.rung == Some(Rung::RenderDistance))
            .map(|step| step.quality.render_distance.distance)
            .collect();
        assert_eq!(distances, [6, 4]);
        // A short distance is kept: nothing under the floor
        ceiling.render_distance.distance = 3;
        assert!(ladder(&ceiling, NO_CONTEXT)
            .iter()
            .all(|step| step.rung != Some(Rung::RenderDistance)));
    }

    /// 60 frames a second, the vertical sync off.
    const AT_60: Budget = Budget {
        target_ms: 1000.0 / 60.0,
        probe: false,
    };

    /// Runs `controller` for `seconds` of frames of `frame_ms(level)`, and returns its moves.
    fn run(
        controller: &mut Controller,
        steps: &[Step],
        budget: Budget,
        seconds: f32,
        frame_ms: impl Fn(usize) -> f32,
    ) -> Vec<Move> {
        let mut moves = Vec::new();
        let mut elapsed = 0.0;
        while elapsed < seconds {
            let dt = frame_ms(controller.level()) / 1000.0;
            elapsed += dt;
            moves.extend(controller.tick(dt, budget, steps));
        }
        moves
    }

    #[test]
    fn frames_at_the_target_never_lower_anything() {
        let steps = ladder(&high(), NO_CONTEXT);
        let mut controller = Controller::default();
        // At the target, and a little slower, within the margin
        for ms in [16.7, 18.0, 18.6] {
            assert!(run(&mut controller, &steps, AT_60, 60.0, |_| ms).is_empty());
            assert_eq!(controller.level(), 0);
        }
    }

    #[test]
    fn brief_hitches_lower_nothing() {
        let steps = ladder(&high(), NO_CONTEXT);
        let mut controller = Controller::default();
        let mut moves = Vec::new();
        for frame in 0..60 * 60 {
            // Two frames of 120 ms each second, and a freeze of 2 s each 20 seconds
            let ms = match frame % 60 {
                0 | 1 => 120.0,
                30 if frame % 1200 == 30 => 2000.0,
                _ => 15.0,
            };
            moves.extend(controller.tick(ms / 1000.0, AT_60, &steps));
        }
        assert!(moves.is_empty(), "{moves:?}");
        assert_eq!(controller.level(), 0);
    }

    #[test]
    fn slow_frames_lower_a_step_at_a_time_down_to_the_bottom() {
        let steps = ladder(&high(), NO_CONTEXT);
        let mut controller = Controller::default();
        // 50 fps: slower than the margin, not by far
        let mut levels = vec![0];
        let mut elapsed = 0.0;
        while elapsed < 600.0 {
            elapsed += 0.02;
            if controller.tick(0.02, AT_60, &steps).is_some() {
                levels.push(controller.level());
            }
        }
        let bottom = steps.len() - 1;
        assert_eq!(
            levels,
            (0..=bottom).collect::<Vec<_>>(),
            "one step at a time"
        );
        // At least the 2 seconds of slow frames between two steps
        let first = run(&mut Controller::default(), &steps, AT_60, 2.4, |_| 20.0);
        assert!(first.is_empty());
        let first = run(&mut Controller::default(), &steps, AT_60, 3.2, |_| 20.0);
        assert_eq!(first, [Move::Down]);
        // Far slower, a step sooner
        let severe = run(&mut Controller::default(), &steps, AT_60, 1.8, |_| 30.0);
        assert_eq!(severe, [Move::Down]);
    }

    #[test]
    fn room_again_raises_back_to_the_ceiling() {
        let steps = ladder(&high(), NO_CONTEXT);
        let mut controller = Controller {
            level: steps.len() - 1,
            ..Controller::default()
        };
        let moves = run(&mut controller, &steps, AT_60, 1200.0, |_| 8.0);
        assert!(moves.iter().all(|&moved| moved == Move::Up));
        assert_eq!(moves.len(), steps.len() - 1);
        assert_eq!(controller.level(), 0);
    }

    /// A GPU whose frames take `base_ms` at the bottom of the ladder and a share more for each
    /// step up.
    fn gpu(steps: usize, base_ms: f32, top_ms: f32) -> impl Fn(usize) -> f32 {
        move |level| {
            let up = (steps - 1 - level) as f32 / (steps - 1) as f32;
            base_ms + (top_ms - base_ms) * up
        }
    }

    #[test]
    fn it_settles_on_a_step_and_does_not_swing() {
        let steps = ladder(&high(), NO_CONTEXT);
        let gpu = gpu(steps.len(), 8.0, 40.0);
        let mut controller = Controller::default();
        run(&mut controller, &steps, AT_60, 300.0, &gpu);
        let held = controller.level();
        assert!(gpu(held) <= AT_60.target_ms * DOWN_RATIO, "{held}");
        // Then it stays: the step above is too slow, and the room of this one under the margin
        let moves = run(&mut controller, &steps, AT_60, 600.0, &gpu);
        let ups = moves.iter().filter(|&&m| m == Move::Up).count();
        assert!(ups <= 1, "{moves:?}");
        assert!((controller.level() as isize - held as isize).abs() <= 1);
    }

    #[test]
    fn with_the_vertical_sync_a_step_up_is_tried_and_taken_back_ever_more_rarely() {
        let steps = ladder(&high(), NO_CONTEXT);
        let budget = Budget::new(60, true, Some(1000.0 / 60.0));
        assert!(budget.probe);
        // The screen shows no frame faster than its own: the frames never show their room
        let screen = 1000.0 / 60.0;
        let gpu = gpu(steps.len(), 6.0, 40.0);
        let shown = |level| {
            let ms: f32 = gpu(level);
            (ms / screen).ceil() * screen
        };
        // The best step that holds 60
        let held = (0..steps.len())
            .find(|&level| shown(level) <= screen + 0.01)
            .unwrap();
        assert!(held > 0);
        let mut controller = Controller {
            level: steps.len() - 1,
            ..Controller::default()
        };
        // It climbs while each step holds 60, then tries the step above now and then
        run(&mut controller, &steps, budget, 900.0, shown);
        let at_held = |controller: &Controller| {
            controller.level() == held
                || (controller.on_probation() && controller.level() + 1 == held)
        };
        assert!(at_held(&controller), "{} {held}", controller.level());
        // Each try fails, and the tries come ever more rarely
        let moves = run(&mut controller, &steps, budget, 1800.0, shown);
        let tries = moves.iter().filter(|&&m| m == Move::Up).count();
        assert!((1..=12).contains(&tries), "{tries} tries in 30 minutes");
        assert_eq!(controller.backoff(), MAX_BACKOFF);
        assert!(at_held(&controller), "{} {held}", controller.level());
    }

    #[test]
    fn the_budget_reckons_with_the_screen() {
        // A target over the screen's rate is the screen's
        let budget = Budget::new(120, true, Some(1000.0 / 60.0));
        assert!((budget.target_ms - 1000.0 / 60.0).abs() < 1e-3);
        assert!(budget.probe);
        // A faster screen shows the room
        let budget = Budget::new(60, true, Some(1000.0 / 144.0));
        assert!((budget.target_ms - 1000.0 / 60.0).abs() < 1e-3);
        assert!(!budget.probe);
        // Not at 144 for 120: its frames are not under the margin
        assert!(Budget::new(120, true, Some(1000.0 / 144.0)).probe);
        assert!(!Budget::new(120, false, Some(1000.0 / 60.0)).probe);
        // An unknown screen is probed
        assert!(Budget::new(60, true, None).probe);
    }

    #[test]
    fn the_warmup_and_the_pauses_are_not_measured() {
        let steps = ladder(&high(), NO_CONTEXT);
        let mut controller = Controller::default();
        controller.reset(WARMUP_SECS);
        assert!(run(&mut controller, &steps, AT_60, WARMUP_SECS, |_| 100.0).is_empty());
        // Held each frame, as while paused: never moves
        for _ in 0..1000 {
            controller.hold(RESUME_SECS);
            assert_eq!(controller.tick(0.1, AT_60, &steps), None);
        }
        assert_eq!(controller.level(), 0);
    }

    /// An app with the drawn settings following the ceiling, at `ceiling`.
    fn app(ceiling: VideoQuality) -> App {
        let mut app = App::new();
        app.insert_resource(VideoCeiling(ceiling))
            .init_resource::<AdaptiveQuality>()
            .insert_resource(ceiling.graphics)
            .insert_resource(ceiling.render_distance)
            .insert_resource(ceiling.clouds)
            .add_systems(Update, apply_video_quality_system);
        app.update();
        app
    }

    fn drawn(app: &App) -> VideoQuality {
        let world = app.world();
        VideoQuality {
            graphics: *world.resource::<GraphicsSettings>(),
            render_distance: *world.resource::<RenderDistance>(),
            clouds: *world.resource::<CloudStyle>(),
        }
    }

    fn lower_to(app: &mut App, level: usize) {
        app.world_mut()
            .resource_mut::<AdaptiveQuality>()
            .controller
            .level = level;
        app.update();
    }

    #[test]
    fn the_steps_lower_what_is_drawn_and_never_the_ceiling() {
        let ceiling = high();
        let mut app = app(ceiling);
        assert_eq!(drawn(&app), ceiling);
        let steps = ladder(&ceiling, NO_CONTEXT);
        for level in [3, 12, steps.len() - 1, 1, 0] {
            lower_to(&mut app, level);
            assert_eq!(drawn(&app), steps[level].quality, "{level}");
            assert_eq!(app.world().resource::<VideoCeiling>().0, ceiling);
        }
    }

    #[test]
    fn turning_the_target_off_draws_the_ceiling_at_once() {
        let ceiling = high();
        let mut app = app(ceiling);
        lower_to(&mut app, 10);
        assert_ne!(drawn(&app), ceiling);
        app.world_mut()
            .resource_mut::<VideoCeiling>()
            .graphics
            .target_fps = TargetFps::Off;
        app.update();
        let off = VideoQuality {
            graphics: GraphicsSettings {
                target_fps: TargetFps::Off,
                ..ceiling.graphics
            },
            ..ceiling
        };
        assert_eq!(drawn(&app), off);
        assert_eq!(app.world().resource::<AdaptiveQuality>().level(), 0);
    }

    #[test]
    fn a_setting_changed_while_lowered_becomes_the_ceiling_and_is_drawn() {
        let ceiling = high();
        let mut app = app(ceiling);
        lower_to(&mut app, 12);
        assert_eq!(drawn(&app).graphics.shaders, ShaderQuality::High);
        // The player asks for Medium shaders: drawn at once, all the steps dropped
        app.world_mut()
            .resource_mut::<VideoCeiling>()
            .graphics
            .shaders = ShaderQuality::Medium;
        app.update();
        let now = *app.world().resource::<VideoCeiling>();
        assert_eq!(now.graphics.shaders, ShaderQuality::Medium);
        assert_eq!(drawn(&app), now.0);
        assert_eq!(app.world().resource::<AdaptiveQuality>().level(), 0);
        // What the controller does not lower keeps the steps
        lower_to(&mut app, 4);
        let lowered = drawn(&app);
        app.world_mut()
            .resource_mut::<VideoCeiling>()
            .graphics
            .brightness = 0.9;
        app.update();
        assert_eq!(app.world().resource::<AdaptiveQuality>().level(), 4);
        assert_eq!(drawn(&app).graphics.brightness, 0.9);
        assert_eq!(
            drawn(&app).graphics.render_scale,
            lowered.graphics.render_scale
        );
    }

    #[test]
    fn leaving_the_world_draws_the_ceiling_again() {
        use bevy::state::app::StatesPlugin;
        let ceiling = high();
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .init_resource::<Time<Real>>()
            .insert_state(GameState::Game)
            .insert_resource(VideoCeiling(ceiling))
            .insert_resource(ceiling.graphics)
            .insert_resource(ceiling.render_distance)
            .insert_resource(ceiling.clouds)
            .add_plugins(adaptive_quality_plugin);
        app.update();
        lower_to(&mut app, 8);
        assert_ne!(drawn(&app), ceiling);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Menu);
        app.update();
        app.update();
        assert_eq!(drawn(&app), ceiling);
    }

    #[test]
    fn only_what_changed_is_carried_to_what_is_drawn() {
        let before = high();
        let mut now = before;
        now.graphics.render_scale = 70;
        // Written by other means, as a test does: kept
        let mut drawn = before;
        drawn.graphics.shaders = ShaderQuality::Low;
        carry_changes(&before, &now, &mut drawn);
        assert_eq!(drawn.graphics.render_scale, 70);
        assert_eq!(drawn.graphics.shaders, ShaderQuality::Low);
    }

    #[test]
    fn the_overlay_names_what_is_lowered() {
        let ceiling = high();
        let steps = ladder(&ceiling, NO_CONTEXT);
        assert_eq!(lowered_words(&ceiling, &steps[0].quality), "");
        assert_eq!(
            lowered_words(&ceiling, &steps[9].quality),
            "scale 85%, clouds Off, effects off, shaders High"
        );
    }
}
