//! The furnace section of the inventory panel, where the chest section goes, laid out as
//! Minecraft's: the input slot, the flame under it, the fuel slot under the flame, then an arrow
//! pointing to a larger output slot. The flame and the arrow are the pack's
//! `gui/sprites/container/furnace/` sprites, drawn at twice their texels like the item icons,
//! over silhouettes of them.
//!
//! An alembic opens the same section; a combustion generator only its flame and its fuel slot;
//! an induction furnace all but its fuel slot, a bolt where the flame was, which shows how much
//! of the power it asks for it gets (`FurnaceKind`). An air generator shows its flame and its
//! fuel slot, and a line on the room it breathes into: its cells and its pressure, or that it is
//! not sealed (`RoomLine`).

use crate::i18n::{tr, trf};
use accesskit::Role;
use bevy::a11y::AccessibilityNode;
use bevy::prelude::*;
use shared::players::inventory::{FURNACE_FUEL_SLOT, FURNACE_INPUT_SLOT, FURNACE_OUTPUT_SLOT};
use shared::players::Inventory;
use shared::world::power::PowerKind;
use shared::world::rooms::{fill, generator_cell, is_air_generator};
use shared::world::{BlockId, ChunkMap, Furnace, Station};

use super::setup::icon;
use super::{FurnaceRow, InventoryCell};
use crate::ui::theme;
use crate::ui::widgets::slot::{slot, slot_node, SLOT_SIZE};
use crate::ui::widgets::tooltip::Tooltip;
use crate::world::{AtlasWrapper, ClientWorldMap};

pub const FURNACE_TITLE: &str = "furnace.title";
pub const ALEMBIC_TITLE: &str = "alembic.title";
pub const GENERATOR_TITLE: &str = "power.generator.title";
pub const INDUCTION_TITLE: &str = "power.induction.title";
pub const AIR_GENERATOR_TITLE: &str = "air_generator.title";
pub const STILL_TITLE: &str = "still.title";

/// What the block of an open furnace is, which sets the title, the slots and the gauges of its
/// section.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FurnaceKind {
    Furnace,
    /// Distils (`shared::world::alchemy`).
    Alembic,
    /// A combustion generator, which only burns its fuel.
    Generator,
    /// An induction furnace, which smelts on electricity and has no fuel.
    Induction,
    /// An air generator, which only burns its ice into the air of its room
    /// (`shared::world::rooms`).
    AirGenerator,
    /// Makes ergol for the rockets (`shared::vehicles::ergol`).
    Still,
}

impl FurnaceKind {
    /// What the block at `at` is: a furnace when it is not known.
    pub fn of(world_map: Option<&ClientWorldMap>, at: IVec3) -> Self {
        let id = world_map
            .and_then(|map| map.blocks.get_block(at))
            .map(|block| block.id);
        match (id, id.and_then(BlockId::power)) {
            (Some(BlockId::Alembic), _) => Self::Alembic,
            (Some(id), _) if is_air_generator(id) => Self::AirGenerator,
            (Some(BlockId::Still), _) => Self::Still,
            (_, Some(PowerKind::Generator)) => Self::Generator,
            (_, Some(PowerKind::Induction)) => Self::Induction,
            _ => Self::Furnace,
        }
    }

    /// The lang key of the title of its section.
    pub fn title(self) -> &'static str {
        match self {
            Self::Furnace => FURNACE_TITLE,
            Self::Alembic => ALEMBIC_TITLE,
            Self::Generator => GENERATOR_TITLE,
            Self::Induction => INDUCTION_TITLE,
            Self::AirGenerator => AIR_GENERATOR_TITLE,
            Self::Still => STILL_TITLE,
        }
    }

    /// What it makes, whose ticks fill the arrow.
    fn station(self) -> Station {
        match self {
            Self::Alembic => Station::Alembic,
            Self::Induction => Station::Induction,
            Self::Still => Station::Still,
            Self::Furnace | Self::Generator | Self::AirGenerator => Station::Furnace,
        }
    }

    /// Whether its section shows the slot `slot`: a generator only its fuel, an induction
    /// furnace all but its fuel.
    fn shows_slot(self, slot: u32) -> bool {
        match self {
            Self::Generator | Self::AirGenerator => slot == FURNACE_FUEL_SLOT,
            Self::Induction => slot != FURNACE_FUEL_SLOT,
            Self::Furnace | Self::Alembic | Self::Still => true,
        }
    }

    /// Whether its section shows `gauge`: the bolt in place of the flame for an induction
    /// furnace, the flame alone for a generator.
    fn shows_gauge(self, gauge: FurnaceGauge) -> bool {
        match self {
            Self::Generator | Self::AirGenerator => gauge == FurnaceGauge::Flame,
            Self::Induction => gauge != FurnaceGauge::Flame,
            Self::Furnace | Self::Alembic | Self::Still => gauge != FurnaceGauge::Bolt,
        }
    }
}

