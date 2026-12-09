//! The scroll list: a recessed well whose items scroll under the wheel, with a scrollbar beside
//! it. Its items can be cards, which the player selects by clicking or focusing them.
//!
//! A list of cards is a single tab stop: only its selected card takes Tab, or its first card while
//! none is selected, and the arrow keys, Home and End move the focus, and with it the selection,
//! between the cards. The caller gives the list its role and label, and observes
//! `On<CardSelected>` on it.

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    ecs::entity::EntityHashSet,
    input::{keyboard::KeyboardInput, mouse::MouseScrollUnit, ButtonState},
    input_focus::{
        tab_navigation::TabIndex, FocusCause, FocusGained, FocusedInput, InputFocus,
        InputFocusVisible,
    },
    picking::{hover::Hovered, PickingSystems},
    prelude::*,
    ui::{Selectable, Selected},
    ui_widgets::{
        ControlOrientation, ScrollArea, ScrollIntoView, Scrollbar, ScrollbarDragState,
        ScrollbarThumb,
    },
};

use super::{focus::FocusRing, raised_bevel, sunken_bevel};
use crate::ui::theme;

/// The width of the scrollbar of a list.
pub const SCROLLBAR_WIDTH: f32 = 8.0;
/// The shortest the thumb of the scrollbar gets.
pub const SCROLLBAR_MIN_THUMB: f32 = 24.0;
/// The room around the items for their focus ring, which the list would clip.
pub fn ring_room() -> f32 {
    theme::focus_ring_width() + theme::focus_ring_offset()
}

/// What `spawn_scroll_list` builds.
pub struct ScrollListParts {
    /// The row to place, which grows to fill its parent: the well, then the scrollbar.
    pub frame: Entity,
    /// The sunken well around the list, `theme::slot()` unless the caller paints it.
    pub well: Entity,
    /// The vertical `ScrollArea` in a sunken well, padded by `ring_room()` on its sides, where the
    /// caller spawns the items. An item carries the room of its ring above and below itself, as
    /// `spawn_list_card` does.
    pub list: Entity,
}

/// A card of a list, in its `CardSlot`.
#[derive(Component)]
pub struct ListCard;

/// The item of a list that holds a card and, above and below it, the room of the card's ring,
/// which the list would clip: the list brings the slot into view, ring included.
#[derive(Component)]
pub struct CardSlot;

/// How far a notch of the wheel scrolls a list. Bevy's `ScrollArea` moves every list by 100 px
/// a notch, a card and a part of the next, or five lines of the chat: each list has its own step.
#[derive(Clone, Copy)]
pub enum WheelStep {
    /// So many logical pixels.
    Px(f32),
    /// The height of the first item of the list: one card, with the room of its ring.
    Item,
}

/// The wheel of a list: its step, and where the list was before the wheel of this frame.
#[derive(Component)]
struct ListWheel {
    step: WheelStep,
    from: f32,
}

/// Triggered on the list when another card is selected.
#[derive(EntityEvent)]
pub struct CardSelected {
    /// The list.
    pub entity: Entity,
    /// The card now selected.
    pub card: Entity,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            (style_thumb, hide_idle_scrollbars).run_if(any_with_component::<ScrollbarThumb>),
            (first_card_takes_tab, style_cards).run_if(any_with_component::<ListCard>),
        ),
    )
    // before the pointer events, which the wheel comes with
    .add_systems(PreUpdate, note_wheel_start.before(PickingSystems::Hover))
    .add_observer(select_focused_card)
    .add_observer(card_keys);
}

/// Spawns a scroll list, without a parent: a recessed well holding the list, and its scrollbar.
/// The wheel scrolls the list under the cursor only, by `step` a notch.
pub fn spawn_scroll_list(commands: &mut Commands, step: WheelStep) -> ScrollListParts {
    let frame = commands
        .spawn(Node {
            flex_grow: 1.0,
            min_height: px(0),
            column_gap: px(theme::space_xs()),
            ..default()
        })
        .id();
    // a recessed well, whose edge clips the items going out of view. The bevel is around the
    // list, not on it: `ScrollIntoView` does not count the border of the list
    let well = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_width: px(0),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::slot()),
            sunken_bevel(),
            ChildOf(frame),
        ))
        .id();
    let list = commands
        .spawn((
            ScrollArea,
            ListWheel { step, from: 0.0 },
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_height: px(0),
                overflow: Overflow::scroll_y(),
                padding: UiRect::horizontal(px(ring_room())),
                ..default()
            },
            ChildOf(well),
        ))
        .observe(wheel_by_step)
        .id();
    spawn_scrollbar(commands, list, frame);
    ScrollListParts { frame, well, list }
}

