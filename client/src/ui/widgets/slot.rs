//! The inventory slot: a sunken square holding an icon, a count and, in the hotbar, its number.
//!
//! The hit test of a slot is its `Hovered`; callers observe the pointer events on the entity.
//! A slot takes the focus, and shows the focus ring, like the other widgets. A slot whose action
//! was refused shakes (`ActionRefused`).

use web_time::Duration;

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode, input_focus::tab_navigation::TabIndex, picking::hover::Hovered,
    prelude::*, ui::UiSystems,
};

use super::focus::FocusRing;
use crate::ui::theme;
use shared::world::ItemStack;

/// The side of a slot, in logical px.
pub const SLOT_SIZE: f32 = 50.0;

/// Twice the 16 px item textures: a whole multiple of them at every UiScale step.
pub const ICON_SIZE: f32 = 32.0;

/// An inventory slot built by `slot`, which keeps its look in step with the cursor and selection.
#[derive(Component)]
#[require(SlotSelected, Hovered)]
pub struct Slot;

/// Whether the slot is the selected one: it then takes the accent colour.
#[derive(Component, Default, Clone, Copy, PartialEq, Eq, Debug)]
pub struct SlotSelected(pub bool);

/// The icon of the item in a slot, hidden while the slot is empty.
#[derive(Component)]
pub struct SlotIcon;

/// The count of the items in a slot.
#[derive(Component)]
pub struct SlotCount;

/// The bar under the icon of a worn tool, as long as what is left of the tool.
#[derive(Component)]
pub struct SlotDurability;

/// The number of a slot of the hotbar: the digit key that selects it.
#[derive(Component)]
pub struct SlotNumber;

/// The gem in the top-right corner of a slot whose item is enchanted.
#[derive(Component)]
pub struct SlotGem;

/// The side of the gem, in logical px.
const GEM_SIZE: f32 = 7.0;
/// What tints the icon of an enchanted item.
pub const ENCHANTED_TINT: Color = Color::srgb(0.66, 0.97, 0.94);

/// Height of the durability bar, in logical px.
const DURABILITY_BAR_HEIGHT: f32 = 3.0;

/// The node of a slot. Callers override the grid placement with `..slot_node()`.
pub fn slot_node() -> Node {
    Node {
        width: px(SLOT_SIZE),
        height: px(SLOT_SIZE),
        border: UiRect::all(px(theme::bevel_width())),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    }
}

/// The icon of a slot, hidden until an item shows in it.
pub fn slot_icon(icon: ImageNode) -> impl Bundle {
    (
        SlotIcon,
        icon,
        Node {
            width: px(ICON_SIZE),
            height: px(ICON_SIZE),
            ..default()
        },
        Visibility::Hidden,
        Pickable::IGNORE,
    )
}

/// The count of a slot, in its bottom-right corner. It is empty until set.
pub fn slot_count(font: Handle<Font>) -> impl Bundle {
    (
        SlotCount,
        Text::new(""),
        TextFont {
            font: font.into(),
            font_size: px(theme::font_s()).into(),
            ..default()
        },
        TextColor(theme::text()),
        TextShadow {
            offset: Vec2::splat(2.0),
            color: theme::bevel_lo(),
        },
        Node {
            position_type: PositionType::Absolute,
            right: px(theme::bevel_width()),
            bottom: px(theme::bevel_width()),
            ..default()
        },
        Pickable::IGNORE,
    )
}

/// The durability bar of a slot, under its icon, hidden until a worn tool shows in it.
pub fn slot_durability() -> impl Bundle {
    (
        SlotDurability,
        Node {
            position_type: PositionType::Absolute,
            left: px((SLOT_SIZE - 2.0 * theme::bevel_width() - ICON_SIZE) / 2.0),
            bottom: px(theme::bevel_width()),
            width: px(ICON_SIZE),
            height: px(DURABILITY_BAR_HEIGHT),
            ..default()
        },
        BackgroundColor(theme::ok()),
        Visibility::Hidden,
        Pickable::IGNORE,
    )
}

/// The gem of a slot, hidden until an enchanted item shows in it.
pub fn slot_gem() -> impl Bundle {
    (
        SlotGem,
        Node {
            position_type: PositionType::Absolute,
            right: px(theme::bevel_width() + 2.0),
            top: px(theme::bevel_width() + 2.0),
            width: px(GEM_SIZE),
            height: px(GEM_SIZE),
            border: UiRect::all(px(1.0)),
            ..default()
        },
        BackgroundColor(theme::experience_hi()),
        BorderColor::all(theme::experience_lo()),
        UiTransform::from_rotation(Rot2::degrees(45.0)),
        Visibility::Hidden,
        Pickable::IGNORE,
    )
}