pub const FLAME_PATH: &str = "./graphics/hud/furnace_flame.png";
pub const FLAME_EMPTY_PATH: &str = "./graphics/hud/furnace_flame_empty.png";
pub const ARROW_PATH: &str = "./graphics/hud/furnace_arrow.png";
pub const ARROW_EMPTY_PATH: &str = "./graphics/hud/furnace_arrow_empty.png";
/// The bolt of an induction furnace: the cyan bolt of the storm charge of the wings, its
/// silhouette the same sprite in the colour of the others.
pub const BOLT_PATH: &str = crate::ui::hud::wings::STORM_CHARGE_PATH;

/// The side of the flame's sprite, in texels.
const FLAME_TEXELS: u32 = 14;
/// The side of the bolt's sprite, in texels.
const BOLT_TEXELS: u32 = 9;
/// The width and the height of the arrow's sprite, in texels.
const ARROW_TEXELS: UVec2 = UVec2::new(24, 16);
/// The logical px of a texel of the sprites: two, like the item icons.
const TEXEL: f32 = 2.0;

/// The side of the output slot, larger than the others like Minecraft's, in logical px.
pub fn output_size() -> f32 {
    SLOT_SIZE + 2.0 * theme::space_s()
}

/// A gauge of the open furnace: the flame, which burns down with the fuel, or the arrow, which
/// fills as the input cooks. Its children are the empty sprite, then the lit one, `GaugeFill`.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum FurnaceGauge {
    Flame,
    Arrow,
    /// The power an induction furnace gets of what it asks for.
    Bolt,
}

/// The lit sprite of a gauge, cut to the part its furnace shows.
#[derive(Component)]
pub struct GaugeFill;

/// The rows of the flame shown from its bottom, as Minecraft draws it: all of them when the fuel
/// is lit, one at its last tick, none once the furnace is out.
pub fn flame_rows(furnace: &Furnace) -> u32 {
    if !furnace.is_lit() {
        return 0;
    }
    // A burn left longer than its total, from a furnace whose total was lost, shows full
    let total = furnace.burn_total.max(furnace.burn_left);
    let left = f32::from(furnace.burn_left) / f32::from(total);
    (left * (FLAME_TEXELS - 1) as f32).ceil() as u32 + 1
}

/// The rows of the bolt of an induction furnace shown from its bottom: its satisfaction, which it
/// keeps in `burn_left` out of `burn_total` (`shared::world::power::devices`), all of them at
/// full power, none without.
pub fn bolt_rows(furnace: &Furnace) -> u32 {
    if furnace.burn_left == 0 || furnace.burn_total == 0 {
        return 0;
    }
    let got = f32::from(furnace.burn_left.min(furnace.burn_total)) / f32::from(furnace.burn_total);
    (got * BOLT_TEXELS as f32).ceil() as u32
}

/// The columns of the arrow of a furnace that makes a thing in `work_ticks`: an alembic's
/// distils slower.
pub fn arrow_columns_of(furnace: &Furnace, work_ticks: u16) -> u32 {
    let cooked = f32::from(furnace.cook.min(work_ticks)) / f32::from(work_ticks);
    (cooked * ARROW_TEXELS.x as f32).ceil() as u32
}

impl FurnaceGauge {
    /// The width and the height of its sprite, in texels.
    fn texels(self) -> UVec2 {
        match self {
            FurnaceGauge::Flame => UVec2::splat(FLAME_TEXELS),
            FurnaceGauge::Arrow => ARROW_TEXELS,
            FurnaceGauge::Bolt => UVec2::splat(BOLT_TEXELS),
        }
    }

