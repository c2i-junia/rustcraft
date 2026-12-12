//! The interface settings the player chose, saved in `interface.ron` in the game folder.

use bevy::prelude::*;
use ron::{from_str, ser::PrettyConfig};
use serde::{Deserialize, Serialize};
use shared::GameFolderPaths;

use crate::constants::INTERFACE_SETTINGS_PATH;
use crate::i18n::{tr, Language};

/// The UI scale the player asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiScaleChoice {
    /// Follows the height of the window.
    #[default]
    Auto,
    X1,
    X1_5,
    X2,
    X3,
}

impl UiScaleChoice {
    pub const ALL: [UiScaleChoice; 5] = [
        UiScaleChoice::Auto,
        UiScaleChoice::X1,
        UiScaleChoice::X1_5,
        UiScaleChoice::X2,
        UiScaleChoice::X3,
    ];

    pub fn label(self) -> &'static str {
        match self {
            UiScaleChoice::Auto => tr("interface.ui_scale.auto"),
            UiScaleChoice::X1 => "1",
            UiScaleChoice::X1_5 => "1.5",
            UiScaleChoice::X2 => "2",
            UiScaleChoice::X3 => "3",
        }
    }

    /// The scale asked for, or `None` when the window height decides.
    pub fn factor(self) -> Option<f32> {
        match self {
            UiScaleChoice::Auto => None,
            UiScaleChoice::X1 => Some(1.0),
            UiScaleChoice::X1_5 => Some(1.5),
            UiScaleChoice::X2 => Some(2.0),
            UiScaleChoice::X3 => Some(3.0),
        }
    }
}

/// What the FPS counter in the top-right corner of the game shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FpsCounterChoice {
    #[default]
    Off,
    /// The frame rate alone.
    Number,
    /// The frame rate, over a graph of the frame times of the last seconds.
    Graph,
}

impl FpsCounterChoice {
    pub const ALL: [FpsCounterChoice; 3] = [
        FpsCounterChoice::Off,
        FpsCounterChoice::Number,
        FpsCounterChoice::Graph,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FpsCounterChoice::Off => tr("common.off"),
            FpsCounterChoice::Number => tr("interface.fps.number"),
            FpsCounterChoice::Graph => tr("interface.fps.graph"),
        }
    }

    /// The choice after this one, back to `Off` after the last.
    pub fn next(self) -> FpsCounterChoice {
        let index = FpsCounterChoice::ALL.iter().position(|&c| c == self);
        FpsCounterChoice::ALL[index.map_or(0, |i| (i + 1) % FpsCounterChoice::ALL.len())]
    }
}

/// Whether the minimap shows in the top-right corner of the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MinimapChoice {
    Off,
    #[default]
    On,
}

impl MinimapChoice {
    pub const ALL: [MinimapChoice; 2] = [MinimapChoice::Off, MinimapChoice::On];

    pub fn label(self) -> &'static str {
        match self {
            MinimapChoice::Off => tr("common.off"),
            MinimapChoice::On => tr("common.on"),
        }
    }
}

/// Whether the hints of the first minutes show (`hud::first_steps`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HintsChoice {
    Off,
    #[default]
    On,
}

impl HintsChoice {
    pub const ALL: [HintsChoice; 2] = [HintsChoice::Off, HintsChoice::On];

    pub fn label(self) -> &'static str {
        match self {
            HintsChoice::Off => tr("common.off"),
            HintsChoice::On => tr("common.on"),
        }
    }
}

/// Whether the way a press of jump would let the grapple's chain go along is drawn while the
/// player hangs from it (`hud::grapple_mark`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GrapplePreviewChoice {
    Off,
    #[default]
    On,
}

impl GrapplePreviewChoice {
    pub const ALL: [GrapplePreviewChoice; 2] =
        [GrapplePreviewChoice::Off, GrapplePreviewChoice::On];

    pub fn label(self) -> &'static str {
        match self {
            GrapplePreviewChoice::Off => tr("common.off"),
            GrapplePreviewChoice::On => tr("common.on"),
        }
    }
}

/// Whether the work of Claude shows in the world: its spark, the builders of its agents, their
/// beams and sites, their marks on the minimap and their sounds (`hud::claude::scene`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClaudeInWorldChoice {
    Off,
    #[default]
    On,
}

