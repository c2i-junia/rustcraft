//! The Video tab of the settings: the field of view, the gravity turn and the fullscreen, then the render distance, applied and saved as soon as it is set,
//! and a note under it, which says when the server of the game grants less; then the clouds,
//! with a note saying what each style draws, the biome blend, the shaders, with a note saying
//! what each quality draws, the smoothing of the edges and the render scale, each with a note,
//! and the lighting, the brightness, the shadows and the effects.

use crate::i18n::{tr, trf};
use bevy::{
    prelude::*,
    ui_widgets::{observe, Activate, ValueChange},
};
use shared::{GameFolderPaths, MIN_RENDER_DISTANCE};

use super::interface::spawn_row;
use super::{SettingsContext, SettingsRoot};
use crate::account::HubUrl;
use crate::camera::{
    write_view_settings, ViewSettings, MAX_FOV_DEGREES, MAX_GRAVITY_TURN_MS, MIN_FOV_DEGREES,
};
use crate::constants::MAX_CHUNK_RENDER_DISTANCE_RADIUS;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::list::spawn_scroll_page;
use crate::ui::widgets::segmented::{spawn_segmented, SegmentChange, Segmented};
use crate::ui::widgets::slider::{spawn_slider, SliderField, SliderScale, LABEL_WIDTH};
use crate::web::IS_WEB;
use crate::world::clouds::mesh::CloudStyle;
use crate::world::{
    AdaptiveQuality, BiomeBlend, Multisampling, ServerRenderDistanceLimit, ShaderQuality,
    TargetFps, VerticalSync, VideoCeiling, MAX_BIOME_BLEND, MIN_RENDER_SCALE,
};

/// The slider of the render distance.
#[derive(Component)]
pub struct RenderDistanceSlider;

/// The slider of the biome blend.
#[derive(Component)]
pub struct BiomeBlendSlider;

/// The note under the render distance.
#[derive(Component)]
pub struct RenderDistanceNote;

/// The note under the clouds.
#[derive(Component)]
pub struct CloudsNote;

/// The note under the shaders.
#[derive(Component)]
pub struct ShadersNote;

/// The note under the target frame rate.
#[derive(Component)]
pub struct TargetFpsNote;

fn shaders_label(quality: ShaderQuality) -> &'static str {
    match quality {
        ShaderQuality::Off => tr("video.shaders.off"),
        ShaderQuality::Low => tr("video.shaders.low"),
        ShaderQuality::Medium => tr("video.shaders.medium"),
        ShaderQuality::High => tr("video.shaders.high"),
        ShaderQuality::Ultra => tr("video.shaders.ultra"),
    }
}

/// What the note under the shaders says of `quality`: what it draws more than the one below.
fn shaders_note(quality: ShaderQuality) -> &'static str {
    match quality {
        ShaderQuality::Off => tr("video.shaders.off.note"),
        ShaderQuality::Low => tr("video.shaders.low.note"),
        ShaderQuality::Medium => tr("video.shaders.medium.note"),
        ShaderQuality::High => tr("video.shaders.high.note"),
        ShaderQuality::Ultra => tr("video.shaders.ultra.note"),
    }
}

/// The styles of the clouds, in the order of their control.
const CLOUD_STYLES: [CloudStyle; 3] = [CloudStyle::Fancy, CloudStyle::Fast, CloudStyle::Off];

fn clouds_label(style: CloudStyle) -> &'static str {
    match style {
        CloudStyle::Fancy => tr("video.clouds.fancy"),
        CloudStyle::Fast => tr("video.clouds.fast"),
        CloudStyle::Off => tr("video.clouds.off"),
    }
}

/// What the note under the clouds says of `style`.
fn clouds_note(style: CloudStyle) -> &'static str {
    match style {
        CloudStyle::Fancy => tr("video.clouds.fancy.note"),
        CloudStyle::Fast => tr("video.clouds.fast.note"),
        CloudStyle::Off => tr("video.clouds.off.note"),
    }
}

fn note_font(font: &Handle<Font>) -> TextFont {
    TextFont {
        font: font.clone().into(),
        font_size: px(theme::font_s()).into(),
        ..default()
    }
}

/// The options of the lighting, in the order of the control: smooth first.
fn lighting_options() -> [&'static str; 2] {
    [tr("video.smooth"), tr("video.flat")]
}
/// The label of a vertical sync choice.
fn vsync_label(vsync: VerticalSync) -> &'static str {
    match vsync {
        VerticalSync::On => tr("video.vsync.on"),
        VerticalSync::Off => tr("video.vsync.off"),
    }
}