/// The wear and the durability of a tool stack, `None` for any other item.
pub fn tool_wear(stack: &ItemStack) -> Option<(u32, u32)> {
    Some((stack.item_type.wear()?, stack.durability()?))
}

/// The share of its durability a worn tool has left, from 0 to 1, and the colour of its bar:
/// `None` for an unworn tool or any other item, which show no bar, like in Minecraft.
pub fn durability_bar(stack: &ItemStack) -> Option<(f32, Color)> {
    let (wear, durability) = tool_wear(stack).filter(|&(wear, _)| wear > 0)?;
    let left = durability.saturating_sub(wear) as f32 / durability as f32;
    let color = if left > 0.5 {
        theme::ok()
    } else if left > 0.25 {
        theme::accent()
    } else {
        theme::danger()
    };
    Some((left, color))
}

/// The text of a count: nothing for a single item.
pub fn count_label(nb: u32) -> String {
    if nb < 2 {
        String::new()
    } else {
        nb.to_string()
    }
}

/// A slot named `label`, with its number in the top-left corner when it has one.
pub fn slot(label: &str, number: Option<u32>, icon: ImageNode, font: Handle<Font>) -> impl Bundle {
    let (background, border) = slot_colors(false, false);
    let number = number.map(|number| {
        (
            SlotNumber,
            Text::new(number.to_string()),
            TextFont {
                font: font.clone().into(),
                font_size: px(theme::font_s()).into(),
                ..default()
            },
            TextColor(theme::muted()),
            // Read over any icon, as the count is
            TextShadow {
                offset: Vec2::splat(2.0),
                color: theme::bevel_lo(),
            },
            Node {
                position_type: PositionType::Absolute,
                left: px(theme::bevel_width()),
                top: px(theme::bevel_width()),
                ..default()
            },
            Pickable::IGNORE,
        )
    });
    (
        Slot,
        // the role before the label: the label's default node must not win
        AccessibilityNode(accesskit::Node::new(Role::GridCell)),
        AccessibleLabel::new(label),
        TabIndex(0),
        FocusRing,
        slot_node(),
        BackgroundColor(background),
        border,
        Children::spawn((
            Spawn(slot_icon(icon)),
            Spawn(slot_durability()),
            Spawn(slot_gem()),
            Spawn(slot_count(font)),
            SpawnIter(number.into_iter()),
        )),
    )
}

pub(super) fn plugin(app: &mut App) {
    app.add_message::<ActionRefused>().add_systems(
        PostUpdate,
        // The shake's border wins over the look, and moves the slot before the layout places it
        (style_slots, start_refusal_shakes, shake_refused_slots)
            .chain()
            .before(UiSystems::Layout),
    );
}

/// An action the player made was refused: the refused sound plays, and `slot`, when it is a
/// `Slot`, shakes. The one way to show a refusal, whatever made the action. A refusal of a slot
/// already shaking shows nothing more: neither a new shake nor the sound.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionRefused {
    pub slot: Option<Entity>,
}

/// How far a refused slot moves to each side, in logical px.
pub const SHAKE_AMPLITUDE: f32 = 3.0;
/// How long a refused slot shakes, its border in `theme::danger()`.
pub const SHAKE_DURATION: Duration = Duration::from_millis(240);
/// One move left and right: three of them in a shake.
const SHAKE_PERIOD: Duration = Duration::from_millis(80);

/// A slot shaking since its action was refused, for `SHAKE_DURATION`.
#[derive(Component, Default, Debug)]
pub struct RefusalShake {
    elapsed: Duration,
}

/// How far right a slot shaking for `elapsed` is, in whole logical px: none once it is over.
pub fn shake_offset(elapsed: Duration) -> f32 {
    if elapsed >= SHAKE_DURATION {
        return 0.0;
    }
    let turn = elapsed.as_secs_f32() / SHAKE_PERIOD.as_secs_f32();
    (SHAKE_AMPLITUDE * (std::f32::consts::TAU * turn).sin()).round()
}

/// Starts the shake of each refused slot; a slot already shaking goes on with its shake, so that
/// a burst of refusals shakes it once.
fn start_refusal_shakes(
    mut refusals: MessageReader<ActionRefused>,
    slots: Query<(), (With<Slot>, Without<RefusalShake>)>,
    mut commands: Commands,
) {
    for refused in refusals.read() {
        if let Some(slot) = refused.slot.filter(|slot| slots.contains(*slot)) {
            commands.entity(slot).try_insert(RefusalShake::default());
        }
    }
}

