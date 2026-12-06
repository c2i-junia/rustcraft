//! The accessory the local player wears in its active slot (`accessories::ACTIVE_SLOT`): a slot
//! beside the right end of the hotbar with its icon and the key that uses it
//! (`GameAction::UseAccessory`), as on the slot of the inventory. A rune at rest darkens the
//! whole square of the slot from the bottom up, by the part of its rest left (`Ether::cooldown`),
//! under an edge in the accent colour: black over the dark slot alone hardly shows, the edge reads
//! at a glance where the rest is. Shown while one is worn and the inventory is closed.

use bevy::prelude::*;
use bevy::ui::prelude::AccessibleLabel;
use shared::players::ether::Rune;
use shared::players::Player;
use shared::world::ItemId;

use crate::i18n::{tr, trf};
use crate::player::CurrentPlayerMarker;
use crate::state::KeyMap;
use crate::ui::assets::load_font;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::inventory::{item_name, key_badge, use_accessory_key, UseAccessoryKey};
use crate::ui::hud::InventoryRoot;
use crate::ui::theme;
use crate::ui::widgets::slot::{slot_node, ICON_SIZE};
use crate::world::MaterialResource;

/// How dark the shade of a rune at rest is: the icon shows through it, clearly darker.
const REST_SHADE: f32 = 0.7;
/// The height of the edge in the accent colour at the top of the shade.
const REST_EDGE: f32 = 2.0;

/// The slot, beside the hotbar.
#[derive(Component)]
pub struct ActiveAccessorySlot;

/// The icon of the accessory in the slot.
#[derive(Component)]
pub struct ActiveAccessoryIcon;

/// The shade over the slot of a rune at rest, as high as the part of its rest left, under its
/// edge; none for a rune ready.
#[derive(Component)]
pub struct ActiveAccessoryRest;

/// What the slot shows of `player`: the accessory worn in its active slot, if any, and the part
/// of its rest a rune has left, from 1 just cast to 0 ready (0 for a grapple).
pub fn shown(player: &Player) -> Option<(ItemId, f32)> {
    let worn = player.inventory.active()?;
    let rest = Rune::of(worn).map_or(0.0, |rune| {
        player.footwork.ether.cooldown(rune) as f32 / rune.cooldown_ms() as f32
    });
    Some((worn, rest.clamp(0.0, 1.0)))
}

/// The slot as the accessibility tree and the tests read it: the accessory, its key, and the
/// seconds of rest left, if any.
pub fn active_label(item: ItemId, key: &str, rest_ms: u32) -> String {
    let item = item_name(item);
    if rest_ms == 0 {
        trf(
            "hud.active_accessory.label",
            &[("item", &item), ("key", &key)],
        )
    } else {
        let seconds = format!("{:.1}", rest_ms as f32 / 1000.0);
        trf(
            "hud.active_accessory.resting",
            &[("item", &item), ("key", &key), ("seconds", &seconds)],
        )
    }
}

/// Spawns the slot at the right of the hotbar, hidden until an accessory is worn.
pub fn spawn_active_accessory(
    mut commands: Commands,
    hotbar: Query<Entity, With<Hotbar>>,
    materials: Res<MaterialResource>,
    asset_server: Res<AssetServer>,
) {
    let (Ok(hotbar), Some(atlas)) = (hotbar.single(), materials.items.as_ref()) else {
        return;
    };
    let font = load_font(&asset_server);
    commands.spawn((
        ActiveAccessorySlot,
        Name::new(tr("hud.active_accessory")),
        AccessibleLabel::new(""),
        Node {
            position_type: PositionType::Absolute,
            left: percent(100.),
            bottom: px(0.),
            margin: UiRect::left(px(theme::space_m())),
            ..slot_node()
        },
        BackgroundColor(theme::slot()),
        BorderColor {
            top: theme::bevel_lo(),
            left: theme::bevel_lo(),
            bottom: theme::bevel_hi(),
            right: theme::bevel_hi(),
        },
        Visibility::Hidden,
        Pickable::IGNORE,
        ChildOf(hotbar),
        children![
            (
                ActiveAccessoryIcon,
                ImageNode::from_atlas_image(
                    atlas.texture.clone(),
                    atlas.sprite("Dirt").unwrap_or_default()
                ),
                Node {
                    width: px(ICON_SIZE),
                    height: px(ICON_SIZE),
                    ..default()
                },
                Pickable::IGNORE,
            ),
            (
                ActiveAccessoryRest,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0.),
                    bottom: px(0.),
                    width: percent(100.),
                    height: px(0.),
                    border: UiRect::top(px(REST_EDGE)),
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(Color::BLACK.with_alpha(REST_SHADE)),
                BorderColor::all(theme::accent()),
                Pickable::IGNORE,
            ),
            key_badge(&font),
        ],
    ));
}