    /// The texels of its sprite `furnace` shows, which makes a thing in `work_ticks`: the
    /// flame burns down from its top, the arrow fills from its left.
    fn shown(self, furnace: &Furnace, work_ticks: u16) -> URect {
        let full = self.texels();
        match self {
            FurnaceGauge::Flame => URect::new(0, full.y - flame_rows(furnace), full.x, full.y),
            FurnaceGauge::Arrow => URect::new(0, 0, arrow_columns_of(furnace, work_ticks), full.y),
            FurnaceGauge::Bolt => URect::new(0, full.y - bolt_rows(furnace), full.x, full.y),
        }
    }

    /// Its accessible name.
    fn label(self) -> &'static str {
        match self {
            FurnaceGauge::Flame => tr("furnace.fuel"),
            FurnaceGauge::Arrow => tr("furnace.smelting"),
            FurnaceGauge::Bolt => tr("power.gauge"),
        }
    }
}

/// A gauge, `Role::ProgressIndicator` from 0 to 100: the silhouette of its sprite in
/// `theme::bevel_hi()`, and the lit sprite over it, of which nothing shows yet.
fn gauge(gauge: FurnaceGauge, assets: &AssetServer) -> impl Bundle {
    let (empty, lit) = match gauge {
        FurnaceGauge::Flame => (FLAME_EMPTY_PATH, FLAME_PATH),
        FurnaceGauge::Arrow => (ARROW_EMPTY_PATH, ARROW_PATH),
        FurnaceGauge::Bolt => (BOLT_PATH, BOLT_PATH),
    };
    let size = gauge.texels().as_vec2() * TEXEL;
    let mut accessible = accesskit::Node::new(Role::ProgressIndicator);
    accessible.set_min_numeric_value(0.0);
    accessible.set_max_numeric_value(100.0);
    accessible.set_numeric_value(0.0);
    (
        gauge,
        // the role before the label: the label's default node must not win
        AccessibilityNode(accessible),
        AccessibleLabel::new(gauge.label()),
        Node {
            width: px(size.x),
            height: px(size.y),
            ..default()
        },
        Pickable::IGNORE,
        children![
            (
                ImageNode {
                    image: assets.load(empty),
                    color: theme::bevel_hi(),
                    ..default()
                },
                Node {
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
                Pickable::IGNORE,
            ),
            (
                GaugeFill,
                ImageNode::new(assets.load(lit)),
                // At the bottom of the flame, at the left of the arrow
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0.),
                    bottom: px(0.),
                    ..default()
                },
                Visibility::Hidden,
                Pickable::IGNORE,
            ),
        ],
    )
}

/// The flame lit in full, as the furnace cards of the item browser show it.
pub fn lit_flame(assets: &AssetServer) -> impl Bundle {
    let side = FLAME_TEXELS as f32 * TEXEL;
    (
        ImageNode::new(assets.load(FLAME_PATH)),
        Node {
            width: px(side),
            height: px(side),
            flex_shrink: 0.0,
            ..default()
        },
        Pickable::IGNORE,
    )
}

/// The furnace section, hidden until a furnace is open: a column of the input slot, the flame and
/// the fuel slot, the arrow, and the output slot.
pub(super) fn spawn_furnace_row(
    parent: &mut ChildSpawnerCommands,
    atlas: &AtlasWrapper,
    font: &Handle<Font>,
    assets: &AssetServer,
) {
    let cell = |id: u32, label: &str| {
        (
            InventoryCell { id },
            Tooltip::default(),
            slot(label, None, icon(atlas), font.clone()),
        )
    };
    parent
        .spawn((
            FurnaceRow,
            Node {
                display: Display::None,
                // In the middle of the panel, Minecraft's place
                align_self: AlignSelf::Center,
                align_items: AlignItems::Center,
                column_gap: px(theme::space_l()),
                ..default()
            },
        ))
        .with_children(|row| {
            row.spawn(Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(theme::space_xs()),
                ..default()
            })
            .with_children(|column| {
                column.spawn(cell(FURNACE_INPUT_SLOT, tr("furnace.input")));
                column.spawn(gauge(FurnaceGauge::Flame, assets));
                column.spawn(gauge(FurnaceGauge::Bolt, assets));
                column.spawn(cell(FURNACE_FUEL_SLOT, tr("furnace.fuel_slot")));
            });
            row.spawn(gauge(FurnaceGauge::Arrow, assets));
            row.spawn(cell(FURNACE_OUTPUT_SLOT, tr("furnace.output")))
                .insert(Node {
                    width: px(output_size()),
                    height: px(output_size()),
                    ..slot_node()
                });
            row.spawn((
                RoomLine,
                Text::new(""),
                TextFont {
                    font: font.clone().into(),
                    font_size: px(theme::font_s()).into(),
                    ..default()
                },
                TextColor(theme::muted()),
                Node {
                    display: Display::None,
                    max_width: px(4.0 * SLOT_SIZE),
                    ..default()
                },
                Pickable::IGNORE,
            ));
        });
}

