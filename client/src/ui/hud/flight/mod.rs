//! The instruments of a ship with thrusters, for the player at its helm
//! (`docs/rfcs/solar-system.md`): a panel at the bottom right with the ship and how hard its jets
//! push each way now (`schematic`), its speed beside the body its dampeners match, how fast it
//! nears it, its height, its weight, its ergol, its batteries and its
//! dampeners; and in space the marks over the
//! world (`marks`). They take the place of the line of the other vehicles (`mount`).

pub mod marks;
pub mod schematic;

use bevy::prelude::*;
use shared::players::Player;
use shared::vehicles::aboard::helm_of;
use shared::vehicles::flight::Lock;
use shared::vehicles::parts::PartKind;
use shared::vehicles::{ergol, fuel, gravity_at, standard_gravity, Vehicle};
use shared::world::solar::Frame;
use shared::world::ChunkMap;

use crate::i18n::{tr, trf};
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::mount::{clear_of_the_bars, decimal, lacks_power};
use crate::ui::hud::InventoryRoot;
use crate::ui::theme;
use crate::vehicles::pilot::{targets, Pilot, Target};
use crate::world::solar::SolarSight;
use crate::world::ClientWorldMap;

/// The width of the panel, in logical px.
const WIDTH: f32 = 216.0;
/// The gauges of the panel, in logical px, and the part under which one turns red.
const GAUGE: Vec2 = Vec2::new(56.0, 8.0);
const LOW: f32 = 0.25;
/// A speed the instruments write as none, in blocks/s.
const SLOW: f32 = 0.05;

/// The panel of the instruments.
#[derive(Component)]
pub struct FlightPanel;

/// A line of the panel, from the top.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Reference,
    Speed,
    Approach,
    Height,
    Weight,
    Ergol,
    Fuel,
    Battery,
    Dampeners,
    FreeLook,
}

impl Line {
    const ALL: [Self; 10] = [
        Self::Reference,
        Self::Speed,
        Self::Approach,
        Self::Height,
        Self::Weight,
        Self::Ergol,
        Self::Fuel,
        Self::Battery,
        Self::Dampeners,
        Self::FreeLook,
    ];

    fn has_a_gauge(self) -> bool {
        matches!(self, Self::Ergol | Self::Fuel | Self::Battery)
    }
}

/// What a line of the panel is called, its value, and the fill of its gauge.
#[derive(Component)]
pub struct LineLabel(Line);
#[derive(Component)]
pub struct LineValue(Line);
#[derive(Component)]
pub struct LineGauge(Line);

/// Whether the instruments show for `vehicle`: it has a thruster, a nozzle, a maneuvering
/// thruster or an ion thruster.
pub fn has_jets(vehicle: &Vehicle) -> bool {
    vehicle.blocks().any(|(_, block)| {
        matches!(
            PartKind::of(block.id),
            Some(
                PartKind::Thruster
                    | PartKind::Nozzle
                    | PartKind::Maneuvering
                    | PartKind::IonThruster
            )
        )
    })
}

/// The name of the body `lock` of `world`.
pub fn name_of(world: &ChunkMap, lock: Lock) -> String {
    let planet = |rank: u8| {
        let planet = world.solar()?.planets.get(usize::from(rank))?;
        Some(tr(&format!("planet.{}", planet.id)).to_string())
    };
    match lock {
        Lock::Earth => tr("planet.earth").to_string(),
        Lock::Planet(rank) => planet(rank).unwrap_or_default(),
        Lock::Vehicle(_) => tr("hud.flight.vehicle").to_string(),
    }
}

/// The body whose frame `frame` is, which a ship without a lock measures itself against.
pub fn body_of(frame: Frame) -> Lock {
    match frame {
        Frame::Earth | Frame::Space => Lock::Earth,
        Frame::Planet(rank) => Lock::Planet(rank as u8),
    }
}

/// How a ship goes beside a body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub speed: f32,
    /// How fast it nears it, in blocks/s.
    pub closing: f32,
    /// How far it is from its ground, in blocks.
    pub height: f32,
}

impl Motion {
    /// The motion of a ship at `at` going at `velocity` beside `body`.
    pub fn beside(body: &Target, at: Vec3, velocity: Vec3) -> Self {
        let way = body.at - at;
        let velocity = velocity - body.velocity;
        Self {
            speed: velocity.length(),
            closing: velocity.dot(way.normalize_or_zero()),
            height: way.length() - body.radius,
        }
    }