/// A page of controls that scrolls when it is taller than its parent, as a tab of the settings at
/// 720 p, with a scrollbar beside it: unlike a list, it has no well around it. What gets the
/// focus is brought into view. Returns the row to place, which grows to fill its parent, and the
/// column where the caller spawns the controls, `row_gap` apart.
pub fn spawn_scroll_page(commands: &mut Commands, row_gap: f32) -> (Entity, Entity) {
    let frame = commands
        .spawn(Node {
            flex_grow: 1.0,
            min_height: px(0),
            column_gap: px(theme::space_xs()),
            ..default()
        })
        .id();
    let page = commands
        .spawn((
            ScrollArea,
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_width: px(0),
                min_height: px(0),
                overflow: Overflow::scroll_y(),
                row_gap: px(row_gap),
                // the room of the focus rings, which the page would clip
                padding: UiRect::vertical(px(ring_room())),
                ..default()
            },
            ChildOf(frame),
        ))
        .observe(|gained: On<FocusGained>, mut commands: Commands| {
            commands.trigger(ScrollIntoView {
                entity: gained.original_event_target(),
            });
        })
        .id();
    spawn_scrollbar(commands, page, frame);
    (frame, page)
}

/// The scrollbar of `area`, the last child of `frame`.
fn spawn_scrollbar(commands: &mut Commands, area: Entity, frame: Entity) {
    spawn_scrollbar_shown(commands, area, frame, Display::Flex);
}

