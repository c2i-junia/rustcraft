//! The multimeter: held and aimed at an electrical block within reach, of the world or of the
//! grid of a vehicle (as building aboard aims, `vehicles::building::aims_at_grid`), it asks the
//! server what it reads there (`PowerMsg::Probe`) at once and then every `PROBE_PERIOD_SECS`,
//! and a card at the
//! top right shows the device (its kind, status, rate and charge) and its network (made, asked,
//! delivered, stored, satisfaction, devices by role), with the last `HISTORY_SECONDS` of what it
//! made and asked. Nothing shows while a screen is open.

use std::collections::VecDeque;

use bevy::prelude::*;
use bevy_renet::RenetClient;
use shared::features::{ids, FeatureCodec};
use shared::messages::ClientToServerMessage;
use shared::messages::PlayerFrameInput;
use shared::players::blocks::INTERACTION_DISTANCE;
use shared::players::{Inventory, Player, ViewMode};
use shared::vehicles::{aboard::frame_for, building::aims_at_grid, VehicleId};
use shared::world::power::units::{joules, scaled, watts};
use shared::world::power::{PowerKind, PowerMsg, PowerReading, PowerStatus, Role};
use shared::world::{raycast, BlockId, ChunkMap, ItemId};

use crate::camera::CameraController;
use crate::features::feature_enabled;
use crate::i18n::{item_name, tr};
use crate::network::SendGameMessageExtension;
use crate::player::CurrentPlayerMarker;
use crate::state::{GameSet, GameState};
use crate::ui::hud::corner::TopRightColumn;
use crate::ui::hud::debug::setup::{bar, card, debug_line, row, Fonts};
use crate::ui::hud::fps_counter::spawn_fps_counter;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::{SpawnHud, UIMode};
use crate::ui::theme;
use crate::world::ClientWorldMap;

/// How often a multimeter aimed at a device asks for its reading: every 10 world ticks.
pub const PROBE_PERIOD_SECS: f32 = 0.5;
/// How far back the card draws what the network made and asked.
pub const HISTORY_SECONDS: f64 = 30.0;
/// The bars of the history: one per reading.
const HISTORY_BARS: usize = (HISTORY_SECONDS / PROBE_PERIOD_SECS as f64) as usize;
/// The height of the history's plot, in logical px.
const HISTORY_HEIGHT: f32 = 40.0;

/// The multimeter's card, in the column at the top right.
#[derive(Component)]
pub struct MeterCard;

/// A text of the card, which `write_meter_card` writes.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum MeterText {
    Device,
    Status,
    Rate,
    Charge,
    Made,
    Asked,
    Delivered,
    Stored,
    Satisfaction,
    /// How many devices of the network have this role.
    Count(Role),
}

/// The lit part of a bar of the card, as wide as the share of the whole it shows.
#[derive(Component, Clone, Copy)]
enum MeterFill {
    Charge,
    Stored,
    Satisfaction,
}

/// A part of the card laid out only when the reading has it.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum MeterPart {
    /// All below the device's name: nothing until the reading of the aimed block comes.
    Body,
    /// The charge of a device that stores.
    Charge,
    /// The network.
    Network,
}

/// The plot of the history, which holds its bars while the card shows.
#[derive(Component)]
struct HistoryPlot;

/// A column of the history's plot, `HISTORY_BARS` of them while the card shows.
#[derive(Component)]
struct HistorySlot;

/// What a column of the history draws, `slot` 0 the oldest: what was made, or the mark of what
/// was asked.
#[derive(Component, Clone, Copy)]
struct HistoryBar {
    slot: usize,
    asked: bool,
}

/// The readings the multimeter got: the last one, with when it came in seconds, and the history
/// of the network of its block, `(seconds, made, asked, stored)` over the last
/// `HISTORY_SECONDS`.
#[derive(Resource, Default)]
pub struct MeterReadings {
    pub last: Option<(PowerReading, f64)>,
    pub history: VecDeque<(f64, u64, u64, u64)>,
}

