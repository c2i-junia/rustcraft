//! What the clients draw for the mods (`scenery` of the mod API): floating labels, portal films,
//! the marks on the mobs and blocks a right click uses, and the players shut in ice. A mod's calls go through its outbox
//! (`Outgoing::Scenery`) to `Scenery`, which the server keeps for its world, sends whole to each
//! player who joins (`snapshot`) and sends again as it changes (`take_changes`). The entries of
//! a pack go away when its mod stops, is unloaded or is put in place again by a reload.

use std::collections::HashMap;
use std::hash::Hash;

use bevy::math::IVec3;
use bevy::prelude::*;
use shared::messages::{
    FilmStyle, InteractMark, PlayerId, PortalFilm, SceneryChange, SceneryLabel, FILM_MAX_SIDE,
    FROZEN_MAX_MS, LABEL_MAX_DISTANCE, LABEL_MAX_SIZE, LABEL_MIN_SIZE,
};
use shared::world::MobId;

use super::host::{cut, finite_or, in_world, lang_text, mob_id, point, Quota};
use super::runtime::rustcraft::modapi::scenery;
use super::runtime::rustcraft::modapi::types::{BlockPos, LangText, MobId as WitMobId};
use super::runtime::{HostState, Outgoing};

/// The longest id of a label or a film, in bytes.
pub const SCENERY_ID_BYTES: usize = 64;
/// The labels, the films and the marks (mobs and blocks together) of a pack, at most.
pub const LABELS_PER_PACK: usize = 256;
pub const FILMS_PER_PACK: usize = 64;
pub const MARKS_PER_PACK: usize = 1024;
/// The players a pack draws frozen, at most.
pub const FROZEN_PER_PACK: usize = 256;

impl scenery::Host for HostState {
    fn set_label(&mut self, id: String, label: Option<scenery::Label>) {
        if !self.spent.spend(Quota::Messages) {
            return;
        }
        let label = match label {
            Some(label) => {
                let Some(pos) = point(label.pos) else {
                    return;
                };
                Some(SceneryLabel {
                    pos,
                    text: lang_text(label.text),
                    color: label.color & 0xFF_FFFF,
                    size: finite_or(label.size, 1.0).clamp(LABEL_MIN_SIZE, LABEL_MAX_SIZE),
                    max_distance: finite_or(label.max_distance, 64.0)
                        .clamp(1.0, LABEL_MAX_DISTANCE),
                    subtitle: label.subtitle.map(lang_text),
                })
            }
            None => None,
        };
        let id = cut(id, SCENERY_ID_BYTES);
        self.push_scenery(SceneryChange::Label { id, label });
    }

    fn set_portal_film(&mut self, id: String, film: Option<scenery::PortalFilm>) {
        if !self.spent.spend(Quota::Messages) {
            return;
        }
        let film = match film {
            Some(film) => {
                let (Some(a), Some(b)) = (point(film.min), point(film.max)) else {
                    return;
                };
                let min = a.min(b);
                let max = b.max(a).min(min + Vec3::splat(FILM_MAX_SIDE));
                Some(PortalFilm {
                    min,
                    max,
                    color: film.color & 0xFF_FFFF,
                    style: film_style(film.style),
                })
            }
            None => None,
        };
        let id = cut(id, SCENERY_ID_BYTES);
        self.push_scenery(SceneryChange::Film { id, film });
    }

    fn set_mob_interactable(&mut self, mob: WitMobId, prompt: Option<LangText>, color: u32) {
        if self.spent.spend(Quota::Messages) {
            let mark = prompt.map(|prompt| mark(prompt, color));
            let mob = mob_id(mob);
            self.push_scenery(SceneryChange::MobMark { mob, mark });
        }
    }

    fn set_block_interactable(&mut self, pos: BlockPos, prompt: Option<LangText>, color: u32) {
        if !self.spent.spend(Quota::Messages) {
            return;
        }
        if let Some(pos) = in_world(pos) {
            let mark = prompt.map(|prompt| mark(prompt, color));
            self.push_scenery(SceneryChange::BlockMark { pos, mark });
        }
    }