/// The label of a target frame rate: "Off", or its frames a second.
fn target_fps_label(target: TargetFps) -> &'static str {
    match target {
        TargetFps::Off => tr("common.off"),
        TargetFps::Fps30 => "30",
        TargetFps::Fps45 => "45",
        TargetFps::Fps60 => "60",
        TargetFps::Fps90 => "90",
        TargetFps::Fps120 => "120",
    }
}

/// The label of a choice of the smoothing of the edges.
fn msaa_label(msaa: Multisampling) -> &'static str {
    match msaa {
        Multisampling::Auto => tr("video.msaa.auto"),
        Multisampling::On => tr("common.on"),
        Multisampling::Off => tr("common.off"),
    }
}

/// A step of 5 %, from a quarter of the pixels to all of them.
const RENDER_SCALE_SCALE: SliderScale = SliderScale {
    min: MIN_RENDER_SCALE as f32,
    max: 100.,
    step: 5.,
    whole: true,
    readout: percent_label,
};

/// A share in percent: "75%".
fn percent_label(value: f32) -> String {
    format!("{}%", value.round())
}

/// The options of the shadows and of the effects: on first.
fn on_off() -> [&'static str; 2] {
    [tr("common.on"), tr("common.off")]
}

/// A step of 5 %, from Minecraft's "Moody" to its "Bright".
const BRIGHTNESS_SCALE: SliderScale = SliderScale {
    min: 0.,
    max: 100.,
    step: 5.,
    whole: true,
    readout: brightness_label,
};

/// The brightness as Minecraft shows it: "Moody", "Bright", or "+40%" in between.
fn brightness_label(value: f32) -> String {
    match value.round() {
        0. => tr("video.brightness.moody").to_string(),
        100. => tr("video.brightness.bright").to_string(),
        percent => format!("+{percent}%"),
    }
}

/// A degree a step.
const FOV_SCALE: SliderScale = SliderScale {
    min: MIN_FOV_DEGREES,
    max: MAX_FOV_DEGREES,
    step: 1.,
    whole: true,
    readout: fov_label,
};

/// The vertical field of view in degrees: "60".
fn fov_label(value: f32) -> String {
    format!("{}", value.round())
}

/// 10 ms a step, from a turn at once to the slowest.
const GRAVITY_TURN_SCALE: SliderScale = SliderScale {
    min: 0.,
    max: MAX_GRAVITY_TURN_MS,
    step: 10.,
    whole: true,
    readout: ms_label,
};

/// A duration in milliseconds: "300ms", to fit the readout.
fn ms_label(value: f32) -> String {
    format!("{}ms", value.round())
}

/// A chunk a step, from the least render distance to the largest the player may choose.
const RENDER_DISTANCE_SCALE: SliderScale = SliderScale {
    min: MIN_RENDER_DISTANCE as f32,
    max: MAX_CHUNK_RENDER_DISTANCE_RADIUS as f32,
    step: 1.,
    whole: true,
    readout: chunks_label,
};

/// The render distance as a number of chunks: "6".
fn chunks_label(value: f32) -> String {
    format!("{}", value.round())
}

/// A column a step, from no blend to the largest.
const BIOME_BLEND_SCALE: SliderScale = SliderScale {
    min: 0.,
    max: MAX_BIOME_BLEND as f32,
    step: 1.,
    whole: true,
    readout: blend_label,
};

/// The biome blend as the square of columns a column takes the mean of: "5x5", as Minecraft
/// shows it.
fn blend_label(value: f32) -> String {
    let side = BiomeBlend {
        radius: value.round() as u32,
    }
    .side();
    format!("{side}x{side}")
}