impl MeterReadings {
    /// Keeps `reading`, which came at `now` seconds. The history of another block, of the world
    /// or of a vehicle, is forgotten, as what is older than `HISTORY_SECONDS`.
    pub fn record(&mut self, reading: PowerReading, now: f64) {
        if self
            .last
            .as_ref()
            .is_some_and(|(last, _)| (last.at, last.vehicle) != (reading.at, reading.vehicle))
        {
            self.history.clear();
        }
        if let Some(net) = &reading.net {
            self.history
                .push_back((now, net.made, net.asked, net.stored));
        }
        while self
            .history
            .front()
            .is_some_and(|&(at, ..)| now - at > HISTORY_SECONDS)
        {
            self.history.pop_front();
        }
        self.last = Some((reading, now));
    }
}

/// The multimeter's systems, after the readings of the frame are in (`receive_power_messages`).
pub(super) fn meter_plugin(app: &mut App) {
    app.init_resource::<MeterReadings>()
        .init_resource::<MeterAim>()
        // Under the FPS counter, in the column at the top right
        .add_systems(SpawnHud, spawn_meter_card.after(spawn_fps_counter))
        .add_systems(OnExit(GameState::Game), forget_readings)
        .add_systems(
            Update,
            (
                aim_meter,
                forget_readings_off_aim,
                show_meter_card,
                spawn_history_bars,
                write_meter_card,
            )
                .chain()
                .after(super::receive_power_messages)
                .after(GameSet::UiMode)
                .run_if(in_state(GameState::Game))
                .run_if(feature_enabled(ids::ELECTRICITY)),
        );
}

/// The electrical block the multimeter aims at while its card shows: the vehicle whose grid
/// holds it (none for the world's), where it is and what.
#[derive(Resource, Default, PartialEq)]
pub struct MeterAim(pub Option<(Option<VehicleId>, IVec3, PowerKind)>);

/// Whether the card shows: the multimeter is `held`, `aimed` at an electrical block, and no
/// screen is open.
pub fn card_shown(held: Option<ItemId>, aimed: Option<BlockId>, mode: UIMode) -> bool {
    held == Some(ItemId::Multimeter)
        && aimed.and_then(BlockId::power).is_some()
        && mode == UIMode::Closed
}

fn forget_readings(mut readings: ResMut<MeterReadings>, mut aim: ResMut<MeterAim>) {
    *readings = MeterReadings::default();
    *aim = MeterAim::default();
}

/// Forgets the readings once the multimeter's aim leaves their block, or the card hides: looking
/// back at it starts afresh, with no old value shown and no history squeezed by the time away.
fn forget_readings_off_aim(aim: Res<MeterAim>, mut readings: ResMut<MeterReadings>) {
    // `aim_meter` changes it only when it aims at another block, or at none
    if aim.is_changed() && (readings.last.is_some() || !readings.history.is_empty()) {
        *readings = MeterReadings::default();
    }
}

/// The block `player`, whose body is at `position`, aims at with the look `look`, within its
/// reach: on the grid of the vehicle it is aboard or near when it aims at it nearer than at the
/// world (`aims_at_grid`), with that vehicle; else in `world`.
pub fn meter_target(
    player: &Player,
    position: Vec3,
    look: &Transform,
    world: &ChunkMap,
    view_mode: ViewMode,
) -> Option<(Option<VehicleId>, IVec3, BlockId)> {
    let input = PlayerFrameInput {
        camera: *look,
        view_mode,
        deck_frame: frame_for(player, world),
        ..Default::default()
    };
    let within_reach = |centre: Vec3| centre.distance(position) <= INTERACTION_DISTANCE;
    if let Some(frame) = aims_at_grid(player, world, &input) {
        let vehicle = world.vehicles().get(frame.vehicle)?;
        let local = frame.camera_to_local(look);
        let hit = raycast::raycast(
            &vehicle.grid,
            &local,
            &frame.pose.to_local(position),
            view_mode,
        )?;
        let centre = frame
            .pose
            .to_world(hit.position.as_vec3() + Vec3::splat(0.5));
        return within_reach(centre).then_some((Some(frame.vehicle), hit.position, hit.block.id));
    }
    raycast::raycast(world, look, &position, view_mode)
        .filter(|hit| within_reach(hit.position.as_vec3() + Vec3::splat(0.5)))
        .map(|hit| (None, hit.position, hit.block.id))
}

