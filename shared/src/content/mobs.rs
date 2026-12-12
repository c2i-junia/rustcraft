//! The stats of the mobs, how they are drawn and heard, as the content files define them, one
//! entry by kind (`docs/rfcs/content-registry.md`, 2.4):
//!
//! ```ron
//! (
//!     mobs: {
//!         "sheep": (
//!             health: 8, size: (0.9, 1.25, 0.9), walk_speed: 1.0,
//!             eats: ["rye"],
//!             drops: [(item: "raw_mutton", count: Range(1, 2)), (item: "wool", when: NotSheared)],
//!             model: "models/animated/Sheep.glb", clips: [Eat, Idle, Walk], sounds: "sheep",
//!         ),
//!     },
//! )
//! ```
//!
//! A file gives each kind of `MobKind::ALL` its numbers, not its behaviour, and the files must
//! give every one. A name no engine kind has defines a kind of a pack (`MobKind::Pack`), which
//! a mod moves: it may also have a `body` and a `name` to show.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::files::{is_content_name, present, Kind, NameDef, Named, Names};
use super::{Content, ContentError, DisplayName, ItemProps};
use crate::utils::snake_case;
use crate::world::hostiles::{Hunt, Strike};
use crate::world::{ItemId, Loot, LootCount, LootWhen, MobKind, Shy};

/// What a mob looks like it does: a clip of the animations of its model. Append only: sent by
/// index with the content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MobClip {
    Idle,
    Walk,
    Run,
    Eat,
    /// A strike, played once.
    Attack,
    // The clips of the giants' poses (`crate::world::giants::GiantPose`)
    Roar,
    Stomp,
    Sweep,
    Throw,
    Fly,
    Breath,
    Land,
    Charge,
    Stunned,
    /// A giant falling dead, played once: it lies as it fell, on the last frame.
    Fall,
    Bite,
}

impl MobClip {
    /// Whether the clip plays once rather than over and over, then holds its last frame.
    pub fn plays_once(self) -> bool {
        matches!(
            self,
            MobClip::Attack
                | MobClip::Roar
                | MobClip::Stomp
                | MobClip::Sweep
                | MobClip::Throw
                | MobClip::Land
                | MobClip::Bite
                | MobClip::Fall
        )
    }
}

/// What a giant kind is beside its numbers as a mob (`MobProps::giant`): the size of its model
/// as built, which a giant of any size is drawn scaled from, and how far its walk takes it.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GiantProps {
    /// The size of its model as built, in blocks: a titan's or a behemoth's height, a wyrm's
    /// wingspan. A giant of `size` is drawn and its box made at `size / native`, and its health
    /// is that of its kind times that scale to the power 1.5.
    pub native: f32,
    /// How far one whole cycle of its walk clip carries it at its native size, in blocks: the
    /// clip is played at the speed that keeps its feet planted.
    pub stride: f32,
}

/// The numbers of a kind of mob, as its getters read them: see each getter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MobProps {
    /// `MobKind::health`.
    pub health: u32,
    /// `MobKind::size`: width, height and depth.
    pub size: [f32; 3],
    /// `MobKind::walk_speed`.
    pub walk_speed: f32,
    /// `MobKind::hunt`.
    pub hunt: Option<Hunt>,
    /// `MobKind::strike`.
    pub strike: Option<Strike>,
    /// `MobKind::shy`.
    pub shy: Option<Shy>,
    /// `MobKind::experience`.
    pub experience: u32,
    /// `MobKind::is_tameable`.
    pub tameable: bool,
    /// `MobKind::eats`.
    pub eats: Vec<ItemId>,
    /// `MobKind::loot`.
    pub drops: Vec<Loot>,
    /// The model it is drawn with, in the assets folder: `models/animated/Sheep.glb`.
    pub model: String,
    /// The clips of its model, in the order of its animations, which the exporter sorts by
    /// name: the index of each is that of its animation.
    pub clips: Vec<MobClip>,
    /// How far above the origin of its model the bottom of its box is, in metres: the model is
    /// drawn that much lower than its box.
    pub lift: f32,
    /// The folder of its sounds in `sounds/mob/`.
    pub sounds: String,
    /// `MobKind::flies`: a pack kind of `body: Flyer`, which has no gravity.
    pub flies: bool,
    /// `MobKind::is_flying_mount`: a flying pack kind of `mount: true`, which its owner rides
    /// once a mod tamed it.
    pub mount: bool,
    /// The name a pack kind is shown under, by language; its name when it has none.
    pub display: Option<DisplayName>,
    /// What a giant kind is (`MobKind::is_giant`); none for the other kinds.
    pub giant: Option<GiantProps>,
}

