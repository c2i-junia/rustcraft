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

    /// The bugs: an item listed twice or not at all, or an item of the game's files (a pack's,
    /// a spawn egg the files add) put at the end of the list instead of in its category.
    #[test]
    fn the_catalog_lists_every_item_once_by_category_the_files_items_among_them() {
        let items = catalog();
        let listed: Vec<ItemId> = ItemId::all().filter(|i| !i.is_placeholder()).collect();
        assert_eq!(items.len(), listed.len());
        let mut seen = std::collections::HashSet::new();
        for item in &items {
            assert!(seen.insert(*item), "{item:?} is listed twice");
        }
        for item in &listed {
            assert!(seen.contains(item), "{item:?} is not listed");
        }
        let rank = |item: &ItemId| {
            let category = ItemCategory::ALL
                .iter()
                .position(|&c| c == item.category())
                .unwrap();
            (category, item.index())
        };
        assert!(items.is_sorted_by_key(rank), "not by category, then number");
        // the content's files add items of their own: they are sorted as the engine's
        assert!(
            items.iter().any(|item| !ItemId::ENGINE.contains(item)),
            "no item of the files to sort among the engine's"
        );
    }

    #[test]
    fn the_catalog_of_the_pictures_is_a_fixed_few_in_the_order_of_the_catalog() {
        let items = CatalogItems::for_pictures().0;
        assert!(!items.is_empty());
        let whole = catalog();
        let ranks: Vec<usize> = items
            .iter()
            .map(|item| whole.iter().position(|i| i == item).unwrap())
            .collect();
        // in the order of the catalog, none twice
        assert!(ranks.is_sorted(), "{items:?}");
        assert!(ranks.windows(2).all(|pair| pair[0] != pair[1]), "{items:?}");
        assert!(items.iter().all(|item| ItemId::ENGINE.contains(item)));
        // fixed: the content gaining an item does not change it
        assert!(items.len() < whole.len());
    }

    /// The bug: a search that keeps an item matching only one of its words, or that loses one
    /// for the case of the letters.
    #[test]
    fn each_word_of_the_search_must_match_the_name() {
        let names = |found: &[ItemId]| -> Vec<String> {
            found.iter().map(|&item| folded(&item_name(item))).collect()
        };
        let both = found("sp pl", None);
        assert!(both.contains(&ItemId::SprucePlanks));
        assert!(!both.contains(&ItemId::SpruceLog), "only \"sp\" matches it");
        assert!(!both.contains(&ItemId::OakPlanks), "only \"pl\" matches it");
        for name in names(&both) {
            assert!(name.contains("sp") && name.contains("pl"), "{name}");
        }
        // any case, and a word inside the name
        assert_eq!(found("PLANKS", None), found("planks", None));
        assert!(found("PLANKS", None).contains(&ItemId::OakPlanks));
        let ore = found("ore", None);
        assert!(ore.contains(&ItemId::CoalOre));
        assert!(names(&ore).iter().all(|name| name.contains("ore")));
        // nothing to match: everything
        assert_eq!(found("", None), catalog());
        assert_eq!(found("  ", None), catalog());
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
        assert_eq!(found("#", None), catalog());
        let coal_ores = found("#ores coal", None);
        assert!(coal_ores.contains(&ItemId::CoalOre));
        assert!(coal_ores.iter().all(|item| item.category() == Ores));
        assert!(found("#tools planks", None).is_empty());
    }

    #[test]
    fn a_category_keeps_only_its_items() {
        assert!(shown_in("", Some(Wood), ItemId::OakLog));
        assert!(!shown_in("", Some(Wood), ItemId::Dirt));
        assert!(shown_in("oak", None, ItemId::OakLeaves));
        assert!(!shown_in("oak", Some(Wood), ItemId::OakLeaves));
    }

    /// The bugs: a message that drops the search or the category, or that says nothing
    /// matches when nothing is craftable (and the other way round).
    #[test]
    fn the_texts_of_the_panel() {
        let label = count_label(12, 35);
        assert!(
            label.find("12").unwrap() < label.find("35").unwrap(),
            "{label}"
        );
        let anywhere = no_match_message("zzz", None, false);
        assert!(anywhere.contains("zzz"), "{anywhere}");
        let within = no_match_message("zzz", Some(Wood), false);
        assert!(within.contains("zzz") && within.contains(category_name(Wood)));
        assert_eq!(no_match_hint("zzz", false), tr(NO_MATCH_HINT));
        // Among the craftable items, a search still says what did not match
        assert_eq!(no_match_message("zzz", Some(Wood), true), within);
        assert_eq!(no_match_hint("zzz", true), tr(NO_MATCH_HINT));
        // an empty one says that nothing is craftable, in the category when there is one
        let none_craftable = no_match_message(" ", None, true);
        assert_ne!(none_craftable, no_match_message(" ", None, false));
        let tools = no_match_message("", Some(Tools), true);
        assert!(tools.contains(category_name(Tools)), "{tools}");
        assert_ne!(tools, none_craftable);
        assert_eq!(no_match_hint("", true), tr(NO_CRAFTABLE_HINT));
        assert_ne!(tr(NO_CRAFTABLE_HINT), tr(NO_MATCH_HINT));
        // the category, and that it is a tool
        assert_eq!(category_detail(ItemId::OakLog), category_name(Wood));
        let pickaxe = category_detail(ItemId::WoodenPickaxe);
        assert!(pickaxe.contains(category_name(Tools)) && pickaxe != category_name(Tools));
    }
}