/// Finds what the multimeter aims at, and asks the server what it reads there: at once on a new
/// block, then every `PROBE_PERIOD_SECS`.
#[allow(clippy::too_many_arguments)]
fn aim_meter(
    player: Query<(&Player, &Transform), With<CurrentPlayerMarker>>,
    camera: Query<&Transform, With<CameraController>>,
    world_map: Res<ClientWorldMap>,
    view_mode: Res<ViewMode>,
    inventory: Res<Inventory>,
    hotbar: Query<&Hotbar>,
    ui_mode: Res<UIMode>,
    time: Res<Time>,
    mut aim: ResMut<MeterAim>,
    mut last_probe: Local<Option<f64>>,
    client: Option<ResMut<RenetClient>>,
) {
    let held = hotbar
        .single()
        .ok()
        .and_then(|hotbar| inventory.inner.get(&hotbar.selected))
        .map(|stack| stack.item_id);
    let aimed =
        camera
            .single()
            .ok()
            .zip(player.single().ok())
            .and_then(|(camera, (player, body))| {
                let look = view_mode.look(camera);
                meter_target(
                    player,
                    body.translation,
                    &look,
                    &world_map.blocks,
                    *view_mode,
                )
            });
    let shown = card_shown(held, aimed.map(|(_, _, block)| block), *ui_mode);
    let at = aimed
        .filter(|_| shown)
        .and_then(|(vehicle, position, block)| Some((vehicle, position, block.power()?)));
    let place = |aim: Option<(Option<VehicleId>, IVec3, PowerKind)>| {
        aim.map(|(vehicle, position, _)| (vehicle, position))
    };
    let moved = place(aim.0) != place(at);
    aim.set_if_neq(MeterAim(at));
    let Some((vehicle, position, _)) = at else {
        return;
    };
    let now = time.elapsed_secs_f64();
    if !moved && last_probe.is_some_and(|sent| now - sent < f64::from(PROBE_PERIOD_SECS)) {
        return;
    }
    *last_probe = Some(now);
    let probe = PowerMsg::Probe {
        at: position,
        vehicle,
    };
    match (probe.encode(), client) {
        (Ok(msg), Some(mut client)) => {
            client.send_game_message(ClientToServerMessage::Feature(msg));
        }
        (Err(err), _) => error!("{err}"),
        (Ok(_), None) => {}
    }
}

