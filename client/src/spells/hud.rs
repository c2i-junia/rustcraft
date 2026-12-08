//! The ether of the local player: a row of violet diamonds over the shields, over the hearts,
//! shown while a staff is in hand (but in creative, where ether costs nothing), each one full,
//! half or empty; it flashes red when a glyph asks more than is left. A glyph learned is told by
//! a title. Beside each glyph of the wheel shown, its key, its name and its costs (`RingLabel`);
//! under the ready glyph, its name for a moment once it changes (`ReadyGlyphLabel`).

use crate::ui::hud::gauges::HudGate;
use crate::ui::settings::HudGauge;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use shared::players::blocks::held_item;
use shared::players::spells::{is_staff, max_ether, Glyph, Ritual, Spell, RITUAL_COST};
use shared::players::Player;

use super::ring::{Ring, RING};
use super::LearnedGlyph;
use crate::audio::PlayNamedSound;
use crate::i18n::{tr, trf};
use crate::network::buffered_client::CurrentFrameInputs;
use crate::player::CurrentPlayerMarker;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::armour::armour_band;
use crate::ui::hud::health::health_band;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::title::ModTitle;
use crate::ui::hud::{InventoryRoot, UIMode};
use crate::ui::theme;

pub const ETHER_EMPTY_PATH: &str = "./graphics/hud/ether_empty.png";
pub const ETHER_FULL_PATH: &str = "./graphics/hud/ether_full.png";
pub const ETHER_HALF_PATH: &str = "./graphics/hud/ether_half.png";

/// The side of a diamond on screen, in logical px: twice its texture, as the hearts.
const DIAMOND_SIZE: f32 = 18.0;
/// The ether a diamond holds.
const DIAMOND_ETHER: f32 = 10.0;
/// The most diamonds: those of the Ember Sceptre.
const MOST_DIAMONDS: u8 = 15;

/// The row of diamonds.
#[derive(Component)]
pub struct EtherBar;

/// The diamond `index` of the row, from the left, and its fill.
#[derive(Component)]
pub struct EtherDiamond {
    index: u8,
}

#[derive(Component)]
pub struct EtherFill {
    index: u8,
}

/// The ether as the accessibility tree reads it.
pub fn ether_label(ether: f32, max: f32) -> String {
    trf(
        "hud.ether.label",
        &[("ether", &(ether.floor() as u32)), ("MAX", &(max as u32))],
    )
}

/// What the diamond `index` shows of `ether`: nothing, half or all of it.
fn diamond_fill(ether: f32, index: u8) -> Option<&'static str> {
    let from = index as f32 * DIAMOND_ETHER;
    if ether >= from + DIAMOND_ETHER - 0.01 {
        Some(ETHER_FULL_PATH)
    } else if ether >= from + DIAMOND_ETHER / 2.0 {
        Some(ETHER_HALF_PATH)
    } else {
        None
    }
}

/// Spawns the diamonds over the hotbar, hidden until a staff is in hand.
pub fn spawn_ether_bar(
    mut commands: Commands,
    hotbar: Query<Entity, With<Hotbar>>,
    assets: Res<AssetServer>,
) {
    let Ok(hotbar) = hotbar.single() else {
        return;
    };
    let empty: Handle<Image> = assets.load(ETHER_EMPTY_PATH);
    let full: Handle<Image> = assets.load(ETHER_FULL_PATH);
    let row = commands
        .spawn((
            EtherBar,
            Name::new(tr("hud.ether")),
            AccessibleLabel::new(ether_label(0.0, 0.0)),
            Node {
                position_type: PositionType::Absolute,
                left: px(0.),
                bottom: percent(100.),
                margin: UiRect::bottom(px(health_band() + armour_band() + theme::space_xs())),
                ..default()
            },
            Visibility::Hidden,
            Pickable::IGNORE,
            ChildOf(hotbar),
        ))
        .id();
    for index in 0..MOST_DIAMONDS {
        commands.spawn((
            EtherDiamond { index },
            ImageNode::new(empty.clone()),
            Node {
                width: px(DIAMOND_SIZE),
                height: px(DIAMOND_SIZE),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(row),
            children![(
                EtherFill { index },
                ImageNode::new(full.clone()),
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100.),
                    height: percent(100.),
                    ..default()
                },
                Pickable::IGNORE,
            )],
        ));
    }
}