/// The line of an open air generator on the room it breathes into, beside its fuel.
#[derive(Component)]
pub struct RoomLine;

/// The frames between two fills of the room of an open air generator: a fill reads up to 4 096
/// cells.
const ROOM_FRAMES: u32 = 15;

/// What the line of an air generator at `at` says of its room in `chunks`, whose air it holds
/// in `furnace` (`Furnace::cook`, sent by the server): walled in, under the open air that is
/// breathed, not sealed, or its cells and its pressure.
pub fn room_line(chunks: &ChunkMap, at: IVec3, furnace: &Furnace) -> String {
    let Some(cell) = generator_cell(chunks, at) else {
        return tr("air_generator.walled").to_string();
    };
    if chunks.breathable_air_at(cell.as_vec3() + 0.5) {
        return tr("air_generator.open_air").to_string();
    }
    let room = fill(chunks, cell);
    if !room.sealed {
        return tr("air_generator.not_sealed").to_string();
    }
    let cells = room.cells.len().max(1);
    let pressure = (f32::from(furnace.cook) / cells as f32 * 100.0)
        .round()
        .min(100.0) as u32;
    trf(
        "air_generator.room",
        &[("cells", &cells), ("pressure", &pressure)],
    )
}

/// Shows the line on its room of the air generator open, filled again every `ROOM_FRAMES`
/// frames; hides it for any other furnace.
pub fn display_room_line_system(
    inventory: Res<Inventory>,
    world_map: Res<ClientWorldMap>,
    mut lines: Query<(&mut Text, &mut Node), With<RoomLine>>,
    mut frames: Local<u32>,
) {
    let open = inventory
        .open_furnace
        .filter(|&at| FurnaceKind::of(Some(&world_map), at) == FurnaceKind::AirGenerator);
    for (_, mut node) in &mut lines {
        let wanted = if open.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != wanted {
            node.display = wanted;
        }
    }
    let Some(at) = open else {
        *frames = 0;
        return;
    };
    *frames = frames.wrapping_add(1);
    if *frames % ROOM_FRAMES != 1 {
        return;
    }
    let furnace = world_map.blocks.furnace(at).cloned().unwrap_or_default();
    let line = room_line(&world_map.blocks, at, &furnace);
    for (mut text, _) in &mut lines {
        if text.0 != line {
            text.0 = line.clone();
        }
    }
}