/// Spawns the card, hidden, in the column at the top right.
fn spawn_meter_card(
    mut commands: Commands,
    assets: Res<AssetServer>,
    column: Single<Entity, With<TopRightColumn>>,
) {
    let fonts = Fonts::new(&assets);
    let root = commands
        .spawn((
            MeterCard,
            // Shown by `show_meter_card`
            Visibility::Hidden,
            Node {
                display: Display::None,
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ChildOf(*column),
        ))
        .id();
    let (card, header) = card(&mut commands, &fonts, root, item_name(ItemId::Multimeter));
    commands.spawn((MeterText::Status, fonts.value(""), ChildOf(header)));
    commands.spawn((MeterText::Device, fonts.value(""), ChildOf(card)));

    let body = commands
        .spawn((
            MeterPart::Body,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(card),
        ))
        .id();
    // One grid for the device and its network, so that their values line up: the labels in a
    // column as wide as the longest, the values beside them
    let rows = commands
        .spawn((
            Node {
                display: Display::Grid,
                grid_template_columns: vec![GridTrack::auto(), GridTrack::flex(1.0)],
                column_gap: px(theme::space_s()),
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(body),
        ))
        .id();
    let cell = grid_row(&mut commands, &fonts, rows, "power.card.power", None);
    commands.spawn((MeterText::Rate, fonts.value(""), ChildOf(cell)));
    let charge = Some(MeterPart::Charge);
    let cell = grid_row(&mut commands, &fonts, rows, "power.card.charge", charge);
    filled(
        &mut commands,
        &fonts,
        cell,
        MeterText::Charge,
        MeterFill::Charge,
    );

    let network = Some(MeterPart::Network);
    commands.spawn((
        MeterPart::Network,
        debug_line(
            tr("power.card.network"),
            theme::accent(),
            fonts.title.clone(),
        ),
        Node {
            grid_column: GridPlacement::span(2),
            margin: UiRect::top(px(theme::space_xs())),
            ..default()
        },
        ChildOf(rows),
    ));
    for (key, text) in [
        ("power.card.made", MeterText::Made),
        ("power.card.asked", MeterText::Asked),
        ("power.card.delivered", MeterText::Delivered),
    ] {
        let cell = grid_row(&mut commands, &fonts, rows, key, network);
        commands.spawn((text, fonts.value(""), ChildOf(cell)));
    }
    let cell = grid_row(&mut commands, &fonts, rows, "power.card.stored", network);
    filled(
        &mut commands,
        &fonts,
        cell,
        MeterText::Stored,
        MeterFill::Stored,
    );
    let cell = grid_row(
        &mut commands,
        &fonts,
        rows,
        "power.card.satisfaction",
        network,
    );
    filled(
        &mut commands,
        &fonts,
        cell,
        MeterText::Satisfaction,
        MeterFill::Satisfaction,
    );
    let cell = grid_row(&mut commands, &fonts, rows, "power.card.devices", network);
    let counts = commands
        .spawn((
            Node {
                flex_wrap: FlexWrap::Wrap,
                row_gap: px(2.0),
                ..row(theme::space_s())
            },
            ChildOf(cell),
        ))
        .id();
    for (role, key) in [
        (Role::Producer, "power.role.producers"),
        (Role::Storage, "power.role.storages"),
        (Role::Consumer, "power.role.consumers"),
        (Role::Conductor, "power.role.conductors"),
    ] {
        commands.spawn((
            row(theme::space_xs()),
            ChildOf(counts),
            children![
                fonts.muted(tr(key)),
                (MeterText::Count(role), fonts.value(""))
            ],
        ));
    }

    // The network's history: what was made, and the marks of what was asked
    let history = commands
        .spawn((
            MeterPart::Network,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(body),
        ))
        .id();
    commands.spawn((
        Node {
            justify_content: JustifyContent::SpaceBetween,
            ..row(theme::space_s())
        },
        ChildOf(history),
        children![
            fonts.muted(tr("power.card.history")),
            (
                row(theme::space_s()),
                children![
                    debug_line(tr("power.card.made"), made_colour(), fonts.label.clone()),
                    debug_line(tr("power.card.asked"), asked_colour(), fonts.label.clone()),
                ],
            ),
        ],
    ));
    commands.spawn((
        HistoryPlot,
        Node {
            width: percent(100),
            height: px(HISTORY_HEIGHT),
            ..default()
        },
        BackgroundColor(theme::slot()),
        ChildOf(history),
    ));
}

/// A row of `grid`, a grid of two columns: the text of `key`, then a cell for the value, which it returns. Both are of
/// `part`, if any.
fn grid_row(
    commands: &mut Commands,
    fonts: &Fonts,
    grid: Entity,
    key: &str,
    part: Option<MeterPart>,
) -> Entity {
    let label = commands
        .spawn((
            fonts.muted(tr(key)),
            // On the baseline of the larger value
            Node {
                margin: UiRect::top(px(2.0)),
                ..default()
            },
            ChildOf(grid),
        ))
        .id();
    let cell = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ChildOf(grid),
        ))
        .id();
    if let Some(part) = part {
        commands.entity(label).insert(part);
        commands.entity(cell).insert(part);
    }
    cell
}

/// A value of `cell`, with a bar under it lit by `fill`.
fn filled(commands: &mut Commands, fonts: &Fonts, cell: Entity, text: MeterText, fill: MeterFill) {
    commands.spawn((text, fonts.value(""), ChildOf(cell)));
    commands.spawn((
        bar(),
        ChildOf(cell),
        children![(
            fill,
            Node {
                width: percent(0),
                height: percent(100),
                ..default()
            },
            BackgroundColor(made_colour()),
        )],
    ));
}

fn made_colour() -> Color {
    theme::experience()
}

fn asked_colour() -> Color {
    theme::accent()
}

/// Shows the card while the multimeter aims at a device, and takes it out of the layout else.
fn show_meter_card(
    aim: Res<MeterAim>,
    mut cards: Query<(&mut Node, &mut Visibility), With<MeterCard>>,
) {
    let (display, visibility) = match aim.0 {
        Some(_) => (Display::Flex, Visibility::Inherited),
        None => (Display::None, Visibility::Hidden),
    };
    for (mut node, mut shown) in &mut cards {
        if node.display != display {
            node.display = display;
        }
        shown.set_if_neq(visibility);
    }
}

