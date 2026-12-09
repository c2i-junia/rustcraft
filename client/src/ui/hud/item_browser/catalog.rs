//! What the catalog lists: its order, the search and the texts of the panel.

use bevy::prelude::Resource;
use shared::world::{ItemCategory, ItemId};

use crate::i18n::{category_name, folded, tr, trf};
use crate::ui::hud::item_name;

/// Under the message saying that nothing matches.
pub const NO_MATCH_HINT: &str = "browser.no_match_hint";

/// Every item of the content, by category in the order of `ItemCategory::ALL`, then by number.
pub fn catalog() -> Vec<ItemId> {
    ItemCategory::ALL
        .into_iter()
        .flat_map(|category| ItemId::all().filter(move |item| item.category() == category))
        // one that only holds the place of an item gone has nothing to show
        .filter(|item| !item.is_placeholder())
        .collect()
}

/// The items the catalog lists instead of the whole content's (`catalog`): for the goldens of the
/// inventory and of the item browser, which must not change each time the content gains an item
/// (its count, `632 / 632`, and its grid). The game never has it.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct CatalogItems(pub Vec<ItemId>);

// Only the goldens set it
#[cfg(test)]
impl CatalogItems {
    /// A fixed few items of the engine, of most categories, that the goldens' inventories hold or
    /// craft, in the order of the catalog: `24 / 24` and three rows of eight.
    pub fn for_pictures() -> Self {
        const ITEMS: [ItemId; 24] = [
            ItemId::Dirt,
            ItemId::Cobblestone,
            ItemId::Sand,
            ItemId::Glass,
            ItemId::OakLog,
            ItemId::OakPlanks,
            ItemId::CraftingTable,
            ItemId::Chest,
            ItemId::Furnace,
            ItemId::Torch,
            ItemId::Ladder,
            ItemId::Stick,
            ItemId::Coal,
            ItemId::Charcoal,
            ItemId::IronIngot,
            ItemId::Diamond,
            ItemId::WoodenPickaxe,
            ItemId::WoodenShovel,
            ItemId::StoneAxe,
            ItemId::IronSword,
            ItemId::Bow,
            ItemId::Arrow,
            ItemId::Bucket,
            ItemId::RyeBread,
        ];
        let mut items = ITEMS.to_vec();
        // as `catalog`: by category, then by number
        items.sort_by_key(|item| {
            let rank = ItemCategory::ALL.iter().position(|&c| c == item.category());
            (rank, item.index())
        });
        Self(items)
    }

    /// Every item of the content, as the game lists them: for the one golden of the whole
    /// content, rewritten when one decides to.
    pub fn whole_content() -> Self {
        Self(catalog())
    }
}

/// Whether `item` answers the search `query`, whose every word must match, whatever the case and
/// the accents, in the language of the game. A
/// word starting with `#` matches when the name of the item's category starts with the rest; any
/// other word matches when the name of the item holds it, which covers a word of the name starting
/// with it.
pub fn matches(query: &str, item: ItemId) -> bool {
    let name = folded(&item_name(item));
    let category = folded(category_name(item.category()));
    folded(query)
        .split_whitespace()
        .all(|word| match word.strip_prefix('#') {
            Some(prefix) => category.starts_with(prefix),
            None => name.contains(word),
        })
}

/// Whether the catalog shows `item` for the search `query` in `category`, `None` being All.
pub fn shown_in(query: &str, category: Option<ItemCategory>, item: ItemId) -> bool {
    category.is_none_or(|category| item.category() == category) && matches(query, item)
}

/// How many items the catalog shows, out of all of them.
pub fn count_label(shown: usize, total: usize) -> String {
    format!("{shown} / {total}")
}

/// Under the message saying that nothing is craftable now, with an empty search.
pub const NO_CRAFTABLE_HINT: &str = "browser.no_craftable_hint";

/// What the catalog says when nothing answers `query` in `category`, among the items craftable
/// now when `craftable`.
pub fn no_match_message(query: &str, category: Option<ItemCategory>, craftable: bool) -> String {
    let within = category.map_or(String::new(), |category| {
        trf("browser.within", &[("category", &category_name(category))])
    });
    if craftable && query.trim().is_empty() {
        trf("browser.no_craftable", &[("within", &within)])
    } else {
        trf(
            "browser.no_match",
            &[("query", &query), ("within", &within)],
        )
    }
}

/// Under `no_match_message`: how to see more.
pub fn no_match_hint(query: &str, craftable: bool) -> &'static str {
    if craftable && query.trim().is_empty() {
        tr(NO_CRAFTABLE_HINT)
    } else {
        tr(NO_MATCH_HINT)
    }
}