/// Spawns the field of view and gravity turn sliders and the fullscreen control, the render distance slider and the clouds control, each with its note, the biome
/// blend slider, then the lighting control, the brightness slider and the shadows and effects
/// controls, under `panel`.
pub fn spawn_video_tab(
    commands: &mut Commands,
    panel_of_tab: Entity,
    (ceiling, biome_blend, view): (&VideoCeiling, &BiomeBlend, &ViewSettings),
    font: Handle<Font>,
) {
    // What the player chose, not what the target frame rate draws
    let (render_distance, clouds, graphics) =
        (&ceiling.render_distance, ceiling.clouds, &ceiling.graphics);
    // the controls scroll when they are taller than the panel
    let (frame, panel) = spawn_scroll_page(commands, theme::space_xl());
    commands.entity(frame).insert(ChildOf(panel_of_tab));
    // The window, closer together
    let column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_m()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let field = SliderField {
        label: tr("video.fov"),
        value: view.fov,
        scale: FOV_SCALE,
    };
    let parts = spawn_slider(commands, &field, font.clone());
    commands.entity(parts.root).insert(ChildOf(column));
    commands
        .entity(parts.slider)
        .observe(set_fov)
        .observe(save_view_on_release);
    let field = SliderField {
        label: tr("video.gravity_turn"),
        value: view.gravity_turn_ms,
        scale: GRAVITY_TURN_SCALE,
    };
    let parts = spawn_slider(commands, &field, font.clone());
    commands.entity(parts.root).insert(ChildOf(column));
    commands
        .entity(parts.slider)
        .observe(set_gravity_turn)
        .observe(save_view_on_release);
    spawn_choice(
        commands,
        (column, &font),
        (tr("video.fullscreen"), &on_off(), !view.fullscreen),
    )
    .observe(choose_fullscreen);
    spawn_choice(
        commands,
        (column, &font),
        (tr("video.reduce_motion"), &on_off(), !view.reduce_motion),
    )
    .observe(choose_reduce_motion);

    // the slider, and its note under it
    let column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let field = SliderField {
        label: tr("video.render_distance"),
        value: render_distance.distance as f32,
        scale: RENDER_DISTANCE_SCALE,
    };
    let parts = spawn_slider(commands, &field, font.clone());
    commands.entity(parts.root).insert(ChildOf(column));
    commands
        .entity(parts.slider)
        .insert(RenderDistanceSlider)
        .observe(set_render_distance)
        .observe(save_on_release);
    // under the slider, written by `show_render_distance_note`
    let note_node = || Node {
        margin: UiRect::left(px(LABEL_WIDTH + theme::space_m())),
        ..default()
    };
    commands.spawn((
        RenderDistanceNote,
        Text::default(),
        note_font(&font),
        TextColor(theme::muted()),
        note_node(),
        ChildOf(column),
    ));

    // the clouds, and their note under them
    let column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let row = spawn_row(commands, column, tr("video.clouds"), &font);
    let labels = CLOUD_STYLES.map(clouds_label);
    let segmented = Segmented {
        label: tr("video.clouds"),
        options: &labels,
        selected: CLOUD_STYLES
            .iter()
            .position(|&style| style == clouds)
            .unwrap_or_default(),
    };
    let group = spawn_segmented(commands, &segmented, font.clone());
    commands
        .entity(group)
        .insert(ChildOf(row))
        .observe(choose_clouds);
    commands.spawn((
        CloudsNote,
        Text::new(clouds_note(clouds)),
        note_font(&font),
        TextColor(theme::muted()),
        note_node(),
        ChildOf(column),
    ));

    let field = SliderField {
        label: tr("video.biome_blend"),
        value: biome_blend.radius as f32,
        scale: BIOME_BLEND_SCALE,
    };
    let parts = spawn_slider(commands, &field, font.clone());
    commands.entity(parts.root).insert(ChildOf(panel));
    commands
        .entity(parts.slider)
        .insert(BiomeBlendSlider)
        .observe(set_biome_blend)
        .observe(save_on_release);

    // the shaders, and their note under them
    let column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let row = spawn_row(commands, column, tr("video.shaders"), &font);
    let labels = ShaderQuality::ALL.map(shaders_label);
    let segmented = Segmented {
        label: tr("video.shaders"),
        options: &labels,
        selected: ShaderQuality::ALL
            .iter()
            .position(|&quality| quality == graphics.shaders)
            .unwrap_or_default(),
    };
    let group = spawn_segmented(commands, &segmented, font.clone());
    commands
        .entity(group)
        .insert(ChildOf(row))
        .observe(choose_shaders);
    commands.spawn((
        ShadersNote,
        Text::new(shaders_note(graphics.shaders)),
        note_font(&font),
        TextColor(theme::muted()),
        note_node(),
        ChildOf(column),
    ));

    // What the GPU draws the world at: the smoothing of the edges and the render scale, each
    // with its note
    let column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let row = spawn_row(commands, column, tr("video.msaa"), &font);
    let labels = Multisampling::ALL.map(msaa_label);
    let segmented = Segmented {
        label: tr("video.msaa"),
        options: &labels,
        selected: Multisampling::ALL
            .iter()
            .position(|&msaa| msaa == graphics.msaa)
            .unwrap_or_default(),
    };
    let group = spawn_segmented(commands, &segmented, font.clone());
    commands
        .entity(group)
        .insert(ChildOf(row))
        .observe(choose_msaa);
    commands.spawn((
        Text::new(tr("video.msaa.note")),
        note_font(&font),
        TextColor(theme::muted()),
        note_node(),
        ChildOf(column),
    ));
    let field = SliderField {
        label: tr("video.render_scale"),
        value: graphics.render_scale as f32,
        scale: RENDER_SCALE_SCALE,
    };
    let parts = spawn_slider(commands, &field, font.clone());
    commands.entity(parts.root).insert(ChildOf(column));
    commands
        .entity(parts.slider)
        .observe(set_render_scale)
        .observe(save_on_release);
    commands.spawn((
        Text::new(tr("video.render_scale.note")),
        note_font(&font),
        TextColor(theme::muted()),
        note_node(),
        ChildOf(column),
    ));

    // How the world is drawn, closer together
    let graphics_column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_m()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    spawn_choice(
        commands,
        (graphics_column, &font),
        (
            tr("video.lighting"),
            &lighting_options(),
            !graphics.smooth_lighting,
        ),
    )
    .observe(choose_lighting);

    let field = SliderField {
        label: tr("video.brightness"),
        value: graphics.brightness * 100.,
        scale: BRIGHTNESS_SCALE,
    };
    let parts = spawn_slider(commands, &field, font.clone());
    commands.entity(parts.root).insert(ChildOf(graphics_column));
    commands
        .entity(parts.slider)
        .observe(set_brightness)
        .observe(save_on_release);

    spawn_choice(
        commands,
        (graphics_column, &font),
        (tr("video.shadows"), &on_off(), !graphics.shadows),
    )
    .observe(choose_shadows);
    spawn_choice(
        commands,
        (graphics_column, &font),
        (tr("video.effects"), &on_off(), !graphics.effects),
    )
    .observe(choose_effects);

    // a page draws its frames when the browser asks for them, with the display's refresh
    if !IS_WEB {
        let row = spawn_row(commands, graphics_column, tr("video.vsync"), &font);
        let labels = VerticalSync::ALL.map(vsync_label);
        let segmented = Segmented {
            label: tr("video.vsync"),
            options: &labels,
            selected: VerticalSync::ALL
                .iter()
                .position(|&vsync| vsync == graphics.vsync)
                .unwrap_or_default(),
        };
        let group = spawn_segmented(commands, &segmented, font.clone());
        commands
            .entity(group)
            .insert(ChildOf(row))
            .observe(choose_vsync);
    }

    // The frame rate held by lowering what is drawn, and its note, which says when it lowers
    let row = spawn_row(commands, graphics_column, tr("video.target_fps"), &font);
    let labels = TargetFps::ALL.map(target_fps_label);
    let segmented = Segmented {
        label: tr("video.target_fps"),
        options: &labels,
        selected: TargetFps::ALL
            .iter()
            .position(|&target| target == graphics.target_fps)
            .unwrap_or_default(),
    };
    let group = spawn_segmented(commands, &segmented, font.clone());
    commands
        .entity(group)
        .insert(ChildOf(row))
        .observe(choose_target_fps);
    commands.spawn((
        TargetFpsNote,
        Text::new(tr("video.target_fps.note")),
        note_font(&font),
        TextColor(theme::muted()),
        note_node(),
        ChildOf(graphics_column),
    ));

    // What the game records of its performance, for a report: a file, which a page cannot write
    if !IS_WEB {
        spawn_choice(
            commands,
            (graphics_column, &font),
            (tr("video.perf_report"), &on_off(), !graphics.perf_report),
        )
        .observe(choose_perf_report);
        commands.spawn((
            Text::new(tr("video.perf_report.note")),
            note_font(&font),
            TextColor(theme::muted()),
            note_node(),
            ChildOf(graphics_column),
        ));
    }

    // Whether the game prepares the world or the server likely to be entered, in the menus
    spawn_choice(
        commands,
        (graphics_column, &font),
        (tr("video.preload"), &on_off(), !graphics.preload),
    )
    .observe(choose_preload);
    commands.spawn((
        Text::new(tr("video.preload.note")),
        note_font(&font),
        TextColor(theme::muted()),
        note_node(),
        ChildOf(graphics_column),
    ));

    // What the game sends of its performance to the hub, and the way to erase it there: from
    // a thread, with files waiting their turn, which a page has none of
    if IS_WEB {
        return;
    }
    spawn_choice(
        commands,
        (graphics_column, &font),
        (tr("video.telemetry"), &on_off(), !graphics.telemetry),
    )
    .observe(choose_telemetry);
    commands.spawn((
        Text::new(tr("video.telemetry.note")),
        note_font(&font),
        TextColor(theme::muted()),
        note_node(),
        ChildOf(graphics_column),
    ));
    let row = commands
        .spawn((
            Node {
                justify_content: JustifyContent::FlexStart,
                ..default()
            },
            ChildOf(graphics_column),
        ))
        .id();
    commands.spawn((
        button(
            tr("video.telemetry.erase"),
            ButtonVariant::Danger,
            font.clone(),
        ),
        observe(erase_sent_data),
        ChildOf(row),
    ));
}