/// Spawns the columns of the history while the card shows, and despawns them when it hides:
/// nodes the UI would otherwise walk each frame for nothing.
fn spawn_history_bars(
    mut commands: Commands,
    aim: Res<MeterAim>,
    plots: Query<Entity, With<HistoryPlot>>,
    slots: Query<Entity, With<HistorySlot>>,
) {
    if aim.0.is_none() {
        for slot in &slots {
            commands.entity(slot).despawn();
        }
        return;
    }
    if !slots.is_empty() {
        return;
    }
    for plot in &plots {
        for slot in 0..HISTORY_BARS {
            commands.spawn((
                HistorySlot,
                Node {
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    height: percent(100),
                    ..default()
                },
                ChildOf(plot),
                children![
                    (
                        HistoryBar { slot, asked: false },
                        Node {
                            position_type: PositionType::Absolute,
                            left: px(0),
                            right: px(1),
                            bottom: px(0),
                            height: percent(0),
                            ..default()
                        },
                        BackgroundColor(made_colour()),
                    ),
                    (
                        HistoryBar { slot, asked: true },
                        Node {
                            display: Display::None,
                            position_type: PositionType::Absolute,
                            left: px(0),
                            right: px(0),
                            height: px(2),
                            ..default()
                        },
                        BackgroundColor(asked_colour()),
                    ),
                ],
            ));
        }
    }
}

/// Writes the card from the last reading of the block aimed at.
#[allow(clippy::type_complexity)]
fn write_meter_card(
    aim: Res<MeterAim>,
    readings: Res<MeterReadings>,
    mut texts: Query<(&MeterText, &mut Text, &mut TextColor)>,
    mut nodes: Query<(&mut Node, AnyOf<(&MeterFill, &MeterPart, &HistoryBar)>)>,
) {
    let Some((vehicle, at, kind)) = aim.0 else {
        return;
    };
    let reading = readings
        .last
        .as_ref()
        .map(|(reading, _)| reading)
        .filter(|reading| (reading.at, reading.vehicle) == (at, vehicle));
    for (&field, mut text, mut colour) in &mut texts {
        let Some((words, tint)) = words(field, kind, reading) else {
            continue;
        };
        if text.0 != words {
            text.0 = words;
        }
        colour.set_if_neq(TextColor(tint));
    }
    let net = reading
        .and_then(|reading| reading.net.clone())
        .unwrap_or_default();
    let history = reading.map_or(0, |_| readings.history.len());
    // A tenth of the plot over the highest value
    let top = readings
        .history
        .iter()
        .map(|&(_, made, asked, _)| made.max(asked))
        .max()
        .unwrap_or(0)
        .max(1) as f32
        * 1.1;
    let first = HISTORY_BARS.saturating_sub(history);
    let skipped = history.saturating_sub(HISTORY_BARS);
    for (mut node, (fill, part, bar)) in &mut nodes {
        if let Some(part) = part {
            let shown = match (part, reading) {
                (MeterPart::Body, Some(_)) => true,
                (MeterPart::Charge, Some(reading)) => reading.device.capacity > 0,
                (MeterPart::Network, Some(reading)) => reading.net.is_some(),
                (_, None) => false,
            };
            let display = if shown { Display::Flex } else { Display::None };
            if node.display != display {
                node.display = display;
            }
        }
        if let (Some(fill), Some(reading)) = (fill, reading) {
            let (part, whole) = match fill {
                MeterFill::Charge => (reading.device.stored, reading.device.capacity),
                MeterFill::Stored => (net.stored, net.capacity),
                MeterFill::Satisfaction => (u64::from(net.satisfaction), 1000),
            };
            let width = percent(share(part, whole) * 100.0);
            if node.width != width {
                node.width = width;
            }
        }
        if let Some(&HistoryBar { slot, asked }) = bar {
            let entry = slot
                .checked_sub(first)
                .and_then(|index| readings.history.get(skipped + index))
                .filter(|_| reading.is_some());
            let value = entry.map_or(0, |&(_, made, wanted, _)| if asked { wanted } else { made });
            let height = percent(value as f32 / top * 100.0);
            if asked {
                let display = if value > 0 {
                    Display::Flex
                } else {
                    Display::None
                };
                if node.display != display {
                    node.display = display;
                }
                if node.bottom != height {
                    node.bottom = height;
                }
            } else if node.height != height {
                node.height = height;
            }
        }
    }
}

