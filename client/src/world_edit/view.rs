//! What the Architect mode shows: the boxes in the world (the selection, the drawing, the ghosts
//! of a paste or a stack), drawn bright where they show and faint through the blocks; its panel
//! at the top left, with its settings, its selection, its progress and its keys; and the size of
//! what is drawn under the reticle.

use bevy::prelude::*;
use shared::world::world_edit::{EditBox, Fill, Mask, Shape, MAX_EDIT_CELLS};

use super::gesture::Tool;
use super::{Architect, Mode};
use crate::i18n::{tr, tr_as, trf};
use crate::input::data::GameAction;
use crate::state::{GameSet, GameState, KeyMap};
use crate::ui::assets::{FONT_PATH, MONO_FONT_PATH};
use crate::ui::hud::corner::TopLeftColumn;
use crate::ui::menus::settings::controls::key_label;
use crate::ui::theme;
use crate::ui::widgets::hints::key_cap;

/// The width of the panel, in px.
const PANEL_WIDTH: f32 = 360.0;
/// How far under the middle of the screen the size of the drawing shows, in px.
const MEASURE_BELOW: f32 = 28.0;

/// The colours of what is drawn: a build, a carving, a selection, the ghosts, the block aimed at.
const BUILD: Color = Color::srgb(0.30, 0.85, 0.42);
const CARVE: Color = Color::srgb(1.0, 0.36, 0.33);
const SELECT: Color = Color::srgb(0.32, 0.66, 1.0);
const GHOST: Color = Color::srgb(1.0, 0.66, 0.20);
const AIMED: Color = Color::srgba(1.0, 1.0, 1.0, 0.8);
/// How opaque a box shows through the blocks.
const XRAY_ALPHA: f32 = 0.3;

/// The boxes where they show, just in front of the faces they outline.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct PlanGizmos;
/// The boxes through the blocks, faint.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct XrayGizmos;

/// The panel of the mode, at the top left while it is on.
#[derive(Component)]
pub struct ArchitectPanel;

/// The lines of the panel that change.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Line {
    Settings,
    Selection,
    Status,
}

/// The keys of the panel: the gestures, or the letters taken with Alt, shown while it is held.
#[derive(Component)]
struct HintRow {
    letters: bool,
}

/// The size of what is drawn, under the reticle.
#[derive(Component)]
struct Measure;

pub fn view_plugin(app: &mut App) {
    app.init_gizmo_group::<PlanGizmos>()
        .init_gizmo_group::<XrayGizmos>()
        .add_systems(Startup, configure_gizmos)
        .add_systems(OnEnter(GameState::Game), spawn_measure)
        .add_systems(
            Update,
            (draw_boxes, show_panel, write_panel, write_measure)
                .chain()
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game)),
        );
}

fn configure_gizmos(mut store: ResMut<GizmoConfigStore>) {
    let (plan, _) = store.config_mut::<PlanGizmos>();
    plan.line.width = 3.0;
    plan.depth_bias = -0.001;
    let (xray, _) = store.config_mut::<XrayGizmos>();
    xray.line.width = 1.5;
    xray.depth_bias = -1.0;
}

/// The centre and the size of the cells of `area`, a hair larger so that its lines stand off
/// the faces of the blocks.
fn bounds(area: &EditBox) -> (Vec3, Vec3) {
    let low = area.min.as_vec3();
    let high = (area.max + IVec3::ONE).as_vec3();
    ((low + high) / 2.0, high - low + Vec3::splat(0.02))
}

fn outline(
    (plan, xray): (&mut Gizmos<PlanGizmos>, &mut Gizmos<XrayGizmos>),
    area: &EditBox,
    color: Color,
) {
    let (centre, size) = bounds(area);
    let transform = Transform::from_translation(centre).with_scale(size);
    plan.cube(transform, color);
    xray.cube(transform, color.with_alpha(XRAY_ALPHA));
}