/// The second line of the tooltip of an item: its category, and whether it is a tool.
pub fn category_detail(item: ItemId) -> String {
    let category = category_name(item.category());
    if item.tool().is_some() {
        trf("browser.category_tool", &[("category", &category)])
    } else {
        category.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ItemCategory::*;

    /// The items of the catalog that `query` and `category` keep.
    fn found(query: &str, category: Option<ItemCategory>) -> Vec<ItemId> {
        catalog()
            .into_iter()
            .filter(|&item| shown_in(query, category, item))
            .collect()
    }

    #[test]
    fn the_catalog_lists_every_item_once_by_category() {
        let items = catalog();
        assert_eq!(items.len(), ItemId::all().count());
        for item in ItemId::ENGINE {
            assert_eq!(items.iter().filter(|&&i| i == item).count(), 1, "{item:?}");
        }
        let rank = |item: &ItemId| {
            ItemCategory::ALL
                .iter()
                .position(|&c| c == item.category())
                .unwrap()
        };
        assert!(items.is_sorted_by_key(rank));
        assert_eq!(items.first(), Some(&ItemId::Dirt));
        // the last of the eggs, one the game's files add
        let training_dummy = ItemId::from_name("training_dummy_spawn_egg").unwrap();
        assert_eq!(items.last(), Some(&training_dummy));
        // the engine's woods: the packs add their own (`abyss_leaning_log`)
        let engine_wood: Vec<ItemId> = found("", Some(Wood))
            .into_iter()
            .filter(|item| ItemId::ENGINE.contains(item))
            .collect();
        assert_eq!(
            engine_wood,
            [
                ItemId::OakLog,
                ItemId::OakPlanks,
                ItemId::SpruceLog,
                ItemId::SprucePlanks,
                ItemId::JungleLog,
                ItemId::JunglePlanks,
                ItemId::WillowLog,
                ItemId::WillowPlanks,
                ItemId::AcaciaLog,
                ItemId::AcaciaPlanks
            ]
        );
    }

    #[test]
    fn the_catalog_of_the_pictures_is_a_fixed_few_in_the_order_of_the_catalog() {
        let items = CatalogItems::for_pictures().0;
        assert_eq!(items.len(), 24);
        let whole = catalog();
        let ranks: Vec<usize> = items
            .iter()
            .map(|item| whole.iter().position(|i| i == item).unwrap())
            .collect();
        assert!(ranks.is_sorted(), "{items:?}");
        assert!(items.iter().all(|item| ItemId::ENGINE.contains(item)));
    }

    #[test]
    fn each_word_of_the_search_must_match_the_name() {
        assert_eq!(
            found("sp pl", None),
            [
                ItemId::SprucePlanks,
                ItemId::SpruceSapling,
                ItemId::SplashPoisonPotion,
                ItemId::SplashSlownessPotion,
                ItemId::SplashWeaknessPotion,
                ItemId::StumplingSpawnEgg
            ]
        );
        assert_eq!(
            found("oak", None),
            [
                ItemId::OakSlab,
                ItemId::OakStairs,
                ItemId::Door,
                ItemId::OakTrapdoor,
                ItemId::OakFenceGate,
                ItemId::OakTable,
                ItemId::OakChair,
                ItemId::OakLog,
                ItemId::OakPlanks,
                ItemId::OakLeaves,
                ItemId::OakSapling
            ]
        );
        // the engine's planks: the packs add their own (`abyss_leaning_planks`)
        let engine_planks: Vec<ItemId> = found("PLANKS", None)
            .into_iter()
            .filter(|item| ItemId::ENGINE.contains(item))
            .collect();
        assert_eq!(
            engine_planks,
            [
                ItemId::OakPlanks,
                ItemId::SprucePlanks,
                ItemId::JunglePlanks,
                ItemId::WillowPlanks,
                ItemId::AcaciaPlanks
            ]
        );
        assert_eq!(
            found("ore", None),
            [
                ItemId::CoalOre,
                ItemId::IronOre,
                ItemId::GoldOre,
                ItemId::DiamondOre,
                ItemId::CopperOre,
                ItemId::TinOre,
                ItemId::from_name("gloomborer_spawn_egg").unwrap()
            ]
        );
        assert_eq!(found("", None).len(), ItemId::all().count());
        assert_eq!(found("  ", None).len(), ItemId::all().count());
        assert!(found("zzz", None).is_empty());
    }

    #[test]
    fn a_hash_word_matches_the_category() {
        // every tool, and only the tools: no count of them, which each new tool would change
        let tools = found("#tools", None);
        assert!(!tools.is_empty());
        assert!(tools.iter().all(|item| item.category() == Tools));
        assert_eq!(tools, found("", Some(Tools)));
        assert_eq!(found("#wo", None), found("", Some(Wood)));
        assert_eq!(found("#", None).len(), ItemId::all().count());
        assert_eq!(found("#ores coal", None), [ItemId::CoalOre]);
        assert!(found("#tools planks", None).is_empty());
    }

    #[test]
    fn a_category_keeps_only_its_items() {
        assert!(shown_in("", Some(Wood), ItemId::OakLog));
        assert!(!shown_in("", Some(Wood), ItemId::Dirt));
        assert!(shown_in("oak", None, ItemId::OakLeaves));
        assert!(!shown_in("oak", Some(Wood), ItemId::OakLeaves));
    }

    #[test]
    fn the_texts_of_the_panel() {
        assert_eq!(count_label(12, 35), "12 / 35");
        assert_eq!(
            no_match_message("zzz", None, false),
            "No item matches \"zzz\"."
        );
        assert_eq!(
            no_match_message("zzz", Some(Wood), false),
            "No item matches \"zzz\" in Wood."
        );
        assert_eq!(no_match_hint("zzz", false), "Esc clears the search.");
        // Among the craftable items, an empty search
        assert_eq!(
            no_match_message("zzz", Some(Wood), true),
            "No item matches \"zzz\" in Wood."
        );
        assert_eq!(no_match_message(" ", None, true), "No craftable item.");
        assert_eq!(
            no_match_message("", Some(Tools), true),
            "No craftable item in Tools."
        );
        assert_eq!(
            no_match_hint("", true),
            "Gather more, or turn Craftable off."
        );
        assert_eq!(no_match_hint("zzz", true), "Esc clears the search.");
        assert_eq!(category_detail(ItemId::OakLog), "Wood");
        assert_eq!(category_detail(ItemId::WoodenPickaxe), "Tools · Tool");
    }
}