    fn set_player_frozen(&mut self, player: PlayerId, ms: Option<u32>) {
        if self.spent.spend(Quota::Messages) {
            let ms = ms.map(|ms| ms.min(FROZEN_MAX_MS));
            self.push_scenery(SceneryChange::Frozen { player, ms });
        }
    }
}

impl HostState {
    fn push_scenery(&mut self, change: SceneryChange) {
        let pack = self.pack.clone();
        self.outbox.push(Outgoing::Scenery { pack, change });
    }
}

fn mark(prompt: LangText, color: u32) -> InteractMark {
    InteractMark {
        prompt: lang_text(prompt),
        color: color & 0xFF_FFFF,
    }
}

fn film_style(style: scenery::FilmStyle) -> FilmStyle {
    use scenery::FilmStyle as Wit;
    match style {
        Wit::Ember => FilmStyle::Ember,
        Wit::Frost => FilmStyle::Frost,
        Wit::Aurora => FilmStyle::Aurora,
        Wit::Verdant => FilmStyle::Verdant,
        Wit::Prism => FilmStyle::Prism,
        Wit::Abyss => FilmStyle::Abyss,
        Wit::Storm => FilmStyle::Storm,
        Wit::Gold => FilmStyle::Gold,
    }
}

/// What the packs set, by pack, and the changes not sent yet.
#[derive(Default)]
pub struct Scenery {
    packs: HashMap<String, PackScenery>,
    /// The entries of the instances replaced by a reload, until `settle`.
    stale: HashMap<String, PackScenery>,
    changes: Vec<SceneryChange>,
}

/// The labels and the films of a pack by their ids, its marks, and the players it draws frozen
/// with how long.
#[derive(Default)]
struct PackScenery {
    labels: HashMap<String, SceneryLabel>,
    films: HashMap<String, PortalFilm>,
    mobs: HashMap<MobId, InteractMark>,
    blocks: HashMap<IVec3, InteractMark>,
    frozen: HashMap<PlayerId, u32>,
}

impl PackScenery {
    fn is_empty(&self) -> bool {
        self.labels.is_empty()
            && self.films.is_empty()
            && self.mobs.is_empty()
            && self.blocks.is_empty()
            && self.frozen.is_empty()
    }

    /// Its entries as changes that set them, their ids those of `pack`.
    fn sets<'a>(&'a self, pack: &'a str) -> impl Iterator<Item = SceneryChange> + 'a {
        let labels = self
            .labels
            .iter()
            .map(move |(id, label)| SceneryChange::Label {
                id: full_id(pack, id),
                label: Some(label.clone()),
            });
        let films = self
            .films
            .iter()
            .map(move |(id, film)| SceneryChange::Film {
                id: full_id(pack, id),
                film: Some(film.clone()),
            });
        let mobs = self.mobs.iter().map(|(&mob, mark)| SceneryChange::MobMark {
            mob,
            mark: Some(mark.clone()),
        });
        let blocks = self
            .blocks
            .iter()
            .map(|(&pos, mark)| SceneryChange::BlockMark {
                pos,
                mark: Some(mark.clone()),
            });
        let frozen = self
            .frozen
            .iter()
            .map(|(&player, &ms)| SceneryChange::Frozen {
                player,
                ms: Some(ms),
            });
        labels.chain(films).chain(mobs).chain(blocks).chain(frozen)
    }

    /// Its entries as changes that take them away, their ids those of `pack`.
    fn removals<'a>(&'a self, pack: &'a str) -> impl Iterator<Item = SceneryChange> + 'a {
        let labels = self.labels.keys().map(move |id| SceneryChange::Label {
            id: full_id(pack, id),
            label: None,
        });
        let films = self.films.keys().map(move |id| SceneryChange::Film {
            id: full_id(pack, id),
            film: None,
        });
        let mobs = self
            .mobs
            .keys()
            .map(|&mob| SceneryChange::MobMark { mob, mark: None });
        let blocks = self
            .blocks
            .keys()
            .map(|&pos| SceneryChange::BlockMark { pos, mark: None });
        let frozen = self
            .frozen
            .keys()
            .map(|&player| SceneryChange::Frozen { player, ms: None });
        labels.chain(films).chain(mobs).chain(blocks).chain(frozen)
    }
}