/// The rings of a round shape in `area`: those of the top and the bottom of a cylinder, the
/// three great ones of a sphere.
fn rings(plan: &mut Gizmos<PlanGizmos>, shape: Shape, area: &EditBox, color: Color) {
    let (centre, size) = bounds(area);
    let flat = Quat::from_rotation_arc(Vec3::Z, Vec3::Y);
    let half = size / 2.0;
    match shape {
        Shape::Cuboid => {}
        Shape::Cylinder => {
            for y in [centre.y - half.y, centre.y + half.y] {
                let at = Vec3::new(centre.x, y, centre.z);
                plan.ellipse(Isometry3d::new(at, flat), Vec2::new(half.x, half.z), color);
            }
        }
        Shape::Sphere => {
            plan.ellipse(
                Isometry3d::new(centre, flat),
                Vec2::new(half.x, half.z),
                color,
            );
            plan.ellipse(Isometry3d::from_translation(centre), half.xy(), color);
            let side = Quat::from_rotation_arc(Vec3::Z, Vec3::X);
            plan.ellipse(
                Isometry3d::new(centre, side),
                Vec2::new(half.z, half.y),
                color,
            );
        }
    }
}

/// The side `side` of `area`, the one the wheel pushes, filled with a cross.
fn side_mark(plan: &mut Gizmos<PlanGizmos>, area: &EditBox, side: IVec3, color: Color) {
    let (centre, size) = bounds(area);
    let normal = side.as_vec3();
    let at = centre + normal * size / 2.0;
    let (u, v) = match super::gesture::normal_axis(side) {
        0 => (Vec3::Z * size.z, Vec3::Y * size.y),
        1 => (Vec3::X * size.x, Vec3::Z * size.z),
        _ => (Vec3::X * size.x, Vec3::Y * size.y),
    };
    let (u, v) = (u * 0.45, v * 0.45);
    plan.line(at - u - v, at + u + v, color);
    plan.line(at - u + v, at + u - v, color);
    plan.linestrip(
        [at - u - v, at + u - v, at + u + v, at - u + v, at - u - v],
        color,
    );
}

fn draw_boxes(
    architect: Res<Architect>,
    mut plan: Gizmos<PlanGizmos>,
    mut xray: Gizmos<XrayGizmos>,
) {
    if !architect.on {
        return;
    }
    let gizmos = (&mut plan, &mut xray);
    if let Some(selection) = architect.selection {
        outline((gizmos.0, gizmos.1), &selection, SELECT);
        if let Some(side) = architect.aimed_side {
            side_mark(gizmos.0, &selection, side, SELECT);
        }
    }
    for ghost in &architect.ghosts {
        outline((gizmos.0, gizmos.1), ghost, GHOST);
    }
    match &architect.drawing {
        Some((drawing, _)) => {
            let area = drawing.area();
            let color = match drawing.tool {
                Tool::Build => BUILD,
                Tool::Carve => CARVE,
                Tool::Select => SELECT,
            };
            outline((gizmos.0, gizmos.1), &area, color);
            if drawing.tool != Tool::Select {
                rings(gizmos.0, architect.shape, &area, color);
            }
        }
        None if architect.mode == Mode::Draw => {
            if let Some((block, _)) = architect.aim {
                let cell = EditBox::new(block, block);
                let (centre, size) = bounds(&cell);
                gizmos
                    .0
                    .cube(Transform::from_translation(centre).with_scale(size), AIMED);
            }
        }
        None => {}
    }
}

/// The caps and what they do, in the panel: the gestures, and while Alt is held, the letters
/// with it in their place, which keeps the panel short.
fn hints(key_map: &KeyMap) -> [Vec<(String, &'static str)>; 2] {
    let cap = |name: &str| tr_as("keycap", name).to_string();
    let twice = |name: &str| format!("{} ×2", cap(name));
    let mode_key = key_map
        .map
        .get(&GameAction::ArchitectMode)
        .and_then(|keys| keys.first())
        .map_or_else(
            || tr("hint.first.no_key").to_string(),
            |&key| key_label(key),
        );
    let gestures = vec![
        (twice("RMB"), "world_edit.hint.build"),
        (twice("LMB"), "world_edit.hint.carve"),
        (format!("Alt+{}", twice("LMB")), "world_edit.hint.select"),
        (cap("Wheel"), "world_edit.hint.wheel"),
        ("Alt".into(), "world_edit.hint.more"),
        (mode_key, "world_edit.hint.quit"),
    ];
    let letters = vec![
        ("Alt+F".into(), "world_edit.hint.fill"),
        ("Alt+D".into(), "world_edit.hint.clear"),
        ("Alt+R".into(), "world_edit.hint.replace"),
        ("Alt+C/X/V".into(), "world_edit.hint.clipboard"),
        ("Alt+E".into(), "world_edit.hint.stack"),
        ("Alt+S/H/M".into(), "world_edit.hint.settings"),
        ("Alt+B".into(), "world_edit.hint.mix"),
        ("Alt+A".into(), "world_edit.hint.air"),
        ("Alt+P".into(), "world_edit.hint.blueprints"),
        ("Alt+Z/Y".into(), "world_edit.hint.history"),
        ("Alt+Q".into(), "world_edit.hint.deselect"),
    ];
    [gestures, letters]
}

fn small_text(text: impl Into<String>, font: &Handle<Font>, color: Color) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            font: font.clone().into(),
            font_size: px(theme::font_s()).into(),
            ..default()
        },
        TextColor(color),
        Pickable::IGNORE,
    )
}

