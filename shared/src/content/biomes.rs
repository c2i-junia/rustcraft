//! The biomes of the Atlas set (`BiomeSet::Atlas`), as the content files define them, by key
//! (`docs/reference/content-format.md`, Biomes):
//!
//! ```ron
//! (
//!     biomes: {
//!         "desert": (
//!             name: "Desert",
//!             climate: [(temperature: (0.2, 1.0), humidity: (-1.0, -0.5), continentalness: (-0.4, 1.0))],
//!             altitude_variants: [(100, "high_mountain_grass"), (84, "medium_mountain")],
//!             tags: ["hot", "dry"],
//!             ground: (surface: "sand", sub_surface: "sand"),
//!             relief: (dunes: (height: 8.0, wavelength: 48.0)),
//!             flora: (cacti: 0.01),
//!             herds: [(mob: "goat", chance: 0.02, size: (2, 3))],
//!             look: (colormap: (1.0, 0.0), precipitation: None, map_colour: (230, 210, 140)),
//!             village: Desert,
//!         ),
//!     },
//! )
//! ```
//!
//! A key is written bare for a biome of the base game (`desert` is `rustcraft:desert`) and after
//! its namespace for one of a pack (`abyss:rim`); so are the biomes a biome links to. Blocks and
//! mobs are named as everywhere in the files. A biome is defined once in the files of a folder;
//! a pack that defines a biome of a folder read before it (the base game's, another pack's)
//! replaces that whole definition, in its place.
//!
//! The biomes of the base game keep the order of its files, the others follow by key: the order
//! of their ids, which breaks the ties of `Biomes::pick`.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::files::{content_name_flaw, present, Kind, Named, Names};
use super::trees::key_of;
use super::ContentError;
use crate::world::{
    relief_fits, AmbientParticles, Bands, BiomeDef, BiomeLook, Biomes, BorderRule, Canyons, Chance,
    ClimateBox, Dunes, Flora, Ground, Herd, Patch, Plant, Plateau, Precipitation, Relief, Span,
    Spires, Stratum, Terraces, Tint, Tree, TreeShape, VillageStyle, BASE_NAMESPACE, DEEPEST_GROUND,
    LOWEST_SURFACE, SUB_SURFACE_DEPTH,
};

/// A biome in a file. What it leaves out is `BiomeDef::new`'s: a biome of grass over dirt,
/// where nothing grows and nothing lives, that stands nowhere.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct BiomeFileDef {
    /// The name shown when no language names it (`biome.<key>`).
    pub name: String,
    #[serde(default)]
    pub climate: Vec<ClimateDef>,
    #[serde(default)]
    pub offset: f64,
    #[serde(default)]
    pub priority: i16,
    #[serde(default = "one")]
    pub weight: f64,
    #[serde(default = "yes")]
    pub dither: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    /// `(height, biome)`.
    #[serde(default)]
    pub altitude_variants: Vec<(i32, String)>,
    /// `(biome, share)`.
    #[serde(default)]
    pub sub_biomes: Vec<(String, f64)>,
    #[serde(default, deserialize_with = "present")]
    pub border: Option<BorderDef>,
    #[serde(default)]
    pub ground: GroundDef,
    #[serde(default)]
    pub relief: ReliefDef,
    #[serde(default)]
    pub flora: FloraDef,
    #[serde(default)]
    pub herds: Vec<HerdDef>,
    #[serde(default)]
    pub look: LookDef,
    #[serde(default, deserialize_with = "present")]
    pub village: Option<VillageStyle>,
}

impl Kind for BiomeFileDef {
    const KIND: &'static str = "biome";
}

fn one() -> f64 {
    1.0
}

fn yes() -> bool {
    true
}

/// A `ClimateBox`, each parameter `(min, max)`, the whole range when left out.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct ClimateDef {
    #[serde(default, deserialize_with = "present")]
    pub temperature: Option<(f64, f64)>,
    #[serde(default, deserialize_with = "present")]
    pub humidity: Option<(f64, f64)>,
    #[serde(default, deserialize_with = "present")]
    pub continentalness: Option<(f64, f64)>,
    #[serde(default, deserialize_with = "present")]
    pub erosion: Option<(f64, f64)>,
    #[serde(default, deserialize_with = "present")]
    pub weirdness: Option<(f64, f64)>,
    #[serde(default, deserialize_with = "present")]
    pub depth: Option<(f64, f64)>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct BorderDef {
    pub biome: String,
    pub width: f64,
}

/// A `Ground`: grass over `SUB_SURFACE_DEPTH` blocks of dirt, not frozen, without patches,
/// strata, slope nor bands, by default.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields, default)]
pub(super) struct GroundDef {
    pub surface: String,
    pub sub_surface: String,
    pub frozen: bool,
    pub depth: i32,
    pub patches: Vec<PatchDef>,
    /// `(block, depth)`, from the top down.
    pub strata: Vec<(String, i32)>,
    #[serde(deserialize_with = "present")]
    pub slope: Option<String>,
    #[serde(deserialize_with = "present")]
    pub bands: Option<BandsDef>,
}