impl ClaudeInWorldChoice {
    pub const ALL: [ClaudeInWorldChoice; 2] = [ClaudeInWorldChoice::Off, ClaudeInWorldChoice::On];

    pub fn label(self) -> &'static str {
        match self {
            ClaudeInWorldChoice::Off => tr("common.off"),
            ClaudeInWorldChoice::On => tr("common.on"),
        }
    }
}

/// The choices of the developer mode control (`InterfaceSettings::developer_mode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeveloperModeChoice {
    #[default]
    Off,
    On,
}

impl DeveloperModeChoice {
    pub const ALL: [DeveloperModeChoice; 2] = [DeveloperModeChoice::Off, DeveloperModeChoice::On];

    pub fn label(self) -> &'static str {
        match self {
            DeveloperModeChoice::Off => tr("common.off"),
            DeveloperModeChoice::On => tr("common.on"),
        }
    }
}

/// Whether the Mouse Tweaks gestures work in the inventory: Shift+drag quick-moves every cell
/// the pointer enters, and a notch of the wheel over a stack moves one item of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InventoryTweaksChoice {
    Off,
    #[default]
    On,
}

impl InventoryTweaksChoice {
    pub const ALL: [InventoryTweaksChoice; 2] =
        [InventoryTweaksChoice::Off, InventoryTweaksChoice::On];

    pub fn label(self) -> &'static str {
        match self {
            InventoryTweaksChoice::Off => tr("common.off"),
            InventoryTweaksChoice::On => tr("common.on"),
        }
    }
}

/// Which gauges of the HUD show, chosen on the HUD tab of the settings. A gauge whose module is
/// off in the world never shows, whatever this says (`hud::gauge_shown`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HudGaugeSettings {
    pub hearts: bool,
    pub armour: bool,
    pub hunger: bool,
    pub air: bool,
    pub experience: bool,
    pub ether: bool,
    pub wings: bool,
    pub ice_axes: bool,
    pub rocket_fuel: bool,
    pub jetpack_fuel: bool,
    /// The bottle of air of the space suit (`hud::bottle`).
    pub bottle: bool,
    pub accessory: bool,
    pub grapple_hint: bool,
    pub posture: bool,
}

impl Default for HudGaugeSettings {
    fn default() -> Self {
        Self::all_on()
    }
}

impl HudGaugeSettings {
    /// Every gauge shown.
    pub fn all_on() -> Self {
        Self {
            hearts: true,
            armour: true,
            hunger: true,
            air: true,
            experience: true,
            ether: true,
            wings: true,
            ice_axes: true,
            rocket_fuel: true,
            jetpack_fuel: true,
            bottle: true,
            accessory: true,
            grapple_hint: true,
            posture: true,
        }
    }

    /// The bars of survival only: hearts, armour, hunger, air and experience; the gauges of the
    /// moves, the accessories, magic and combat hidden.
    pub fn compact() -> Self {
        Self {
            ether: false,
            wings: false,
            ice_axes: false,
            rocket_fuel: false,
            jetpack_fuel: false,
            accessory: false,
            grapple_hint: false,
            posture: false,
            ..Self::all_on()
        }
    }
}

/// A gauge of the HUD the player may hide (`HudGaugeSettings`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudGauge {
    Hearts,
    Armour,
    Hunger,
    Air,
    Experience,
    Ether,
    Wings,
    IceAxes,
    RocketFuel,
    JetpackFuel,
    Bottle,
    Accessory,
    GrappleHint,
    Posture,
}

impl HudGauge {
    #[cfg(test)]
    pub const ALL: [HudGauge; 14] = [
        HudGauge::Hearts,
        HudGauge::Armour,
        HudGauge::Hunger,
        HudGauge::Air,
        HudGauge::Experience,
        HudGauge::Ether,
        HudGauge::Wings,
        HudGauge::IceAxes,
        HudGauge::RocketFuel,
        HudGauge::JetpackFuel,
        HudGauge::Bottle,
        HudGauge::Accessory,
        HudGauge::GrappleHint,
        HudGauge::Posture,
    ];