/// Draws the gauges of the open furnace as the server last sent it, and tells their values in
/// percent. They show nothing while its state is not known. Shows the slots and the gauges its
/// kind has (`FurnaceKind`).
pub fn display_furnace_system(
    inventory: Res<Inventory>,
    world_map: Res<ClientWorldMap>,
    mut gauges: Query<
        (&FurnaceGauge, &mut AccessibilityNode, &Children, &mut Node),
        Without<GaugeFill>,
    >,
    mut fills: Query<
        (&mut Node, &mut ImageNode, &mut Visibility),
        (With<GaugeFill>, Without<FurnaceGauge>),
    >,
    mut cells: Query<(&InventoryCell, &mut Node), (Without<FurnaceGauge>, Without<GaugeFill>)>,
) {
    let furnace = inventory
        .open_furnace
        .and_then(|pos| world_map.blocks.furnace(pos))
        .cloned()
        .unwrap_or_default();
    let kind = inventory.open_furnace.map_or(FurnaceKind::Furnace, |at| {
        FurnaceKind::of(Some(&world_map), at)
    });
    let display = |shown: bool| if shown { Display::Flex } else { Display::None };
    for (cell, mut node) in &mut cells {
        if [FURNACE_INPUT_SLOT, FURNACE_FUEL_SLOT, FURNACE_OUTPUT_SLOT].contains(&cell.id) {
            let wanted = display(kind.shows_slot(cell.id));
            if node.display != wanted {
                node.display = wanted;
            }
        }
    }
    for (&gauge, mut accessible, children, mut frame) in &mut gauges {
        let wanted = display(kind.shows_gauge(gauge));
        if frame.display != wanted {
            frame.display = wanted;
        }
        let shown = gauge.shown(&furnace, kind.station().work_ticks());
        let full = gauge.texels();
        let value = f64::from(shown.width() * shown.height()) / f64::from(full.x * full.y) * 100.0;
        if accessible.numeric_value() != Some(value) {
            accessible.set_numeric_value(value);
        }
        for child in children.iter() {
            let Ok((mut node, mut image, mut visibility)) = fills.get_mut(child) else {
                continue;
            };
            visibility.set_if_neq(if shown.is_empty() {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            });
            let rect = Some(shown.as_rect());
            if image.rect != rect {
                image.rect = rect;
            }
            let size = shown.size().as_vec2() * TEXEL;
            // A write marks the node changed, which lays the UI out again: only on a change
            if node.width != px(size.x) || node.height != px(size.y) {
                node.width = px(size.x);
                node.height = px(size.y);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use shared::world::{BlockId, ChunkMap, COOK_TICKS};

    /// The columns of the arrow of a furnace, shown from its left as Minecraft draws it: as far
    /// as the input has cooked.
    fn arrow_columns(furnace: &Furnace) -> u32 {
        arrow_columns_of(furnace, COOK_TICKS)
    }

    fn burning(burn_left: u16, burn_total: u16) -> Furnace {
        Furnace {
            burn_left,
            burn_total,
            ..default()
        }
    }

    fn cooking(cook: u16) -> Furnace {
        Furnace { cook, ..default() }
    }

    #[test]
    fn the_flame_burns_down_by_whole_rows_as_minecraft_s() {
        assert_eq!(flame_rows(&burning(0, 1600)), 0);
        assert_eq!(flame_rows(&burning(1600, 1600)), 14);
        assert_eq!(flame_rows(&burning(800, 1600)), 8);
        // Its last tick still shows a row
        assert_eq!(flame_rows(&burning(1, 1600)), 2);
        assert_eq!(flame_rows(&burning(1, 100)), 2);
        assert_eq!(flame_rows(&burning(100, 0)), 14);
    }

    #[test]
    fn a_bolt_is_full_at_full_power_and_empty_without() {
        use shared::world::power::devices::SATISFACTION_SCALE;
        let full = SATISFACTION_SCALE;
        assert_eq!(bolt_rows(&burning(full, full)), BOLT_TEXELS);
        assert_eq!(bolt_rows(&burning(0, full)), 0);
        let half = bolt_rows(&burning(full / 2, full));
        assert!(half > 0 && half < BOLT_TEXELS, "{half}");
        assert!(bolt_rows(&burning(1, full)) > 0, "a little power shows");
        // a furnace never told its scale shows nothing
        assert_eq!(bolt_rows(&burning(full, 0)), 0);
    }

    #[test]
    fn a_generator_shows_its_fuel_alone_and_an_induction_furnace_no_fuel() {
        use FurnaceKind as K;
        let all = [FURNACE_INPUT_SLOT, FURNACE_FUEL_SLOT, FURNACE_OUTPUT_SLOT];
        for slot in all {
            assert!(K::Furnace.shows_slot(slot) && K::Alembic.shows_slot(slot));
            assert_eq!(K::Generator.shows_slot(slot), slot == FURNACE_FUEL_SLOT);
            assert_eq!(K::Induction.shows_slot(slot), slot != FURNACE_FUEL_SLOT);
        }
        // The flame or the bolt, never both
        for kind in [K::Furnace, K::Alembic, K::Generator, K::Induction] {
            assert_ne!(
                kind.shows_gauge(FurnaceGauge::Flame),
                kind.shows_gauge(FurnaceGauge::Bolt),
                "{kind:?}"
            );
        }
        for gauge in [FurnaceGauge::Flame, FurnaceGauge::Arrow, FurnaceGauge::Bolt] {
            assert_eq!(
                K::Generator.shows_gauge(gauge),
                gauge == FurnaceGauge::Flame
            );
            assert_eq!(
                K::Induction.shows_gauge(gauge),
                gauge != FurnaceGauge::Flame
            );
        }
        let blocks = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        let mut world_map = ClientWorldMap {
            blocks,
            ..default()
        };
        let at = IVec3::new(1, 2, 3);
        for (id, kind) in [
            (BlockId::Furnace, K::Furnace),
            (BlockId::Alembic, K::Alembic),
            (BlockId::LitCombustionGenerator, K::Generator),
            (BlockId::InductionFurnace, K::Induction),
            (BlockId::LitAirGenerator, K::AirGenerator),
        ] {
            world_map.blocks.fill_box(at, at, id);
            assert_eq!(K::of(Some(&world_map), at), kind, "{id:?}");
        }
    }

    #[test]
    fn the_arrow_fills_by_whole_columns_as_the_input_cooks() {
        assert_eq!(arrow_columns(&cooking(0)), 0);
        assert_eq!(arrow_columns(&cooking(1)), 1);
        assert_eq!(arrow_columns(&cooking(100)), 12);
        assert_eq!(arrow_columns(&cooking(199)), 24);
        assert_eq!(arrow_columns(&cooking(COOK_TICKS)), 24);
    }

    /// The size, the part of its sprite and the visibility of the lit sprite of `gauge`, and the
    /// value it tells, once displayed.
    fn displayed(world: &mut World, gauge: Entity) -> (Vec2, Option<Rect>, Visibility, f64) {
        world.run_system_once(display_furnace_system).unwrap();
        let fill = world.get::<Children>(gauge).unwrap()[1];
        let node = world.get::<Node>(fill).unwrap();
        let size = match (node.width, node.height) {
            (Val::Px(width), Val::Px(height)) => Vec2::new(width, height),
            other => panic!("{other:?}"),
        };
        let value = world
            .get::<AccessibilityNode>(gauge)
            .unwrap()
            .numeric_value()
            .unwrap();
        (
            size,
            world.get::<ImageNode>(fill).unwrap().rect,
            *world.get::<Visibility>(fill).unwrap(),
            value,
        )
    }

    #[test]
    fn the_gauges_show_the_furnace_the_server_sent() {
        // The gauges load their sprites
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let world = app.world_mut();
        world.init_resource::<Inventory>();
        world.init_resource::<ClientWorldMap>();
        let assets = world.resource::<AssetServer>().clone();
        let flame = world.spawn(gauge(FurnaceGauge::Flame, &assets)).id();
        let arrow = world.spawn(gauge(FurnaceGauge::Arrow, &assets)).id();

        // No furnace known: nothing shows
        let (_, _, visibility, value) = displayed(world, flame);
        assert_eq!((visibility, value), (Visibility::Hidden, 0.0));

        let pos = IVec3::new(1, 2, 3);
        let mut blocks = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        blocks.fill_box(pos, pos, BlockId::LitFurnace);
        blocks.insert_furnace(
            pos,
            Furnace {
                burn_left: 800,
                burn_total: 1600,
                cook: 100,
                ..default()
            },
        );
        world.resource_mut::<ClientWorldMap>().blocks = blocks;
        world.resource_mut::<Inventory>().open_furnace = Some(pos);

        // The 8 bottom rows of the flame, twice as large
        assert_eq!(
            displayed(world, flame),
            (
                Vec2::new(28.0, 16.0),
                Some(Rect::new(0.0, 6.0, 14.0, 14.0)),
                Visibility::Inherited,
                8.0 / 14.0 * 100.0
            )
        );
        // Half the arrow
        assert_eq!(
            displayed(world, arrow),
            (
                Vec2::new(24.0, 32.0),
                Some(Rect::new(0.0, 0.0, 12.0, 16.0)),
                Visibility::Inherited,
                50.0
            )
        );
    }
}
