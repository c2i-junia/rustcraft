use super::{InventoryRoot, UIMode};
use crate::constants::MAX_HOTBAR_SLOTS;
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_pressed;
use crate::state::KeyMap;
use crate::ui::theme;
use crate::ui::widgets::scroll::scroll_steps;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use shared::players::Inventory;
use web_time::Duration;

/// How long the name of the selected item stays on screen.
pub const ITEM_NAME_DURATION: Duration = Duration::from_secs(2);

/// The height the name of the selected item takes above the hotbar, in logical px: its margin,
/// then a line of `theme::font_m()`.
pub fn item_name_band() -> f32 {
    theme::space_s() + theme::font_m() * 1.2
}

/// The keys that select a hotbar slot, and name it over a slot of the inventory: `Digit1` is
/// slot 0. Hard-wired, they are not part of the `KeyMap`.
pub const HOTBAR_KEYS: [KeyCode; 9] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

/// The hotbar slot of the first digit key pressed this frame.
pub fn hotbar_key_index(input: &ButtonInput<KeyCode>) -> Option<u32> {
    HOTBAR_KEYS
        .iter()
        .position(|key| input.just_pressed(*key))
        .map(|index| index as u32)
}

/// The keys of the offers or the cards of a screen of the mini-games (a shop, the Workshop): the
/// row of the digits, 1 to 9, then 0, - and =. Hard-wired as those of the hotbar, which they
/// replace while a screen shows.
pub const SCREEN_KEYS: [KeyCode; 12] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
    KeyCode::Digit0,
    KeyCode::Minus,
    KeyCode::Equal,
];

/// The rank on a screen of the first of `SCREEN_KEYS` pressed this frame.
pub fn screen_key_index(input: &ButtonInput<KeyCode>) -> Option<usize> {
    SCREEN_KEYS.iter().position(|key| input.just_pressed(*key))
}

/// How the key of the rank `index` on a screen is written on its card: `1` to `9`, `0`, then the
/// two signs as the player's layout prints them; nothing past `SCREEN_KEYS`.
pub fn screen_key_label(index: usize) -> String {
    match index {
        0..=8 => (index + 1).to_string(),
        9 => "0".to_string(),
        10 => crate::input::key_names::layout_name(KeyCode::Minus).unwrap_or("-".to_string()),
        11 => crate::input::key_names::layout_name(KeyCode::Equal).unwrap_or("=".to_string()),
        _ => String::new(),
    }
}

#[derive(Component)]
pub struct Hotbar {
    pub selected: u32,
}

/// The name of the selected item, shown over the hotbar for a moment when the selection changes.
#[derive(Component, Default)]
pub struct HotbarItemName {
    /// When the name hides again, on the game clock.
    pub hide_at: Option<Duration>,
    /// The selection seen on the last frame. It lives with the name, which is spawned with the
    /// hotbar in each world, so a new world never counts its first frame as a change.
    seen: Option<u32>,
}

/// The whole slots a scroll of `y` adds to the selection, going down the hotbar for a positive
/// result: scrolling up selects the slot before. `remainder` is that of `scroll_steps`.
fn slot_steps(remainder: &mut f32, unit: MouseScrollUnit, y: f32) -> i32 {
    -scroll_steps(remainder, unit, y)
}

/// Whether the spell wheel takes the number keys and the mouse wheel (`crate::spells`):
/// while the wheel is open or spent, or on the exact frame its key is pressed with a staff in
/// hand (hotbar systems run before `cast_with_ring`).
fn spell_wheel_holds(
    ring: Option<Res<crate::spells::Ring>>,
    keyboard: Option<&ButtonInput<KeyCode>>,
    key_map: Option<&KeyMap>,
) -> bool {
    ring.is_some_and(|ring| {
        ring.holds_hotbar()
            || (ring.staff_held()
                && keyboard
                    .zip(key_map)
                    .is_some_and(|(kb, km)| is_action_pressed(GameAction::SpellWheel, kb, km)))
    })
}

/// The number keys select a hotbar slot, during gameplay only, but while the spell wheel picks a
/// glyph with them, or the photo camera raised a film.
pub fn select_hotbar_slot_with_keys(
    keyboard_input: Res<ButtonInput<KeyCode>>,
    ui_mode: Res<UIMode>,
    mut hotbar: Query<&mut Hotbar>,
    ring: Option<Res<crate::spells::Ring>>,
    key_map: Option<Res<KeyMap>>,
    viewfinder: Option<Res<crate::photo::Viewfinder>>,
) {
    if *ui_mode != UIMode::Closed
        || spell_wheel_holds(ring, Some(&keyboard_input), key_map.as_deref())
        || viewfinder.is_some_and(|viewfinder| viewfinder.raised())
    {
        return;
    }
    let (Some(index), Ok(mut hotbar)) = (hotbar_key_index(&keyboard_input), hotbar.single_mut())
    else {
        return;
    };
    hotbar.selected = index;
}