    pub fn label(self) -> &'static str {
        match self {
            HudGauge::Hearts => tr("settings.hud.hearts"),
            HudGauge::Armour => tr("settings.hud.armour"),
            HudGauge::Hunger => tr("settings.hud.hunger"),
            HudGauge::Air => tr("settings.hud.air"),
            HudGauge::Experience => tr("settings.hud.experience"),
            HudGauge::Ether => tr("settings.hud.ether"),
            HudGauge::Wings => tr("settings.hud.wings"),
            HudGauge::IceAxes => tr("settings.hud.ice_axes"),
            HudGauge::RocketFuel => tr("settings.hud.rocket_fuel"),
            HudGauge::JetpackFuel => tr("settings.hud.jetpack_fuel"),
            HudGauge::Bottle => tr("settings.hud.bottle"),
            HudGauge::Accessory => tr("settings.hud.accessory"),
            HudGauge::GrappleHint => tr("settings.hud.grapple_hint"),
            HudGauge::Posture => tr("settings.hud.posture"),
        }
    }

    /// The official module the gauge belongs to: off in the world, the gauge never shows.
    /// `None` for the gauges of the core.
    pub fn module(self) -> Option<&'static str> {
        use shared::features::ids;
        match self {
            HudGauge::Hearts
            | HudGauge::Armour
            | HudGauge::Air
            | HudGauge::Experience
            | HudGauge::Accessory => None,
            HudGauge::Hunger => Some(ids::SURVIVAL),
            HudGauge::Ether => Some(ids::MAGIC),
            HudGauge::Wings | HudGauge::RocketFuel | HudGauge::JetpackFuel => {
                Some(ids::AIR_MOBILITY)
            }
            HudGauge::IceAxes | HudGauge::GrappleHint => Some(ids::TRAVERSAL),
            HudGauge::Bottle => Some(ids::SPACE_LIVING),
            HudGauge::Posture => Some(ids::COMBAT),
        }
    }

    /// Whether the player shows the gauge.
    pub fn get(self, hud: &HudGaugeSettings) -> bool {
        let mut copy = *hud;
        *self.field(&mut copy)
    }

    /// Shows or hides the gauge.
    pub fn set(self, hud: &mut HudGaugeSettings, shown: bool) {
        *self.field(hud) = shown;
    }

    fn field(self, hud: &mut HudGaugeSettings) -> &mut bool {
        match self {
            HudGauge::Hearts => &mut hud.hearts,
            HudGauge::Armour => &mut hud.armour,
            HudGauge::Hunger => &mut hud.hunger,
            HudGauge::Air => &mut hud.air,
            HudGauge::Experience => &mut hud.experience,
            HudGauge::Ether => &mut hud.ether,
            HudGauge::Wings => &mut hud.wings,
            HudGauge::IceAxes => &mut hud.ice_axes,
            HudGauge::RocketFuel => &mut hud.rocket_fuel,
            HudGauge::JetpackFuel => &mut hud.jetpack_fuel,
            HudGauge::Bottle => &mut hud.bottle,
            HudGauge::Accessory => &mut hud.accessory,
            HudGauge::GrappleHint => &mut hud.grapple_hint,
            HudGauge::Posture => &mut hud.posture,
        }
    }

    /// Whether the gauge may show: the player did not hide it (`hud`, all shown when absent),
    /// and its module is on in the world (`features`, all on when absent).
    pub fn shown(
        self,
        hud: Option<&HudGaugeSettings>,
        features: Option<&shared::ActiveFeatures>,
    ) -> bool {
        hud.is_none_or(|hud| self.get(hud))
            && self
                .module()
                .is_none_or(|module| features.is_none_or(|features| features.is_enabled(module)))
    }
}

/// The interface settings, saved in `interface.ron`.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InterfaceSettings {
    pub ui_scale: UiScaleChoice,
    pub fps_counter: FpsCounterChoice,
    pub minimap: MinimapChoice,
    pub hints: HintsChoice,
    /// Chosen on the Controls tab.
    pub inventory_tweaks: InventoryTweaksChoice,
    /// Whether the way a jump would let go along shows on the grapple's chain.
    pub grapple_preview: GrapplePreviewChoice,
    /// Whether the work of Claude shows in the world.
    pub claude_in_world: ClaudeInWorldChoice,
    /// The language of the game; that of the system until the player chooses one.
    pub language: Option<Language>,
    /// Whether a friend coming online goes without a toast; chosen in the settings of the
    /// friends' screen (`crate::friends`).
    pub mute_friends_online: bool,
    /// Which gauges of the HUD show; all of them until the player hides some.
    pub hud: HudGaugeSettings,
    /// Whether the tools of those who build the game show (the mini-game bench, the performance
    /// reports); chosen on the Interface tab. Read it with `developer_mode`.
    pub developer_mode: bool,
}