/// Spawns the panel in the top-left column while the mode is on, and takes it away when it goes
/// off; the keys bound anew spawn it again.
fn show_panel(
    architect: Res<Architect>,
    key_map: Res<KeyMap>,
    panels: Query<Entity, With<ArchitectPanel>>,
    corner: Option<Single<Entity, With<TopLeftColumn>>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let shown = !panels.is_empty();
    if shown && (!architect.on || key_map.is_changed()) {
        for panel in &panels {
            commands.entity(panel).despawn();
        }
    } else if shown || !architect.on {
        return;
    }
    let (Some(corner), true) = (corner, architect.on) else {
        return;
    };
    let font: Handle<Font> = assets.load(FONT_PATH);
    let glyph_font: Handle<Font> = assets.load(MONO_FONT_PATH);
    let panel = commands
        .spawn((
            ArchitectPanel,
            Name::new(tr("world_edit.title")),
            ChildOf(*corner),
            Node {
                width: px(PANEL_WIDTH),
                padding: UiRect::all(px(theme::space_s())),
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                ..default()
            },
            BackgroundColor(theme::panel().with_alpha(0.85)),
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        Text::new(tr("world_edit.title")),
        TextFont {
            font: font.clone().into(),
            font_size: px(theme::font_m()).into(),
            ..default()
        },
        TextColor(theme::accent()),
        Pickable::IGNORE,
        ChildOf(panel),
    ));
    for line in [Line::Settings, Line::Selection, Line::Status] {
        commands.spawn((line, small_text("", &font, theme::text()), ChildOf(panel)));
    }
    for (letters, pairs) in [false, true].into_iter().zip(hints(&key_map)) {
        let keys = commands
            .spawn((
                HintRow { letters },
                Node {
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: px(theme::space_s()),
                    row_gap: px(theme::space_xs()),
                    margin: UiRect::top(px(theme::space_xs())),
                    display: if letters {
                        Display::None
                    } else {
                        Display::Flex
                    },
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(panel),
            ))
            .id();
        for (cap, label) in pairs {
            let pair = commands
                .spawn((
                    Node {
                        column_gap: px(theme::space_xs()),
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    Pickable::IGNORE,
                    ChildOf(keys),
                ))
                .id();
            commands.spawn((
                key_cap(&cap, font.clone(), glyph_font.clone()),
                ChildOf(pair),
            ));
            commands.spawn((small_text(tr(label), &font, theme::muted()), ChildOf(pair)));
        }
    }
}

fn shape_key(shape: Shape) -> &'static str {
    match shape {
        Shape::Cuboid => "world_edit.shape.cuboid",
        Shape::Cylinder => "world_edit.shape.cylinder",
        Shape::Sphere => "world_edit.shape.sphere",
    }
}

fn fill_key(fill: Fill) -> &'static str {
    match fill {
        Fill::Solid => "world_edit.fill.solid",
        Fill::Hollow => "world_edit.fill.hollow",
        Fill::Walls => "world_edit.fill.walls",
        Fill::Outline => "world_edit.fill.outline",
    }
}

fn mask_key(mask: Mask) -> &'static str {
    match mask {
        Mask::All | Mask::Only(_) => "world_edit.mask.all",
        Mask::Empty => "world_edit.mask.empty",
        Mask::Blocks => "world_edit.mask.blocks",
    }
}