    /// That of `vehicle` over the ground of `world`, whose height is told as on the maps.
    fn over_the_ground(world: &ChunkMap, vehicle: &Vehicle) -> Self {
        let at = vehicle.centre_of_mass();
        let down = gravity_at(world, at).normalize_or(Vec3::NEG_Y);
        Self {
            speed: vehicle.velocity.length(),
            closing: vehicle.velocity.dot(down),
            height: at.y,
        }
    }
}

/// A speed as the instruments write it: to a tenth when slow, as one docks.
pub fn speed_text(speed: f32) -> String {
    let speed = if speed < 9.95 {
        decimal(speed)
    } else {
        format!("{speed:.0}")
    };
    trf("hud.vehicle.speed", &[("speed", &speed)])
}

/// A distance in blocks, as the instruments write it.
pub fn distance_text(blocks: f32) -> String {
    trf("hud.flight.blocks", &[("blocks", &(blocks.round() as i32))])
}

/// A line as it shows: its label, its value and its colour, and how full its gauge is.
struct Shown {
    label: String,
    value: String,
    colour: Color,
    gauge: f32,
}

/// What the instruments read.
struct Reading<'a> {
    world: &'a ChunkMap,
    vehicle: &'a Vehicle,
    /// The body the ship is measured against, and whether the pilot locked it.
    body: Lock,
    locked: bool,
    motion: Motion,
    /// Whether the fuel and the ergol count: not in Creative.
    burns: bool,
    /// In space, whether the dampeners are on and whether the look is free.
    space: Option<(bool, bool)>,
}

impl Reading<'_> {
    /// What `line` shows, if it does.
    fn line(&self, line: Line) -> Option<Shown> {
        let plain = |label: &str, value: String| Shown {
            label: tr(label).to_string(),
            value,
            colour: theme::text(),
            gauge: 0.0,
        };
        let tank = |label: &str, part: f32| Shown {
            colour: if part < LOW {
                theme::danger()
            } else {
                theme::text()
            },
            gauge: part,
            ..plain(
                label,
                trf(
                    "hud.flight.percent",
                    &[("percent", &((part * 100.0).ceil() as u32))],
                ),
            )
        };
        let motion = &self.motion;
        Some(match line {
            Line::Reference => Shown {
                colour: if self.locked {
                    theme::accent()
                } else {
                    theme::text()
                },
                ..plain(
                    if self.locked {
                        "hud.flight.locked"
                    } else {
                        "hud.flight.beside"
                    },
                    name_of(self.world, self.body),
                )
            },
            Line::Speed => plain("hud.flight.speed", speed_text(motion.speed)),
            Line::Approach => {
                let label = match (self.locked, motion.closing >= -SLOW) {
                    (true, true) => "hud.flight.closing",
                    (true, false) => "hud.flight.leaving",
                    (false, _) if motion.closing > SLOW => "hud.flight.descent",
                    (false, _) => "hud.flight.climb",
                };
                plain(label, speed_text(motion.closing.abs()))
            }
            Line::Height => {
                let label = match self.body {
                    Lock::Vehicle(_) => "hud.flight.distance",
                    _ => "hud.flight.altitude",
                };
                plain(label, distance_text(motion.height))
            }
            Line::Weight => {
                let gravity = gravity_at(self.world, self.vehicle.centre_of_mass());
                let g = decimal(gravity.length() / standard_gravity());
                plain("hud.flight.weight", format!("{g} g"))
            }
            Line::Ergol => {
                let capacity = ergol::capacity(self.vehicle);
                if !self.burns || capacity <= 0.0 {
                    return None;
                }
                tank("hud.flight.ergol", self.vehicle.ergol() / capacity)
            }
            Line::Fuel => {
                if !self.burns || !fuel::burns_fuel(self.vehicle) {
                    return None;
                }
                tank("hud.flight.fuel", self.vehicle.fuel / fuel::MAX_FUEL)
            }
            // Creative's batteries run out as any
            Line::Battery => {
                let charge = self.vehicle.charge;
                let short = lacks_power(self.vehicle);
                if charge.is_none() && !short {
                    return None;
                }
                let mut shown = tank("hud.flight.battery", f32::from(charge.unwrap_or(0)) / 100.0);
                if short {
                    shown.value = tr("hud.vehicle.no_power").to_string();
                    shown.colour = theme::danger();
                }
                shown
            }
            Line::Dampeners => {
                let (on, _) = self.space?;
                let value = tr(if on {
                    "hud.flight.on"
                } else {
                    "hud.flight.off"
                });
                Shown {
                    colour: if on { theme::ok() } else { theme::danger() },
                    ..plain("hud.flight.dampeners", value.to_string())
                }
            }
            Line::FreeLook => {
                let (_, free) = self.space?;
                if !free {
                    return None;
                }
                Shown {
                    colour: theme::accent(),
                    ..plain("hud.flight.free_look", String::new())
                }
            }
        })
    }
}