/// Moves the shaking slots and keeps their border in `theme::danger()`; once a shake is over, the
/// slot goes back to its place and its look.
fn shake_refused_slots(
    time: Res<Time<Real>>,
    mut commands: Commands,
    mut slots: Query<(
        Entity,
        &mut RefusalShake,
        &mut UiTransform,
        &mut BorderColor,
        &Hovered,
        &SlotSelected,
    )>,
) {
    for (slot, mut shake, mut transform, mut border, hovered, selected) in &mut slots {
        shake.elapsed += time.delta();
        let translation = Val2::px(shake_offset(shake.elapsed), 0.0);
        if transform.translation != translation {
            transform.translation = translation;
        }
        if shake.elapsed >= SHAKE_DURATION {
            border.set_if_neq(slot_colors(hovered.0, selected.0).1);
            commands.entity(slot).try_remove::<RefusalShake>();
        } else {
            border.set_if_neq(BorderColor::all(theme::danger()));
        }
    }
}

/// The background and the border of a slot in a given state.
fn slot_colors(hovered: bool, selected: bool) -> (Color, BorderColor) {
    let background = if hovered {
        theme::raise_hover()
    } else {
        theme::slot()
    };
    let border = if selected {
        BorderColor::all(theme::accent())
    } else {
        BorderColor {
            top: theme::bevel_lo(),
            left: theme::bevel_lo(),
            bottom: theme::bevel_hi(),
            right: theme::bevel_hi(),
        }
    };
    (background, border)
}