/// How a kind of a pack moves: on its feet, or flying, without gravity.
#[derive(Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Body {
    #[default]
    Walker,
    Flyer,
}

/// A kind of mob in a file. What it leaves out is none: no hunt, no strike, not shy, no
/// experience, not tameable, eats nothing, drops nothing, no lift.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct MobDef {
    pub health: u32,
    pub size: [f32; 3],
    pub walk_speed: f32,
    #[serde(default, deserialize_with = "present")]
    pub hunt: Option<Hunt>,
    #[serde(default, deserialize_with = "present")]
    pub strike: Option<Strike>,
    #[serde(default, deserialize_with = "present")]
    pub shy: Option<Shy>,
    #[serde(default)]
    pub experience: u32,
    #[serde(default)]
    pub tameable: bool,
    #[serde(default)]
    pub eats: Vec<String>,
    #[serde(default)]
    pub drops: Vec<LootDef>,
    pub model: String,
    pub clips: Vec<MobClip>,
    #[serde(default)]
    pub lift: f32,
    pub sounds: String,
    /// A pack kind's only: `Walker` by default.
    #[serde(default, deserialize_with = "present")]
    pub body: Option<Body>,
    /// A flying pack kind's only: tamed by a mod (`mobs::tame`), it is a flying mount, which
    /// its owner rides and a passenger behind it (`players::riding`).
    #[serde(default)]
    pub mount: bool,
    /// A pack kind's only: the name it is shown under, by language.
    #[serde(default, deserialize_with = "present")]
    pub name: Option<NameDef>,
    /// A giant kind's only, which must have it (`MobKind::is_giant`).
    #[serde(default, deserialize_with = "present")]
    pub giant: Option<GiantProps>,
}

impl Kind for MobDef {
    const KIND: &'static str = "mob";
}

/// A line of loot in a file: one `item` by default, always.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct LootDef {
    pub item: String,
    #[serde(default = "one")]
    pub count: LootCount,
    #[serde(default)]
    pub when: LootWhen,
}

fn one() -> LootCount {
    LootCount::Range(1, 1)
}

/// The name of `kind` in the files: `gust_owl` for `MobKind::GustOwl`, and for a pack kind the
/// name the content of the process gives it (`Content::mob_names`).
pub fn mob_name(kind: MobKind) -> String {
    match kind {
        MobKind::Pack(n) => super::content()
            .mob_names
            .get(kind.index())
            .cloned()
            .unwrap_or_else(|| format!("pack_mob_{n}")),
        engine => snake_case(&format!("{engine:?}")),
    }
}

/// The names of every kind, by `MobKind::index`, from the names of the `mobs` of the files,
/// each with the path of its file: the kinds of `MobKind::ALL`, then those of the packs,
/// numbered as in `previous`, the content they replace in a process, and the new ones after in
/// the order of their names. Before the items, whose spawn eggs name the kinds.
pub(super) fn number_kinds<'a>(
    defined: impl Iterator<Item = (&'a String, &'a Path)>,
    folder: &Path,
    previous: Option<&Content>,
) -> Result<Vec<String>, ContentError> {
    let fail = |file: &Path, reason: String| ContentError {
        file: file.to_path_buf(),
        reason,
    };
    let engine = MobKind::ALL.len();
    let mut kind_names: Vec<String> = MobKind::ALL.into_iter().map(mob_name).collect();
    if let Some(previous) = previous {
        kind_names.extend(previous.mob_names.iter().skip(engine).cloned());
    }
    let mut new: Vec<(&String, &Path)> = Vec::new();
    for (name, file) in defined {
        if !kind_names.contains(name) && !new.iter().any(|(other, _)| *other == name) {
            if !is_content_name(name) {
                return Err(fail(
                    file,
                    format!(
                        "mob \"{name}\": a name is words in lowercase joined by _, as gust_owl"
                    ),
                ));
            }
            new.push((name, file));
        }
    }
    new.sort();
    kind_names.extend(new.into_iter().map(|(name, _)| name.clone()));
    if kind_names.len() - engine > usize::from(u16::MAX) {
        return Err(fail(folder, "more than 65535 kinds of mobs".to_string()));
    }
    Ok(kind_names)
}