/// Whether a change is sent: one that `changed` the entries, but for an entry an instance
/// replaced by a reload had (`was`), which is sent only when it differs from `now`.
fn sent<V: PartialEq>(changed: bool, was: Option<V>, now: &Option<V>) -> bool {
    match was {
        Some(was) => Some(&was) != now.as_ref(),
        None => changed,
    }
}

/// The id the clients know a label or a film of `pack` by: `<pack>/<id>`.
fn full_id(pack: &str, id: &str) -> String {
    format!("{pack}/{id}")
}

/// Sets `key` of `map` to `value`, or takes it away with none, unless a new key would go past
/// `max` entries: whether it changed.
fn set<K: Hash + Eq, V: PartialEq>(
    map: &mut HashMap<K, V>,
    key: K,
    value: Option<V>,
    max: usize,
) -> bool {
    match value {
        Some(value) => {
            match map.get(&key) {
                Some(old) if *old == value => return false,
                None if map.len() >= max => return false,
                _ => {}
            }
            map.insert(key, value);
            true
        }
        None => map.remove(&key).is_some(),
    }
}

impl Scenery {
    /// Applies `change`, which the mod of `pack` asked for, its id the mod's: kept as a change
    /// to send when it changed something. A new entry past the bounds of a pack is dropped.
    pub fn apply(&mut self, pack: &str, change: SceneryChange) {
        let entries = self.packs.entry(pack.to_string()).or_default();
        // what the instance it replaced had the same is not sent again
        let mut stale = self.stale.get_mut(pack);
        let marks = entries.mobs.len() + entries.blocks.len();
        let (changed, change) = match change {
            SceneryChange::Label { id, label } => {
                let was = stale.as_mut().and_then(|stale| stale.labels.remove(&id));
                let changed = set(
                    &mut entries.labels,
                    id.clone(),
                    label.clone(),
                    LABELS_PER_PACK,
                );
                let change = SceneryChange::Label {
                    id: full_id(pack, &id),
                    label: label.clone(),
                };
                (sent(changed, was, &label), change)
            }
            SceneryChange::Film { id, film } => {
                let was = stale.as_mut().and_then(|stale| stale.films.remove(&id));
                let changed = set(&mut entries.films, id.clone(), film.clone(), FILMS_PER_PACK);
                let change = SceneryChange::Film {
                    id: full_id(pack, &id),
                    film: film.clone(),
                };
                (sent(changed, was, &film), change)
            }
            SceneryChange::MobMark { mob, mark } => {
                let was = stale.as_mut().and_then(|stale| stale.mobs.remove(&mob));
                let room = MARKS_PER_PACK - marks + entries.mobs.len();
                let changed = set(&mut entries.mobs, mob, mark.clone(), room);
                (
                    sent(changed, was, &mark),
                    SceneryChange::MobMark { mob, mark },
                )
            }
            SceneryChange::BlockMark { pos, mark } => {
                let was = stale.as_mut().and_then(|stale| stale.blocks.remove(&pos));
                let room = MARKS_PER_PACK - marks + entries.blocks.len();
                let changed = set(&mut entries.blocks, pos, mark.clone(), room);
                (
                    sent(changed, was, &mark),
                    SceneryChange::BlockMark { pos, mark },
                )
            }
            SceneryChange::Frozen { player, ms } => {
                let was = stale
                    .as_mut()
                    .and_then(|stale| stale.frozen.remove(&player));
                let changed = set(&mut entries.frozen, player, ms, FROZEN_PER_PACK);
                (
                    sent(changed, was, &ms),
                    SceneryChange::Frozen { player, ms },
                )
            }
        };
        if changed {
            self.changes.push(change);
        } else if entries.is_empty() {
            self.packs.remove(pack);
        }
    }

