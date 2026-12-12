use super::FpsText;
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::state::{GameState, KeyMap};
use crate::ui::assets::{FONT_PATH, MONO_FONT_PATH};
use crate::ui::hud::corner::TopLeftColumn;
use crate::ui::hud::UIMode;
use crate::ui::theme;
use bevy::prelude::*;

/// Marker to find the container entity so we can show/hide the FPS counter
#[derive(Component)]
pub struct HudRoot;

/// How much the debug overlay shows: Shift+F3 goes to the next one while it is shown.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebugMode {
    /// One line: the frame rate, the position, the biome and the facing.
    Compact,
    /// The cards of the performance, the position, the world and the target.
    #[default]
    Standard,
    /// The standard cards, and that of the entities and the network.
    Full,
}

impl DebugMode {
    pub fn next(self) -> Self {
        match self {
            DebugMode::Compact => DebugMode::Standard,
            DebugMode::Standard => DebugMode::Full,
            DebugMode::Full => DebugMode::Compact,
        }
    }
}

/// A part of the overlay, shown in the modes it lists.
#[derive(Component)]
pub struct ModePart(pub &'static [DebugMode]);

/// A text of the overlay, written by the system of its card.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    FrameMs,
    OnePercentLow,
    /// What the target frame rate lowers (`adaptive_quality`).
    AdaptiveQuality,
    /// The coordinate of the player on the axis 0 (x), 1 (y) or 2 (z), to the hundredth.
    Axis(usize),
    /// The same, to the tenth, in the compact line.
    ShortAxis(usize),
    Block,
    Chunk,
    InChunk,
    Facing,
    FacingAngles,
    Biome,
    Day,
    Clock,
    Tick,
    Weather,
    WeatherLevels,
    Chunks,
    Meshing,
    TargetName,
    TargetDetail,
    TargetDistance,
    Entities,
    EntityKinds,
    Players,
    Ping,
    Protocol,
    /// How the game reaches the friends of the world, or the friend's world.
    FriendLink,
}

/// The bar `n` of the frame time graph, from the left. Spawned only while the overlay is shown
/// (`spawn_graph_bars`): the UI walks every node each frame, hidden or not.
#[derive(Component)]
pub struct GraphBar(pub usize);

/// The plot of the frame time graph, which holds its bars while the overlay is shown.
#[derive(Component)]
pub struct GraphPlot;

/// The colour of the biome on the maps, before its name.
#[derive(Component)]
pub struct BiomeSwatch;

/// The needle of the compass, turned to the facing of the camera.
#[derive(Component)]
pub struct CompassNeedle;

/// The mark of the time on the bar of the day.
#[derive(Component)]
pub struct DayMarker;

/// The rain level, filling its bar.
#[derive(Component)]
pub struct RainFill;

/// The icon of the targeted block.
#[derive(Component)]
pub struct TargetIcon;

/// The colours of the axes: x red, y green, z blue, as in the editors.
pub const AXIS_COLORS: [Color; 3] = [
    Color::srgb(0.937, 0.420, 0.357),
    Color::srgb(0.471, 0.780, 0.373),
    Color::srgb(0.373, 0.620, 0.910),
];
/// The bars of the frame time graph: the last 7 s, 2 px each.
pub const GRAPH_BARS: usize = 140;
pub const GRAPH_BAR_WIDTH: f32 = 2.0;
pub const GRAPH_HEIGHT: f32 = 60.0;
/// The frame time at the top of the graph; longer frames are cut there.
pub const GRAPH_SCALE_MS: f32 = 40.0;
const CARD_WIDTH: f32 = 300.0;
const LABEL_WIDTH: f32 = 76.0;
const BAR_HEIGHT: f32 = 6.0;

/// The height of the bar of a frame of `ms` in the graph.
pub fn graph_bar_height(ms: f32) -> f32 {
    (ms.min(GRAPH_SCALE_MS) / GRAPH_SCALE_MS * GRAPH_HEIGHT).max(1.0)
}

/// The font of the overlay, monospaced so that the numbers do not jitter.
pub(crate) fn debug_font(assets: &AssetServer) -> TextFont {
    TextFont {
        font: assets.load(MONO_FONT_PATH).into(),
        ..TextFont::from_font_size(theme::font_s())
    }
}