/// The kind numbered `index` by `number_kinds`.
pub(super) fn kind_at(index: usize) -> MobKind {
    MobKind::ALL
        .get(index)
        .copied()
        .unwrap_or_else(|| MobKind::Pack((index - MobKind::ALL.len()) as u16))
}

/// The props of every kind of `kind_names` (`number_kinds`), from the `mobs` of `files`, the
/// definitions of each file by its path, against the items of `names`, whose properties are
/// `items`. Every kind of `MobKind::ALL` must be defined, in one file; one of the packs that
/// `previous`, the content they replace in a process, has and the files no longer define keeps
/// its props.
pub(super) fn build(
    files: Vec<(&Path, Named<MobDef>)>,
    kind_names: Vec<String>,
    folder: &Path,
    names: &Names,
    items: &[ItemProps],
    previous: Option<&Content>,
) -> Result<(Vec<String>, Vec<MobProps>), ContentError> {
    let fail = |file: &Path, reason: String| ContentError {
        file: file.to_path_buf(),
        reason,
    };
    let engine = MobKind::ALL.len();

    let mut mobs: Vec<Option<(MobProps, &Path)>> = vec![None; kind_names.len()];
    for (file, defs) in files {
        for (name, def) in defs.0 {
            let in_mob = |reason: String| fail(file, format!("mob \"{name}\": {reason}"));
            let index = kind_names
                .iter()
                .position(|known| *known == name)
                .expect("numbered above");
            let kind = kind_at(index);
            let props = build_mob(kind, def, names, items).map_err(in_mob)?;
            if let Some((_, other)) = mobs[index].replace((props, file)) {
                return Err(fail(
                    file,
                    format!("mob \"{name}\" is also defined in {}", other.display()),
                ));
            }
        }
    }
    let props = mobs
        .into_iter()
        .zip(&kind_names)
        .enumerate()
        .map(|(index, (mob, name))| match mob {
            Some((props, _)) => Ok(props),
            // a pack kind the files dropped keeps its last props
            None if index >= engine => {
                Ok(previous.expect("a former pack kind").mobs[index].clone())
            }
            None => Err(fail(
                folder,
                format!("mob \"{name}\" is defined in no file"),
            )),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((kind_names, props))
}

/// The item `name` names, which a file must define (not a placeholder).
fn defined_item(
    names: &Names,
    items: &[ItemProps],
    field: &str,
    name: &str,
) -> Result<ItemId, String> {
    let item = names.item(field, name)?;
    if items[item.index()].placeholder {
        return Err(format!(
            "{field}: the item \"{name}\" is defined in no file"
        ));
    }
    Ok(item)
}

fn build_mob(
    kind: MobKind,
    def: MobDef,
    names: &Names,
    items: &[ItemProps],
) -> Result<MobProps, String> {
    if def.health == 0 {
        return Err("health 0: a mob has 1 point at least".to_string());
    }
    if def.size.iter().any(|side| side.is_nan() || *side <= 0.0) {
        return Err(format!("size {:?}: each side is above 0", def.size));
    }
    let mut floats = vec![("walk_speed", def.walk_speed), ("lift", def.lift)];
    if let Some(hunt) = def.hunt {
        floats.extend([
            ("hunt.sight", hunt.sight),
            ("hunt.forget", hunt.forget),
            ("hunt.speed", hunt.speed),
        ]);
    }
    if let Some(strike) = def.strike {
        floats.extend([
            ("strike.reach", strike.reach),
            ("strike.knock_back", strike.knock_back),
        ]);
    }
    if let Some(shy) = def.shy {
        floats.extend([
            ("shy.sneaking", shy.sneaking),
            ("shy.walking", shy.walking),
            ("shy.running", shy.running),
        ]);
    }
    if let Some((field, value)) = floats
        .into_iter()
        .find(|(_, value)| value.is_nan() || *value < 0.0)
    {
        return Err(format!("{field} {value}: a number of 0 or more"));
    }
    // the AI of a hostile reads its hunt and its strike, and so does that of an animal that
    // strikes back, which has both; a kind of a pack strikes with its strike, if it has one,
    // when its mod tells it to attack
    let hostile = kind.is_hostile();
    let strikes_back = kind.is_animal() && (def.hunt.is_some() || def.strike.is_some());
    for (field, present) in [
        ("hunt", def.hunt.is_some()),
        ("strike", def.strike.is_some()),
    ] {
        if field == "strike" && kind.is_scripted() {
            continue;
        }
        if present != (hostile || strikes_back) {
            return Err(if hostile {
                format!("{field}: a hostile kind has one")
            } else if strikes_back {
                format!("{field}: an animal that strikes back has a hunt and a strike")
            } else {
                format!("{field}: only a hostile kind has one, or an animal that strikes back")
            });
        }
    }
    if def.shy.is_some() && (!kind.is_animal() || kind.is_aquatic()) {
        return Err("shy: only an animal of the land is".to_string());
    }
    if !def.model.ends_with(".glb") {
        return Err(format!("model \"{}\": a .glb file", def.model));
    }
    if let Some(i) = (1..def.clips.len()).find(|&i| def.clips[..i].contains(&def.clips[i])) {
        return Err(format!("clips: {:?} is listed twice", def.clips[i]));
    }
    // what `clip_for` falls back to
    for needed in [MobClip::Idle, MobClip::Walk] {
        if !def.clips.contains(&needed) {
            return Err(format!("clips: a model has {needed:?}"));
        }
    }
    // what only a pack kind may have
    if !kind.is_scripted() {
        for (field, present) in [("body", def.body.is_some()), ("name", def.name.is_some())] {
            if present {
                return Err(format!("{field}: only a kind of a pack has one"));
            }
        }
    }
    // a giant kind has its giant's numbers, and only a giant kind
    match (kind.is_giant(), def.giant) {
        (true, None) => return Err("giant: a giant kind has one".to_string()),
        (false, Some(_)) => return Err("giant: only a giant kind has one".to_string()),
        (_, Some(giant)) => {
            if let Some((field, value)) = [
                ("giant.native", giant.native),
                ("giant.stride", giant.stride),
            ]
            .into_iter()
            .find(|(_, value)| value.is_nan() || *value <= 0.0)
            {
                return Err(format!("{field} {value}: a number above 0"));
            }
        }
        (false, None) => {}
    }
    // a mount of a pack flies: the walking mounts are the engine's steeds
    if def.mount && def.body != Some(Body::Flyer) {
        return Err("mount: only a kind of a pack of body Flyer is one".to_owned());
    }
    if !is_content_name(&def.sounds) {
        return Err(format!(
            "sounds \"{}\": a folder is words in lowercase joined by _",
            def.sounds
        ));
    }
    let eats = def
        .eats
        .iter()
        .map(|name| defined_item(names, items, "eats", name))
        .collect::<Result<Vec<_>, _>>()?;
    let drops = def
        .drops
        .iter()
        .map(|line| {
            let item = defined_item(names, items, "drops", &line.item)?;
            check_count(line.count)
                .map_err(|reason| format!("drops: \"{}\": {reason}", line.item))?;
            Ok(Loot {
                item,
                count: line.count,
                when: line.when,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(MobProps {
        health: def.health,
        size: def.size,
        walk_speed: def.walk_speed,
        hunt: def.hunt,
        strike: def.strike,
        shy: def.shy,
        experience: def.experience,
        tameable: def.tameable,
        eats,
        drops,
        model: def.model,
        clips: def.clips,
        lift: def.lift,
        sounds: def.sounds,
        flies: def.body == Some(Body::Flyer),
        mount: def.mount,
        display: def.name.map(DisplayName::from),
        giant: def.giant,
    })
}

/// Why `count` cannot be rolled (`roll_loot`), which would stop the server.
fn check_count(count: LootCount) -> Result<(), String> {
    match count {
        LootCount::Range(min, max) if min > max => Err(format!("Range({min}, {max}): min > max")),
        LootCount::Odds(n, d) if d == 0 || n > d => {
            Err(format!("Odds({n}, {d}): n in d, d above 0 and n at most d"))
        }
        LootCount::Chance(p) if !(0.0..=1.0).contains(&p) => {
            Err(format!("Chance({p}): from 0 to 1"))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::files::tests::{content_with_packs, game_folder};
    use crate::content::Content;

    const FOX: &str = r#""fox": (
            health: 10,
            size: (0.7, 0.7, 0.7),
            walk_speed: 1.6,
            shy: (sneaking: 6.0, walking: 6.0, running: 6.0),
            eats: ["berries"],
            model: "models/animated/Fox.glb",
            clips: [Idle, Run, Walk],
            sounds: "fox",
        ),"#;

    /// A copy of the content files of the game, in which `from` is replaced by `to` in
    /// `mobs.ron`, where it is written once.
    fn mobs_edited(from: &str, to: &str) -> tempfile::TempDir {
        let folder = super::super::files::tests::edited_game_folder(&[]);
        let path = folder.path().join("mobs.ron");
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches(from).count(), 1, "{from}");
        std::fs::write(&path, text.replace(from, to)).unwrap();
        folder
    }

    #[test]
    fn an_edited_mob_reads_its_new_numbers() {
        let folder = mobs_edited(
            "health: 10,\n            size: (0.7, 0.7, 0.7),",
            "health: 11,\n            size: (0.7, 0.7, 0.7),\n            lift: 0.5,",
        );
        let content = Content::load(folder.path()).unwrap();
        assert_eq!(content.mob(MobKind::Fox).health, 11);
        assert_eq!(content.mob(MobKind::Fox).lift, 0.5);
        let game = Content::load(&game_folder()).unwrap();
        assert_eq!(content.mob(MobKind::Wolf), game.mob(MobKind::Wolf));
        assert!(!content.same_properties(&game));
    }

    #[test]
    fn a_bad_mob_is_refused_with_its_file_and_its_entry() {
        let fox = |from: &str, to: &str| FOX.replace(from, to);
        let drops = |line: &str| fox("eats", &format!("drops: [{line}],\n            eats"));
        let cases = [
            (String::new(), "mob \"fox\" is defined in no file"),
            (
                format!("{FOX}{}", fox("\"fox\"", "\"Dragon\"")),
                "mob \"Dragon\": a name is words in lowercase joined by _",
            ),
            (
                fox("berries", "bery"),
                "mob \"fox\": eats: no item is named \"bery\"",
            ),
            (
                drops("(item: \"stik\")"),
                "mob \"fox\": drops: no item is named \"stik\"",
            ),
            (
                drops("(item: \"stick\", count: Odds(1, 0))"),
                "mob \"fox\": drops: \"stick\": Odds(1, 0)",
            ),
            (
                drops("(item: \"stick\", count: Range(3, 2))"),
                "mob \"fox\": drops: \"stick\": Range(3, 2)",
            ),
            (
                drops("(item: \"stick\", count: Chance(1.5))"),
                "mob \"fox\": drops: \"stick\": Chance(1.5)",
            ),
            (
                fox("[Idle, Run, Walk]", "[Idle, Jump, Walk]"),
                "mob \"fox\"",
            ),
            (
                fox("[Idle, Run, Walk]", "[Idle, Run]"),
                "mob \"fox\": clips: a model has Walk",
            ),
            (
                fox("[Idle, Run, Walk]", "[Idle, Walk, Idle]"),
                "mob \"fox\": clips: Idle is listed twice",
            ),
            (
                fox("Fox.glb", "Fox.gltf"),
                "mob \"fox\": model \"models/animated/Fox.gltf\": a .glb file",
            ),
            (fox("health: 10", "health: 0"), "mob \"fox\": health 0"),
            (
                fox("(0.7, 0.7, 0.7)", "(0.7, 0.0, 0.7)"),
                "mob \"fox\": size [0.7, 0.0, 0.7]",
            ),
            (
                fox("sounds: \"fox\"", "sounds: \"Fox\""),
                "mob \"fox\": sounds \"Fox\"",
            ),
            (
                fox("walk_speed: 1.6", "walk_speed: -1.0"),
                "mob \"fox\": walk_speed -1: a number of 0 or more",
            ),
            (
                fox("walk_speed: 1.6", "walk_speed: NaN"),
                "mob \"fox\": walk_speed NaN",
            ),
            (
                fox("walk_speed: 1.6", "walk_speed: 1.6, lift: -0.5"),
                "mob \"fox\": lift -0.5",
            ),
            (
                fox(
                    "walk_speed: 1.6",
                    "walk_speed: 1.6, hunt: (sight: 16.0, forget: 24.0, speed: 2.0)",
                ),
                "mob \"fox\": strike: an animal that strikes back has a hunt and a strike",
            ),
            (
                fox(
                    "walk_speed: 1.6",
                    "walk_speed: 1.6, strike: (damage: 1, reach: 1.0, cooldown: 20, knock_back: 0.0)",
                ),
                "mob \"fox\": hunt: an animal that strikes back has a hunt and a strike",
            ),
            (
                fox("running: 6.0", "running: -6.0"),
                "mob \"fox\": shy.running -6",
            ),
        ];
        for (to, expected) in cases {
            let folder = mobs_edited(FOX, &to);
            let err = Content::load(folder.path()).unwrap_err();
            assert!(
                err.file.ends_with("mobs.ron") || err.file == folder.path(),
                "{err}"
            );
            assert!(err.reason.contains(expected), "{expected}: {err}");
        }
        // a hostile: its floats, and its hunt and strike, which it must have
        let gnawer_hunt = "hunt: (sight: 16.0, forget: 24.0, speed: 2.8),";
        let gnawer_strike = "strike: (damage: 2, reach: 1.0, cooldown: 15, knock_back: 0.0),";
        for (from, to, expected) in [
            (
                gnawer_hunt,
                "hunt: (sight: 16.0, forget: NaN, speed: 2.8),",
                "mob \"gnawer\": hunt.forget NaN",
            ),
            (
                gnawer_hunt,
                "hunt: (sight: 16.0, forget: 24.0, speed: 2.8), shy: (sneaking: 1.0, walking: 1.0, running: 1.0),",
                "mob \"gnawer\": shy: only an animal of the land is",
            ),
            (
                gnawer_hunt,
                "hunt: (sight: -1.0, forget: 24.0, speed: 2.8),",
                "mob \"gnawer\": hunt.sight -1",
            ),
            (
                gnawer_strike,
                "strike: (damage: 2, reach: 1.0, cooldown: 15, knock_back: -8.0),",
                "mob \"gnawer\": strike.knock_back -8",
            ),
            (
                gnawer_hunt,
                "",
                "mob \"gnawer\": hunt: a hostile kind has one",
            ),
            (
                gnawer_strike,
                "",
                "mob \"gnawer\": strike: a hostile kind has one",
            ),
        ] {
            let folder = mobs_edited(from, to);
            let err = Content::load(folder.path()).unwrap_err();
            assert!(err.file.ends_with("mobs.ron"), "{err}");
            assert!(err.reason.contains(expected), "{expected}: {err}");
        }
        // a kind defined in two files names both
        let folder = super::super::files::tests::game_folder_with(&format!("(mobs: {{{FOX}}})"));
        let err = Content::load(folder.path()).unwrap_err();
        assert!(err.file.ends_with("mobs.ron"), "{err}");
        assert!(
            err.reason.contains("mob \"fox\" is also defined in"),
            "{err}"
        );
        assert!(err.reason.contains("extra.ron"), "{err}");
    }

    /// The kind numbered `name` in `content`, which must have one.
    fn kind_of(content: &Content, name: &str) -> MobKind {
        content
            .mob_named(name)
            .unwrap_or_else(|| panic!("no kind is named {name}"))
    }

    /// Whether the numbering of `content` is sound: the engine's kinds at their own numbers, one
    /// name per number, none twice, every number found back from its name.
    fn assert_numbered(content: &Content) {
        for (index, engine) in MobKind::ALL.into_iter().enumerate() {
            assert_eq!(engine.index(), index);
            assert_eq!(content.mob_names[index], mob_name(engine), "{engine:?}");
        }
        let mut seen = std::collections::HashSet::new();
        for (index, name) in content.mob_names.iter().enumerate() {
            assert!(seen.insert(name), "{name} is numbered twice");
            let kind = kind_of(content, name);
            assert_eq!(kind.index(), index, "{name}");
            assert_eq!(content.mob_kind(index), Some(kind), "{name}");
        }
        assert_eq!(content.mob_kind(content.mob_names.len()), None);
    }

    /// A pack's file of one kind of mob, `name`, which flies when `body` is `Flyer`.
    fn moth(name: &str, body: &str) -> String {
        format!(
            r#"(mobs: {{"{name}": (
                health: 4, size: (0.6, 0.4, 0.6), walk_speed: 1.6, body: {body},
                name: (en: "Probe Moth", fr: "Phalène sonde"),
                model: "models/animated/Fox.glb", clips: [Idle, Walk], sounds: "fox",
            )}})"#
        )
    }

    #[test]
    fn a_file_defines_a_new_kind_of_mob_numbered_after_the_engines() {
        let game = Content::load(&game_folder()).unwrap();
        let file = moth("probe_moth", "Flyer");
        let (_folder, base) = content_with_packs(&[("probe", "probe.ron", &file)]);
        let (content, ..) = Content::load_packs(&base, None).unwrap();
        let kind = kind_of(&content, "probe_moth");
        assert!(matches!(kind, MobKind::Pack(_)), "{kind:?}");
        assert!(kind.index() >= MobKind::ALL.len());
        // one kind more than the game's own files, the numbering whole
        assert_eq!(content.mob_names.len(), game.mob_names.len() + 1);
        assert_numbered(&content);
        let props = content.mob(kind);
        assert!(props.flies);
        assert_eq!(props.health, 4);
        assert_eq!(
            props.display.as_ref().and_then(|name| name.fr.as_deref()),
            Some("Phalène sonde")
        );
        assert!(kind.is_scripted());
        assert!(!kind.is_animal() && !kind.is_hostile() && !kind.is_leashable());
        assert!(!props.mount);
        assert!(MobKind::ALL.iter().all(|engine| !engine.is_scripted()));
        assert_eq!(content.flaw(), None);
        // a walker, by default
        let walker = moth("probe_moth", "Walker").replace("body: Walker,", "");
        let (_folder, base) = content_with_packs(&[("probe", "probe.ron", &walker)]);
        let (content, ..) = Content::load_packs(&base, None).unwrap();
        assert!(!content.mob(kind_of(&content, "probe_moth")).flies);
    }

    #[test]
    fn a_spawn_egg_names_a_kind_of_a_pack_or_of_the_engine_by_its_name() {
        let eggs = r#"(items: {
            "probe_moth_spawn_egg": (spawned_mob: probe_moth, category: Mobs),
            "probe_owl_spawn_egg": (spawned_mob: gust_owl, category: Mobs),
        }, mobs:"#;
        let file = moth("probe_moth", "Flyer").replacen("(mobs:", eggs, 1);
        let (_folder, base) = content_with_packs(&[("probe", "probe.ron", &file)]);
        let (content, ..) = Content::load_packs(&base, None).unwrap();
        let spawned = |name: &str| {
            let egg = content.item_named(name).expect("the egg");
            content.item(egg).spawned_mob
        };
        let moth_kind = kind_of(&content, "probe_moth");
        assert!(matches!(moth_kind, MobKind::Pack(_)));
        assert_eq!(spawned("probe_moth_spawn_egg"), Some(moth_kind));
        assert_eq!(spawned("probe_owl_spawn_egg"), Some(MobKind::GustOwl));
        assert_eq!(spawned("fox_spawn_egg"), Some(MobKind::Fox));

        // a name no kind has is refused
        let file = moth("probe_moth", "Flyer").replacen(
            "(mobs:",
            r#"(items: {"probe_egg": (spawned_mob: probe_moht)}, mobs:"#,
            1,
        );
        let (_folder, base) = content_with_packs(&[("probe", "probe.ron", &file)]);
        let err = Content::load_packs(&base, None).unwrap_err();
        assert!(
            err.reason
                .contains("item \"probe_egg\": spawned_mob: no mob is named \"probe_moht\""),
            "{err}"
        );
    }

    #[test]
    fn a_flying_pack_kind_may_be_a_mount_but_not_a_walking_one() {
        let mount = moth("probe_moth", "Flyer")
            .replace("walk_speed: 1.6,", "walk_speed: 1.6, mount: true,");
        let (_folder, base) = content_with_packs(&[("probe", "probe.ron", &mount)]);
        let (content, ..) = Content::load_packs(&base, None).unwrap();
        assert!(content.mob(kind_of(&content, "probe_moth")).mount);

        let walker = moth("probe_moth", "Walker")
            .replace("walk_speed: 1.6,", "walk_speed: 1.6, mount: true,");
        let (_folder, base) = content_with_packs(&[("probe", "probe.ron", &walker)]);
        let err = Content::load_packs(&base, None).unwrap_err();
        assert!(
            err.reason
                .contains("mob \"probe_moth\": mount: only a kind of a pack of body Flyer is one"),
            "{err}"
        );
    }

    #[test]
    fn a_pack_kind_may_strike_but_not_hunt() {
        let striking = moth("probe_moth", "Flyer").replace(
            "walk_speed: 1.6,",
            "walk_speed: 1.6, strike: (damage: 2, reach: 1.0, cooldown: 20, knock_back: 0.0),",
        );
        let (_folder, base) = content_with_packs(&[("probe", "probe.ron", &striking)]);
        let (content, ..) = Content::load_packs(&base, None).unwrap();
        let kind = content.mob_named("probe_moth").unwrap();
        assert_eq!(
            content.mob(kind).strike.map(|strike| strike.damage),
            Some(2)
        );
        assert!(!kind.is_hostile());

        let hunting = moth("probe_moth", "Flyer").replace(
            "walk_speed: 1.6,",
            "walk_speed: 1.6, hunt: (sight: 16.0, forget: 24.0, speed: 2.0),",
        );
        let (_folder, base) = content_with_packs(&[("probe", "probe.ron", &hunting)]);
        let err = Content::load_packs(&base, None).unwrap_err();
        assert!(
            err.reason
                .contains("mob \"probe_moth\": hunt: only a hostile kind has one"),
            "{err}"
        );
    }

    /// The bug: a reload that numbers the kinds afresh, so that the mobs of a running world
    /// change kind.
    #[test]
    fn a_reload_keeps_the_number_of_every_kind() {
        let (folder, base) = content_with_packs(&[("probe", "z.ron", &moth("z_moth", "Flyer"))]);
        let (first, ..) = Content::load_packs(&base, None).unwrap();
        assert_numbered(&first);
        let z_moth = kind_of(&first, "z_moth");
        // a kind named before it comes after it, and one the files drop keeps its place
        let probe = folder.path().join("probe");
        std::fs::remove_file(probe.join("z.ron")).unwrap();
        std::fs::write(probe.join("y.ron"), moth("y_moth", "Walker")).unwrap();
        let (again, ..) = Content::load_packs(&base, Some(&first)).unwrap();
        assert_numbered(&again);
        for name in &first.mob_names {
            assert_eq!(again.mob_named(name), first.mob_named(name), "{name}");
        }
        assert_eq!(again.mob(z_moth), first.mob(z_moth));
        let y_moth = kind_of(&again, "y_moth");
        assert_eq!(
            y_moth.index(),
            first.mob_names.len(),
            "not after every known kind"
        );
        assert!(!again.mob(y_moth).flies);
        // the same files numbered afresh: the dropped kind is gone, the new one numbered among
        // the game's own
        let (fresh, ..) = Content::load_packs(&base, None).unwrap();
        assert_numbered(&fresh);
        assert_eq!(fresh.mob_named("z_moth"), None);
        assert_eq!(fresh.mob_names.len(), first.mob_names.len());
        assert!(fresh.mob_named("y_moth").is_some());
    }

    #[test]
    fn a_pack_kind_round_trips_through_bincode_and_ron() {
        use bincode::Options;
        for kind in [MobKind::Pack(0), MobKind::Pack(300), MobKind::GustOwl] {
            let bytes = bincode::options().serialize(&kind).unwrap();
            let read: MobKind = bincode::options().deserialize(&bytes).unwrap();
            assert_eq!(read, kind);
            let text = ron::ser::to_string(&kind).unwrap();
            assert_eq!(ron::de::from_str::<MobKind>(&text).unwrap(), kind, "{text}");
        }
        assert_eq!(ron::ser::to_string(&MobKind::Pack(2)).unwrap(), "Pack(2)");
    }

    #[test]
    fn an_engine_kind_cannot_be_given_a_body() {
        for (field, to) in [
            ("body", "walk_speed: 1.6, body: Flyer"),
            ("name", "walk_speed: 1.6, name: (en: \"Vixen\")"),
        ] {
            let folder = mobs_edited(FOX, &FOX.replace("walk_speed: 1.6", to));
            let err = Content::load(folder.path()).unwrap_err();
            assert!(
                err.reason.contains(&format!(
                    "mob \"fox\": {field}: only a kind of a pack has one"
                )),
                "{err}"
            );
        }
    }

    #[test]
    fn every_engine_kind_is_still_required() {
        // a pack kind is no stand-in for an engine kind the files lack
        let folder = mobs_edited(FOX, "");
        std::fs::write(folder.path().join("moth.ron"), moth("probe_moth", "Flyer")).unwrap();
        let err = Content::load(folder.path()).unwrap_err();
        assert!(
            err.reason.contains("mob \"fox\" is defined in no file"),
            "{err}"
        );
        let mut short = Content::load(&game_folder()).unwrap();
        // the game's own pack kinds (the mini-games') aside, the last kind is an engine's
        short.mobs.truncate(MobKind::ALL.len());
        short.mob_names.truncate(MobKind::ALL.len());
        short.mobs.pop();
        assert!(short.flaw().is_some(), "not one name per kind");
        short.mob_names.pop();
        assert!(short.flaw().is_some(), "short of an engine kind");
    }
}