/// Spawns a row of `parent` with the segmented control `label` of two `options`, the second
/// checked if `second`, and returns the control to observe.
fn spawn_choice<'a>(
    commands: &'a mut Commands,
    (parent, font): (Entity, &Handle<Font>),
    (label, options, second): (&str, &[&str; 2], bool),
) -> EntityCommands<'a> {
    let row = spawn_row(commands, parent, label, font);
    let segmented = Segmented {
        label,
        options,
        selected: usize::from(second),
    };
    let group = spawn_segmented(commands, &segmented, font.clone());
    let mut control = commands.entity(group);
    control.insert(ChildOf(row));
    control
}

/// Applies the field of view of the slider, and saves it once the player is done with it. In
/// game, the camera follows at once (`fov_system`).
fn set_fov(
    change: On<ValueChange<f32>>,
    mut settings: ResMut<ViewSettings>,
    paths: Res<GameFolderPaths>,
) {
    settings.set_fov(change.value.round());
    if change.is_final {
        write_view_settings(&settings, &paths);
    }
}

/// Applies how long the view takes to turn to a new gravity, and saves it once the player is
/// done with it.
fn set_gravity_turn(
    change: On<ValueChange<f32>>,
    mut settings: ResMut<ViewSettings>,
    paths: Res<GameFolderPaths>,
) {
    settings.set_gravity_turn_ms(change.value.round());
    if change.is_final {
        write_view_settings(&settings, &paths);
    }
}

