//! What the catalog lists: its order, the search and the texts of the panel.

use bevy::prelude::Resource;
use shared::content::content;
use shared::world::{ItemCategory, ItemId};
use shared::ActiveFeatures;

use crate::i18n::{category_name, folded, language, tr, trf};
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

/// Whether the module or the pack `origin` is on in the world (`features`, all on outside one).
/// An empty origin, that of a placeholder, is.
pub fn origin_on(origin: &str, features: Option<&ActiveFeatures>) -> bool {
    origin.is_empty() || features.is_none_or(|features| features.is_enabled(origin))
}

/// Whether the module or the pack `item` comes from is on in the world.
pub fn item_on(item: ItemId, features: Option<&ActiveFeatures>) -> bool {
    origin_on(content().item_origin(item), features)
}

/// Whether `item` comes from the module or the pack `pack`, `None` being All Packs.
pub fn in_pack(pack: Option<&str>, item: ItemId) -> bool {
    pack.is_none_or(|pack| content().item_origin(item) == pack)
}

/// The modules and the packs the items of `items` come from that are on in the world, in the
/// order of the manifests: what the pack chip goes through after All Packs.
pub fn pack_choices(items: &[ItemId], features: Option<&ActiveFeatures>) -> Vec<String> {
    let content = content();
    let origins: Vec<&str> = items
        .iter()
        .map(|&item| content.item_origin(item))
        .filter(|origin| !origin.is_empty() && origin_on(origin, features))
        .collect();
    let mut choices: Vec<String> = Vec::new();
    let known = content.pack_manifests().iter().flat_map(|manifest| {
        std::iter::once(manifest.id.as_str())
            .chain(manifest.modules.iter().map(|module| module.id.as_str()))
    });
    // those the manifests know first, in their order, then any other
    for origin in known.chain(origins.iter().copied()) {
        if origins.contains(&origin) && !choices.iter().any(|choice| choice == origin) {
            choices.push(origin.to_string());
        }
    }
    choices
}

/// The choice of the pack chip after `pack` among `choices`: All Packs after the last one, or
/// after a choice no longer there.
pub fn next_pack(pack: Option<&str>, choices: &[String]) -> Option<String> {
    let next = match pack {
        None => 0,
        Some(pack) => choices.iter().position(|choice| choice == pack)? + 1,
    };
    choices.get(next).cloned()
}

/// The name of the module or the pack `origin` in the language of the game, as its manifest
/// names it; its id when no manifest does.
pub fn origin_name(origin: &str) -> String {
    let lang = language().code();
    content()
        .pack_manifests()
        .iter()
        .find_map(|manifest| {
            if manifest.id == origin {
                return Some(manifest.name.get(lang).to_string());
            }
            manifest
                .modules
                .iter()
                .find(|module| module.id == origin)
                .map(|module| module.name.get(lang).to_string())
        })
        .unwrap_or_else(|| origin.to_string())
}

/// What the pack chip says: All Packs, or the name of the module or the pack chosen.
pub fn pack_label(pack: Option<&str>) -> String {
    pack.map_or_else(|| tr("item_browser.pack_all").to_string(), origin_name)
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

    #[test]
    fn the_pack_chip_goes_through_the_packs_then_back_to_all() {
        let choices = vec!["rustcraft:core".to_string(), "abyss".to_string()];
        assert_eq!(next_pack(None, &choices).as_deref(), Some("rustcraft:core"));
        assert_eq!(
            next_pack(Some("rustcraft:core"), &choices).as_deref(),
            Some("abyss")
        );
        assert_eq!(next_pack(Some("abyss"), &choices), None);
        assert_eq!(next_pack(Some("gone"), &choices), None);
        assert_eq!(next_pack(None, &[]), None);
    }

    #[test]
    fn the_items_of_a_module_off_are_left_out() {
        let items = catalog();
        let all = ActiveFeatures::all_default();
        assert!(items.iter().all(|&item| item_on(item, None)));
        assert!(items.iter().all(|&item| item_on(item, Some(&all))));
        let choices = pack_choices(&items, Some(&all));
        assert!(choices.iter().any(|choice| choice == "rustcraft:core"));
        let core_only = ActiveFeatures {
            enabled_modules: ["rustcraft:core".to_string()].into(),
            enabled_packs: Vec::new(),
            ..ActiveFeatures::all_default()
        };
        assert_eq!(pack_choices(&items, Some(&core_only)), ["rustcraft:core"]);
        let magic = items
            .iter()
            .find(|&&item| content().item_origin(item) == "rustcraft:magic");
        if let Some(&magic) = magic {
            assert!(!item_on(magic, Some(&core_only)));
            assert!(in_pack(Some("rustcraft:magic"), magic));
            assert!(!in_pack(Some("rustcraft:core"), magic));
        }
    }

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