impl Default for GroundDef {
    fn default() -> Self {
        Self {
            surface: "grass".to_string(),
            sub_surface: "dirt".to_string(),
            frozen: false,
            depth: SUB_SURFACE_DEPTH,
            patches: Vec::new(),
            strata: Vec::new(),
            slope: None,
            bands: None,
        }
    }
}

/// A `Patch`: its sub-surface the ground's when left out.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct PatchDef {
    pub surface: String,
    #[serde(default, deserialize_with = "present")]
    pub sub_surface: Option<String>,
    pub share: f32,
}

/// `Bands`.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct BandsDef {
    pub from: i32,
    pub blocks: Vec<String>,
}

impl GroundDef {
    /// The ground, its blocks found in `names`.
    fn build(self, names: &Names) -> Result<Ground, String> {
        let mut shares = 0.0;
        let patches = self
            .patches
            .into_iter()
            .map(|patch| {
                let field = format!("ground: patches: \"{}\"", patch.surface);
                shares += chance(&field, patch.share)?;
                Ok(Patch {
                    surface: names.block(&field, &patch.surface)?,
                    sub_surface: patch
                        .sub_surface
                        .map(|block| names.block(&field, &block))
                        .transpose()?,
                    share: patch.share,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        if shares > 1.0 {
            return Err(format!(
                "ground: patches: their shares add up to {shares}, more than 1"
            ));
        }
        let strata = self
            .strata
            .into_iter()
            .map(|(block, depth)| {
                let field = format!("ground: strata: \"{block}\"");
                if depth < 1 {
                    return Err(format!("{field}: depth {depth} is not 1 or more"));
                }
                Ok(Stratum {
                    block: names.block(&field, &block)?,
                    depth,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let bands = self
            .bands
            .map(|BandsDef { from, blocks }| {
                if blocks.is_empty() {
                    return Err("ground: bands: no blocks".to_string());
                }
                if from < LOWEST_SURFACE {
                    return Err(format!(
                        "ground: bands: from {from} is below the lowest ground, {LOWEST_SURFACE}"
                    ));
                }
                let blocks = blocks
                    .iter()
                    .map(|block| names.block("ground: bands", block))
                    .collect::<Result<Vec<_>, String>>()?;
                Ok(Bands { from, blocks })
            })
            .transpose()?;
        if self.depth < 0 {
            return Err(format!("ground: depth {} is below 0", self.depth));
        }
        let ground = Ground {
            surface: names.block("ground: surface", &self.surface)?,
            sub_surface: names.block("ground: sub_surface", &self.sub_surface)?,
            frozen: self.frozen,
            depth: self.depth,
            patches,
            strata,
            slope: self
                .slope
                .map(|block| names.block("ground: slope", &block))
                .transpose()?,
            bands,
        };
        let deep = ground.layers_depth();
        if deep > DEEPEST_GROUND {
            return Err(format!(
                "ground: its depth and strata go {deep} blocks deep, more than {DEEPEST_GROUND}"
            ));
        }
        Ok(ground)
    }
}

/// A `Relief`: none of its operators by default, the land as it is.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields, default)]
pub(super) struct ReliefDef {
    pub amplitude: f64,
    pub offset: f64,
    #[serde(deserialize_with = "present")]
    pub plateau: Option<PlateauDef>,
    #[serde(deserialize_with = "present")]
    pub canyons: Option<CanyonsDef>,
    #[serde(deserialize_with = "present")]
    pub terraces: Option<TerracesDef>,
    #[serde(deserialize_with = "present")]
    pub dunes: Option<DunesDef>,
    #[serde(deserialize_with = "present")]
    pub spires: Option<SpiresDef>,
}

impl Default for ReliefDef {
    fn default() -> Self {
        let relief = Relief::default();
        Self {
            amplitude: relief.amplitude,
            offset: relief.offset,
            plateau: None,
            canyons: None,
            terraces: None,
            dunes: None,
            spires: None,
        }
    }
}

/// A `Plateau`.
#[derive(Deserialize, Debug, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub(super) struct PlateauDef {
    pub from: f64,
    pub height: f64,
}

/// `Canyons`.
#[derive(Deserialize, Debug, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub(super) struct CanyonsDef {
    pub depth: f64,
    pub width: f64,
}

/// `Terraces`.
#[derive(Deserialize, Debug, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub(super) struct TerracesDef {
    pub step: f64,
    pub sharpness: f64,
}

/// `Dunes`.
#[derive(Deserialize, Debug, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub(super) struct DunesDef {
    pub height: f64,
    pub wavelength: f64,
}

/// `Spires`.
#[derive(Deserialize, Debug, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub(super) struct SpiresDef {
    pub chance: f64,
    pub height: f64,
    pub radius: f64,
}

impl ReliefDef {
    /// The relief, refused when its numbers make none or when it could raise or sink a column
    /// beyond the bounds of the ground.
    fn build(self) -> Result<Relief, String> {
        let relief = Relief {
            amplitude: self.amplitude,
            offset: self.offset,
            plateau: self
                .plateau
                .map(|PlateauDef { from, height }| Plateau { from, height }),
            canyons: self
                .canyons
                .map(|CanyonsDef { depth, width }| Canyons { depth, width }),
            terraces: self
                .terraces
                .map(|TerracesDef { step, sharpness }| Terraces { step, sharpness }),
            dunes: self
                .dunes
                .map(|DunesDef { height, wavelength }| Dunes { height, wavelength }),
            spires: self.spires.map(
                |SpiresDef {
                     chance,
                     height,
                     radius,
                 }| Spires {
                    chance,
                    height,
                    radius,
                },
            ),
        };
        relief_fits(&relief).map_err(|reason| format!("relief: {reason}"))?;
        Ok(relief)
    }
}

/// A `Chance`: one number for the same chance everywhere in the biome, or `(edge, heart)`.
#[derive(Deserialize, Debug, Clone, Copy)]
#[serde(untagged)]
pub(super) enum ChanceDef {
    Flat(f32),
    Grows(f32, f32),
}

impl Default for ChanceDef {
    fn default() -> Self {
        ChanceDef::Flat(0.0)
    }
}

impl ChanceDef {
    fn chance(self) -> Chance {
        match self {
            ChanceDef::Flat(chance) => Chance::flat(chance),
            ChanceDef::Grows(edge, heart) => Chance::new(edge, heart),
        }
    }
}

/// A `Flora`: nothing grows by default.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields, default)]
pub(super) struct FloraDef {
    pub flowers: f32,
    pub tall_grass: ChanceDef,
    pub ferns: ChanceDef,
    pub cacti: f32,
    pub ice_spikes: f32,
    pub trees: Vec<(TreeDef, ChanceDef)>,
    pub giant_trees: bool,
    pub plants: Vec<PlantDef>,
}

/// A `Plant`: its block by its name, everywhere in the biome by default.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct PlantDef {
    pub plant: String,
    pub chance: f32,
    #[serde(default = "everywhere")]
    pub share: f32,
}

fn everywhere() -> f32 {
    1.0
}

/// A `Tree`: a shape of the Classic set by its name, or one of the content by its key
/// (`Shape("spruce")`).
#[derive(Deserialize, Debug, Clone)]
pub(super) enum TreeDef {
    Oak,
    BigOak,
    Jungle,
    Bush,
    Acacia,
    BounceMushroom,
    Shape(String),
}

impl TreeDef {
    /// The tree, its shape found among `trees`.
    fn tree(self, trees: &[TreeShape]) -> Result<Tree, String> {
        Ok(match self {
            TreeDef::Oak => Tree::Oak,
            TreeDef::BigOak => Tree::BigOak,
            TreeDef::Jungle => Tree::Jungle,
            TreeDef::Bush => Tree::Bush,
            TreeDef::Acacia => Tree::Acacia,
            TreeDef::BounceMushroom => Tree::BounceMushroom,
            TreeDef::Shape(name) => {
                let key = key_of(&name);
                let shape = trees.iter().find(|shape| shape.key == key);
                Tree::Shape(Box::new(shape.cloned().ok_or_else(|| {
                    format!("flora: trees: no tree is named \"{key}\"")
                })?))
            }
        })
    }
}

/// A `Herd`: the kind of mob by its name, its chance, its size `(fewest, most)`.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct HerdDef {
    pub mob: String,
    pub chance: f32,
    pub size: (u64, u64),
}

/// A `BiomeLook`, `BiomeLook::default()`'s by default.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields, default)]
pub(super) struct LookDef {
    pub colormap: (f64, f64),
    pub precipitation: Precipitation,
    pub map_colour: (u8, u8, u8),
    pub water: Option<TintDef>,
    pub fog: Option<TintDef>,
    pub fog_density: Option<f32>,
    pub sky: Option<TintDef>,
    pub particles: AmbientParticles,
    pub ambience: Option<String>,
}

/// A `Tint`: a colour and how strongly it is mixed in, in `[0, 1]`.
#[derive(Deserialize, Debug, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub(super) struct TintDef {
    pub colour: (u8, u8, u8),
    pub strength: f32,
}