/// Applies and saves whether the game fills the screen.
fn choose_fullscreen(
    change: On<SegmentChange>,
    mut settings: ResMut<ViewSettings>,
    paths: Res<GameFolderPaths>,
) {
    settings.fullscreen = change.index == 0;
    write_view_settings(&settings, &paths);
}

/// Applies and saves whether the screen effects keep still (`ViewSettings::reduce_motion`).
fn choose_reduce_motion(
    change: On<SegmentChange>,
    mut settings: ResMut<ViewSettings>,
    paths: Res<GameFolderPaths>,
) {
    settings.reduce_motion = change.index == 0;
    write_view_settings(&settings, &paths);
}

/// Saves the view settings when the button is released on a slider, as `save_on_release`.
pub(super) fn save_view_on_release(
    _: On<Pointer<Release>>,
    settings: Res<ViewSettings>,
    paths: Res<GameFolderPaths>,
) {
    write_view_settings(&settings, &paths);
}

/// The ceiling of the video settings and what saving it needs: a handler of the tab changes the
/// ceiling, never what is drawn, which follows it (`apply_video_quality_system`).
type Saved<'w> = (Res<'w, BiomeBlend>, Res<'w, GameFolderPaths>);

/// Applies and saves the chosen lighting: the chunks are meshed again.
fn choose_lighting(
    change: On<SegmentChange>,
    mut ceiling: ResMut<VideoCeiling>,
    (blend, paths): Saved,
) {
    ceiling.graphics.smooth_lighting = change.index == 0;
    ceiling.save(&blend, &paths);
}

/// Applies and saves the chosen shaders, and says what they draw. In game, the world is drawn
/// with them at once (`shaders.rs`).
fn choose_shaders(
    change: On<SegmentChange>,
    mut ceiling: ResMut<VideoCeiling>,
    (blend, paths): Saved,
    mut notes: Query<&mut Text, With<ShadersNote>>,
) {
    ceiling.graphics.shaders = ShaderQuality::ALL[change.index];
    ceiling.save(&blend, &paths);
    for mut text in &mut notes {
        text.0 = shaders_note(ceiling.graphics.shaders).to_string();
    }
}

/// Applies and saves whether the sun and the moon cast shadows.
fn choose_shadows(
    change: On<SegmentChange>,
    mut ceiling: ResMut<VideoCeiling>,
    (blend, paths): Saved,
) {
    ceiling.graphics.shadows = change.index == 0;
    ceiling.save(&blend, &paths);
}