/// "12 × 4 × 30".
pub(super) fn size_words(size: IVec3) -> String {
    format!("{} × {} × {}", size.x, size.y, size.z)
}

/// What a line of the panel says now.
fn line_words(architect: &Architect, line: Line) -> String {
    match line {
        Line::Settings => {
            let mut words = format!(
                "{} · {} · {}",
                tr(shape_key(architect.shape)),
                tr(fill_key(architect.fill)),
                tr(mask_key(architect.mask))
            );
            if architect.mix {
                words = format!("{words} · {}", tr("world_edit.hud.mix"));
            }
            words
        }
        Line::Selection => match &architect.selection {
            Some(area) => trf(
                "world_edit.hud.selection",
                &[
                    ("size", &size_words(area.size())),
                    ("count", &area.volume()),
                ],
            ),
            None => tr("world_edit.hud.no_selection").to_string(),
        },
        Line::Status => match (architect.working, architect.mode) {
            (Some((done, total)), _) => {
                let percent = done * 100 / total.max(1);
                trf("world_edit.hud.working", &[("percent", &percent)])
            }
            (None, Mode::Paste { .. }) => {
                let air = if architect.skip_air {
                    "world_edit.hud.air_skipped"
                } else {
                    "world_edit.hud.air_pasted"
                };
                format!("{} · {}", tr("world_edit.hud.pasting"), tr(air))
            }
            (None, Mode::Stack { count }) => trf("world_edit.hud.stacking", &[("count", &count)]),
            (None, Mode::Draw) => trf(
                "world_edit.hud.history",
                &[("undo", &architect.undo), ("redo", &architect.redo)],
            ),
        },
    }
}

fn write_panel(
    architect: Res<Architect>,
    keys: Res<ButtonInput<KeyCode>>,
    mut lines: Query<(&Line, &mut Text)>,
    mut rows: Query<(&HintRow, &mut Node)>,
) {
    for (line, mut text) in &mut lines {
        let words = line_words(&architect, *line);
        if text.0 != words {
            text.0 = words;
        }
    }
    let alt = keys.pressed(KeyCode::AltLeft);
    for (row, mut node) in &mut rows {
        let display = if row.letters == alt {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

fn spawn_measure(assets: Res<AssetServer>, mut commands: Commands) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: percent(50),
            left: px(0),
            right: px(0),
            margin: UiRect::top(px(MEASURE_BELOW)),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Pickable::IGNORE,
        DespawnOnExit(GameState::Game),
        children![(
            Measure,
            Visibility::Hidden,
            Node {
                padding: UiRect::axes(px(theme::space_s()), px(theme::space_xs())),
                ..default()
            },
            BackgroundColor(theme::panel().with_alpha(0.7)),
            small_text("", &font, theme::text()),
        )],
    ));
}

/// The size of the box drawn, pasted or stacked, and its cells; too many, in the danger colour.
fn write_measure(
    architect: Res<Architect>,
    mut measure: Query<(&mut Text, &mut TextColor, &mut Visibility), With<Measure>>,
) {
    let Ok((mut text, mut color, mut visibility)) = measure.single_mut() else {
        return;
    };
    let shown = match (&architect.drawing, architect.mode) {
        _ if !architect.on => None,
        (Some((drawing, _)), _) => Some(drawing.area()),
        (None, Mode::Paste { .. }) => architect.ghosts.first().copied(),
        (None, Mode::Stack { .. }) => match (architect.ghosts.first(), architect.ghosts.last()) {
            (Some(first), Some(last)) => Some(EditBox::new(first.min, last.max)),
            _ => None,
        },
        (None, Mode::Draw) => None,
    };
    let Some(area) = shown else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    visibility.set_if_neq(Visibility::Inherited);
    let cells = area.volume();
    let mut words = format!("{} · {cells}", size_words(area.size()));
    if cells > MAX_EDIT_CELLS {
        words = format!("{words} · {}", tr("world_edit.too_large"));
    }
    if text.0 != words {
        text.0 = words;
    }
    let wanted = if cells > MAX_EDIT_CELLS {
        theme::danger()
    } else {
        theme::text()
    };
    color.set_if_neq(TextColor(wanted));
}
