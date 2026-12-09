//! The spell wheel and the ready glyph, drawn on the screen with the UI, fixed about the
//! crosshair whatever the camera does.
//!
//! The wheel: eight stone tiles about the crosshair, each with the pixel icon of its glyph and
//! its key; a plaque in the middle tells of the glyph lit, or of the ready one while the pointer
//! is in the middle: its name, its cost, and its grand spell and what that costs. The ready glyph
//! wears gold corners, the one a tap swaps back to a small hollow mark; a glyph not known yet is
//! grey under a padlock, one learned since the wheel last showed has a new mark; in a circle of
//! rune stones, the glyphs of the rituals have a gold edge. A small gem on the edge of the plaque
//! shows where the mouse points. The wheel unfolds in 90 ms and fades in 70 ms.
//!
//! The ready glyph: a small tile under the crosshair, the glyph a tap of the wheel swaps back to
//! beside it with the wheel's key, the name for a moment once it changes. While the glyph
//! charges, a frame fills round the tile, gold once grand.

use bevy::prelude::*;
use shared::players::blocks::held_item;
use shared::players::spells::{is_staff, Glyph, Ritual, Spell, RITUAL_COST};
use shared::players::Player;

use super::glyph_colour;
use super::hud::{glyph_name, rite_name, ETHER_FULL_PATH};
use super::icons::{padlock_size, GlyphIcons};
use super::ring::{sector_direction, wheel_key, Phase, Ring, ON_TIME, RING, WHEEL_DEADZONE};
use crate::i18n::{tr, trf};
use crate::network::buffered_client::CurrentFrameInputs;
use crate::player::CurrentPlayerMarker;
use crate::state::{GameState, KeyMap};
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::UIMode;
use crate::ui::theme;

/// The distance of the middles of the tiles from the crosshair, and their side, in logical px.
const RADIUS: f32 = 176.0;
const TILE: f32 = 64.0;
/// The side of a glyph's icon on a tile: twice its pixels.
const ICON: f32 = 32.0;
/// How much larger the tile lit is.
const LIT_SCALE: f32 = 1.125;
/// How much room the hotbar and the gauges take at the bottom of the screen, in logical px: the
/// wheel is drawn smaller on a screen too short for it to clear them.
const HUD_BELOW: f32 = 175.0;
/// The plaque in the middle, in logical px.
const PLAQUE: Vec2 = Vec2::new(260.0, 104.0);
/// The gem on the edge of the plaque, in logical px.
const GEM: f32 = 10.0;
/// How long the wheel takes to unfold and to fade, in s.
const OPEN_SECONDS: f32 = 0.09;
const CLOSE_SECONDS: f32 = 0.07;
/// How long a tile takes to grow when lit, in s.
const LIT_SECONDS: f32 = 0.06;
/// The side of the corners of the ready glyph, and their width, in logical px.
const CORNER: f32 = 12.0;
const CORNER_WIDTH: f32 = 3.0;
/// The ready glyph under the crosshair: how far below its middle the tile's middle is, its side,
/// and the side of the frame of the charge round it, in logical px.
const CREST_BELOW: f32 = 38.0;
const CREST: f32 = 28.0;
const FRAME: f32 = 38.0;
const FRAME_WIDTH: f32 = 3.0;
/// The tile of the glyph a tap swaps back to, beside the ready one.
const PREVIOUS: f32 = 20.0;
/// How long the ready glyph swells once it changes, in s.
const POP_SECONDS: f32 = 0.16;
/// The last part of `Ring::ready_shown` the name fades in, in s.
const NAME_FADE: f32 = 0.4;

/// The root of all of it.
#[derive(Component)]
pub struct SpellWheelRoot;

/// The wheel, scaled as it unfolds.
#[derive(Component)]
pub struct WheelDial;

/// The dark glow behind the wheel.
#[derive(Component)]
pub struct WheelBackdrop;

/// The tile of a glyph on the wheel, and how much larger it is drawn now.
#[derive(Component)]
pub struct WheelTile {
    pub glyph: Glyph,
    scale: f32,
}

/// The parts of a tile.
#[derive(Component, Clone, Copy, PartialEq)]
pub enum TilePart {
    Icon,
    Key,
    Padlock,
    New,
    Previous,
    Corner,
}

/// The plaque in the middle, and its lines.
#[derive(Component)]
pub struct WheelPlaque;
#[derive(Component, Clone, Copy, PartialEq)]
pub enum PlaqueLine {
    Tag,
    Name,
    Cost,
    CostDiamond,
    Grand,
    GrandDiamond,
    GrandCost,
}

/// The gem showing where the mouse points.
#[derive(Component)]
pub struct WheelGem;

/// What the keys do, under the wheel.
#[derive(Component)]
pub struct WheelFooter;

/// The ready glyph under the crosshair, and its parts.
#[derive(Component)]
pub struct ReadyCrest;
#[derive(Component, Clone, Copy, PartialEq)]
pub enum CrestPart {
    Tile,
    Icon,
    Previous,
    PreviousIcon,
    Key,
    Track,
    /// The four sides of the frame of the charge, clockwise from the top.
    Fill(u8),
    Name,
    NameText,
}

/// How far the wheel is shown and the ready glyph last seen, for the motion.
#[derive(Resource, Default)]
pub struct WheelMotion {
    open: f32,
    ready: Option<Glyph>,
    pop: f32,
}