/// One line of the debug overlay, showing `text` until its system updates it.
pub(crate) fn debug_line(text: &str, color: Color, font: TextFont) -> impl Bundle {
    (Text::new(text), font, TextColor(color))
}

/// The fonts of the overlay: the numbers, the labels and the titles of the cards. The
/// multimeter's card (`world::power::meter`) is drawn with them too.
#[derive(Clone)]
pub(crate) struct Fonts {
    pub(crate) value: TextFont,
    pub(crate) label: TextFont,
    pub(crate) title: TextFont,
}

impl Fonts {
    pub(crate) fn new(assets: &AssetServer) -> Self {
        let value = debug_font(assets);
        Self {
            label: sized(&value, theme::font_s() - 2.0),
            title: TextFont {
                font: assets.load(FONT_PATH).into(),
                ..TextFont::from_font_size(theme::font_s())
            },
            value,
        }
    }

    pub(crate) fn value(&self, text: &str) -> impl Bundle {
        debug_line(text, theme::text(), self.value.clone())
    }

    pub(crate) fn muted(&self, text: &str) -> impl Bundle {
        debug_line(text, theme::muted(), self.label.clone())
    }

    fn field(&self, field: Field) -> impl Bundle {
        (field, self.value(""))
    }

    fn muted_field(&self, field: Field) -> impl Bundle {
        (field, self.muted(""))
    }
}

/// `font` at `size`.
fn sized(font: &TextFont, size: f32) -> TextFont {
    TextFont {
        font: font.font.clone(),
        ..TextFont::from_font_size(size)
    }
}

/// A raised bevel: the light edge on the top and the left.
fn bevel() -> BorderColor {
    BorderColor {
        top: theme::bevel_hi(),
        left: theme::bevel_hi(),
        bottom: theme::bevel_lo(),
        right: theme::bevel_lo(),
    }
}

pub(crate) fn row(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: px(gap),
        ..default()
    }
}

/// A card of the overlay, titled, with the thing on the right of its title if any.
pub(crate) fn card(
    commands: &mut Commands,
    fonts: &Fonts,
    parent: Entity,
    title: &str,
) -> (Entity, Entity) {
    let card = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                width: px(CARD_WIDTH),
                padding: UiRect::all(px(theme::space_s())),
                border: UiRect::all(px(2.0)),
                row_gap: px(theme::space_xs()),
                ..default()
            },
            bevel(),
            BackgroundColor(theme::panel()),
            ChildOf(parent),
        ))
        .id();
    let header = commands
        .spawn((
            Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                margin: UiRect::bottom(px(2.0)),
                ..default()
            },
            ChildOf(card),
        ))
        .id();
    commands.spawn((
        debug_line(title, theme::accent(), fonts.title.clone()),
        ChildOf(header),
    ));
    (card, header)
}

/// A row of a card: its label, then what `fill` puts in its value.
fn labelled(
    commands: &mut Commands,
    fonts: &Fonts,
    card: Entity,
    label: &str,
    fill: impl FnOnce(&mut ChildSpawnerCommands),
) {
    commands
        .spawn((
            Node {
                align_items: AlignItems::FlexStart,
                ..row(theme::space_xs())
            },
            ChildOf(card),
        ))
        .with_children(|row_| {
            row_.spawn((
                fonts.muted(label),
                Node {
                    width: px(LABEL_WIDTH),
                    // On the baseline of the larger value
                    margin: UiRect::top(px(2.0)),
                    flex_shrink: 0.0,
                    ..default()
                },
            ));
            row_.spawn(Node {
                flex_grow: 1.0,
                ..row(theme::space_xs() + 2.0)
            })
            .with_children(fill);
        });
}

/// A thin bar under a value.
pub(crate) fn bar() -> impl Bundle {
    (
        Node {
            width: percent(100),
            height: px(BAR_HEIGHT),
            margin: UiRect::top(px(2.0)),
            ..default()
        },
        BackgroundColor(theme::slot()),
    )
}