/// Applies and saves the chosen vertical sync: the window presents its frames so at once
/// (`apply_vertical_sync_system`).
fn choose_vsync(
    change: On<SegmentChange>,
    mut ceiling: ResMut<VideoCeiling>,
    (blend, paths): Saved,
) {
    ceiling.graphics.vsync = VerticalSync::ALL[change.index];
    ceiling.save(&blend, &paths);
}

/// Applies and saves the chosen target frame rate (`adaptive_quality.rs`): off, what the player
/// chose is drawn again at once.
fn choose_target_fps(
    change: On<SegmentChange>,
    mut ceiling: ResMut<VideoCeiling>,
    (blend, paths): Saved,
) {
    ceiling.graphics.target_fps = TargetFps::ALL[change.index];
    ceiling.save(&blend, &paths);
}

/// Applies and saves the chosen smoothing of the edges: the cameras draw with it at once
/// (`shaders.rs`).
fn choose_msaa(
    change: On<SegmentChange>,
    mut ceiling: ResMut<VideoCeiling>,
    (blend, paths): Saved,
) {
    ceiling.graphics.msaa = Multisampling::ALL[change.index];
    ceiling.save(&blend, &paths);
}

/// Applies the render scale of the slider (`render_scale.rs`), and saves it once the player is
/// done with it.
fn set_render_scale(
    change: On<ValueChange<f32>>,
    mut ceiling: ResMut<VideoCeiling>,
    (blend, paths): Saved,
) {
    let percent = change.value.round() as u32;
    if ceiling.graphics.render_scale != percent {
        ceiling.graphics.set_render_scale(percent);
    }
    if change.is_final {
        ceiling.save(&blend, &paths);
    }
}

/// Applies and saves whether the performance report records (`perf_report`): it starts or
/// stops at once.
fn choose_perf_report(
    change: On<SegmentChange>,
    mut ceiling: ResMut<VideoCeiling>,
    (blend, paths): Saved,
) {
    ceiling.graphics.perf_report = change.index == 0;
    ceiling.save(&blend, &paths);
}

/// Applies and saves whether the game sends its measures to the hub (`perf_report::telemetry`):
/// it starts or stops at once.
fn choose_telemetry(
    change: On<SegmentChange>,
    mut ceiling: ResMut<VideoCeiling>,
    (blend, paths): Saved,
) {
    ceiling.graphics.telemetry = change.index == 0;
    ceiling.save(&blend, &paths);
}

/// Applies and saves whether the game prepares in the background the world or the server likely
/// to be entered (`preload`): what it prepared is dropped at once when it is turned off.
fn choose_preload(
    change: On<SegmentChange>,
    mut ceiling: ResMut<VideoCeiling>,
    (blend, paths): Saved,
) {
    ceiling.graphics.preload = change.index == 0;
    ceiling.save(&blend, &paths);
}

/// "Erase my sent data": the hub forgets what this game sent, then the game what it kept.
fn erase_sent_data(
    _: On<Activate>,
    paths: Res<GameFolderPaths>,
    hub: Option<Res<HubUrl>>,
    mut commands: Commands,
) {
    if let Some(hub) = hub {
        crate::perf_report::telemetry::erase_sent_data(&mut commands, &paths, &hub);
    }
}

/// Applies and saves whether the plants sway and the water ripples.
fn choose_effects(
    change: On<SegmentChange>,
    mut ceiling: ResMut<VideoCeiling>,
    (blend, paths): Saved,
) {
    ceiling.graphics.effects = change.index == 0;
    ceiling.save(&blend, &paths);
}

/// Applies the brightness of the slider, and saves it once the player is done with it.
fn set_brightness(
    change: On<ValueChange<f32>>,
    mut ceiling: ResMut<VideoCeiling>,
    (blend, paths): Saved,
) {
    let brightness = change.value.round() / 100.;
    if ceiling.graphics.brightness != brightness {
        ceiling.graphics.set_brightness(brightness);
    }
    if change.is_final {
        ceiling.save(&blend, &paths);
    }
}

/// Applies and saves the chosen clouds, and says what they are. In game, the clouds are drawn
/// again at once by `rebuild_clouds_system`.
fn choose_clouds(
    change: On<SegmentChange>,
    mut ceiling: ResMut<VideoCeiling>,
    (blend, paths): Saved,
    mut notes: Query<&mut Text, With<CloudsNote>>,
) {
    ceiling.clouds = CLOUD_STYLES[change.index];
    ceiling.save(&blend, &paths);
    for mut text in &mut notes {
        text.0 = clouds_note(ceiling.clouds).to_string();
    }
}