/// Applies the look of a slot to the slots whose state changed.
pub(crate) fn style_slots(
    mut slots: Query<
        (
            &Hovered,
            &SlotSelected,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        (With<Slot>, Or<(Changed<Hovered>, Changed<SlotSelected>)>),
    >,
) {
    for (hovered, selected, mut background, mut border) in &mut slots {
        let (new_background, new_border) = slot_colors(hovered.0, selected.0);
        background.0 = new_background;
        *border = new_border;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::ItemType;

    #[test]
    fn a_count_shows_from_two_items() {
        assert_eq!(count_label(0), "");
        assert_eq!(count_label(1), "");
        assert_eq!(count_label(2), "2");
        assert_eq!(count_label(64), "64");
    }

    fn tool(wear: u32) -> ItemStack {
        ItemStack {
            item_id: shared::world::ItemId::WoodenPickaxe,
            item_type: ItemType::Tool { wear },
            nb: 1,
        }
    }

    #[test]
    fn only_a_worn_tool_shows_a_durability_bar() {
        let dirt = ItemStack {
            item_id: shared::world::ItemId::Dirt,
            item_type: shared::world::ItemId::Dirt.get_default_type(),
            nb: 3,
        };
        assert_eq!(durability_bar(&dirt), None);
        assert_eq!(durability_bar(&tool(0)), None);
        let durability = tool(0).item_id.tool().unwrap().durability;
        let (left, _) = durability_bar(&tool(durability / 2)).unwrap();
        assert!((left - 0.5).abs() < 0.02, "{left}");
    }

    #[test]
    fn the_durability_bar_turns_from_green_to_red() {
        let durability = tool(0).item_id.tool().unwrap().durability;
        let color = |wear| durability_bar(&tool(wear)).unwrap().1;
        assert_eq!(color(1), theme::ok());
        assert_eq!(color(durability * 2 / 3), theme::accent());
        assert_eq!(color(durability - 1), theme::danger());
    }

    #[test]
    fn a_slot_is_sunken_lightens_on_hover_and_takes_the_accent_when_selected() {
        let (background, border) = slot_colors(false, false);
        assert_eq!(background, theme::slot());
        assert_eq!(
            [border.top, border.left, border.bottom, border.right],
            [
                theme::bevel_lo(),
                theme::bevel_lo(),
                theme::bevel_hi(),
                theme::bevel_hi()
            ]
        );
        assert_eq!(slot_colors(true, false).0, theme::raise_hover());
        assert_eq!(
            slot_colors(false, true).1,
            BorderColor::all(theme::accent())
        );
    }

    #[test]
    fn icons_are_whole_multiples_of_their_texels_at_every_scale() {
        for scale in [1.0, 1.5, 2.0, 3.0] {
            assert_eq!((ICON_SIZE * scale) % 16.0, 0.0, "scale {scale}");
        }
        // the icon is centred on whole pixels
        assert_eq!(
            (SLOT_SIZE - ICON_SIZE - 2.0 * theme::bevel_width()) % 2.0,
            0.0
        );
    }

    #[test]
    fn a_shake_moves_3_whole_px_both_ways_for_0_24_s() {
        assert_eq!(SHAKE_AMPLITUDE, 3.0);
        assert_eq!(SHAKE_DURATION, Duration::from_millis(240));
        let offsets: Vec<f32> = (0..240)
            .map(|ms| shake_offset(Duration::from_millis(ms)))
            .collect();
        assert!(offsets.iter().all(|offset| offset.abs() <= 3.0));
        assert!(offsets.iter().all(|offset| offset.fract() == 0.0));
        assert!(offsets.contains(&3.0) && offsets.contains(&-3.0));
        assert_eq!(shake_offset(SHAKE_DURATION), 0.0);
        assert_eq!(shake_offset(Duration::from_secs(1)), 0.0);
    }

    /// An app shaking the refused slots, whose real clock moves only when told.
    fn shaking_app() -> App {
        let mut app = App::new();
        app.add_message::<ActionRefused>()
            .add_systems(Update, (start_refusal_shakes, shake_refused_slots).chain());
        // A clock's first update starts it: the next ones move it on
        let mut time = Time::<Real>::default();
        time.update_with_duration(Duration::ZERO);
        app.insert_resource(time);
        app
    }

    /// Runs frames of 20 ms for `ms` milliseconds.
    fn run_for(app: &mut App, ms: u64) {
        for _ in 0..ms / 20 {
            app.world_mut()
                .resource_mut::<Time<Real>>()
                .update_with_duration(Duration::from_millis(20));
            app.update();
        }
    }

    fn look_of(app: &App, slot: Entity) -> (f32, BorderColor) {
        let transform = app.world().get::<UiTransform>(slot).unwrap();
        let Val::Px(x) = transform.translation.x else {
            panic!("{:?}", transform.translation);
        };
        assert_eq!(transform.translation.y, Val::Px(0.0));
        (x, *app.world().get::<BorderColor>(slot).unwrap())
    }

    #[test]
    fn a_refused_slot_shakes_red_then_takes_its_look_back() {
        let mut app = shaking_app();
        let slot = app
            .world_mut()
            .spawn((Slot, SlotSelected(true), Node::default()))
            .id();

        app.world_mut()
            .write_message(ActionRefused { slot: Some(slot) });
        run_for(&mut app, 20);

        // A quarter of a period in: the furthest right
        assert_eq!(
            look_of(&app, slot),
            (3.0, BorderColor::all(theme::danger()))
        );
        run_for(&mut app, 40);
        assert_eq!(
            look_of(&app, slot),
            (-3.0, BorderColor::all(theme::danger()))
        );
        run_for(&mut app, 180);
        assert_eq!(
            look_of(&app, slot),
            (0.0, BorderColor::all(theme::accent()))
        );
        assert!(app.world().get::<RefusalShake>(slot).is_none());
    }

    #[test]
    fn a_slot_refused_again_while_it_shakes_keeps_its_shake() {
        let mut app = shaking_app();
        let slot = app.world_mut().spawn((Slot, Node::default())).id();

        app.world_mut()
            .write_message(ActionRefused { slot: Some(slot) });
        run_for(&mut app, 200);
        app.world_mut()
            .write_message(ActionRefused { slot: Some(slot) });
        run_for(&mut app, 40);

        // Over at 0.24 s from the first refusal, as if the second had not come
        assert_eq!(look_of(&app, slot), (0.0, slot_colors(false, false).1));
        assert!(app.world().get::<RefusalShake>(slot).is_none());
        // Refused once it is still, it shakes again
        app.world_mut()
            .write_message(ActionRefused { slot: Some(slot) });
        run_for(&mut app, 20);
        assert_eq!(
            look_of(&app, slot),
            (3.0, BorderColor::all(theme::danger()))
        );
    }

    #[test]
    fn a_refusal_without_a_slot_shakes_nothing() {
        let mut app = shaking_app();
        let slot = app.world_mut().spawn((Slot, Node::default())).id();
        let not_a_slot = app.world_mut().spawn(Node::default()).id();

        app.world_mut().write_message(ActionRefused { slot: None });
        app.world_mut().write_message(ActionRefused {
            slot: Some(not_a_slot),
        });
        run_for(&mut app, 20);

        for entity in [slot, not_a_slot] {
            assert!(app.world().get::<RefusalShake>(entity).is_none());
            assert_eq!(look_of(&app, entity).0, 0.0);
        }
    }

    #[test]
    fn a_slot_has_the_grid_cell_role_and_its_label() {
        let mut world = World::new();
        let id = world
            .spawn(slot(
                "Hotbar slot 1",
                Some(1),
                ImageNode::default(),
                Handle::default(),
            ))
            .id();
        let node = world.get::<AccessibilityNode>(id).unwrap();
        assert_eq!(node.role(), Role::GridCell);
        assert_eq!(node.label(), Some("Hotbar slot 1"));
    }
}