/// A row of the three coordinates, each on the colour of its axis.
fn axes(parent: &mut ChildSpawnerCommands, fonts: &Fonts, field: fn(usize) -> Field, boxed: bool) {
    for (axis, color) in AXIS_COLORS.iter().enumerate() {
        if !boxed {
            parent.spawn((field(axis), debug_line("", *color, fonts.value.clone())));
            continue;
        }
        parent
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    padding: UiRect::axes(px(6.0), px(2.0)),
                    border: UiRect::left(px(3.0)),
                    ..default()
                },
                BorderColor::all(*color),
                BackgroundColor(theme::slot()),
            ))
            .with_children(|cell| {
                let name = ["X", "Y", "Z"][axis];
                cell.spawn(debug_line(name, *color, fonts.title.clone()));
                cell.spawn(fonts.field(field(axis)));
            });
    }
}

/// The debug overlay in the top-left corner, in cards: the performance, the position, the
/// world, the targeted block, and the entities and the network; or one compact line. Each card
/// is written by its own system, only while the overlay is shown.
pub fn setup_hud(
    mut commands: Commands,
    assets: Res<AssetServer>,
    column: Single<Entity, With<TopLeftColumn>>,
) {
    let fonts = Fonts::new(&assets);
    let big = sized(&fonts.value, theme::font_xl());
    let root = commands
        .spawn((
            HudRoot,
            DespawnOnExit(GameState::Game),
            // Hidden until F3, and under the HUD panel (1), the held stack (3), the pause menu
            // (5) and the chat
            Visibility::Hidden,
            GlobalZIndex(-1),
            // First in the column, above the effects and the first-step hint
            ChildOf(*column),
            Node {
                // Out of the layout while hidden, so the rest of the column moves up
                display: Display::None,
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::FlexStart,
                column_gap: px(theme::space_s()),
                ..default()
            },
        ))
        .id();

    // The compact line
    commands
        .spawn((
            ModePart(&[DebugMode::Compact]),
            Node {
                padding: UiRect::axes(px(theme::space_s()), px(theme::space_xs())),
                border: UiRect::all(px(2.0)),
                ..row(theme::space_m())
            },
            bevel(),
            BackgroundColor(theme::panel()),
            ChildOf(root),
        ))
        .with_children(|line| {
            line.spawn(fonts.value("")).with_child((
                FpsText,
                TextSpan::new(" N/A"),
                fonts.value.clone(),
                TextColor(theme::text()),
            ));
            line.spawn(fonts.muted("fps"));
            line.spawn(fonts.muted_field(Field::FrameMs));
            line.spawn(row(theme::space_s()))
                .with_children(|xyz| axes(xyz, &fonts, Field::ShortAxis, false));
            line.spawn(row(theme::space_xs() + 2.0))
                .with_children(|biome| {
                    biome.spawn(swatch());
                    biome.spawn(fonts.field(Field::Biome));
                });
            line.spawn(fonts.muted_field(Field::Facing));
        });

    let standard: &'static [DebugMode] = &[DebugMode::Standard, DebugMode::Full];
    let column = |commands: &mut Commands, modes: &'static [DebugMode]| {
        commands
            .spawn((
                ModePart(modes),
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(theme::space_s()),
                    ..default()
                },
                ChildOf(root),
            ))
            .id()
    };
    let first = column(&mut commands, standard);
    let second = column(&mut commands, standard);
    let third = column(&mut commands, &[DebugMode::Full]);

    // Performance
    let (perf, _) = card(&mut commands, &fonts, first, "Performance");
    commands
        .spawn((
            Node {
                align_items: AlignItems::FlexEnd,
                ..row(theme::space_m())
            },
            ChildOf(perf),
        ))
        .with_children(|line| {
            line.spawn((Node {
                align_items: AlignItems::Baseline,
                ..row(theme::space_xs())
            },))
                .with_children(|fps| {
                    fps.spawn(debug_line("", theme::text(), big.clone()))
                        .with_child((
                            FpsText,
                            TextSpan::new(" N/A"),
                            big.clone(),
                            TextColor(theme::text()),
                        ));
                    fps.spawn(fonts.muted("fps"));
                });
            line.spawn(Node {
                flex_direction: FlexDirection::Column,
                ..default()
            })
            .with_children(|stats| {
                stats.spawn(row(theme::space_xs())).with_children(|ms| {
                    ms.spawn(fonts.field(Field::FrameMs));
                });
                stats.spawn(row(theme::space_xs())).with_children(|low| {
                    low.spawn(fonts.muted("1% low"));
                    low.spawn(fonts.field(Field::OnePercentLow));
                });
            });
        });
    let plot = commands
        .spawn((
            Node {
                width: px(GRAPH_BAR_WIDTH * GRAPH_BARS as f32),
                height: px(GRAPH_HEIGHT),
                align_items: AlignItems::FlexEnd,
                margin: UiRect::top(px(theme::space_xs())),
                ..default()
            },
            BackgroundColor(theme::slot()),
            GraphPlot,
            ChildOf(perf),
        ))
        .id();
    for (fps, color) in [(60.0, theme::ok()), (30.0, theme::danger())] {
        let ms: f32 = 1000.0 / fps;
        let height = graph_bar_height(ms);
        commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                bottom: px(height),
                height: px(1),
                ..default()
            },
            BackgroundColor(color.with_alpha(0.7)),
            ChildOf(plot),
        ));
        commands.spawn((
            debug_line(
                &format!("{ms:.1} ms"),
                theme::muted(),
                sized(&fonts.value, theme::font_s() - 4.0),
            ),
            Node {
                position_type: PositionType::Absolute,
                left: px(2.0),
                bottom: px(height + 1.0),
                ..default()
            },
            ChildOf(plot),
        ));
    }

    // What the target frame rate lowers, under the graph
    commands.spawn((fonts.muted_field(Field::AdaptiveQuality), ChildOf(perf)));

    // Position
    let (position, header) = card(&mut commands, &fonts, first, "Position");
    commands.spawn((compass(&fonts), ChildOf(header)));
    commands
        .spawn((
            Node {
                column_gap: px(theme::space_xs()),
                margin: UiRect::bottom(px(2.0)),
                ..default()
            },
            ChildOf(position),
        ))
        .with_children(|xyz| axes(xyz, &fonts, Field::Axis, true));
    labelled(&mut commands, &fonts, position, "Block", |value| {
        value.spawn(fonts.field(Field::Block));
    });
    labelled(&mut commands, &fonts, position, "Chunk", |value| {
        value.spawn(fonts.field(Field::Chunk));
        value.spawn(fonts.muted_field(Field::InChunk));
    });
    labelled(&mut commands, &fonts, position, "Facing", |value| {
        value.spawn(fonts.field(Field::Facing));
        value.spawn(fonts.muted_field(Field::FacingAngles));
    });
    labelled(&mut commands, &fonts, position, "Biome", |value| {
        value.spawn(swatch());
        value.spawn(fonts.field(Field::Biome));
    });

    // World
    let (world, header) = card(&mut commands, &fonts, second, "World");
    commands.spawn((fonts.muted_field(Field::Day), ChildOf(header)));
    labelled(&mut commands, &fonts, world, "Time", |value| {
        value
            .spawn(Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                ..default()
            })
            .with_children(|time| {
                time.spawn(row(theme::space_xs() + 2.0))
                    .with_children(|line| {
                        line.spawn(fonts.field(Field::Clock));
                        line.spawn(fonts.muted_field(Field::Tick));
                    });
                // The night, from 18:00, then the day, from 6:00
                time.spawn(bar()).with_children(|track| {
                    for color in [theme::bevel_hi(), theme::accent_lo()] {
                        track.spawn((
                            Node {
                                width: percent(50),
                                height: percent(100),
                                ..default()
                            },
                            BackgroundColor(color),
                        ));
                    }
                    track.spawn((
                        DayMarker,
                        Node {
                            position_type: PositionType::Absolute,
                            width: px(2.0),
                            top: px(-1.0),
                            bottom: px(-1.0),
                            ..default()
                        },
                        BackgroundColor(theme::text()),
                    ));
                });
            });
    });
    labelled(&mut commands, &fonts, world, "Weather", |value| {
        value
            .spawn(Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                ..default()
            })
            .with_children(|weather| {
                weather
                    .spawn(row(theme::space_xs() + 2.0))
                    .with_children(|line| {
                        line.spawn(fonts.field(Field::Weather));
                        line.spawn(fonts.muted_field(Field::WeatherLevels));
                    });
                weather.spawn(bar()).with_child((
                    RainFill,
                    Node {
                        width: percent(0),
                        height: percent(100),
                        ..default()
                    },
                    BackgroundColor(AXIS_COLORS[2]),
                ));
            });
    });
    labelled(&mut commands, &fonts, world, "Chunks", |value| {
        value.spawn(fonts.field(Field::Chunks));
        value.spawn(fonts.muted("loaded"));
    });
    labelled(&mut commands, &fonts, world, "Meshing", |value| {
        value.spawn(fonts.field(Field::Meshing));
        value.spawn(fonts.muted("queued"));
    });

    // Target
    let (target, header) = card(&mut commands, &fonts, second, "Target");
    commands.spawn((fonts.muted_field(Field::TargetDistance), ChildOf(header)));
    commands
        .spawn((row(theme::space_s()), ChildOf(target)))
        .with_children(|line| {
            line.spawn((
                TargetIcon,
                ImageNode::default(),
                Node {
                    display: Display::None,
                    width: px(32.0),
                    height: px(32.0),
                    flex_shrink: 0.0,
                    ..default()
                },
            ));
            line.spawn(Node {
                flex_direction: FlexDirection::Column,
                ..default()
            })
            .with_children(|text| {
                text.spawn(fonts.field(Field::TargetName));
                text.spawn(fonts.muted_field(Field::TargetDetail));
            });
        });

    // Entities and network
    let (network, _) = card(&mut commands, &fonts, third, "Entities & network");
    labelled(&mut commands, &fonts, network, "Entities", |value| {
        value.spawn(fonts.field(Field::Entities));
        value.spawn(fonts.muted_field(Field::EntityKinds));
    });
    labelled(&mut commands, &fonts, network, "Players", |value| {
        value.spawn(fonts.field(Field::Players));
    });
    labelled(&mut commands, &fonts, network, "Ping", |value| {
        value.spawn(fonts.field(Field::Ping));
    });
    labelled(&mut commands, &fonts, network, "Protocol", |value| {
        value.spawn(fonts.field(Field::Protocol));
    });
    labelled(&mut commands, &fonts, network, "Friends", |value| {
        value.spawn(fonts.field(Field::FriendLink));
    });
}