/// Applies the render distance of the slider, and saves it once the player is done with it. In
/// game, the server is told by `send_render_distance_system`.
fn set_render_distance(
    change: On<ValueChange<f32>>,
    mut ceiling: ResMut<VideoCeiling>,
    (blend, paths): Saved,
) {
    let distance = change.value.round() as u32;
    if ceiling.render_distance.distance != distance {
        ceiling.render_distance.set(distance);
    }
    if change.is_final {
        ceiling.save(&blend, &paths);
    }
}

/// Applies the biome blend of the slider, which colours the grass again (`climate.rs`), and
/// saves it once the player is done with it.
fn set_biome_blend(
    change: On<ValueChange<f32>>,
    mut biome_blend: ResMut<BiomeBlend>,
    ceiling: Res<VideoCeiling>,
    paths: Res<GameFolderPaths>,
) {
    let radius = change.value.round() as u32;
    if biome_blend.radius != radius {
        biome_blend.set(radius);
    }
    if change.is_final {
        ceiling.save(&biome_blend, &paths);
    }
}

/// Saves the video settings when the button is released on a slider: a click on the track
/// sets a value that the widget never reports as final.
fn save_on_release(_: On<Pointer<Release>>, ceiling: Res<VideoCeiling>, (blend, paths): Saved) {
    ceiling.save(&blend, &paths);
}

/// What the note under the render distance says: what the distance is, or that the server of
/// the game grants less, when its `limit` is below the `distance` chosen.
fn render_distance_note(distance: u32, limit: Option<u32>) -> String {
    match limit {
        Some(limit) if limit < distance => {
            trf("video.render_distance.limited", &[("limit", &limit)])
        }
        _ => tr("video.render_distance.note").to_string(),
    }
}

/// Writes the note under the render distance. The limit of the server is only told in game:
/// from the main menu, no server is joined.
pub(super) fn show_render_distance_note(
    ceiling: Res<VideoCeiling>,
    limit: Option<Res<ServerRenderDistanceLimit>>,
    roots: Query<&SettingsRoot>,
    added: Query<(), Added<RenderDistanceNote>>,
    mut notes: Query<&mut Text, With<RenderDistanceNote>>,
) {
    if !(ceiling.is_changed() || !added.is_empty()) {
        return;
    }
    let in_game = roots
        .iter()
        .any(|root| root.context == SettingsContext::Game);
    let limit = limit.filter(|_| in_game).map(|limit| limit.0);
    let note = render_distance_note(ceiling.render_distance.distance, limit);
    for mut text in &mut notes {
        text.0.clone_from(&note);
    }
}

/// What the note under the target frame rate says: what it does, and, while it draws lower than
/// the settings `lowered` to hold `target`, that it does.
fn target_fps_note(target: TargetFps, lowered: bool) -> String {
    match target.fps() {
        Some(fps) if lowered => format!(
            "{} {}",
            tr("video.target_fps.note"),
            trf("video.target_fps.lowered", &[("fps", &fps)])
        ),
        _ => tr("video.target_fps.note").to_string(),
    }
}