/// Whether the work of Claude shows in the world: a run condition.
pub fn claude_in_world(settings: Res<InterfaceSettings>) -> bool {
    settings.claude_in_world == ClaudeInWorldChoice::On
}

/// Whether the developer mode is on: a run condition, for what only shows or works in it.
pub fn developer_mode(settings: Res<InterfaceSettings>) -> bool {
    settings.developer_mode
}

impl InterfaceSettings {
    /// The language the game is in: the one chosen, or that of the system. The tests run in
    /// English whatever the system.
    pub fn language(&self) -> Language {
        if cfg!(test) {
            return self.language.unwrap_or_default();
        }
        self.language.unwrap_or_else(Language::of_system)
    }
}

/// The saved settings, or the default ones when none were saved or the file cannot be read.
pub fn load_interface_settings(paths: &GameFolderPaths) -> InterfaceSettings {
    let path = paths.game_folder_path.join(INTERFACE_SETTINGS_PATH);
    crate::storage::read_to_string(&path)
        .ok()
        .and_then(|content| from_str(&content).ok())
        .unwrap_or_default()
}

/// Writes the settings to `interface.ron` in the game folder.
pub fn write_interface_settings(settings: &InterfaceSettings, paths: &GameFolderPaths) {
    let path = paths.game_folder_path.join(INTERFACE_SETTINGS_PATH);
    let serialized = match ron::ser::to_string_pretty(settings, PrettyConfig::new()) {
        Ok(serialized) => serialized,
        Err(e) => {
            error!("Failed to serialize the interface settings: {e}");
            return;
        }
    };
    match crate::storage::write(&path, serialized) {
        Ok(()) => info!("Interface settings saved to {path:?}"),
        Err(e) => error!("Failed to save the interface settings to {path:?}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_paths(name: &str) -> GameFolderPaths {
        let dir = std::env::temp_dir().join(format!("rustcraft-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        GameFolderPaths {
            game_folder_path: dir.clone(),
            assets_folder_path: dir.join("assets"),
        }
    }

    #[test]
    fn the_interface_settings_are_saved_and_loaded_back() {
        let paths = temp_paths("interface-roundtrip");
        let settings = InterfaceSettings {
            ui_scale: UiScaleChoice::X1_5,
            fps_counter: FpsCounterChoice::Graph,
            minimap: MinimapChoice::Off,
            hints: HintsChoice::Off,
            inventory_tweaks: InventoryTweaksChoice::Off,
            grapple_preview: GrapplePreviewChoice::Off,
            claude_in_world: ClaudeInWorldChoice::Off,
            language: Some(Language::French),
            mute_friends_online: true,
            hud: HudGaugeSettings::compact(),
            developer_mode: true,
        };
        write_interface_settings(&settings, &paths);
        let reloaded = load_interface_settings(&paths);
        fs::remove_dir_all(&paths.game_folder_path).unwrap();
        assert_eq!(reloaded, settings);
    }

    #[test]
    fn a_missing_or_unreadable_interface_file_gives_auto() {
        let paths = temp_paths("interface-unreadable");
        let file = paths.game_folder_path.join(INTERFACE_SETTINGS_PATH);
        assert_eq!(
            load_interface_settings(&paths).ui_scale,
            UiScaleChoice::Auto
        );
        for (content, expected) in [
            ("garbage", UiScaleChoice::Auto),
            ("()", UiScaleChoice::Auto),
            ("(ui_scale: X2)", UiScaleChoice::X2),
        ] {
            fs::write(&file, content).unwrap();
            assert_eq!(
                load_interface_settings(&paths).ui_scale,
                expected,
                "{content}"
            );
        }
        fs::remove_dir_all(&paths.game_folder_path).unwrap();
    }

    #[test]
    fn the_minimap_shows_unless_saved_off() {
        let paths = temp_paths("interface-minimap");
        let file = paths.game_folder_path.join(INTERFACE_SETTINGS_PATH);
        assert_eq!(load_interface_settings(&paths).minimap, MinimapChoice::On);
        for (content, expected) in [
            // a file saved before the minimap existed
            ("(ui_scale: X2, fps_counter: Graph)", MinimapChoice::On),
            ("(minimap: Off)", MinimapChoice::Off),
        ] {
            fs::write(&file, content).unwrap();
            assert_eq!(
                load_interface_settings(&paths).minimap,
                expected,
                "{content}"
            );
        }
        fs::remove_dir_all(&paths.game_folder_path).unwrap();
    }

    #[test]
    fn every_hud_gauge_shows_unless_saved_off() {
        let old: InterfaceSettings = from_str("(ui_scale: X2, minimap: Off)").unwrap();
        assert_eq!(
            old.hud,
            HudGaugeSettings::all_on(),
            "a file saved before the gauges"
        );
        let some: InterfaceSettings = from_str("(hud: (ether: false))").unwrap();
        assert_eq!(
            some.hud,
            HudGaugeSettings {
                ether: false,
                ..HudGaugeSettings::all_on()
            }
        );
        let compact = HudGaugeSettings::compact();
        assert!(compact.hearts && compact.armour && compact.hunger && compact.air);
        assert!(compact.experience && !compact.wings && !compact.ether && !compact.posture);
    }

    #[test]
    fn a_gauge_shows_unless_hidden_or_its_module_is_off() {
        let all = HudGaugeSettings::all_on();
        for gauge in HudGauge::ALL {
            assert!(gauge.shown(None, None), "{gauge:?}");
            assert!(gauge.shown(Some(&all), None), "{gauge:?}");
            let mut hidden = all;
            gauge.set(&mut hidden, false);
            assert!(!gauge.get(&hidden) && !gauge.shown(Some(&hidden), None));
        }
        let mut features = shared::ActiveFeatures::all_default();
        assert!(HudGauge::Ether.shown(Some(&all), Some(&features)));
        features
            .enabled_modules
            .remove(shared::features::ids::MAGIC);
        assert!(!HudGauge::Ether.shown(Some(&all), Some(&features)));
        assert!(HudGauge::Hearts.shown(Some(&all), Some(&features)));
    }

    #[test]
    fn the_inventory_tweaks_are_on_unless_saved_off() {
        let paths = temp_paths("interface-tweaks");
        let file = paths.game_folder_path.join(INTERFACE_SETTINGS_PATH);
        assert_eq!(
            load_interface_settings(&paths).inventory_tweaks,
            InventoryTweaksChoice::On
        );
        for (content, expected) in [
            // a file saved before the tweaks existed
            ("(ui_scale: X2, minimap: Off)", InventoryTweaksChoice::On),
            ("(inventory_tweaks: Off)", InventoryTweaksChoice::Off),
        ] {
            fs::write(&file, content).unwrap();
            assert_eq!(
                load_interface_settings(&paths).inventory_tweaks,
                expected,
                "{content}"
            );
        }
        fs::remove_dir_all(&paths.game_folder_path).unwrap();
    }

    #[test]
    fn the_developer_mode_is_off_unless_saved_on() {
        assert!(!InterfaceSettings::default().developer_mode);
        // a file saved before the developer mode existed
        let old: InterfaceSettings = from_str("(ui_scale: X2, minimap: Off)").unwrap();
        assert!(!old.developer_mode);
        let on: InterfaceSettings = from_str("(developer_mode: true)").unwrap();
        assert!(on.developer_mode);
    }

    #[test]
    fn the_fps_counter_choices_go_round() {
        use FpsCounterChoice::*;
        assert_eq!(Off.next(), Number);
        assert_eq!(Number.next(), Graph);
        assert_eq!(Graph.next(), Off);
    }

    #[test]
    fn the_fps_counter_is_off_unless_saved_on() {
        let paths = temp_paths("interface-fps");
        let file = paths.game_folder_path.join(INTERFACE_SETTINGS_PATH);
        for (content, expected) in [
            ("(ui_scale: X2)", FpsCounterChoice::Off),
            ("(fps_counter: Number)", FpsCounterChoice::Number),
            ("(fps_counter: Graph)", FpsCounterChoice::Graph),
        ] {
            fs::write(&file, content).unwrap();
            assert_eq!(
                load_interface_settings(&paths).fps_counter,
                expected,
                "{content}"
            );
        }
        fs::remove_dir_all(&paths.game_folder_path).unwrap();
    }
}