pub fn wheel_plugin(app: &mut App) {
    app.init_resource::<WheelMotion>().add_systems(
        OnExit(GameState::Game),
        |mut motion: ResMut<WheelMotion>| {
            *motion = WheelMotion::default();
        },
    );
}

/// A node placed with its middle `at` (logical px from its parent's top-left corner), `size`
/// large.
fn centred(at: Vec2, size: Vec2) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(at.x - size.x / 2.0),
        top: px(at.y - size.y / 2.0),
        width: px(size.x),
        height: px(size.y),
        ..default()
    }
}

/// A node of no size at the middle of its parent: the others are placed about it.
fn anchor() -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: percent(50.),
        top: percent(50.),
        width: px(0.),
        height: px(0.),
        ..default()
    }
}

fn text(font: &Handle<Font>, size: f32, content: String, colour: Color) -> impl Bundle {
    (
        Text::new(content),
        TextFont {
            font: font.clone().into(),
            font_size: px(size).into(),
            ..default()
        },
        TextColor(colour),
        TextShadow {
            offset: Vec2::splat(2.0),
            color: theme::bevel_lo(),
        },
        ShadowFollowsText,
        Pickable::IGNORE,
    )
}

/// A text whose shadow fades with it: a shadow left whole under a faded text reads as dark text.
#[derive(Component)]
pub struct ShadowFollowsText;

/// Fades the shadow of each text of the wheel and of the ready glyph with the text.
pub fn fade_text_shadows(
    mut texts: Query<(&TextColor, &mut TextShadow), (With<ShadowFollowsText>, Changed<TextColor>)>,
) {
    for (colour, mut shadow) in &mut texts {
        let wanted = theme::bevel_lo().with_alpha(colour.0.alpha());
        if shadow.color != wanted {
            shadow.color = wanted;
        }
    }
}

/// The inset edges of a stone: dark above and left, light below and right, as the hotbar's.
fn inset() -> BorderColor {
    BorderColor {
        top: theme::bevel_lo(),
        left: theme::bevel_lo(),
        bottom: theme::bevel_hi(),
        right: theme::bevel_hi(),
    }
}

/// The raised edges of the plaque.
fn raised() -> BorderColor {
    BorderColor {
        top: theme::bevel_hi(),
        left: theme::bevel_hi(),
        bottom: theme::bevel_lo(),
        right: theme::bevel_lo(),
    }
}