/// Fills the diamonds with the ether of the local player, shown while a staff is in hand and
/// the inventory closed, red for a moment when a glyph asked more than is left.
#[allow(clippy::type_complexity)]
pub fn update_ether_bar(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    frame_inputs: Res<CurrentFrameInputs>,
    ring: Res<Ring>,
    mut bar: Query<(Entity, &mut Visibility), With<EtherBar>>,
    mut diamonds: Query<
        (&EtherDiamond, &mut ImageNode, &mut Node, &mut Visibility),
        (Without<EtherBar>, Without<EtherFill>),
    >,
    mut fills: Query<
        (&EtherFill, &mut ImageNode, &mut Visibility),
        (Without<EtherBar>, Without<EtherDiamond>),
    >,
    inventory: Query<
        &Visibility,
        (
            With<InventoryRoot>,
            Without<EtherBar>,
            Without<EtherDiamond>,
            Without<EtherFill>,
        ),
    >,
    assets: Res<AssetServer>,
    gate: HudGate,
    mut shown: Local<Option<(Entity, u32, u32, bool, bool)>>,
    mut commands: Commands,
) {
    let (Ok(player), Ok((bar, mut visibility))) = (player.single(), bar.single_mut()) else {
        return;
    };
    let held = held_item(player, &frame_inputs.0);
    let inventory_open = inventory
        .single()
        .is_ok_and(|inventory| *inventory == Visibility::Visible);
    let visible = held.is_some_and(is_staff)
        && !player.game_mode.is_creative()
        && !player.is_dead()
        && !inventory_open
        && gate.shown(HudGauge::Ether);
    let max = max_ether(held);
    let ether = player.spellbook.ether;
    let flashing = ring.ether_flash > 0.0;
    // by half diamonds: nothing changes the row between them
    let state = (
        bar,
        (ether / (DIAMOND_ETHER / 2.0)) as u32,
        max as u32,
        visible,
        flashing,
    );
    if *shown == Some(state) {
        return;
    }
    *shown = Some(state);
    *visibility = if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if !visible {
        return;
    }
    commands
        .entity(bar)
        .insert(AccessibleLabel::new(ether_label(ether, max)));
    let diamonds_shown = (max / DIAMOND_ETHER).ceil() as u8;
    let tint = if flashing {
        Color::srgb(1.0, 0.45, 0.45)
    } else {
        Color::WHITE
    };
    for (diamond, mut image, mut node, mut visibility) in &mut diamonds {
        node.display = if diamond.index < diamonds_shown {
            Display::Flex
        } else {
            Display::None
        };
        image.color = tint;
        *visibility = Visibility::Inherited;
    }
    for (fill, mut image, mut visibility) in &mut fills {
        match diamond_fill(ether, fill.index) {
            Some(path) => {
                image.image = assets.load(path);
                *visibility = Visibility::Inherited;
            }
            None => *visibility = Visibility::Hidden,
        }
    }
}

/// The name of `glyph` in the player's language, or of its grand spell.
pub fn glyph_name(glyph: Glyph, grand: bool) -> String {
    let group = if grand { "grand" } else { "glyph" };
    tr(&format!("spells.{group}.{glyph:?}")).to_string()
}

/// Tells the local player of the glyph it just learned: a title and a chime.
pub fn tell_learned(
    mut learned: MessageReader<LearnedGlyph>,
    mut title: ResMut<ModTitle>,
    mut sounds: MessageWriter<PlayNamedSound>,
) {
    for LearnedGlyph(glyph) in learned.read() {
        title.0 = Some((
            tr("spells.learned").to_string(),
            format!(
                "{} · {}",
                glyph_name(*glyph, false),
                glyph_name(*glyph, true)
            ),
        ));
        sounds.write(PlayNamedSound {
            name: "spells/learn".into(),
            at: None,
            volume: 1.0,
            pitch: Some(1.0),
        });
    }
}

/// The key, the name and the costs beside a glyph of the wheel.
#[derive(Component)]
pub struct RingLabel(Glyph);