/// Shows the accessory the local player wears in its active slot, its key and the rest of a
/// rune, the inventory closed. Writes nothing while none of them changes.
#[allow(clippy::too_many_arguments)]
pub fn update_active_accessory(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    materials: Res<MaterialResource>,
    key_map: Option<Res<KeyMap>>,
    inventory: Query<&Visibility, (With<InventoryRoot>, Without<ActiveAccessorySlot>)>,
    mut slot: Query<(Entity, &mut Visibility), With<ActiveAccessorySlot>>,
    mut icon: Query<&mut ImageNode, With<ActiveAccessoryIcon>>,
    mut rest: Query<&mut Node, With<ActiveAccessoryRest>>,
    mut badge: Query<&mut Text, With<UseAccessoryKey>>,
    mut seen: Local<Option<(Entity, Option<ItemId>, u32, String)>>,
    mut commands: Commands,
) {
    let (Ok(player), Ok((entity, mut visibility))) = (player.single(), slot.single_mut()) else {
        return;
    };
    let inventory_open = inventory
        .single()
        .is_ok_and(|inventory| *inventory == Visibility::Visible);
    let worn = shown(player).filter(|_| !inventory_open && !player.is_dead());
    let key = use_accessory_key(key_map.as_deref());
    let rest_ms = worn
        .and_then(|(item, _)| Rune::of(item))
        .map_or(0, |rune| player.footwork.ether.cooldown(rune));
    // The slot of another session, or of a HUD spawned again, starts afresh
    let state = (entity, worn.map(|(item, _)| item), rest_ms, key.clone());
    if seen.as_ref() == Some(&state) {
        return;
    }
    *seen = Some(state);
    visibility.set_if_neq(if worn.is_some() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let Some((item, part)) = worn else {
        return;
    };
    if let (Ok(mut image), Some(atlas)) = (icon.single_mut(), materials.items.as_ref()) {
        let sprite = atlas.sprite(&format!("{item:?}"));
        if image.texture_atlas != sprite {
            image.texture_atlas = sprite;
        }
    }
    if let Ok(mut node) = rest.single_mut() {
        node.height = percent(100. * part);
        node.display = if part > 0.0 {
            Display::Flex
        } else {
            Display::None
        };
    }
    for mut text in &mut badge {
        if text.0 != key {
            text.0.clone_from(&key);
        }
    }
    commands
        .entity(entity)
        .insert(AccessibleLabel::new(active_label(item, &key, rest_ms)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::accessories::ACTIVE_SLOT;
    use shared::world::ItemStack;

    fn wearing(item: ItemId) -> Player {
        let mut player = Player::default();
        player.inventory.inner.insert(
            ACTIVE_SLOT,
            ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb: 1,
            },
        );
        player
    }

    #[test]
    fn the_slot_shows_the_active_accessory_and_the_rest_of_a_rune() {
        assert_eq!(shown(&Player::default()), None);
        assert_eq!(
            shown(&wearing(ItemId::ChainGrapple)),
            Some((ItemId::ChainGrapple, 0.0))
        );
        let mut caster = wearing(ItemId::RisingColumnRune);
        assert_eq!(shown(&caster), Some((ItemId::RisingColumnRune, 0.0)));
        let rune = Rune::RisingColumn;
        caster.footwork.ether.cooldown_ms[rune as usize] = rune.cooldown_ms() / 4;
        assert_eq!(shown(&caster), Some((ItemId::RisingColumnRune, 0.25)));
        // The rest of another rune is not this one's
        caster.footwork.ether.cooldown_ms = [0; 3];
        caster.footwork.ether.cooldown_ms[Rune::EtherStep as usize] = 1000;
        assert_eq!(shown(&caster), Some((ItemId::RisingColumnRune, 0.0)));
    }

    #[test]
    fn the_label_names_the_accessory_its_key_and_its_rest() {
        assert_eq!(
            active_label(ItemId::ChainGrapple, "V", 0),
            "Active accessory: Chain Grapple, key V"
        );
        assert_eq!(
            active_label(ItemId::EtherStepRune, "V", 800),
            "Active accessory: Rune of the Ether Step, key V, resting 0.8 s"
        );
    }
}