/// What the text `field` says of the device `kind` and of its `reading`, if any, in its colour;
/// nothing to write while no reading came.
fn words(
    field: MeterText,
    kind: PowerKind,
    reading: Option<&PowerReading>,
) -> Option<(String, Color)> {
    if field == MeterText::Device {
        return Some((item_name(item_of(kind)).to_string(), theme::text()));
    }
    let Some(reading) = reading else {
        return (field == MeterText::Status)
            .then(|| (tr("power.card.no_reading").to_string(), theme::muted()));
    };
    let device = &reading.device;
    let net = reading.net.clone().unwrap_or_default();
    let words = match field {
        MeterText::Device => unreachable!(),
        MeterText::Status => {
            return Some((
                tr(device.status.lang_key()).to_string(),
                status_colour(device.status),
            ))
        }
        MeterText::Rate => signed_power(device.rate),
        MeterText::Charge => energy_of(device.stored, device.capacity),
        MeterText::Made => power(net.made),
        MeterText::Asked => power(net.asked),
        MeterText::Delivered => power(net.delivered),
        MeterText::Stored => energy_of(net.stored, net.capacity),
        MeterText::Satisfaction => format!("{} %", net.satisfaction / 10),
        MeterText::Count(role) => match role {
            Role::Producer => net.producers,
            Role::Storage => net.storages,
            Role::Consumer => net.consumers,
            Role::Conductor => net.conductors,
        }
        .to_string(),
    };
    Some((words, theme::text()))
}

/// The colour of `status`: running, at rest, or kept from running.
fn status_colour(status: PowerStatus) -> Color {
    use PowerStatus as S;
    match status {
        S::Working | S::Charging | S::Discharging => theme::ok(),
        S::Idle | S::Full | S::Open | S::Night | S::NoWind | S::StoppedBySignal => theme::muted(),
        _ => theme::danger(),
    }
}

/// The item of a device of `kind`, whose name the card shows.
fn item_of(kind: PowerKind) -> ItemId {
    match kind {
        PowerKind::Cable => ItemId::PowerCable,
        PowerKind::Pole => ItemId::PowerPole,
        PowerKind::Breaker => ItemId::Breaker,
        PowerKind::Generator => ItemId::CombustionGenerator,
        PowerKind::Solar => ItemId::SolarPanel,
        PowerKind::Wind => ItemId::WindTurbine,
        PowerKind::WaterWheel => ItemId::WaterWheel,
        PowerKind::Rod => ItemId::LightningRod,
        PowerKind::Battery => ItemId::Battery,
        PowerKind::Induction => ItemId::InductionFurnace,
        PowerKind::Drill => ItemId::Drill,
        PowerKind::Tesla => ItemId::TeslaCoil,
        PowerKind::Regenerator => ItemId::AirRegenerator,
        PowerKind::Motor => ItemId::ElectricMotor,
        PowerKind::IonThruster => ItemId::IonThruster,
        PowerKind::Plug => ItemId::ShipPlug,
        PowerKind::Socket => ItemId::ShoreSocket,
    }
}

/// `part` of `whole`, from 0 to 1; nothing of nothing.
fn share(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        return 0.0;
    }
    (part as f64 / whole as f64).clamp(0.0, 1.0) as f32
}

/// `value` in `unit`, with its prefix and three digits: "1.25 kW". It is rounded to its three
/// digits first, so that what rounds up to the next prefix or decade is shown in it.
fn quantity(value: f64, unit: &str) -> String {
    if value == 0.0 {
        return format!("0 {unit}");
    }
    let step = 10f64.powi(value.abs().log10().floor() as i32 - 2);
    let (mantissa, prefix) = scaled((value / step).round() * step);
    let decimals = match mantissa.abs() {
        m if m >= 100.0 => 0,
        m if m >= 10.0 => 1,
        _ => 2,
    };
    format!("{mantissa:.decimals$} {}{unit}", prefix.symbol())
}

/// A power of `mj_per_tick`.
fn power(mj_per_tick: u64) -> String {
    quantity(watts(mj_per_tick), "W")
}

/// A device's rate: "+" what it gives, "-" what it takes.
fn signed_power(rate: i64) -> String {
    let sign = match rate.signum() {
        1 => "+",
        -1 => "-",
        _ => "",
    };
    format!("{sign}{}", power(rate.unsigned_abs()))
}