impl TintDef {
    fn build(self, field: &str) -> Result<Tint, String> {
        if !(0.0..=1.0).contains(&self.strength) {
            return Err(format!(
                "look: {field}: strength {} is not within (0.0, 1.0)",
                self.strength
            ));
        }
        let (r, g, b) = self.colour;
        Ok(Tint::new([r, g, b], self.strength))
    }
}

impl Default for LookDef {
    fn default() -> Self {
        let look = BiomeLook::default();
        Self {
            colormap: (look.colormap[0], look.colormap[1]),
            precipitation: look.precipitation,
            map_colour: (look.map_colour[0], look.map_colour[1], look.map_colour[2]),
            water: None,
            fog: None,
            fog_density: None,
            sky: None,
            particles: look.particles,
            ambience: None,
        }
    }
}

/// `(min, max)` as a span, within `[-1, 1]`, `min` not above `max`.
fn span(field: &str, (min, max): (f64, f64)) -> Result<Span, String> {
    if !(-1.0..=1.0).contains(&min) || !(-1.0..=1.0).contains(&max) || min > max {
        return Err(format!(
            "{field}: ({min}, {max}) is not a range within (-1.0, 1.0)"
        ));
    }
    Ok(Span::new(min, max))
}

/// A chance, within `[0, 1]`.
fn chance(field: &str, chance: f32) -> Result<f32, String> {
    if !(0.0..=1.0).contains(&chance) {
        return Err(format!("{field}: {chance} is not a chance within 0 and 1"));
    }
    Ok(chance)
}