/// Spawns the wheel and the ready glyph, hidden.
pub fn spawn_spell_wheel(mut commands: Commands, assets: Res<AssetServer>, icons: Res<GlyphIcons>) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let diamond: Handle<Image> = assets.load(ETHER_FULL_PATH);
    let root = commands
        .spawn((
            SpellWheelRoot,
            Name::new("Spell wheel"),
            Node {
                position_type: PositionType::Absolute,
                left: px(0.),
                right: px(0.),
                top: px(0.),
                bottom: px(0.),
                ..default()
            },
            Pickable::IGNORE,
            DespawnOnExit(GameState::Game),
        ))
        .id();

    // the wheel
    let dial = commands
        .spawn((
            WheelDial,
            anchor(),
            UiTransform::IDENTITY,
            Visibility::Hidden,
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    let glow = 2.0 * (RADIUS + TILE);
    commands.spawn((
        WheelBackdrop,
        centred(Vec2::ZERO, Vec2::splat(glow)),
        BackgroundGradient::default(),
        Pickable::IGNORE,
        ChildOf(dial),
    ));
    for (index, glyph) in RING.into_iter().enumerate() {
        let at = sector_direction(index) * RADIUS;
        let tile = commands
            .spawn((
                WheelTile { glyph, scale: 1.0 },
                Node {
                    border: UiRect::all(px(theme::bevel_width())),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..centred(at, Vec2::splat(TILE))
                },
                BackgroundColor(theme::slot()),
                inset(),
                BoxShadow::default(),
                UiTransform::IDENTITY,
                Pickable::IGNORE,
                ChildOf(dial),
            ))
            .id();
        commands.spawn((
            TilePart::Icon,
            ImageNode::new(icons.of(glyph)),
            Node {
                width: px(ICON),
                height: px(ICON),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(tile),
        ));
        commands.spawn((
            TilePart::Key,
            text(
                &font,
                theme::font_s(),
                (index + 1).to_string(),
                theme::muted(),
            ),
            Node {
                position_type: PositionType::Absolute,
                left: px(3.),
                top: px(0.),
                ..default()
            },
            ChildOf(tile),
        ));
        let lock = padlock_size().as_vec2() * 2.0;
        commands.spawn((
            TilePart::Padlock,
            ImageNode::new(icons.padlock.clone()),
            Node {
                position_type: PositionType::Absolute,
                right: px(-6.),
                bottom: px(-6.),
                width: px(lock.x),
                height: px(lock.y),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(tile),
        ));
        commands.spawn((
            TilePart::New,
            Node {
                position_type: PositionType::Absolute,
                right: px(4.),
                top: px(4.),
                width: px(8.),
                height: px(8.),
                ..default()
            },
            BackgroundColor(theme::accent()),
            Pickable::IGNORE,
            ChildOf(tile),
        ));
        commands.spawn((
            TilePart::Previous,
            Node {
                position_type: PositionType::Absolute,
                left: px((TILE - 2.0 * theme::bevel_width()) / 2.0 - 5.0),
                bottom: px(3.),
                width: px(10.),
                height: px(10.),
                border: UiRect::all(px(2.)),
                ..default()
            },
            BorderColor::all(theme::muted()),
            Pickable::IGNORE,
            ChildOf(tile),
        ));
        // the gold corners of the ready glyph, just outside the tile
        let out = -(theme::bevel_width() + 4.0);
        for (left, top) in [(true, true), (false, true), (false, false), (true, false)] {
            let width = px(CORNER_WIDTH);
            commands.spawn((
                TilePart::Corner,
                Node {
                    position_type: PositionType::Absolute,
                    left: if left { px(out) } else { auto() },
                    right: if left { auto() } else { px(out) },
                    top: if top { px(out) } else { auto() },
                    bottom: if top { auto() } else { px(out) },
                    width: px(CORNER),
                    height: px(CORNER),
                    border: UiRect {
                        left: if left { width } else { px(0.) },
                        right: if left { px(0.) } else { width },
                        top: if top { width } else { px(0.) },
                        bottom: if top { px(0.) } else { width },
                    },
                    ..default()
                },
                BorderColor::all(theme::accent()),
                Pickable::IGNORE,
                ChildOf(tile),
            ));
        }
    }

    // the plaque
    let plaque = commands
        .spawn((
            WheelPlaque,
            Node {
                border: UiRect::all(px(theme::bevel_width())),
                padding: UiRect::axes(px(theme::space_m()), px(theme::space_s())),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: px(2.),
                ..centred(Vec2::ZERO, PLAQUE)
            },
            BackgroundColor(theme::panel()),
            raised(),
            BoxShadow::new(
                Color::BLACK.with_alpha(0.45),
                px(3.),
                px(3.),
                px(0.),
                px(0.),
            ),
            Pickable::IGNORE,
            ChildOf(dial),
        ))
        .id();
    commands.spawn((
        PlaqueLine::Tag,
        text(&font, theme::font_s(), String::new(), theme::text()),
        ChildOf(plaque),
    ));
    commands.spawn((
        PlaqueLine::Name,
        text(&font, theme::font_m(), String::new(), theme::text()),
        ChildOf(plaque),
    ));
    let row = |commands: &mut Commands| {
        commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: px(4.),
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(plaque),
            ))
            .id()
    };
    let diamond_node = |line: PlaqueLine| {
        (
            line,
            ImageNode::new(diamond.clone()),
            Node {
                width: px(18.),
                height: px(18.),
                ..default()
            },
            Pickable::IGNORE,
        )
    };
    let cost = row(&mut commands);
    commands.spawn((diamond_node(PlaqueLine::CostDiamond), ChildOf(cost)));
    commands.spawn((
        PlaqueLine::Cost,
        text(&font, theme::font_s(), String::new(), theme::text()),
        ChildOf(cost),
    ));
    let grand = row(&mut commands);
    commands.spawn((
        PlaqueLine::Grand,
        text(&font, theme::font_s(), String::new(), theme::text()),
        ChildOf(grand),
    ));
    commands.spawn((diamond_node(PlaqueLine::GrandDiamond), ChildOf(grand)));
    commands.spawn((
        PlaqueLine::GrandCost,
        text(&font, theme::font_s(), String::new(), theme::text()),
        ChildOf(grand),
    ));
    commands.spawn((
        WheelGem,
        centred(Vec2::ZERO, Vec2::splat(GEM)),
        BackgroundColor(theme::accent()),
        BorderColor::all(theme::bevel_lo()),
        UiTransform::from_rotation(Rot2::degrees(45.0)),
        Pickable::IGNORE,
        ChildOf(dial),
    ));
    // what the keys do, under the wheel
    // above the wheel: below it, the hotbar and the gauges
    let above = -(RADIUS + TILE / 2.0 + 28.0);
    let footer = commands
        .spawn((
            Node {
                justify_content: JustifyContent::Center,
                ..centred(Vec2::new(0.0, above), Vec2::new(600.0, 30.0))
            },
            Pickable::IGNORE,
            ChildOf(dial),
        ))
        .id();
    commands.spawn((
        WheelFooter,
        text(&font, theme::font_s(), String::new(), theme::muted()),
        Node {
            padding: UiRect::axes(px(theme::space_s()), px(theme::space_xs())),
            ..default()
        },
        BackgroundColor(theme::panel().with_alpha(0.8)),
        ChildOf(footer),
    ));

    // the ready glyph under the crosshair
    let crest = commands
        .spawn((
            ReadyCrest,
            anchor(),
            Visibility::Hidden,
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    let at = Vec2::new(0.0, CREST_BELOW);
    commands.spawn((
        CrestPart::Track,
        Node {
            border: UiRect::all(px(FRAME_WIDTH)),
            ..centred(at, Vec2::splat(FRAME))
        },
        BorderColor::all(Color::WHITE.with_alpha(0.0)),
        Pickable::IGNORE,
        ChildOf(crest),
    ));
    for side in 0..4 {
        commands.spawn((
            CrestPart::Fill(side),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            BackgroundColor(theme::accent()),
            Pickable::IGNORE,
            ChildOf(crest),
        ));
    }
    let tile = commands
        .spawn((
            CrestPart::Tile,
            Node {
                border: UiRect::all(px(2.)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..centred(at, Vec2::splat(CREST))
            },
            BackgroundColor(theme::slot().with_alpha(0.8)),
            BorderColor::all(theme::bevel_lo()),
            UiTransform::IDENTITY,
            Pickable::IGNORE,
            ChildOf(crest),
        ))
        .id();
    commands.spawn((
        CrestPart::Icon,
        ImageNode::default(),
        Node {
            width: px(16.),
            height: px(16.),
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(tile),
    ));
    let beside = Vec2::new(CREST / 2.0 + 6.0 + PREVIOUS / 2.0, CREST_BELOW);
    let previous = commands
        .spawn((
            CrestPart::Previous,
            Node {
                border: UiRect::all(px(1.)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..centred(beside, Vec2::splat(PREVIOUS))
            },
            BackgroundColor(theme::slot().with_alpha(0.6)),
            BorderColor::all(theme::bevel_lo()),
            Pickable::IGNORE,
            ChildOf(crest),
        ))
        .id();
    commands.spawn((
        CrestPart::PreviousIcon,
        ImageNode::default(),
        Node {
            width: px(16.),
            height: px(16.),
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(previous),
    ));
    commands.spawn((
        CrestPart::Key,
        text(&font, theme::font_s(), String::new(), theme::muted()),
        Node {
            position_type: PositionType::Absolute,
            left: px(beside.x + PREVIOUS / 2.0 + 4.0),
            top: px(CREST_BELOW - 10.0),
            ..default()
        },
        ChildOf(crest),
    ));
    let name = commands
        .spawn((
            CrestPart::Name,
            Node {
                justify_content: JustifyContent::Center,
                ..centred(
                    Vec2::new(0.0, CREST_BELOW + FRAME / 2.0 + 16.0),
                    Vec2::new(300.0, 26.0),
                )
            },
            Pickable::IGNORE,
            ChildOf(crest),
        ))
        .id();
    commands.spawn((
        CrestPart::NameText,
        text(&font, theme::font_s(), String::new(), theme::text()),
        Node {
            padding: UiRect::axes(px(theme::space_s()), px(2.)),
            ..default()
        },
        BackgroundColor(theme::panel().with_alpha(0.75)),
        ChildOf(name),
    ));
}

/// `colour` with its alpha times `k`.
fn faded(colour: Color, k: f32) -> Color {
    colour.with_alpha(colour.alpha() * k)
}

/// The colour of `glyph`, `k` as bright.
fn glyph_tint(glyph: Glyph, k: f32) -> Color {
    let c = glyph_colour(Some(glyph));
    Color::from(LinearRgba::rgb(c.red * k, c.green * k, c.blue * k))
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let (a, b) = (a.to_srgba(), b.to_srgba());
    Color::srgba(
        a.red + (b.red - a.red) * t,
        a.green + (b.green - a.green) * t,
        a.blue + (b.blue - a.blue) * t,
        a.alpha + (b.alpha - a.alpha) * t,
    )
}

/// Ease out: fast, then slow.
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// How large the wheel is drawn on a screen `height` logical px high: whole when its lowest tile
/// clears the hotbar and the gauges, else smaller, down to 70 %.
pub fn fit(height: f32) -> f32 {
    let reach = RADIUS + TILE * LIT_SCALE / 2.0 + 6.0;
    ((height / 2.0 - HUD_BELOW) / reach).clamp(0.7, 1.0)
}

/// Where on the edge of the plaque a ray from its middle toward `direction` comes out.
pub fn plaque_edge(direction: Vec2) -> Vec2 {
    let half = PLAQUE / 2.0;
    let t = [
        (direction.x.abs() > 1e-4).then(|| half.x / direction.x.abs()),
        (direction.y.abs() > 1e-4).then(|| half.y / direction.y.abs()),
    ]
    .into_iter()
    .flatten()
    .fold(f32::INFINITY, f32::min);
    direction * t
}

/// What the wheel shows of a glyph, to draw its tile.
#[derive(Clone, Copy)]
struct Look {
    known: bool,
    lit: bool,
    ready: bool,
    previous: bool,
    fresh: bool,
    short: bool,
    ritual: bool,
}

/// Draws the wheel as the ring is: unfolding, the tile lit, the plaque.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn draw_spell_wheel(
    ring: Res<Ring>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    key_map: Res<KeyMap>,
    time: Res<Time>,
    mut motion: ResMut<WheelMotion>,
    mut dial: Query<(&mut Visibility, &mut UiTransform), (With<WheelDial>, Without<WheelTile>)>,
    root: Query<&ComputedNode, With<SpellWheelRoot>>,
    mut backdrop: Query<&mut BackgroundGradient, With<WheelBackdrop>>,
    mut tiles: Query<
        (
            &mut WheelTile,
            &Children,
            &mut BackgroundColor,
            &mut BorderColor,
            &mut BoxShadow,
            &mut UiTransform,
        ),
        Without<WheelDial>,
    >,
    mut parts: Query<
        (
            &TilePart,
            &mut Visibility,
            Option<&mut ImageNode>,
            Option<&mut TextColor>,
            Option<&mut BackgroundColor>,
            Option<&mut BorderColor>,
        ),
        (Without<WheelTile>, Without<WheelDial>, Without<PlaqueLine>),
    >,
    mut plaque: Query<
        (&mut BackgroundColor, &mut BorderColor, &mut BoxShadow),
        (With<WheelPlaque>, Without<WheelTile>, Without<TilePart>),
    >,
    mut lines: Query<
        (
            &PlaqueLine,
            &mut Node,
            Option<&mut Text>,
            Option<&mut TextColor>,
            Option<&mut ImageNode>,
        ),
        (Without<TilePart>, Without<WheelTile>),
    >,
    mut gem: Query<
        (&mut Node, &mut BackgroundColor, &mut BorderColor),
        (
            With<WheelGem>,
            Without<PlaqueLine>,
            Without<WheelTile>,
            Without<WheelPlaque>,
            Without<TilePart>,
        ),
    >,
    mut footer: Query<
        (&mut Text, &mut TextColor, &mut BackgroundColor),
        (
            With<WheelFooter>,
            Without<PlaqueLine>,
            Without<TilePart>,
            Without<WheelTile>,
            Without<WheelPlaque>,
            Without<WheelGem>,
        ),
    >,
) {
    let seconds = time.delta_secs();
    let Ok((mut visibility, mut dial_transform)) = dial.single_mut() else {
        return;
    };
    let shown = ring.wheel_visible();
    motion.open = if shown {
        (motion.open + seconds / OPEN_SECONDS).min(1.0)
    } else {
        (motion.open - seconds / CLOSE_SECONDS).max(0.0)
    };
    let open = motion.open;
    visibility.set_if_neq(if open > 0.0 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let Ok(player) = player.single() else {
        return;
    };
    if open <= 0.0 {
        return;
    }
    // unfolding: from a little smaller, and fading in
    let unfolding = if shown {
        0.88 + 0.12 * ease_out(open)
    } else {
        1.0
    };
    let height = root.single().map_or(f32::INFINITY, |node| {
        node.size().y * node.inverse_scale_factor()
    });
    let scale = unfolding * fit(height);
    dial_transform.set_if_neq(UiTransform::from_scale(Vec2::splat(scale)));
    if let Ok(mut gradient) = backdrop.single_mut() {
        let wanted = BackgroundGradient::from(RadialGradient {
            stops: vec![
                ColorStop::percent(Color::BLACK.with_alpha(0.5 * open), 0),
                ColorStop::percent(Color::BLACK.with_alpha(0.32 * open), 45),
                ColorStop::percent(Color::NONE, 100),
            ],
            ..default()
        });
        gradient.set_if_neq(wanted);
    }

    let creative = player.game_mode.is_creative();
    let book = player.spellbook;
    let picked = ring.picked.map(|(glyph, _)| glyph);
    let lit = ring.highlighted().or(picked);
    let refused = ring.refused;
    let looks = |glyph: Glyph| Look {
        known: book.knows(glyph, creative),
        lit: lit == Some(glyph),
        ready: ring.active() == glyph,
        previous: ring.previous() == Some(glyph) && ring.active() != glyph,
        fresh: ring.fresh.contains(glyph),
        short: !creative && book.ether < Spell::Glyph(glyph).cost(false),
        ritual: ring.ritual && Ritual::of(glyph).is_some(),
    };
    let flash = ((time.elapsed_secs() * 4.0) as u32).is_multiple_of(2);

    for (mut tile, children, mut background, mut border, mut shadow, mut transform) in &mut tiles {
        let look = looks(tile.glyph);
        let target = if look.lit { LIT_SCALE } else { 1.0 };
        let step = (LIT_SCALE - 1.0) * seconds / LIT_SECONDS;
        tile.scale = if tile.scale < target {
            (tile.scale + step).min(target)
        } else {
            (tile.scale - step).max(target)
        };
        let shake = match refused {
            Some((glyph, left)) if glyph == tile.glyph => {
                (left * 70.0).sin() * 5.0 * (left / super::ring::REFUSED_SECONDS)
            }
            _ => 0.0,
        };
        transform.set_if_neq(UiTransform {
            translation: Val2::px(shake, 0.0),
            scale: Vec2::splat(tile.scale),
            ..UiTransform::IDENTITY
        });
        let colour = glyph_tint(tile.glyph, 1.0);
        let flashing = picked == Some(tile.glyph);
        let base = theme::slot().with_alpha(0.9);
        background.set_if_neq(BackgroundColor(faded(
            if look.lit && look.known {
                mix(base, colour.with_alpha(0.9), 0.24)
            } else if look.known {
                base
            } else {
                theme::panel().with_alpha(0.7)
            },
            open,
        )));
        let edge = if flashing {
            BorderColor::all(Color::WHITE)
        } else if look.lit {
            BorderColor::all(if look.known { colour } else { theme::muted() })
        } else if look.ritual && look.known {
            BorderColor::all(if flash {
                theme::accent()
            } else {
                theme::accent_lo()
            })
        } else {
            inset()
        };
        border.set_if_neq(BorderColor {
            top: faded(edge.top, open),
            right: faded(edge.right, open),
            bottom: faded(edge.bottom, open),
            left: faded(edge.left, open),
        });
        let mut shadows = vec![ShadowStyle {
            color: Color::BLACK.with_alpha(0.4 * open),
            x_offset: px(3.),
            y_offset: px(3.),
            spread_radius: px(0.),
            blur_radius: px(0.),
        }];
        if look.lit && look.known {
            shadows.push(ShadowStyle {
                color: colour.with_alpha(0.35 * open),
                x_offset: px(0.),
                y_offset: px(0.),
                spread_radius: px(4.),
                blur_radius: px(0.),
            });
        }
        shadow.set_if_neq(BoxShadow(shadows));
        for child in children {
            let Ok((part, mut part_visibility, image, text_colour, part_background, part_border)) =
                parts.get_mut(*child)
            else {
                continue;
            };
            let wanted = match part {
                TilePart::Icon | TilePart::Key => true,
                TilePart::Padlock => !look.known,
                TilePart::New => look.fresh && look.known,
                TilePart::Previous => look.previous && look.known,
                TilePart::Corner => look.ready,
            };
            part_visibility.set_if_neq(if wanted {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
            match part {
                TilePart::Icon => {
                    let tint = if !look.known {
                        Color::srgba(0.42, 0.42, 0.46, 0.5)
                    } else if look.lit || flashing {
                        glyph_tint(tile.glyph, 1.25)
                    } else if look.short {
                        glyph_tint(tile.glyph, 0.8).with_alpha(0.55)
                    } else {
                        glyph_tint(tile.glyph, 0.85)
                    };
                    if let Some(mut image) = image {
                        if image.color != faded(tint, open) {
                            image.color = faded(tint, open);
                        }
                    }
                }
                TilePart::Key => {
                    let c = if look.lit {
                        theme::text()
                    } else {
                        theme::muted()
                    };
                    if let Some(mut text_colour) = text_colour {
                        text_colour.set_if_neq(TextColor(faded(c, open)));
                    }
                }
                TilePart::Padlock => {
                    if let Some(mut image) = image {
                        if image.color != Color::WHITE.with_alpha(open) {
                            image.color = Color::WHITE.with_alpha(open);
                        }
                    }
                }
                TilePart::New => {
                    if let Some(mut background) = part_background {
                        let c = if flash {
                            theme::accent()
                        } else {
                            theme::accent_hi()
                        };
                        background.set_if_neq(BackgroundColor(faded(c, open)));
                    }
                }
                TilePart::Previous => {
                    if let Some(mut border) = part_border {
                        border.set_if_neq(BorderColor::all(faded(theme::muted(), open)));
                    }
                }
                TilePart::Corner => {
                    if let Some(mut border) = part_border {
                        border.set_if_neq(BorderColor::all(faded(theme::accent(), open)));
                    }
                }
            }
        }
    }

    // the plaque: the glyph lit, or the ready one
    let shown_glyph = lit.unwrap_or(ring.active());
    let look = looks(shown_glyph);
    if let Ok((mut background, mut border, mut shadow)) = plaque.single_mut() {
        background.set_if_neq(BackgroundColor(faded(
            theme::panel().with_alpha(0.94),
            open,
        )));
        let edge = raised();
        border.set_if_neq(BorderColor {
            top: faded(edge.top, open),
            right: faded(edge.right, open),
            bottom: faded(edge.bottom, open),
            left: faded(edge.left, open),
        });
        shadow.set_if_neq(BoxShadow::new(
            Color::BLACK.with_alpha(0.45 * open),
            px(3.),
            px(3.),
            px(0.),
            px(0.),
        ));
    }
    let key = wheel_key(&key_map);
    let ritual = Ritual::of(shown_glyph).filter(|_| ring.ritual && look.known);
    let spell = Spell::Glyph(shown_glyph);
    let affordable = |cost: f32| creative || book.ether >= cost;
    let cost_colour = |cost: f32| {
        if affordable(cost) {
            theme::text()
        } else {
            theme::danger()
        }
    };
    let (tag, tag_colour) = if !look.known {
        (tr("spells.wheel.unknown").to_string(), theme::muted())
    } else if look.ready {
        (tr("spells.wheel.ready").to_string(), theme::accent())
    } else {
        (
            trf("spells.wheel.release", &[("key", &key)]),
            theme::muted(),
        )
    };
    let name = match ritual {
        Some(ritual) => rite_name(ritual),
        None => glyph_name(shown_glyph, false),
    };
    let name_colour = if !look.known {
        theme::muted()
    } else if ritual.is_some() {
        theme::accent()
    } else {
        glyph_tint(shown_glyph, 1.2)
    };
    let (cost, grand, grand_cost) = match ritual {
        Some(_) => (
            Some(RITUAL_COST),
            Some(tr("spells.wheel.ritual").to_string()),
            None,
        ),
        None if look.known => (
            Some(spell.cost(false)),
            Some(glyph_name(shown_glyph, true)),
            Some(spell.cost(true)),
        ),
        None => (None, Some(tr("spells.wheel.tablet").to_string()), None),
    };
    for (line, mut node, text, text_colour, image) in &mut lines {
        let (content, colour, display) = match line {
            PlaqueLine::Tag => (Some(tag.clone()), tag_colour, true),
            PlaqueLine::Name => (Some(name.clone()), name_colour, true),
            PlaqueLine::Cost => (
                cost.map(|c| (c as u32).to_string()),
                cost.map_or(theme::text(), cost_colour),
                cost.is_some(),
            ),
            PlaqueLine::CostDiamond => (None, Color::WHITE, cost.is_some()),
            PlaqueLine::Grand => (
                grand.clone(),
                if grand_cost.is_some() {
                    theme::accent_hi()
                } else {
                    theme::muted()
                },
                grand.is_some(),
            ),
            PlaqueLine::GrandDiamond => (None, Color::WHITE, grand_cost.is_some()),
            PlaqueLine::GrandCost => (
                grand_cost.map(|c| (c as u32).to_string()),
                grand_cost.map_or(theme::text(), cost_colour),
                grand_cost.is_some(),
            ),
        };
        let wanted = if display {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != wanted {
            node.display = wanted;
        }
        if let (Some(mut text), Some(content)) = (text, content) {
            if text.0 != content {
                text.0 = content;
            }
        }
        if let Some(mut text_colour) = text_colour {
            text_colour.set_if_neq(TextColor(faded(colour, open)));
        }
        if let Some(mut image) = image {
            if image.color != Color::WHITE.with_alpha(open) {
                image.color = Color::WHITE.with_alpha(open);
            }
        }
    }

    // the gem on the edge of the plaque, toward the mouse
    if let Ok((mut node, mut background, mut border)) = gem.single_mut() {
        let length = ring.pointer.length();
        let strength = if ring.wheel_open() && length > 2.0 {
            (length / WHEEL_DEADZONE).min(1.0) * if lit.is_some() { 1.0 } else { 0.6 }
        } else {
            0.0
        };
        let at = if length > 0.0 {
            plaque_edge(ring.pointer / length)
        } else {
            Vec2::ZERO
        };
        let (left, top) = (px(at.x - GEM / 2.0), px(at.y - GEM / 2.0));
        if node.left != left || node.top != top {
            node.left = left;
            node.top = top;
        }
        background.set_if_neq(BackgroundColor(faded(theme::accent(), strength * open)));
        border.set_if_neq(BorderColor::all(faded(theme::bevel_lo(), strength * open)));
    }

    if let Ok((mut text, mut colour, mut background)) = footer.single_mut() {
        let content = tr("spells.wheel.footer").to_string();
        if text.0 != content {
            text.0 = content;
        }
        colour.set_if_neq(TextColor(faded(theme::muted(), open)));
        background.set_if_neq(BackgroundColor(faded(theme::panel().with_alpha(0.8), open)));
    }
}

/// Draws the ready glyph under the crosshair, the one a tap swaps back to beside it, its name for
/// a moment once it changes, and the charge round it.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn draw_ready_crest(
    ring: Res<Ring>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    frame_inputs: Res<CurrentFrameInputs>,
    ui_mode: Res<UIMode>,
    key_map: Res<KeyMap>,
    icons: Res<GlyphIcons>,
    time: Res<Time>,
    mut motion: ResMut<WheelMotion>,
    mut crest: Query<&mut Visibility, With<ReadyCrest>>,
    mut parts: Query<
        (
            &CrestPart,
            &mut Node,
            &mut Visibility,
            Option<&mut ImageNode>,
            Option<&mut BackgroundColor>,
            Option<&mut BorderColor>,
            Option<&mut UiTransform>,
            Option<&mut Text>,
            Option<&mut TextColor>,
        ),
        Without<ReadyCrest>,
    >,
) {
    let (Ok(player), Ok(mut visibility)) = (player.single(), crest.single_mut()) else {
        return;
    };
    let focused = windows.single().is_ok_and(|window| window.focused);
    let staff = held_item(player, &frame_inputs.0).is_some_and(is_staff);
    let shown = staff
        && focused
        && *ui_mode == UIMode::Closed
        && !player.is_dead()
        && !ring.wheel_visible();
    visibility.set_if_neq(if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let active = ring.active();
    // it swells once it changes
    if motion.ready != Some(active) {
        if motion.ready.is_some() {
            motion.pop = POP_SECONDS;
        }
        motion.ready = Some(active);
    }
    motion.pop = (motion.pop - time.delta_secs()).max(0.0);
    if !shown {
        return;
    }
    let creative = player.game_mode.is_creative();
    let book = player.spellbook;
    let charging = match ring.phase {
        Phase::Charging(glyph) => Some(glyph),
        _ => None,
    };
    let glyph = charging.unwrap_or(active);
    let ritual = ring.ritual && Ritual::of(glyph).is_some();
    let short = !creative && book.ether < Spell::Glyph(glyph).cost(false);
    let previous = ring
        .previous()
        .filter(|p| *p != active && book.knows(*p, creative));
    let elapsed = time.elapsed_secs();
    let charge = ring.charge.min(1.0);
    let grand = charging.is_some() && ring.charge >= 1.0;
    let on_time = grand && ring.charge <= ON_TIME;
    let fill = if ring.short && ring.charge >= 0.9 {
        theme::danger()
    } else if grand {
        if on_time && ((elapsed * 12.0) as u32).is_multiple_of(2) {
            theme::accent_hi()
        } else {
            theme::accent()
        }
    } else {
        glyph_tint(glyph, 1.0)
    };
    let name_alpha = (ring.ready_shown / NAME_FADE).min(1.0);
    let pop = 1.0 + 0.35 * (motion.pop / POP_SECONDS);
    let key = wheel_key(&key_map);
    let frame_top = Vec2::new(-FRAME / 2.0, CREST_BELOW - FRAME / 2.0);

    for (part, mut node, mut part_visibility, image, background, border, transform, text, colour) in
        &mut parts
    {
        let wanted = match part {
            CrestPart::Previous | CrestPart::PreviousIcon | CrestPart::Key => {
                previous.is_some() && charging.is_none()
            }
            CrestPart::Track | CrestPart::Fill(_) => charging.is_some(),
            CrestPart::Name | CrestPart::NameText => ring.ready_shown > 0.0,
            CrestPart::Tile | CrestPart::Icon => true,
        };
        part_visibility.set_if_neq(if wanted {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if !wanted {
            continue;
        }
        match part {
            CrestPart::Tile => {
                if let Some(mut border) = border {
                    border.set_if_neq(BorderColor::all(if ritual {
                        theme::accent()
                    } else if short {
                        theme::danger()
                    } else {
                        glyph_tint(glyph, 0.7)
                    }));
                }
                if let Some(mut transform) = transform {
                    transform.set_if_neq(UiTransform::from_scale(Vec2::splat(pop)));
                }
            }
            CrestPart::Icon => {
                if let Some(mut image) = image {
                    let handle = icons.of(glyph);
                    if image.image != handle {
                        image.image = handle;
                    }
                    let tint = if charging.is_some() {
                        glyph_tint(glyph, 1.3)
                    } else {
                        glyph_tint(glyph, 1.0).with_alpha(if short { 0.6 } else { 0.95 })
                    };
                    if image.color != tint {
                        image.color = tint;
                    }
                }
            }
            CrestPart::Previous => {}
            CrestPart::PreviousIcon => {
                if let (Some(mut image), Some(previous)) = (image, previous) {
                    let handle = icons.of(previous);
                    if image.image != handle {
                        image.image = handle;
                    }
                    let tint = glyph_tint(previous, 0.85).with_alpha(0.6);
                    if image.color != tint {
                        image.color = tint;
                    }
                }
            }
            CrestPart::Key => {
                if let Some(mut text) = text {
                    if text.0 != key {
                        text.0 = key.clone();
                    }
                }
            }
            CrestPart::Track => {
                if let Some(mut border) = border {
                    border.set_if_neq(BorderColor::all(Color::BLACK.with_alpha(0.4)));
                }
            }
            CrestPart::Fill(side) => {
                // the frame fills clockwise from the top-left corner, a side a quarter
                let k = (charge * 4.0 - *side as f32).clamp(0.0, 1.0);
                let length = FRAME * k;
                let (at, size) = match side {
                    0 => (frame_top, Vec2::new(length, FRAME_WIDTH)),
                    1 => (
                        frame_top + Vec2::new(FRAME - FRAME_WIDTH, 0.0),
                        Vec2::new(FRAME_WIDTH, length),
                    ),
                    2 => (
                        frame_top + Vec2::new(FRAME - length, FRAME - FRAME_WIDTH),
                        Vec2::new(length, FRAME_WIDTH),
                    ),
                    _ => (
                        frame_top + Vec2::new(0.0, FRAME - length),
                        Vec2::new(FRAME_WIDTH, length),
                    ),
                };
                let (left, top, width, height) = (px(at.x), px(at.y), px(size.x), px(size.y));
                if node.left != left
                    || node.top != top
                    || node.width != width
                    || node.height != height
                {
                    node.left = left;
                    node.top = top;
                    node.width = width;
                    node.height = height;
                }
                if let Some(mut background) = background {
                    background.set_if_neq(BackgroundColor(fill));
                }
            }
            CrestPart::Name => {}
            CrestPart::NameText => {
                let name = match Ritual::of(active).filter(|_| ring.ritual) {
                    Some(ritual) => rite_name(ritual),
                    None => glyph_name(active, false),
                };
                if let Some(mut text) = text {
                    if text.0 != name {
                        text.0 = name;
                    }
                }
                if let Some(mut colour) = colour {
                    colour.set_if_neq(TextColor(theme::text().with_alpha(name_alpha)));
                }
                if let Some(mut background) = background {
                    background.set_if_neq(BackgroundColor(
                        theme::panel().with_alpha(0.75 * name_alpha),
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_is_whole_on_a_tall_screen_and_smaller_on_a_short_one() {
        assert_eq!(fit(1080.0), 1.0);
        assert!(fit(720.0) < 1.0);
        assert!(fit(720.0) >= fit(600.0));
        // shrunk, its lowest tile clears the hotbar and the gauges as far as it can
        let reach = RADIUS + TILE * LIT_SCALE / 2.0;
        assert!(720.0 / 2.0 - reach * fit(720.0) >= HUD_BELOW);
    }

    #[test]
    fn the_gem_rides_the_edge_of_the_plaque() {
        for degrees in (0..360).step_by(15) {
            let angle = (degrees as f32).to_radians();
            let direction = Vec2::new(angle.sin(), -angle.cos());
            let at = plaque_edge(direction);
            let half = PLAQUE / 2.0;
            // on the edge: on one side, within the other
            let on_side = (at.x.abs() - half.x).abs() < 0.01 || (at.y.abs() - half.y).abs() < 0.01;
            assert!(on_side, "{degrees}: {at}");
            assert!(at.x.abs() <= half.x + 0.01 && at.y.abs() <= half.y + 0.01);
            assert!(at.normalize().dot(direction) > 0.999);
        }
    }

    #[test]
    fn the_tiles_clear_the_plaque_and_each_other_even_lit() {
        let half_tile = TILE * LIT_SCALE / 2.0 + CORNER_WIDTH + 4.0;
        let half = PLAQUE / 2.0;
        for index in 0..RING.len() {
            let at = sector_direction(index) * RADIUS;
            // apart from the plaque on at least one axis
            let clear = at.x.abs() - half_tile > half.x || at.y.abs() - half_tile > half.y;
            assert!(clear, "tile {index} over the plaque");
            let next = sector_direction((index + 1) % RING.len()) * RADIUS;
            let apart = (at.x - next.x).abs().max((at.y - next.y).abs());
            assert!(
                apart > 2.0 * half_tile,
                "tiles {index} and the next overlap"
            );
        }
    }
}