/// `stored` of `capacity`, in joules.
fn energy_of(stored: u64, capacity: u64) -> String {
    format!(
        "{} / {}",
        quantity(joules(stored), "J"),
        quantity(joules(capacity), "J")
    )
}

#[cfg(test)]
mod tests {
    use shared::world::power::{DeviceReading, NetReading};
    use shared::world::ItemType;

    use super::*;

    /// A reading of the battery at `at`, whose network made `made`.
    fn reading(at: IVec3, made: u64) -> PowerReading {
        PowerReading {
            at,
            vehicle: None,
            device: DeviceReading {
                kind: PowerKind::Battery,
                status: PowerStatus::Idle,
                rate: 0,
                stored: 0,
                capacity: 0,
            },
            net: Some(NetReading { made, ..default() }),
        }
    }

    #[test]
    fn the_history_forgets_what_is_older_than_its_span() {
        let mut readings = MeterReadings::default();
        let step = f64::from(PROBE_PERIOD_SECS);
        let mut now = 0.0;
        // Readings over twice the span
        while now <= 2.0 * HISTORY_SECONDS {
            readings.record(reading(IVec3::ZERO, 1), now);
            now += step;
        }
        let last = now - step;
        let (newest, oldest) = (
            readings.history.back().expect("a history").0,
            readings.history.front().expect("a history").0,
        );
        assert_eq!(newest, last);
        assert!(
            last - oldest <= HISTORY_SECONDS,
            "kept from {oldest} at {last}"
        );
        // and all of the span is kept
        assert!(
            last - oldest + step > HISTORY_SECONDS,
            "kept from {oldest} at {last}"
        );
    }

    #[test]
    fn a_reading_of_another_block_starts_a_new_history() {
        let mut readings = MeterReadings::default();
        let step = f64::from(PROBE_PERIOD_SECS);
        readings.record(reading(IVec3::ZERO, 1), 0.0);
        readings.record(reading(IVec3::ZERO, 2), step);
        assert_eq!(
            readings.history.len(),
            2,
            "the same block's history goes on"
        );
        readings.record(reading(IVec3::X, 3), 2.0 * step);
        let made: Vec<u64> = readings.history.iter().map(|&(_, made, ..)| made).collect();
        assert_eq!(made, [3]);
        assert_eq!(readings.last.map(|(reading, _)| reading.at), Some(IVec3::X));
    }

    #[test]
    fn the_card_is_shown_only_with_the_multimeter_held_aiming_at_a_device_with_the_inventory_closed(
    ) {
        let devices: Vec<BlockId> = BlockId::ENGINE
            .into_iter()
            .filter(|block| block.power().is_some())
            .collect();
        assert!(!devices.is_empty());
        let other_item = ItemId::ENGINE
            .into_iter()
            .find(|&item| item != ItemId::Multimeter)
            .unwrap();
        let meter = Some(ItemId::Multimeter);
        for &device in &devices {
            assert!(
                card_shown(meter, Some(device), UIMode::Closed),
                "{device:?}"
            );
            assert!(!card_shown(meter, Some(device), UIMode::Opened));
            assert!(!card_shown(meter, Some(device), UIMode::Typing));
            assert!(!card_shown(None, Some(device), UIMode::Closed));
            assert!(!card_shown(Some(other_item), Some(device), UIMode::Closed));
        }
        for block in BlockId::ENGINE.into_iter().filter(|b| b.power().is_none()) {
            assert!(!card_shown(meter, Some(block), UIMode::Closed), "{block:?}");
        }
        assert!(!card_shown(meter, None, UIMode::Closed));
    }

    #[test]
    fn every_status_and_device_is_named_on_the_card() {
        for status in PowerStatus::ALL {
            assert!(
                crate::i18n::tr_known(status.lang_key()).is_some(),
                "{status:?}"
            );
        }
        let devices = BlockId::ENGINE.into_iter().filter_map(BlockId::power);
        for kind in devices {
            let item = item_of(kind);
            let placed = match item.get_default_type() {
                ItemType::Block(block) => block.power(),
                _ => None,
            };
            assert_eq!(placed, Some(kind), "{kind:?} is shown as {item:?}");
        }
    }