fn grows(field: &str, def: ChanceDef) -> Result<Chance, String> {
    let built = def.chance();
    chance(field, built.edge)?;
    chance(field, built.heart)?;
    Ok(built)
}

impl BiomeFileDef {
    /// The biome `key` this defines, its blocks and its mobs found in `names`, the shapes of its
    /// trees in `trees`.
    fn build(self, key: String, names: &Names, trees: &[TreeShape]) -> Result<BiomeDef, String> {
        let climate = self
            .climate
            .into_iter()
            .map(|def| {
                let range = |field, value: Option<(f64, f64)>| {
                    value.map_or(Ok(Span::ALL), |value| span(field, value))
                };
                Ok(ClimateBox {
                    temperature: range("temperature", def.temperature)?,
                    humidity: range("humidity", def.humidity)?,
                    continentalness: range("continentalness", def.continentalness)?,
                    erosion: range("erosion", def.erosion)?,
                    weirdness: range("weirdness", def.weirdness)?,
                    depth: range("depth", def.depth)?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        if !self.offset.is_finite() {
            return Err(format!("offset: {} is not a number", self.offset));
        }
        if !(self.weight.is_finite() && self.weight > 0.0) {
            return Err(format!("weight: {} is not above 0", self.weight));
        }
        let sub_biomes = self
            .sub_biomes
            .into_iter()
            .map(|(name, share)| {
                if !(share > 0.0 && share <= 1.0) {
                    return Err(format!(
                        "sub_biomes: \"{name}\": {share} is not a share within 0 and 1"
                    ));
                }
                Ok((key_of(&name), share))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let border = self
            .border
            .map(|BorderDef { biome, width }| {
                if !(width.is_finite() && width > 0.0) {
                    return Err(format!("border: width {width} is not above 0"));
                }
                Ok(BorderRule {
                    biome: key_of(&biome),
                    width,
                })
            })
            .transpose()?;
        let ground = self.ground.build(names)?;
        let relief = self.relief.build()?;
        let flora = Flora {
            flowers: chance("flora: flowers", self.flora.flowers)?,
            tall_grass: grows("flora: tall_grass", self.flora.tall_grass)?,
            ferns: grows("flora: ferns", self.flora.ferns)?,
            cacti: chance("flora: cacti", self.flora.cacti)?,
            ice_spikes: chance("flora: ice_spikes", self.flora.ice_spikes)?,
            trees: self
                .flora
                .trees
                .into_iter()
                .map(|(tree, def)| {
                    let chance = grows(&format!("flora: trees: {tree:?}"), def)?;
                    Ok((tree.tree(trees)?, chance))
                })
                .collect::<Result<Vec<_>, String>>()?,
            giant_trees: self.flora.giant_trees,
            plants: self
                .flora
                .plants
                .into_iter()
                .map(
                    |PlantDef {
                         plant,
                         chance: odds,
                         share,
                     }| {
                        let field = format!("flora: plants: \"{plant}\"");
                        Ok(Plant {
                            block: names.block("flora: plants", &plant)?,
                            chance: chance(&field, odds)?,
                            share: chance(&field, share)?,
                        })
                    },
                )
                .collect::<Result<Vec<_>, String>>()?,
        };
        let herds = self
            .herds
            .into_iter()
            .map(
                |HerdDef {
                     mob,
                     chance: odds,
                     size: (fewest, most),
                 }| {
                    let field = format!("herds: \"{mob}\"");
                    if fewest == 0 || fewest > most {
                        return Err(format!(
                            "{field}: size ({fewest}, {most}) is not 1 or more, fewest first"
                        ));
                    }
                    Ok(Herd {
                        kind: names.mob("herds", &mob)?,
                        chance: chance(&field, odds)?,
                        fewest,
                        most,
                    })
                },
            )
            .collect::<Result<Vec<_>, String>>()?;
        let (temperature, downfall) = self.look.colormap;
        for value in [temperature, downfall] {
            if !(0.0..=1.0).contains(&value) {
                return Err(format!(
                    "look: colormap: ({temperature}, {downfall}) is not within (0.0, 1.0)"
                ));
            }
        }
        let (r, g, b) = self.look.map_colour;
        let tint = |tint: Option<TintDef>, field| tint.map(|tint| tint.build(field)).transpose();
        let (water, fog, sky) = (
            tint(self.look.water, "water")?,
            tint(self.look.fog, "fog")?,
            tint(self.look.sky, "sky")?,
        );
        if let Some(density) = self.look.fog_density {
            if !(density.is_finite() && density > 0.0) {
                return Err(format!("look: fog_density: {density} is not positive"));
            }
        }
        if self.look.ambience.as_deref() == Some("") {
            return Err("look: ambience: an empty name".into());
        }
        Ok(BiomeDef {
            climate,
            offset: self.offset,
            priority: self.priority,
            weight: self.weight,
            dither: self.dither,
            tags: self.tags,
            altitude_variants: self
                .altitude_variants
                .into_iter()
                .map(|(height, name)| (height, key_of(&name)))
                .collect(),
            sub_biomes,
            border,
            ground,
            relief,
            flora,
            herds,
            look: BiomeLook {
                colormap: [temperature, downfall],
                precipitation: self.look.precipitation,
                map_colour: [r, g, b],
                water,
                fog,
                fog_density: self.look.fog_density,
                sky,
                particles: self.look.particles,
                ambience: self.look.ambience,
            },
            village: self.village,
            ..BiomeDef::new(&key, &self.name)
        })
    }
}

/// The biomes of `files`, the definitions of each file by its path, read in this order, the
/// files of `folder` being the base game's (`folder` names the errors no file is at fault for),
/// the shapes of their trees among `trees`. Each biome is checked as `Biomes::from_defs` checks
/// them, every key it links to among them.
pub(super) fn build(
    files: Vec<(&Path, Named<BiomeFileDef>)>,
    folder: &Path,
    names: &Names,
    trees: &[TreeShape],
) -> Result<Vec<BiomeDef>, ContentError> {
    let fail = |file: &Path, reason: String| ContentError {
        file: file.to_path_buf(),
        reason,
    };
    // each biome, with its file, in the order it was first defined
    let mut biomes: Vec<(BiomeDef, PathBuf, bool)> = Vec::new();
    for (file, defs) in files {
        for (name, def) in defs.0 {
            if let Some(flaw) = content_name_flaw("biome", &name) {
                return Err(fail(file, flaw));
            }
            let key = key_of(&name);
            let def = def
                .build(key.clone(), names, trees)
                .map_err(|reason| fail(file, format!("biome \"{name}\": {reason}")))?;
            match biomes.iter_mut().find(|(other, ..)| other.key == key) {
                Some((_, other, _)) if other.parent() == file.parent() => {
                    return Err(fail(
                        file,
                        format!("biome \"{name}\" is also defined in {}", other.display()),
                    ));
                }
                // a pack changes a biome of a folder read before it
                Some(found) => *found = (def, file.to_path_buf(), found.2),
                None => biomes.push((def, file.to_path_buf(), file.parent() == Some(folder))),
            }
        }
    }
    if biomes.is_empty() {
        return Err(fail(folder, "no file defines a biome".to_string()));
    }
    // the base game's in their order, then the others by key
    biomes.sort_by(|(a, _, base_a), (b, _, base_b)| match (base_a, base_b) {
        (true, true) => std::cmp::Ordering::Equal,
        _ => base_b.cmp(base_a).then_with(|| a.key.cmp(&b.key)),
    });
    for (def, file, _) in &biomes {
        let links = def
            .altitude_variants
            .iter()
            .map(|(_, key)| ("altitude_variants", key));
        let links = links
            .chain(def.sub_biomes.iter().map(|(key, _)| ("sub_biomes", key)))
            .chain(def.border.iter().map(|rule| ("border", &rule.biome)));
        for (field, key) in links {
            if *key == def.key || !biomes.iter().any(|(other, ..)| other.key == *key) {
                let name = def.key.strip_prefix(BASE_NAMESPACE).unwrap_or(&def.key);
                return Err(fail(
                    file,
                    format!("biome \"{name}\": {field}: no other biome is named \"{key}\""),
                ));
            }
        }
    }
    let defs: Vec<BiomeDef> = biomes.into_iter().map(|(def, ..)| def).collect();
    // what is left to check is of the biomes together: altitude variants that loop
    Biomes::from_defs(defs.clone()).map_err(|reason| fail(folder, reason))?;
    Ok(defs)
}

#[cfg(test)]
mod tests {
    use super::super::files::tests::{content_with_packs, game_folder, game_folder_with};
    use super::super::Content;
    use crate::world::{tags, BiomeId, ClimatePoint, Precipitation};

    /// A biome of a file, `fields` added to its name.
    fn biome(key: &str, fields: &str) -> String {
        format!(r#"(biomes: {{"{key}": (name: "Test", {fields})}})"#)
    }

    #[test]
    fn the_biomes_of_the_files_build_and_name_what_the_content_defines() {
        let content = Content::load(&game_folder()).unwrap();
        let biomes = crate::world::Biomes::from_defs(content.biomes.clone()).unwrap();
        for def in biomes.defs() {
            for block in [def.ground.surface, def.ground.sub_surface] {
                assert!(
                    !content.block_origin(block).is_empty(),
                    "{}: {block:?}",
                    def.key
                );
            }
            for herd in &def.herds {
                assert!(herd.kind.index() < content.mobs.len(), "{}", def.key);
                assert!(herd.fewest >= 1 && herd.fewest <= herd.most, "{}", def.key);
            }
        }
    }

    /// The climates of the land, on a grid.
    fn land_climates() -> impl Iterator<Item = ClimatePoint> {
        let axis = || (0..=40).map(|step| -0.99 + 0.0495 * f64::from(step));
        axis().flat_map(move |temperature| {
            axis().flat_map(move |humidity| {
                [-0.3, 0.6].into_iter().flat_map(move |continentalness| {
                    [-0.9, -0.2, 0.2, 0.9].map(|weirdness| ClimatePoint {
                        temperature,
                        humidity,
                        continentalness,
                        weirdness,
                        ..ClimatePoint::default()
                    })
                })
            })
        })
    }

    /// A climate between the boxes falls to the nearest of them, the sea's perhaps.
    #[test]
    fn no_climate_of_the_land_is_left_between_the_boxes_of_the_biomes() {
        let content = Content::load(&game_folder()).unwrap();
        for point in land_climates() {
            let held = content
                .biomes
                .iter()
                .filter(|def| !def.has_tag(tags::OCEAN))
                .any(|def| def.climate.iter().any(|b| b.distance(&point) == 0.0));
            assert!(held, "{point:?}");
        }
    }

    #[test]
    fn it_snows_in_the_coldest_lands_only_and_their_water_freezes() {
        let content = Content::load(&game_folder()).unwrap();
        let biomes = crate::world::Biomes::from_defs(content.biomes).unwrap();
        let (mut warmest_snow, mut coldest_rain) = (-1.0f64, 1.0f64);
        for point in land_climates() {
            let def = biomes.get(biomes.pick(&point, 0.5).biome);
            let snows = def.look.precipitation == Precipitation::Snow;
            assert_eq!(snows, def.ground.frozen, "{}", def.key);
            if snows {
                warmest_snow = warmest_snow.max(point.temperature);
            } else {
                coldest_rain = coldest_rain.min(point.temperature);
            }
        }
        assert!(warmest_snow < coldest_rain, "{warmest_snow} {coldest_rain}");
    }

    /// A biome of trees on a ground where nothing roots is a bare land.
    #[test]
    fn a_biome_of_trees_has_a_ground_that_roots_them() {
        for def in &crate::content::content().biomes {
            let grows = !def.flora.trees.is_empty();
            let patches = def.ground.patches.iter().map(|patch| patch.surface);
            // snow roots them over the earth
            let roots = patches
                .chain([def.ground.surface, def.ground.sub_surface])
                .any(|block| block.roots_plants());
            assert!(!grows || roots, "{}", def.key);
        }
    }

    #[test]
    fn a_bad_biome_is_refused_with_its_file_and_its_entry() {
        let cases = [
            (
                biome("badlands", r#"ground: (surface: "gras")"#),
                r#"biome "badlands": ground: surface: no block is named "gras""#,
            ),
            (
                biome(
                    "badlands",
                    r#"herds: [(mob: "dragon", chance: 0.1, size: (1, 2))]"#,
                ),
                r#"biome "badlands": herds: no mob is named "dragon""#,
            ),
            (
                biome(
                    "badlands",
                    r#"herds: [(mob: "sheep", chance: 0.1, size: (3, 2))]"#,
                ),
                r#"biome "badlands": herds: "sheep": size (3, 2)"#,
            ),
            (
                biome("badlands", r#"sub_biomes: [("nowhere", 0.5)]"#),
                r#"biome "badlands": sub_biomes: no other biome is named "rustcraft:nowhere""#,
            ),
            (
                biome("badlands", r#"border: (biome: "badlands", width: 0.1)"#),
                r#"biome "badlands": border: no other biome is named "rustcraft:badlands""#,
            ),
            (
                biome("badlands", "weight: 0.0"),
                r#"biome "badlands": weight: 0"#,
            ),
            (
                biome("badlands", "climate: [(temperature: (0.5, -0.5))]"),
                r#"biome "badlands": temperature: (0.5, -0.5) is not a range"#,
            ),
            (
                biome("badlands", "flora: (tall_grass: (0.1, 1.5))"),
                r#"biome "badlands": flora: tall_grass: 1.5 is not a chance"#,
            ),
            (
                biome(
                    "badlands",
                    "look: (water: Some((colour: (1, 2, 3), strength: 1.5)))",
                ),
                r#"biome "badlands": look: water: strength 1.5"#,
            ),
            (
                biome("badlands", "look: (fog_density: Some(0.0))"),
                r#"biome "badlands": look: fog_density: 0"#,
            ),
            (biome("badlands", "colour: 3"), r#"biome "badlands""#),
            (
                biome(
                    "badlands",
                    r#"ground: (patches: [(surface: "gravel", share: 0.7), (surface: "sand", share: 0.6)])"#,
                ),
                r#"biome "badlands": ground: patches: their shares add up"#,
            ),
            (
                biome("badlands", r#"ground: (strata: [("gravel", 0)])"#),
                r#"biome "badlands": ground: strata: "gravel": depth 0"#,
            ),
            (
                biome("badlands", r#"ground: (bands: (from: 70, blocks: []))"#),
                r#"biome "badlands": ground: bands: no blocks"#,
            ),
            (
                biome(
                    "badlands",
                    r#"ground: (bands: (from: -40, blocks: ["clay"]))"#,
                ),
                r#"biome "badlands": ground: bands: from -40 is below the lowest ground"#,
            ),
            (
                biome(
                    "badlands",
                    r#"ground: (depth: 30, strata: [("gravel", 10)])"#,
                ),
                r#"biome "badlands": ground: its depth and strata go 40 blocks deep"#,
            ),
            (
                biome("badlands", r#"ground: (slope: "gravle")"#),
                r#"biome "badlands": ground: slope: no block is named "gravle""#,
            ),
            (
                biome("badlands", "relief: (offset: 150.0)"),
                r#"biome "badlands": relief: it may raise the land to"#,
            ),
            (
                biome("badlands", "relief: (amplitude: 0.2, offset: -50.0)"),
                r#"biome "badlands": relief: it may sink the land to"#,
            ),
            (
                biome(
                    "badlands",
                    "relief: (terraces: (step: 0.5, sharpness: 0.5))",
                ),
                r#"biome "badlands": relief: terraces: step 0.5"#,
            ),
            (
                biome("badlands", "relief: (dunes: (height: 4.0))"),
                r#"biome "badlands""#,
            ),
            (biome("plains", ""), r#"biome "plains" is also defined in"#),
            (
                biome("rustcraft:badlands", ""),
                r#"biome "rustcraft:badlands": a name of the base game is written bare"#,
            ),
        ];
        for (file, reason) in cases {
            let folder = game_folder_with(&file);
            let error = Content::load(folder.path()).unwrap_err();
            assert_eq!(error.file.file_name().unwrap(), "extra.ron", "{error}");
            assert!(error.reason.contains(reason), "{error}\nexpected: {reason}");
        }
    }

    #[test]
    fn a_ground_reads_its_patches_strata_slope_and_bands() {
        let file = biome(
            "test_canyon",
            r#"ground: (
                surface: "sand", sub_surface: "sand", depth: 2,
                patches: [(surface: "gravel", share: 0.2), (surface: "clay", sub_surface: "stone", share: 0.1)],
                strata: [("cobblestone", 3)],
                slope: "gravel",
                bands: (from: 70, blocks: ["clay", "cobblestone"]),
            )"#,
        );
        let folder = game_folder_with(&file);
        let content = Content::load(folder.path()).unwrap();
        let ground = &content
            .biomes
            .iter()
            .find(|def| def.key == "rustcraft:test_canyon")
            .unwrap()
            .ground;
        assert_eq!(ground.depth, 2);
        assert_eq!(ground.patches.len(), 2);
        assert_eq!(ground.patches[0].sub_surface, None);
        assert!(ground.patches[1].sub_surface.is_some());
        assert_eq!(ground.strata.len(), 1);
        assert!(ground.slope.is_some());
        assert!(ground
            .bands
            .as_ref()
            .is_some_and(|bands| bands.blocks.len() == 2));
        // and a ground that says none of them has none
        let file = biome("test_meadow", r#"ground: (surface: "sand", frozen: true)"#);
        let folder = game_folder_with(&file);
        let content = Content::load(folder.path()).unwrap();
        let meadow = content
            .biomes
            .iter()
            .find(|def| def.key == "rustcraft:test_meadow");
        let ground = &meadow.unwrap().ground;
        let neutral = crate::world::Ground {
            frozen: true,
            ..crate::world::Ground::of(ground.surface, ground.sub_surface)
        };
        assert_eq!(*ground, neutral);
    }

    #[test]
    fn a_relief_reads_each_of_its_operators_and_none_is_the_land_as_it_is() {
        let file = biome(
            "test_mesa",
            "relief: (
                amplitude: 0.8, offset: 4,
                plateau: (from: 70, height: 88),
                canyons: (depth: 16, width: 20),
                terraces: (step: 5, sharpness: 0.8),
                dunes: (height: 6, wavelength: 40),
                spires: (chance: 0.2, height: 30, radius: 5),
            )",
        );
        let folder = game_folder_with(&file);
        let content = Content::load(folder.path()).unwrap();
        let find = |key: &str| content.biomes.iter().find(|def| def.key == key).unwrap();
        let relief = &find("rustcraft:test_mesa").relief;
        assert!(relief.amplitude < 1.0 && relief.offset > 0.0);
        assert!(relief.plateau.is_some() && relief.canyons.is_some());
        assert!(relief.terraces.is_some() && relief.dunes.is_some() && relief.spires.is_some());
        // a biome that says none keeps the land as it is
        let file = biome("test_meadow", "");
        let folder = game_folder_with(&file);
        let content = Content::load(folder.path()).unwrap();
        assert!(content
            .biomes
            .iter()
            .find(|def| def.key == "rustcraft:test_meadow")
            .unwrap()
            .relief
            .is_neutral());
    }

    #[test]
    fn altitude_variants_that_loop_are_refused() {
        let file = r#"(biomes: {
            "test_a": (name: "A", altitude_variants: [(90, "test_b")]),
            "test_b": (name: "B", altitude_variants: [(120, "test_a")]),
        })"#;
        let folder = game_folder_with(file);
        let error = Content::load(folder.path()).unwrap_err();
        assert!(error.reason.contains("lead back"), "{error}");
    }

    #[test]
    fn a_chance_is_one_number_or_grows_from_the_edge_to_the_heart() {
        let file = biome(
            "test_meadow",
            "flora: (tall_grass: 0.2, ferns: (0.0, 0.1), trees: [(Oak, (0.01, 0.05))])",
        );
        let folder = game_folder_with(&file);
        let content = Content::load(folder.path()).unwrap();
        let meadow = content
            .biomes
            .iter()
            .find(|def| def.key == "rustcraft:test_meadow")
            .unwrap();
        assert_eq!(meadow.flora.tall_grass.edge, meadow.flora.tall_grass.heart);
        assert!(meadow.flora.ferns.edge < meadow.flora.ferns.heart);
        assert!(meadow.flora.trees[0].1.edge < meadow.flora.trees[0].1.heart);
    }

    #[test]
    fn a_pack_adds_biomes_after_the_base_game_and_changes_one_in_its_place() {
        let game = Content::load(&game_folder()).unwrap();
        let first = &game.biomes[0];
        let changed = first.key.strip_prefix("rustcraft:").unwrap();
        let file = format!(
            r#"(biomes: {{
                "mypack:zeta": (name: "Zeta", climate: [()], priority: 9),
                "mypack:alpha": (name: "Alpha", sub_biomes: [("{changed}", 0.5)]),
                "{changed}": (name: "Changed", climate: [(humidity: (0.9, 1.0))]),
            }})"#
        );
        let (_content, base) = content_with_packs(&[("mypack", "biomes.ron", &file)]);
        let (content, ..) = Content::load_packs(&base, None).unwrap();
        let base_count = game.biomes.len();
        // the base game's first, in their order, the one changed in its place
        assert_eq!(content.biomes[0].key, first.key);
        assert_eq!(content.biomes[0].name, "Changed");
        for (ours, theirs) in content.biomes[1..base_count].iter().zip(&game.biomes[1..]) {
            assert_eq!(ours, theirs);
        }
        // the pack's after, by key
        let added: Vec<&str> = content.biomes[base_count..]
            .iter()
            .map(|def| def.key.as_str())
            .collect();
        assert_eq!(added, ["mypack:alpha", "mypack:zeta"]);
        let biomes = crate::world::Biomes::from_defs(content.biomes.clone()).unwrap();
        let zeta = biomes.id("mypack:zeta").unwrap();
        assert_eq!(zeta, BiomeId(base_count as u16 + 1));
        assert_eq!(biomes.pick(&ClimatePoint::default(), 0.5).biome, zeta);
    }

    #[test]
    fn a_pack_biome_is_refused_with_the_pack_file() {
        let file = biome("mypack:zeta", r#"ground: (sub_surface: "stoen")"#);
        let (_content, base) = content_with_packs(&[("mypack", "biomes.ron", &file)]);
        let error = Content::load_packs(&base, None).unwrap_err();
        assert!(error.file.ends_with("mypack/biomes.ron"), "{error}");
        assert!(error.reason.contains("mypack:zeta"), "{error}");
    }

    #[test]
    fn the_biomes_go_over_the_wire_with_the_content() {
        let content = Content::load(&game_folder()).unwrap();
        let sent = bincode::serialize(&content).unwrap();
        let received: Content = bincode::deserialize(&sent).unwrap();
        assert_eq!(received.biomes, content.biomes);
        assert!(received.same_properties(&content));
    }
}