/// The name of the ready glyph, under it, for a moment once it changes.
#[derive(Component)]
pub struct ReadyGlyphLabel;

/// The width of the name of the ready glyph, in logical px, and how far under the middle of the
/// screen it is: under the glyph (`ink::READY_AT`).
const READY_LABEL_WIDTH: f32 = 240.0;
const READY_LABEL_TOP: f32 = 52.0;
/// The last part of `Ring::ready_shown` the name fades in, in s.
const READY_FADE: f32 = 0.4;

/// Spawns the labels of the wheel, hidden until it shows, and the name of the ready glyph.
pub fn spawn_ring_labels(mut commands: Commands, assets: Res<AssetServer>) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let root = commands
        .spawn((
            Name::new("Spell ring"),
            Node {
                position_type: PositionType::Absolute,
                left: px(0.),
                right: px(0.),
                top: px(0.),
                bottom: px(0.),
                ..default()
            },
            Pickable::IGNORE,
            DespawnOnExit(crate::state::GameState::Game),
        ))
        .id();
    for glyph in RING {
        // outside the ring, in the glyph's direction
        let at = super::ink::ring_spot(glyph) * LABEL_OUT;
        commands.spawn((
            RingLabel(glyph),
            Text::new(""),
            TextFont {
                font: font.clone().into(),
                font_size: px(theme::font_s()).into(),
                ..default()
            },
            TextColor(Color::WHITE),
            TextLayout::justify(Justify::Center),
            TextShadow {
                offset: Vec2::splat(1.5),
                color: Color::srgba(0.0, 0.0, 0.0, 0.85),
            },
            Node {
                position_type: PositionType::Absolute,
                left: percent(50.),
                top: percent(50.),
                width: px(LABEL_WIDTH),
                margin: UiRect {
                    left: px(at.x - LABEL_WIDTH / 2.0),
                    top: px(at.y - LABEL_HEIGHT / 2.0),
                    ..default()
                },
                justify_content: JustifyContent::Center,
                ..default()
            },
            Visibility::Hidden,
            Pickable::IGNORE,
            ChildOf(root),
        ));
    }
    commands.spawn((
        ReadyGlyphLabel,
        Text::new(""),
        TextFont {
            font: font.into(),
            font_size: px(theme::font_s()).into(),
            ..default()
        },
        TextColor(Color::WHITE),
        TextLayout::justify(Justify::Center),
        TextShadow {
            offset: Vec2::splat(1.5),
            color: Color::srgba(0.0, 0.0, 0.0, 0.85),
        },
        Node {
            position_type: PositionType::Absolute,
            left: percent(50.),
            top: percent(50.),
            width: px(READY_LABEL_WIDTH),
            margin: UiRect {
                left: px(-READY_LABEL_WIDTH / 2.0),
                top: px(READY_LABEL_TOP),
                ..default()
            },
            justify_content: JustifyContent::Center,
            ..default()
        },
        Visibility::Hidden,
        Pickable::IGNORE,
        ChildOf(root),
    ));
}

/// The size of a label of the ring, in logical px, and how far out its middle is, for the
/// radius of the ring.
const LABEL_WIDTH: f32 = 130.0;
const LABEL_HEIGHT: f32 = 40.0;
const LABEL_OUT: f32 = 1.55;

/// The name of the ritual of `glyph` in the player's language.
fn rite_name(ritual: Ritual) -> String {
    tr(&format!("spells.rite.{ritual:?}")).to_string()
}

/// The text beside `glyph` on the wheel: its key (1 to 8, in the order of `RING`), its name and
/// its costs, normal and grand, or in a circle of rune stones its ritual and what it costs.
pub fn ring_label(glyph: Glyph, known: bool, in_circle: bool) -> String {
    let key = RING.iter().position(|g| *g == glyph).unwrap_or(0) + 1;
    if !known {
        return format!("{key} · {}", glyph_name(glyph, false));
    }
    match Ritual::of(glyph).filter(|_| in_circle) {
        Some(ritual) => format!("{key} · {}\n{}", rite_name(ritual), RITUAL_COST as u32),
        None => {
            let spell = Spell::Glyph(glyph);
            format!(
                "{key} · {}\n{} · {}",
                glyph_name(glyph, false),
                spell.cost(false) as u32,
                spell.cost(true) as u32
            )
        }
    }
}