/// The mouse wheel and the trackpad change the selected hotbar slot, during gameplay only, but
/// while the spell wheel turns with them, the photo camera raised zooms, or the Architect mode
/// draws, pushes or turns with them (`crate::world_edit`).
#[allow(clippy::too_many_arguments)]
pub fn select_hotbar_slot_with_wheel(
    mut scroll: MessageReader<MouseWheel>,
    ui_mode: Res<UIMode>,
    mut hotbar: Query<&mut Hotbar>,
    mut remainder: Local<f32>,
    ring: Option<Res<crate::spells::Ring>>,
    keyboard_input: Option<Res<ButtonInput<KeyCode>>>,
    key_map: Option<Res<KeyMap>>,
    viewfinder: Option<Res<crate::photo::Viewfinder>>,
    architect: Option<Res<crate::world_edit::Architect>>,
) {
    if *ui_mode != UIMode::Closed
        || spell_wheel_holds(ring, keyboard_input.as_deref(), key_map.as_deref())
        || viewfinder.is_some_and(|viewfinder| viewfinder.raised())
        || architect.is_some_and(|architect| architect.takes_the_wheel())
    {
        scroll.clear();
        *remainder = 0.;
        return;
    }
    let Ok(mut hotbar) = hotbar.single_mut() else {
        return;
    };
    let mut selected = hotbar.selected as i32;
    for event in scroll.read() {
        selected += slot_steps(&mut remainder, event.unit, event.y);
    }
    let selected = selected.rem_euclid(MAX_HOTBAR_SLOTS as i32) as u32;
    if hotbar.selected != selected {
        hotbar.selected = selected;
    }
}