/// The scrollbar of `area`, the last child of `frame`, shown with `display` until the list sees
/// whether `area` overflows (`hide_idle_scrollbars`): `Display::None` for an area that seldom
/// does, which then never shows a scrollbar for a frame.
pub(crate) fn spawn_scrollbar_shown(
    commands: &mut Commands,
    area: Entity,
    frame: Entity,
    display: Display,
) {
    commands.spawn((
        Scrollbar::new(area, ControlOrientation::Vertical, SCROLLBAR_MIN_THUMB),
        Node {
            display,
            width: px(SCROLLBAR_WIDTH),
            border: UiRect::all(px(theme::bevel_width())),
            ..default()
        },
        BackgroundColor(theme::slot()),
        sunken_bevel(),
        ChildOf(frame),
        children![(
            ScrollbarThumb {
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            Hovered::default(),
            BackgroundColor(theme::bevel_hi()),
            raised_bevel(),
        )],
    ));
}

/// Notes where each list is before the wheel of this frame moves it.
fn note_wheel_start(mut lists: Query<(&ScrollPosition, &mut ListWheel)>) {
    for (position, mut wheel) in &mut lists {
        wheel.from = position.y;
    }
}

/// Scrolls the list under the cursor by its `WheelStep` a notch of the wheel. Bevy's observer of
/// `ScrollArea`, global, has moved it by 100 px a notch already, as the global observers of an
/// entity run before its own: the list is put where its step takes it from where it was. The
/// pixels of a trackpad move it by as many pixels, as Bevy did.
fn wheel_by_step(
    scroll: On<Pointer<Scroll>>,
    mut lists: Query<(
        &mut ListWheel,
        &mut ScrollPosition,
        &ComputedNode,
        Option<&Children>,
    )>,
    items: Query<&ComputedNode>,
) {
    let Ok((mut wheel, mut position, list, children)) = lists.get_mut(scroll.entity) else {
        return;
    };
    if scroll.unit == MouseScrollUnit::Line {
        let step = match wheel.step {
            WheelStep::Px(step) => step,
            WheelStep::Item => children
                .and_then(|children| items.get(*children.first()?).ok())
                .map_or(0.0, |item| item.size().y * item.inverse_scale_factor()),
        };
        let end = (list.content_size().y - list.size().y) * list.inverse_scale_factor();
        position.y = (wheel.from - scroll.y * step).clamp(0.0, end.max(0.0));
    }
    wheel.from = position.y;
}

/// Spawns a card labelled `label` for screen readers at the end of `list`, in its slot, and
/// returns the card, under which the caller spawns what it shows.
pub fn spawn_list_card(commands: &mut Commands, list: Entity, label: &str) -> Entity {
    spawn_list_card_in_slot(commands, list, label).1
}

/// `spawn_list_card`, returning the slot too: the child of `list` to move or despawn with the
/// card.
pub fn spawn_list_card_in_slot(
    commands: &mut Commands,
    list: Entity,
    label: &str,
) -> (Entity, Entity) {
    let slot = commands
        .spawn((
            CardSlot,
            Node {
                flex_direction: FlexDirection::Column,
                padding: UiRect::vertical(px(ring_room())),
                ..default()
            },
            ChildOf(list),
        ))
        .id();
    let card = commands
        .spawn((
            ListCard,
            // the role before the label: the label's default node must not win
            AccessibilityNode(accesskit::Node::new(Role::ListItem)),
            AccessibleLabel::new(label),
            Selectable,
            // only the selected card takes Tab: the list is one tab stop
            TabIndex(-1),
            FocusRing,
            Hovered::default(),
            Node {
                border: UiRect::all(px(theme::bevel_width())),
                padding: UiRect::all(px(theme::space_m())),
                column_gap: px(theme::space_m()),
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(theme::raise()),
            raised_bevel(),
            ChildOf(slot),
        ))
        .id();
    (slot, card)
}

/// The list holding `card`, and the slot of the card in it.
fn list_of(
    card: Entity,
    parents: &Query<&ChildOf>,
    slots: &Query<(), With<CardSlot>>,
) -> Option<(Entity, Entity)> {
    let slot = parents.get(card).ok()?.parent();
    if !slots.contains(slot) {
        return None;
    }
    Some((parents.get(slot).ok()?.parent(), slot))
}

/// The cards of `list`, in the order of their slots.
pub fn cards_of(list: Entity, children: &Query<&Children>) -> Vec<Entity> {
    children
        .get(list)
        .into_iter()
        .flatten()
        .filter_map(|&slot| children.get(slot).ok()?.first().copied())
        .collect()
}

/// Selects the card gaining the focus, which becomes the tab stop of its list in place of the
/// card selected before, and brings its slot into view. The list is told when the selection
/// changes.
fn select_focused_card(
    gained: On<FocusGained>,
    cards: Query<Has<Selected>, With<ListCard>>,
    parents: Query<&ChildOf>,
    slots: Query<(), With<CardSlot>>,
    children: Query<&Children>,
    mut commands: Commands,
) {
    // the event bubbles up from the focused entity: handle it once, on its first step
    let card = gained.original_event_target();
    if gained.entity != card {
        return;
    }
    let Ok(selected) = cards.get(card) else {
        return;
    };
    let Some((list, slot)) = list_of(card, &parents, &slots) else {
        return;
    };
    for other in cards_of(list, &children) {
        if other != card {
            commands
                .entity(other)
                .remove::<Selected>()
                .insert(TabIndex(-1));
        }
    }
    commands.entity(card).insert((Selected, TabIndex(0)));
    commands.trigger(ScrollIntoView { entity: slot });
    if !selected {
        commands.trigger(CardSelected { entity: list, card });
    }
}

/// Moves the focus from a focused card to the previous or next card of its list with Up or Down,
/// and to the first or last with Home or End, without wrapping. A key that moves nothing goes on
/// to the ancestors.
fn card_keys(
    mut event: On<FocusedInput<KeyboardInput>>,
    cards: Query<(), With<ListCard>>,
    parents: Query<&ChildOf>,
    slots: Query<(), With<CardSlot>>,
    children: Query<&Children>,
    mut focus: ResMut<InputFocus>,
    mut visible: ResMut<InputFocusVisible>,
) {
    // the event bubbles: only the step on the card itself is handled
    let card = event.focused_entity;
    if !cards.contains(card) || event.input.state != ButtonState::Pressed {
        return;
    }
    let Some((list, _)) = list_of(card, &parents, &slots) else {
        return;
    };
    let order = cards_of(list, &children);
    let Some(index) = order.iter().position(|&other| other == card) else {
        return;
    };
    let target = match event.input.key_code {
        KeyCode::ArrowUp => index.saturating_sub(1),
        KeyCode::ArrowDown => (index + 1).min(order.len() - 1),
        KeyCode::Home => 0,
        KeyCode::End => order.len() - 1,
        _ => return,
    };
    if target != index {
        event.propagate(false);
        focus.set(order[target], FocusCause::Navigated);
        visible.0 = true;
    }
}

/// Makes the first card of a list without a selected card its tab stop, so that Tab enters the
/// list before anything is selected.
fn first_card_takes_tab(
    slots: Query<&ChildOf, With<CardSlot>>,
    children: Query<&Children>,
    mut cards: Query<(&mut TabIndex, Has<Selected>), With<ListCard>>,
) {
    let lists: EntityHashSet = slots.iter().map(ChildOf::parent).collect();
    for list in lists {
        let order = cards_of(list, &children);
        if order
            .iter()
            .any(|&card| cards.get(card).is_ok_and(|(_, selected)| selected))
        {
            continue;
        }
        if let Some(Ok((mut tab_index, _))) = order.first().map(|&card| cards.get_mut(card)) {
            if tab_index.0 != 0 {
                tab_index.0 = 0;
            }
        }
    }
}

/// Lightens the card under the cursor, and gives the selected card an accent border in place of
/// its bevel.
fn style_cards(
    mut cards: Query<
        (
            &Hovered,
            Has<Selected>,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        With<ListCard>,
    >,
) {
    for (hovered, selected, mut background, mut border) in &mut cards {
        let surface = if hovered.get() {
            theme::raise_hover()
        } else {
            theme::raise()
        };
        background.set_if_neq(BackgroundColor(surface));
        let edge = if selected {
            BorderColor::all(theme::accent())
        } else {
            raised_bevel()
        };
        border.set_if_neq(edge);
    }
}

/// Hides the scrollbar of a list whose items all fit, and shows it again once they overflow. The
/// well then takes its room: it only grows while nothing overflows, so this never flickers.
pub(crate) fn hide_idle_scrollbars(
    mut bars: Query<(&Scrollbar, &mut Node)>,
    areas: Query<&ComputedNode>,
) {
    for (bar, mut node) in &mut bars {
        // a list not laid out yet keeps its scrollbar: a list that overflows shows it at once
        let Some(area) = areas
            .get(bar.target)
            .ok()
            .filter(|area| area.size().y > 0.0)
        else {
            continue;
        };
        // as the scrollbar widget measures it, with half a pixel for the rounding
        let visible = area.size().y - area.scrollbar_size.y;
        let display = if area.content_size().y > visible + 0.5 {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

/// Lightens the thumb of a scrollbar while it is under the cursor or dragged.
fn style_thumb(
    mut thumbs: Query<(&Hovered, &ScrollbarDragState, &mut BackgroundColor), With<ScrollbarThumb>>,
) {
    for (hovered, drag, mut background) in &mut thumbs {
        let fill = if hovered.get() || drag.dragging {
            theme::muted()
        } else {
            theme::bevel_hi()
        };
        background.set_if_neq(BackgroundColor(fill));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_is_a_list_item_with_its_label() {
        let mut world = World::new();
        let list = world.spawn_empty().id();
        let card = spawn_list_card(&mut world.commands(), list, "Probe");
        world.flush();
        // in a slot, the room of its ring, which is the item of the list
        let slot = world.get::<ChildOf>(card).unwrap().parent();
        assert!(world.get::<CardSlot>(slot).is_some());
        assert_eq!(world.get::<ChildOf>(slot).unwrap().parent(), list);
        let node = world.get::<AccessibilityNode>(card).unwrap();
        assert_eq!(node.role(), Role::ListItem);
        assert_eq!(node.label(), Some("Probe"));
        assert_eq!(world.get::<TabIndex>(card), Some(&TabIndex(-1)));
    }
}