/// A text of the instruments, in `colour`.
pub(super) fn text(assets: &AssetServer, colour: Color) -> impl Bundle {
    (
        Text::default(),
        TextFont {
            font: assets.load(FONT_PATH).into(),
            font_size: px(theme::font_s()).into(),
            ..default()
        },
        TextColor(colour),
        TextShadow {
            offset: Vec2::splat(1.0),
            color: theme::bevel_lo(),
        },
        TextLayout::default().with_no_wrap(),
        Pickable::IGNORE,
    )
}

/// Spawns the panel, hidden.
pub fn spawn_flight_panel(mut commands: Commands, assets: Res<AssetServer>) {
    commands
        .spawn((
            FlightPanel,
            Name::new(tr("hud.flight")),
            DespawnOnExit(GameState::Game),
            // under the panels, like the columns
            GlobalZIndex(-1),
            Node {
                position_type: PositionType::Absolute,
                right: px(theme::space_s()),
                bottom: px(theme::space_s()),
                width: px(WIDTH),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(theme::space_xs())),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::panel()),
            BorderColor::all(theme::bevel_lo()),
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .with_children(|panel| {
            schematic::spawn(panel, &assets);
            for line in Line::ALL {
                spawn_line(panel, &assets, line);
            }
        });
}

fn spawn_line(panel: &mut ChildSpawnerCommands, assets: &AssetServer, line: Line) {
    let row = Node {
        align_items: AlignItems::Center,
        column_gap: px(theme::space_xs()),
        ..default()
    };
    panel
        .spawn((line, row, Pickable::IGNORE))
        .with_children(|row| {
            row.spawn((
                LineLabel(line),
                text(assets, theme::muted()),
                Node {
                    flex_grow: 1.0,
                    ..default()
                },
            ));
            if line.has_a_gauge() {
                row.spawn((
                    Node {
                        width: px(GAUGE.x),
                        height: px(GAUGE.y),
                        border: UiRect::all(px(1.)),
                        ..default()
                    },
                    BackgroundColor(theme::slot()),
                    BorderColor::all(theme::bevel_hi()),
                    Pickable::IGNORE,
                    children![(
                        LineGauge(line),
                        Node {
                            height: percent(100.),
                            ..default()
                        },
                        BackgroundColor(theme::text()),
                        Pickable::IGNORE,
                    )],
                ));
            }
            row.spawn((LineValue(line), text(assets, theme::text())));
        });
}

/// Puts the panel in a window `wide`: at its foot on the right, or where it would cover the
/// `hotbar`, on the left over the bars of the player, clear of the minimap.
fn place(node: &mut Mut<Node>, wide: f32, hotbar: f32) {
    let edge = px(theme::space_s());
    let (left, right, bottom) = if (wide - hotbar) / 2.0 >= WIDTH + 2.0 * theme::space_s() {
        (Val::Auto, edge, edge)
    } else {
        (edge, Val::Auto, px(clear_of_the_bars()))
    };
    if (node.left, node.right, node.bottom) != (left, right, bottom) {
        (node.left, node.right, node.bottom) = (left, right, bottom);
    }
}

/// Shows the instruments to who is at the helm of a ship with jets.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_flight_panel(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    (world, sight, pilot): (Res<ClientWorldMap>, Res<SolarSight>, Res<Pilot>),
    (windows, ui_scale): (Query<&Window>, Res<UiScale>),
    inventory: Query<&Visibility, (With<InventoryRoot>, Without<FlightPanel>)>,
    hotbar: Query<&ComputedNode, With<Hotbar>>,
    mut panel: Query<(&mut Node, &mut Visibility), With<FlightPanel>>,
    mut lines: Query<(&Line, &mut Node), Without<FlightPanel>>,
    mut texts: Query<(&mut Text, &mut TextColor, AnyOf<(&LineLabel, &LineValue)>)>,
    mut gauges: Query<
        (&LineGauge, &mut Node, &mut BackgroundColor),
        (Without<FlightPanel>, Without<Line>),
    >,
) {
    let Ok((mut node, mut visibility)) = panel.single_mut() else {
        return;
    };
    let blocks = &world.blocks;
    let open = inventory
        .single()
        .is_ok_and(|inventory| *inventory == Visibility::Visible);
    let flown = player.single().ok().and_then(|player| {
        let id = helm_of(player, blocks).filter(|_| !open && !player.is_dead())?;
        let vehicle = blocks.vehicles().get(id).filter(|v| has_jets(v))?;
        Some((player, id, vehicle))
    });
    let Some((player, id, vehicle)) = flown else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    visibility.set_if_neq(Visibility::Inherited);
    if let (Ok(window), Ok(hotbar)) = (windows.single(), hotbar.single()) {
        let hotbar = hotbar.size().x * hotbar.inverse_scale_factor();
        place(&mut node, window.width() / ui_scale.0, hotbar);
    }

    let steering = pilot.steering();
    let lock = pilot.lock.filter(|_| steering.is_some());
    let frame = sight.0.as_ref().map_or(Frame::Earth, |sight| sight.frame);
    let body = lock.unwrap_or(body_of(frame));
    let at = vehicle.centre_of_mass();
    let motion = targets(blocks, &sight, at, id)
        .iter()
        .find(|target| target.lock == body)
        .map_or_else(
            || Motion::over_the_ground(blocks, vehicle),
            |target| Motion::beside(target, at, vehicle.velocity),
        );
    let reading = Reading {
        world: blocks,
        vehicle,
        body,
        locked: lock.is_some(),
        motion,
        burns: !player.game_mode.is_creative(),
        space: steering.map(|ride| (pilot.dampeners, ride.free)),
    };
    let shown = Line::ALL.map(|line| reading.line(line));
    let of = |line: Line| shown[line as usize].as_ref();
    for (&line, mut node) in &mut lines {
        let display = if of(line).is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    for (mut text, mut colour, (label, value)) in &mut texts {
        let Some(shown) = label
            .map(|label| label.0)
            .or(value.map(|value| value.0))
            .and_then(of)
        else {
            continue;
        };
        let said = if label.is_some() {
            &shown.label
        } else {
            &shown.value
        };
        if text.0 != *said {
            text.0.clone_from(said);
        }
        // a line without a value speaks by its label
        if value.is_some() || shown.value.is_empty() {
            colour.set_if_neq(TextColor(shown.colour));
        }
    }
    for (gauge, mut node, mut colour) in &mut gauges {
        let Some(shown) = of(gauge.0) else { continue };
        let width = percent((shown.gauge * 100.0).round());
        if node.width != width {
            node.width = width;
        }
        colour.set_if_neq(BackgroundColor(shown.colour));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bug caught: a closing speed of the wrong sign, or one that forgets that the body goes
    /// too: the ship that follows a planet at its own speed would seem to crash on it.
    #[test]
    fn a_ship_nears_a_body_by_its_own_motion_less_that_of_the_body() {
        let body = Target {
            lock: Lock::Planet(0),
            at: Vec3::new(0.0, 0.0, -1000.0),
            radius: 200.0,
            velocity: Vec3::new(5.0, 0.0, -10.0),
        };
        let beside = |velocity| Motion::beside(&body, Vec3::ZERO, velocity);
        let still = beside(body.velocity);
        assert!(still.speed < 1e-3 && still.closing.abs() < 1e-3);
        assert!((still.height - (1000.0 - body.radius)).abs() < 1e-2);
        assert!(beside(Vec3::NEG_Z * 20.0).closing > 0.0);
        assert!(beside(Vec3::ZERO).closing < 0.0, "it goes away");
    }
}