    /// Sets aside the entries of `pack`, as another instance of its mod takes its place: those
    /// it sets again as they were are not sent again, and the others go at the next `settle`.
    pub fn replace_pack(&mut self, pack: &str) {
        if let Some(entries) = self.packs.remove(pack) {
            let stale = self.stale.entry(pack.to_string()).or_default();
            stale.labels.extend(entries.labels);
            stale.films.extend(entries.films);
            stale.mobs.extend(entries.mobs);
            stale.blocks.extend(entries.blocks);
            stale.frozen.extend(entries.frozen);
        }
    }

    /// Takes away the entries set aside that the new instances did not set again.
    pub fn settle(&mut self) {
        for (pack, entries) in std::mem::take(&mut self.stale) {
            self.changes.extend(entries.removals(&pack));
        }
    }

    /// Takes away every entry of `pack`, as its mod stopped or another instance takes its place.
    pub fn clear_pack(&mut self, pack: &str) {
        if let Some(entries) = self.packs.remove(pack) {
            self.changes.extend(entries.removals(pack));
        }
    }

    /// Takes away the entries of the packs `live` does not name.
    pub fn keep_packs(&mut self, live: &[&str]) {
        let gone: Vec<String> = self
            .packs
            .keys()
            .filter(|pack| !live.contains(&pack.as_str()))
            .cloned()
            .collect();
        for pack in gone {
            self.clear_pack(&pack);
        }
    }

    /// Takes away the marks of the mobs `alive` says are gone.
    pub fn forget_mobs(&mut self, alive: impl Fn(MobId) -> bool) {
        for entries in self.packs.values_mut() {
            entries.mobs.retain(|&mob, _| {
                let kept = alive(mob);
                if !kept {
                    self.changes
                        .push(SceneryChange::MobMark { mob, mark: None });
                }
                kept
            });
        }
    }

    /// Everything the packs set, as changes that set it: what a player who joins is sent.
    pub fn snapshot(&self) -> Vec<SceneryChange> {
        let mut packs: Vec<&String> = self.packs.keys().collect();
        packs.sort();
        packs
            .into_iter()
            .flat_map(|pack| self.packs[pack].sets(pack))
            .collect()
    }