/// Writes the note under the target frame rate, which says when the game draws lower than the
/// settings to hold it.
pub(super) fn show_target_fps_note(
    ceiling: Res<VideoCeiling>,
    adaptive: Option<Res<AdaptiveQuality>>,
    mut notes: Query<&mut Text, With<TargetFpsNote>>,
) {
    let lowered = adaptive.is_some_and(|adaptive| adaptive.level() > 0);
    let note = target_fps_note(ceiling.graphics.target_fps, lowered);
    for mut text in &mut notes {
        if text.0 != note {
            text.0.clone_from(&note);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// While the target frame rate draws lower than the settings, a choice of the tab changes
    /// and saves the settings the player chose, never what is drawn.
    #[test]
    fn a_choice_while_lowered_saves_the_ceiling_and_never_what_is_drawn() {
        use crate::constants::VIDEO_SETTINGS_PATH;
        use crate::world::clouds::mesh::CloudStyle;
        use crate::world::{load_video_settings, GraphicsSettings, RenderDistance};
        let dir = std::env::temp_dir().join(format!("rustcraft-video-tab-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let paths = GameFolderPaths {
            game_folder_path: dir.clone(),
            assets_folder_path: dir.join("assets"),
        };
        let chosen = GraphicsSettings {
            shaders: ShaderQuality::Ultra,
            target_fps: TargetFps::Fps60,
            ..default()
        };
        let mut app = App::new();
        app.insert_resource(VideoCeiling::new(
            chosen,
            RenderDistance { distance: 12 },
            CloudStyle::Fancy,
        ))
        // Lowered by the target frame rate
        .insert_resource(GraphicsSettings {
            shaders: ShaderQuality::Low,
            render_scale: 50,
            effects: false,
            ..chosen
        })
        .insert_resource(RenderDistance { distance: 6 })
        .insert_resource(CloudStyle::Off)
        .insert_resource(BiomeBlend::default())
        .insert_resource(paths.clone());
        let shadows = app.world_mut().spawn_empty().observe(choose_shadows).id();
        app.world_mut().trigger(SegmentChange {
            entity: shadows,
            index: 1,
        });
        let (render_distance, clouds, _, graphics) = load_video_settings(&paths);
        std::fs::remove_dir_all(&dir).ok();
        let expected = GraphicsSettings {
            shadows: false,
            ..chosen
        };
        assert_eq!(graphics, expected);
        assert_eq!((render_distance.distance, clouds), (12, CloudStyle::Fancy));
        assert_eq!(app.world().resource::<VideoCeiling>().graphics, expected);
        // What is drawn follows the ceiling by `apply_video_quality_system`, not here
        assert_eq!(
            app.world().resource::<GraphicsSettings>().shaders,
            ShaderQuality::Low
        );
        assert!(!dir.join(VIDEO_SETTINGS_PATH).exists());
    }

    #[test]
    fn each_target_frame_rate_has_its_label_and_the_note_says_when_it_lowers() {
        assert_eq!(
            TargetFps::ALL.map(target_fps_label),
            ["Off", "30", "45", "60", "90", "120"]
        );
        let plain = target_fps_note(TargetFps::Fps60, false);
        assert_eq!(plain, tr("video.target_fps.note"));
        assert_eq!(target_fps_note(TargetFps::Off, true), plain);
        let lowered = target_fps_note(TargetFps::Fps60, true);
        assert!(
            lowered.starts_with(&plain) && lowered.contains("60"),
            "{lowered}"
        );
    }

    #[test]
    fn the_note_says_when_the_server_grants_less_than_chosen() {
        let plain = "Chunks loaded in every direction around you";
        assert_eq!(
            render_distance_note(8, Some(6)),
            "Limited to 6 by this server"
        );
        assert_eq!(render_distance_note(6, Some(6)), plain);
        assert_eq!(render_distance_note(3, Some(6)), plain);
        assert_eq!(render_distance_note(8, None), plain);
    }

    #[test]
    fn each_style_of_the_clouds_has_its_label_and_note() {
        let labels = CLOUD_STYLES.map(clouds_label);
        assert_eq!(labels, ["Fancy", "Fast", "Off"]);
        let notes = CLOUD_STYLES.map(clouds_note);
        assert_eq!(
            notes,
            [
                "Clouds made of blocks",
                "A flat layer of clouds",
                "No clouds"
            ]
        );
    }

    #[test]
    fn each_quality_of_the_shaders_has_its_label_and_note() {
        let labels = ShaderQuality::ALL.map(shaders_label);
        assert_eq!(labels, ["Off", "Low", "Medium", "High", "Ultra"]);
        let notes = ShaderQuality::ALL.map(shaders_note);
        for (i, note) in notes.iter().enumerate() {
            assert!(!note.is_empty());
            assert!(!notes[..i].contains(note), "{note}");
        }
    }

    #[test]
    fn each_vertical_sync_choice_has_its_label() {
        assert_eq!(VerticalSync::ALL.map(vsync_label), ["On", "Off"]);
    }

    #[test]
    fn the_biome_blend_reads_as_the_square_of_columns_it_takes() {
        assert_eq!(blend_label(0.), "1x1");
        assert_eq!(blend_label(2.), "5x5");
        assert_eq!(blend_label(6.6), "15x15");
    }

    #[test]
    fn the_brightness_reads_as_minecraft_shows_it() {
        assert_eq!(brightness_label(0.), "Moody");
        assert_eq!(brightness_label(40.), "+40%");
        assert_eq!(brightness_label(99.7), "Bright");
    }

    #[test]
    fn the_render_distance_reads_as_a_whole_number_of_chunks() {
        assert_eq!(chunks_label(6.), "6");
        assert_eq!(chunks_label(5.6), "6");
        assert_eq!(chunks_label(1.), "1");
    }
}