/// Shows the labels while the wheel shows, the glyph lit brighter.
pub fn update_ring_labels(
    ring: Res<Ring>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut labels: Query<(&RingLabel, &mut Text, &mut TextColor, &mut Visibility)>,
    mut shown: Local<Option<(Option<Glyph>, Option<Glyph>, bool, u16)>>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    let creative = player.game_mode.is_creative();
    let open = ring.wheel_visible() || ring.learned.is_some();
    let lit = ring.learned.map(|(glyph, _)| glyph);
    let aimed = ring.highlighted().or(lit);
    let known = player.spellbook.all_known(creative);
    let state = (
        open.then_some(aimed).flatten(),
        lit,
        ring.ritual && open,
        if open { known.0 | 0x8000 } else { 0 },
    );
    if *shown == Some(state) {
        return;
    }
    *shown = Some(state);
    for (RingLabel(glyph), mut text, mut colour, mut visibility) in &mut labels {
        *visibility = if open {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if !open {
            continue;
        }
        let knows = known.contains(*glyph);
        text.0 = ring_label(*glyph, knows, ring.ritual);
        colour.0 = if aimed == Some(*glyph) {
            Color::WHITE
        } else if knows {
            Color::srgb(0.86, 0.85, 0.8)
        } else {
            Color::srgb(0.55, 0.55, 0.58)
        };
    }
}

/// Shows the name of the ready glyph under it for a moment once it changes, while a staff is in
/// hand and the wheel closed, fading out; in a circle of rune stones, the name of its ritual.
pub fn update_ready_label(
    ring: Res<Ring>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    frame_inputs: Res<CurrentFrameInputs>,
    ui_mode: Res<UIMode>,
    mut label: Query<(&mut Text, &mut TextColor, &mut Visibility), With<ReadyGlyphLabel>>,
) {
    let (Ok(player), Ok((mut text, mut colour, mut visibility))) =
        (player.single(), label.single_mut())
    else {
        return;
    };
    let focused = windows.single().is_ok_and(|window| window.focused);
    let staff = held_item(player, &frame_inputs.0).is_some_and(is_staff);
    let shown = ring.ready_shown > 0.0
        && !ring.wheel_visible()
        && staff
        && focused
        && *ui_mode == UIMode::Closed
        && !player.is_dead();
    let wanted = if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    visibility.set_if_neq(wanted);
    if !shown {
        return;
    }
    let active = ring.active();
    let name = match Ritual::of(active).filter(|_| ring.ritual) {
        Some(ritual) => rite_name(ritual),
        None => glyph_name(active, false),
    };
    if text.0 != name {
        text.0 = name;
    }
    let alpha = (ring.ready_shown / READY_FADE).min(1.0);
    colour.set_if_neq(TextColor(Color::WHITE.with_alpha(alpha)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_diamond_holds_ten_ether_by_halves() {
        assert_eq!(diamond_fill(100.0, 9), Some(ETHER_FULL_PATH));
        assert_eq!(diamond_fill(95.0, 9), Some(ETHER_HALF_PATH));
        assert_eq!(diamond_fill(94.0, 9), None);
        assert_eq!(diamond_fill(0.0, 0), None);
        assert_eq!(diamond_fill(10.0, 0), Some(ETHER_FULL_PATH));
    }

    #[test]
    fn a_label_of_the_ring_tells_the_costs_or_the_ritual() {
        let fire = ring_label(Glyph::Fire, true, false);
        assert_eq!(fire, "2 · Firebolt\n14 · 48");
        let storm = ring_label(Glyph::Storm, true, true);
        assert!(
            storm.starts_with("5 · ") && storm.ends_with("80"),
            "{storm}"
        );
        // the fire has no ritual: its costs, even in a circle
        assert!(ring_label(Glyph::Fire, true, true).ends_with("14 · 48"));
        // an unknown glyph: its key and its name, no costs
        let unknown = ring_label(Glyph::Storm, false, false);
        assert!(
            unknown.starts_with("5 · ") && !unknown.contains('\n'),
            "{unknown}"
        );
    }
}