    /// The changes made since the last call, to send to every player.
    pub fn take_changes(&mut self) -> Vec<SceneryChange> {
        std::mem::take(&mut self.changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::messages::LangText as Text;

    fn label(text: &str) -> SceneryLabel {
        SceneryLabel {
            pos: Vec3::new(0.0, 80.0, 0.0),
            text: Text {
                key: text.to_string(),
                args: Vec::new(),
            },
            color: 0xFFC14D,
            size: 2.5,
            max_distance: 128.0,
            subtitle: None,
        }
    }

    fn set_label(scenery: &mut Scenery, pack: &str, id: &str, label: Option<SceneryLabel>) {
        let id = id.to_string();
        scenery.apply(pack, SceneryChange::Label { id, label });
    }

    #[test]
    fn a_label_is_sent_once_and_named_after_its_pack() {
        let mut scenery = Scenery::default();
        set_label(&mut scenery, "lobby", "replica", Some(label("Replica")));
        set_label(&mut scenery, "lobby", "replica", Some(label("Replica")));
        let changes = scenery.take_changes();
        assert_eq!(changes.len(), 1, "the same label is not sent again");
        assert!(
            matches!(&changes[0], SceneryChange::Label { id, label: Some(_) } if id == "lobby/replica")
        );
        assert_eq!(scenery.snapshot(), changes);
    }

    #[test]
    fn a_pack_that_stops_takes_its_entries_away() {
        let mut scenery = Scenery::default();
        set_label(&mut scenery, "lobby", "a", Some(label("A")));
        set_label(&mut scenery, "other", "b", Some(label("B")));
        let mark = InteractMark {
            prompt: Text::default(),
            color: 0xFF6A1A,
        };
        scenery.apply(
            "lobby",
            SceneryChange::MobMark {
                mob: 7,
                mark: Some(mark),
            },
        );
        scenery.take_changes();
        scenery.keep_packs(&["other"]);
        let changes = scenery.take_changes();
        assert_eq!(changes.len(), 2);
        assert!(changes.contains(&SceneryChange::Label {
            id: "lobby/a".to_string(),
            label: None
        }));
        assert!(changes.contains(&SceneryChange::MobMark { mob: 7, mark: None }));
        assert_eq!(
            scenery.snapshot().len(),
            1,
            "the other pack keeps its label"
        );
    }

    #[test]
    fn a_reloaded_pack_sends_only_what_it_did_not_set_again() {
        let mut scenery = Scenery::default();
        set_label(&mut scenery, "lobby", "kept", Some(label("Kept")));
        set_label(&mut scenery, "lobby", "changed", Some(label("Old")));
        set_label(&mut scenery, "lobby", "dropped", Some(label("Dropped")));
        scenery.take_changes();
        scenery.replace_pack("lobby");
        set_label(&mut scenery, "lobby", "kept", Some(label("Kept")));
        set_label(&mut scenery, "lobby", "changed", Some(label("New")));
        scenery.settle();
        let changes = scenery.take_changes();
        assert_eq!(changes.len(), 2, "{changes:?}");
        assert!(
            matches!(&changes[0], SceneryChange::Label { id, label: Some(l) } if id == "lobby/changed" && l.text.key == "New")
        );
        assert_eq!(
            changes[1],
            SceneryChange::Label {
                id: "lobby/dropped".to_string(),
                label: None
            }
        );
        assert_eq!(scenery.snapshot().len(), 2);
        // a label taken away is sent, whether the last instance had it or not
        scenery.replace_pack("lobby");
        set_label(&mut scenery, "lobby", "kept", None);
        set_label(&mut scenery, "lobby", "changed", Some(label("New")));
        set_label(&mut scenery, "lobby", "changed", None);
        scenery.settle();
        let changes = scenery.take_changes();
        assert_eq!(changes.len(), 2, "{changes:?}");
        assert!(changes
            .iter()
            .all(|change| matches!(change, SceneryChange::Label { label: None, .. })));
        assert!(scenery.snapshot().is_empty());
    }

    #[test]
    fn a_frozen_player_is_sent_kept_for_who_joins_and_shattered_with_its_pack() {
        let mut scenery = Scenery::default();
        let freeze = |player, ms| SceneryChange::Frozen { player, ms };
        scenery.apply("weightless", freeze(4, Some(3000)));
        scenery.apply("weightless", freeze(4, Some(3000)));
        assert_eq!(
            scenery.take_changes(),
            [freeze(4, Some(3000))],
            "frozen again as it is: nothing sent"
        );
        assert_eq!(scenery.snapshot(), [freeze(4, Some(3000))]);
        scenery.apply("weightless", freeze(4, None));
        assert_eq!(scenery.take_changes(), [freeze(4, None)]);
        assert!(scenery.snapshot().is_empty());
        scenery.apply("weightless", freeze(5, Some(3000)));
        scenery.take_changes();
        scenery.keep_packs(&[]);
        assert_eq!(scenery.take_changes(), [freeze(5, None)]);
    }

    #[test]
    fn the_labels_of_a_pack_are_bounded() {
        let mut scenery = Scenery::default();
        for at in 0..LABELS_PER_PACK + 10 {
            set_label(&mut scenery, "lobby", &at.to_string(), Some(label("x")));
        }
        assert_eq!(scenery.snapshot().len(), LABELS_PER_PACK);
        // one there may still change
        set_label(&mut scenery, "lobby", "0", Some(label("y")));
        assert!(scenery.take_changes().last().is_some_and(|change| matches!(
            change,
            SceneryChange::Label { label: Some(label), .. } if label.text.key == "y"
        )));
    }

    #[test]
    fn the_marks_of_gone_mobs_are_forgotten() {
        let mut scenery = Scenery::default();
        for mob in [1, 2] {
            let mark = InteractMark {
                prompt: Text::default(),
                color: 0,
            };
            scenery.apply(
                "lobby",
                SceneryChange::MobMark {
                    mob,
                    mark: Some(mark),
                },
            );
        }
        scenery.take_changes();
        scenery.forget_mobs(|mob| mob == 2);
        assert_eq!(
            scenery.take_changes(),
            vec![SceneryChange::MobMark { mob: 1, mark: None }]
        );
    }
}