    #[test]
    fn looking_away_and_back_starts_the_readings_afresh() {
        let mut app = App::new();
        app.init_resource::<MeterReadings>()
            .add_systems(Update, forget_readings_off_aim);
        let at = IVec3::new(2, 0, 0);
        let aimed = MeterAim(Some((None, at, PowerKind::Battery)));
        app.insert_resource(aimed);
        app.update();
        let step = f64::from(PROBE_PERIOD_SECS);
        let count = 3;
        for k in 0..count {
            app.world_mut()
                .resource_mut::<MeterReadings>()
                .record(reading(at, 1), f64::from(k) * step);
        }
        app.update();
        let kept = app.world().resource::<MeterReadings>().history.len();
        assert_eq!(kept, count as usize, "kept while it aims at the block");

        app.insert_resource(MeterAim(None));
        app.update();
        app.insert_resource(MeterAim(Some((None, at, PowerKind::Battery))));
        app.update();
        let readings = app.world().resource::<MeterReadings>();
        assert!(readings.history.is_empty());
        assert!(readings.last.is_none());
    }

    /// The bug caught: a multimeter aimed at a battery aboard a ship read the world behind it,
    /// or nothing.
    #[test]
    fn the_multimeter_aims_at_a_block_aboard_nearer_than_the_worlds() {
        use shared::vehicles::{Vehicle, VehiclePose};
        use shared::world::{BlockData, BlockDirection};
        let battery = BlockData::new(BlockId::Battery, BlockDirection::Front);
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        // a ship's battery the next block ahead (north), near enough to be aimed at as building
        // aims, a battery of the world behind it
        let ship = VehicleId(4);
        let pose = VehiclePose::at(Vec3::new(0.0, 0.0, -2.0));
        let vehicle = Vehicle::from_blocks([(IVec3::ZERO, battery)], pose);
        world.vehicles_mut().insert(ship, vehicle);
        let behind = IVec3::new(0, 0, -5);
        world.set_block(behind, battery);
        let position = Vec3::new(0.5, 0.5, 0.5);
        let player = Player::new(1, "tester".to_string(), position, Transform::default());
        let look =
            Transform::from_translation(position).looking_at(Vec3::new(0.5, 0.5, -10.0), Vec3::Y);
        let aimed = meter_target(&player, position, &look, &world, ViewMode::FirstPerson);
        assert_eq!(aimed, Some((Some(ship), IVec3::ZERO, BlockId::Battery)));

        // the ship gone, the world's battery
        world.vehicles_mut().remove(ship);
        let aimed = meter_target(&player, position, &look, &world, ViewMode::FirstPerson);
        assert_eq!(aimed, Some((None, behind, BlockId::Battery)));
    }

    #[test]
    fn a_reading_of_a_block_aboard_starts_a_history_apart_from_the_worlds_at_the_same_cell() {
        let mut readings = MeterReadings::default();
        let step = f64::from(PROBE_PERIOD_SECS);
        readings.record(reading(IVec3::ZERO, 1), 0.0);
        readings.record(
            PowerReading {
                vehicle: Some(VehicleId(2)),
                ..reading(IVec3::ZERO, 2)
            },
            step,
        );
        let made: Vec<u64> = readings.history.iter().map(|&(_, made, ..)| made).collect();
        assert_eq!(made, [2]);
    }

    #[test]
    fn a_quantity_is_rounded_before_its_prefix_and_its_decimals_are_chosen() {
        use rand::{Rng, SeedableRng};
        // just under a prefix, and just under a decade
        assert_eq!(quantity(999.6, "W"), quantity(1000.0, "W"));
        assert_eq!(quantity(9_996.0, "J"), quantity(10_000.0, "J"));
        // every value shows three digits, under 1000 of its prefix
        let mut rng = rand::rngs::StdRng::seed_from_u64(3);
        for _ in 0..2000 {
            let value = 10f64.powf(rng.gen_range(0.0..11.0));
            let shown = quantity(value, "W");
            let number = shown.split(' ').next().unwrap();
            let digits = number.chars().filter(char::is_ascii_digit).count();
            assert_eq!(digits, 3, "{value}: {shown}");
            let number: f64 = number.parse().unwrap();
            assert!((1.0..1000.0).contains(&number), "{value}: {shown}");
        }
    }
}