/// Shows the name of the item of the slot just selected for `ITEM_NAME_DURATION`, and hides it
/// when the time is up. An empty slot, or the open inventory, shows nothing.
pub fn show_selected_item_name(
    time: Res<Time>,
    inventory: Res<Inventory>,
    hotbar: Query<&Hotbar>,
    inventory_root: Query<&Visibility, (With<InventoryRoot>, Without<HotbarItemName>)>,
    mut name: Query<(&mut HotbarItemName, &mut Text, &mut Visibility)>,
) {
    let (Ok(hotbar), Ok((mut name, mut text, mut visibility))) =
        (hotbar.single(), name.single_mut())
    else {
        return;
    };
    let now = time.elapsed();
    if name.hide_at.is_some_and(|hide_at| now >= hide_at) {
        name.hide_at = None;
        *visibility = Visibility::Hidden;
    }
    let is_open = matches!(inventory_root.single(), Ok(&Visibility::Visible));
    // The first frame only records the selection
    let changed = name.seen.is_some_and(|seen| seen != hotbar.selected);
    name.seen = Some(hotbar.selected);
    if is_open {
        name.hide_at = None;
        *visibility = Visibility::Hidden;
        return;
    }
    if !changed {
        return;
    }
    match inventory.inner.get(&hotbar.selected) {
        Some(stack) => {
            text.0 = super::inventory::stack_name(stack);
            name.hide_at = Some(now + ITEM_NAME_DURATION);
            *visibility = Visibility::Inherited;
        }
        _ => {
            name.hide_at = None;
            *visibility = Visibility::Hidden;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::hud::InventoryRoot;
    use crate::ui::widgets::scroll::SCROLL_PIXELS_PER_STEP;
    use shared::players::Inventory;
    use shared::world::{ItemId, ItemStack};
    use web_time::Duration;

    #[test]
    fn the_keys_of_a_screen_are_the_row_of_the_digits() {
        let labels: Vec<String> = (0..13).map(screen_key_label).collect();
        assert_eq!(
            labels,
            ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "=", ""]
        );
        let mut input = ButtonInput::<KeyCode>::default();
        input.press(KeyCode::Equal);
        assert_eq!(screen_key_index(&input), Some(11));
    }

    #[test]
    fn line_scrolling_moves_one_slot_per_line() {
        assert_eq!(slot_steps(&mut 0., MouseScrollUnit::Line, -1.), 1);
        assert_eq!(slot_steps(&mut 0., MouseScrollUnit::Line, 2.), -2);
    }

    #[test]
    fn pixel_scrolling_accumulates_into_steps() {
        let mut remainder = 0.;
        let steps: Vec<i32> = (0..4)
            .map(|_| slot_steps(&mut remainder, MouseScrollUnit::Pixel, -5.))
            .collect();
        assert_eq!(steps, [0, 0, 0, 1]);
        assert_eq!(slot_steps(&mut remainder, MouseScrollUnit::Pixel, -45.), 2);
        // 5 px are left over, still going the same way
        assert_eq!(remainder * SCROLL_PIXELS_PER_STEP, -5.);
    }

    #[test]
    fn reversing_the_wheel_drops_the_remainder() {
        let mut remainder = 0.;
        assert_eq!(slot_steps(&mut remainder, MouseScrollUnit::Pixel, -15.), 0);
        assert_eq!(slot_steps(&mut remainder, MouseScrollUnit::Pixel, 10.), 0);
        assert_eq!(remainder * SCROLL_PIXELS_PER_STEP, 10.);
        assert_eq!(slot_steps(&mut remainder, MouseScrollUnit::Pixel, 10.), -1);
    }

    fn planks_in_slot_2() -> Inventory {
        let mut inventory = Inventory::new();
        inventory.inner.insert(
            2,
            ItemStack {
                item_id: ItemId::OakPlanks,
                item_type: ItemId::OakPlanks.get_default_type(),
                nb: 4,
            },
        );
        inventory
    }

    /// A world with a hotbar and its item name, and an inventory panel in `panel`.
    fn name_world(panel: Visibility) -> (World, Entity, Entity) {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(planks_in_slot_2());
        let hotbar = world.spawn(Hotbar { selected: 0 }).id();
        world.spawn((InventoryRoot, panel));
        let name = world
            .spawn((HotbarItemName::default(), Text::new(""), Visibility::Hidden))
            .id();
        (world, hotbar, name)
    }

    fn shown(world: &World, name: Entity) -> (String, Visibility) {
        (
            world.get::<Text>(name).unwrap().0.clone(),
            *world.get::<Visibility>(name).unwrap(),
        )
    }

    #[test]
    fn the_item_name_shows_for_two_seconds_when_the_selection_changes() {
        let (mut world, hotbar, name) = name_world(Visibility::Hidden);
        // `Local` lives in the system state: one system instance, run several times
        let mut run = IntoSystem::into_system(show_selected_item_name);
        run.initialize(&mut world);
        let mut step = |world: &mut World| {
            run.run((), world).unwrap();
        };
        step(&mut world);
        assert_eq!(shown(&world, name).1, Visibility::Hidden);

        world.get_mut::<Hotbar>(hotbar).unwrap().selected = 2;
        step(&mut world);
        assert_eq!(
            shown(&world, name),
            ("Oak Planks".to_string(), Visibility::Inherited)
        );

        world
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(1900));
        step(&mut world);
        assert_eq!(shown(&world, name).1, Visibility::Inherited);

        world
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(200));
        step(&mut world);
        assert_eq!(shown(&world, name).1, Visibility::Hidden);
    }

    #[test]
    fn the_item_name_stays_hidden_on_an_empty_slot_or_with_the_inventory_open() {
        let (mut world, hotbar, name) = name_world(Visibility::Hidden);
        let mut run = IntoSystem::into_system(show_selected_item_name);
        run.initialize(&mut world);
        run.run((), &mut world).unwrap();
        // Slot 5 is empty
        world.get_mut::<Hotbar>(hotbar).unwrap().selected = 5;
        run.run((), &mut world).unwrap();
        assert_eq!(shown(&world, name).1, Visibility::Hidden);

        let (mut world, hotbar, name) = name_world(Visibility::Visible);
        let mut run = IntoSystem::into_system(show_selected_item_name);
        run.initialize(&mut world);
        run.run((), &mut world).unwrap();
        world.get_mut::<Hotbar>(hotbar).unwrap().selected = 2;
        run.run((), &mut world).unwrap();
        assert_eq!(shown(&world, name).1, Visibility::Hidden);
    }

    #[test]
    fn a_new_world_does_not_flash_the_name_on_its_first_frame() {
        let (mut world, hotbar, name) = name_world(Visibility::Hidden);
        let mut run = IntoSystem::into_system(show_selected_item_name);
        run.initialize(&mut world);
        run.run((), &mut world).unwrap();
        world.get_mut::<Hotbar>(hotbar).unwrap().selected = 2;
        run.run((), &mut world).unwrap();
        assert_eq!(shown(&world, name).1, Visibility::Inherited);

        // The next world: a new hotbar and name, the same system state
        world.despawn(hotbar);
        world.despawn(name);
        world.spawn(Hotbar { selected: 0 });
        let name = world
            .spawn((HotbarItemName::default(), Text::new(""), Visibility::Hidden))
            .id();
        run.run((), &mut world).unwrap();
        assert_eq!(shown(&world, name).1, Visibility::Hidden);
    }

    #[test]
    fn opening_the_inventory_hides_the_name() {
        let (mut world, hotbar, name) = name_world(Visibility::Hidden);
        let mut run = IntoSystem::into_system(show_selected_item_name);
        run.initialize(&mut world);
        run.run((), &mut world).unwrap();
        world.get_mut::<Hotbar>(hotbar).unwrap().selected = 2;
        run.run((), &mut world).unwrap();
        assert_eq!(shown(&world, name).1, Visibility::Inherited);

        let mut root = world.query_filtered::<&mut Visibility, With<InventoryRoot>>();
        *root.single_mut(&mut world).unwrap() = Visibility::Visible;
        run.run((), &mut world).unwrap();
        assert_eq!(shown(&world, name).1, Visibility::Hidden);
    }

    #[test]
    fn the_wheel_leaves_the_hotbar_selection_alone_while_a_dialog_is_open() {
        use bevy::ecs::system::RunSystemOnce;
        for (mode, selected) in [
            (UIMode::Opened, 0),
            (UIMode::Typing, 0),
            (UIMode::Closed, 1),
        ] {
            let mut world = World::new();
            world.init_resource::<Messages<MouseWheel>>();
            world.insert_resource(mode);
            let hotbar = world.spawn(Hotbar { selected: 0 }).id();
            world.write_message(MouseWheel {
                unit: MouseScrollUnit::Line,
                x: 0.,
                y: -1.,
                window: Entity::PLACEHOLDER,
                phase: bevy::input::touch::TouchPhase::Moved,
            });
            world
                .run_system_once(select_hotbar_slot_with_wheel)
                .unwrap();
            assert_eq!(world.get::<Hotbar>(hotbar).unwrap().selected, selected);
        }
    }

    #[test]
    fn the_spell_wheel_keeps_the_digits_and_the_mouse_wheel() {
        use bevy::ecs::system::RunSystemOnce;
        for open in [true, false] {
            let mut world = World::new();
            world.init_resource::<Messages<MouseWheel>>();
            world.insert_resource(UIMode::Closed);
            let mut ring = crate::spells::Ring::default();
            ring.wheel_open = open;
            world.insert_resource(ring);
            let mut keys = ButtonInput::<KeyCode>::default();
            keys.press(KeyCode::Digit3);
            world.insert_resource(keys);
            let hotbar = world.spawn(Hotbar { selected: 0 }).id();
            world.run_system_once(select_hotbar_slot_with_keys).unwrap();
            let by_key = world.get::<Hotbar>(hotbar).unwrap().selected;
            assert_eq!(by_key, if open { 0 } else { 2 });
            world.write_message(MouseWheel {
                unit: MouseScrollUnit::Line,
                x: 0.,
                y: -1.,
                window: Entity::PLACEHOLDER,
                phase: bevy::input::touch::TouchPhase::Moved,
            });
            world
                .run_system_once(select_hotbar_slot_with_wheel)
                .unwrap();
            let by_wheel = world.get::<Hotbar>(hotbar).unwrap().selected;
            assert_eq!(by_wheel, if open { 0 } else { 3 });
        }

        // Same-frame guard: R + Digit3 with a staff held yields before cast_with_ring opens the wheel.
        let mut world = World::new();
        world.init_resource::<Messages<MouseWheel>>();
        world.insert_resource(UIMode::Closed);
        world.insert_resource(crate::input::keyboard::default_bindings());
        let mut ring = crate::spells::Ring::default();
        ring.set_staff_held(true);
        world.insert_resource(ring);
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::KeyR);
        keys.press(KeyCode::Digit3);
        world.insert_resource(keys);
        let hotbar = world.spawn(Hotbar { selected: 0 }).id();
        world.run_system_once(select_hotbar_slot_with_keys).unwrap();
        assert_eq!(world.get::<Hotbar>(hotbar).unwrap().selected, 0);
    }
}