fn swatch() -> impl Bundle {
    (
        BiomeSwatch,
        Node {
            width: px(10.0),
            height: px(10.0),
            ..default()
        },
        BackgroundColor(theme::muted()),
    )
}

/// The compass: north up, the needle pointing where the camera faces, its red end forward.
fn compass(fonts: &Fonts) -> impl Bundle {
    (
        Node {
            width: px(26.0),
            height: px(26.0),
            border: UiRect::all(px(1.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BorderColor::all(theme::bevel_hi()),
        BackgroundColor(theme::slot()),
        children![
            (
                debug_line("N", theme::muted(), sized(&fonts.value, 9.0)),
                Node {
                    position_type: PositionType::Absolute,
                    top: px(-1.0),
                    ..default()
                },
            ),
            (
                CompassNeedle,
                Node {
                    flex_direction: FlexDirection::Column,
                    width: px(3.0),
                    height: px(18.0),
                    ..default()
                },
                children![
                    (
                        Node {
                            height: percent(50),
                            ..default()
                        },
                        BackgroundColor(theme::danger()),
                    ),
                    (
                        Node {
                            height: percent(50),
                            ..default()
                        },
                        BackgroundColor(theme::muted()),
                    ),
                ],
            ),
        ],
    )
}

/// Whether the player acts on the world: no dialog is open and nothing is being typed. The run
/// condition of the game keys.
pub fn in_gameplay(ui_mode: Res<UIMode>) -> bool {
    *ui_mode == UIMode::Closed
}

/// Whether the debug overlay is shown: the run condition of its texts, and of the egui
/// inspector, which opens and closes with it.
pub fn debug_overlay_shown(overlay: Query<&Visibility, With<HudRoot>>) -> bool {
    overlay
        .iter()
        .any(|visibility| *visibility == Visibility::Visible)
}

/// F3 shows and hides the overlay; Shift+F3 shows its next mode while it is shown.
pub fn toggle_hud_system(
    mut q: Query<&mut Visibility, With<HudRoot>>,
    kbd: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    mut mode: ResMut<DebugMode>,
) {
    if !is_action_just_pressed(GameAction::ToggleFps, &kbd, &key_map) {
        return;
    }
    let Ok(mut vis) = q.single_mut() else {
        return;
    };
    let shift = kbd.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    *vis = match (*vis, shift) {
        (Visibility::Hidden, _) => Visibility::Visible,
        (_, true) => {
            *mode = mode.next();
            Visibility::Visible
        }
        (_, false) => Visibility::Hidden,
    };
}

/// Spawns the bars of the frame time graph when the overlay is shown, and despawns them when it
/// is hidden: 140 nodes the UI would otherwise walk each frame for nothing. They are spawned
/// before the plot's guide lines, which are absolute and drawn over them either way.
pub fn spawn_graph_bars(
    mut commands: Commands,
    overlay: Query<&Visibility, With<HudRoot>>,
    plots: Query<Entity, With<GraphPlot>>,
    bars: Query<Entity, With<GraphBar>>,
) {
    let shown = overlay
        .iter()
        .any(|visibility| *visibility == Visibility::Visible);
    if !shown {
        for bar in &bars {
            commands.entity(bar).despawn();
        }
        return;
    }
    if !bars.is_empty() {
        return;
    }
    for plot in &plots {
        let spawned: Vec<Entity> = (0..GRAPH_BARS)
            .map(|n| {
                commands
                    .spawn((
                        GraphBar(n),
                        Node {
                            width: px(GRAPH_BAR_WIDTH),
                            height: px(0),
                            ..default()
                        },
                        BackgroundColor(theme::text()),
                    ))
                    .id()
            })
            .collect();
        // First among the children, where they were spawned with the overlay
        commands.entity(plot).insert_children(0, &spawned);
    }
}

/// Takes the hidden overlay out of the layout, so that it leaves no gap at the top of its
/// column, and puts it back once shown.
pub fn lay_out_debug_overlay(
    mut overlay: Query<(&Visibility, &mut Node), (With<HudRoot>, Changed<Visibility>)>,
) {
    for (visibility, mut node) in &mut overlay {
        node.display = match visibility {
            Visibility::Hidden => Display::None,
            _ => Display::Flex,
        };
    }
}

/// Lays out the parts of the overlay of its mode, and takes the others out.
pub fn show_debug_mode(mode: Res<DebugMode>, mut parts: Query<(&ModePart, &mut Node)>) {
    for (ModePart(modes), mut node) in &mut parts {
        let display = if modes.contains(&mode) {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn the_overlay_texts_and_the_inspector_run_only_while_the_overlay_is_shown() {
        let mut world = World::new();
        assert!(!world.run_system_once(debug_overlay_shown).unwrap());

        let root = world.spawn((HudRoot, Visibility::Hidden)).id();
        assert!(!world.run_system_once(debug_overlay_shown).unwrap());

        world.entity_mut(root).insert(Visibility::Visible);
        assert!(world.run_system_once(debug_overlay_shown).unwrap());
    }

    #[test]
    fn the_modes_go_round() {
        assert_eq!(DebugMode::default(), DebugMode::Standard);
        assert_eq!(DebugMode::Standard.next(), DebugMode::Full);
        assert_eq!(DebugMode::Full.next(), DebugMode::Compact);
        assert_eq!(DebugMode::Compact.next(), DebugMode::Standard);
    }

    #[test]
    fn only_the_parts_of_the_mode_are_laid_out() {
        let mut world = World::new();
        world.insert_resource(DebugMode::Compact);
        let compact = world
            .spawn((ModePart(&[DebugMode::Compact]), Node::default()))
            .id();
        let full = world
            .spawn((ModePart(&[DebugMode::Full]), Node::default()))
            .id();
        world.run_system_once(show_debug_mode).unwrap();
        assert_eq!(world.get::<Node>(compact).unwrap().display, Display::Flex);
        assert_eq!(world.get::<Node>(full).unwrap().display, Display::None);
    }

    #[test]
    fn the_graph_bars_are_cut_at_its_top() {
        assert_eq!(graph_bar_height(GRAPH_SCALE_MS * 2.0), GRAPH_HEIGHT);
        assert_eq!(graph_bar_height(GRAPH_SCALE_MS / 2.0), GRAPH_HEIGHT / 2.0);
        assert_eq!(graph_bar_height(0.0), 1.0);
    }
}
