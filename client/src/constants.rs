pub const INTERACTION_DISTANCE: f32 = 7.;
pub const BASE_ROUGHNESS: f32 = 0.6;
pub const BASE_SPECULAR_HIGHLIGHT: f32 = 0.;

/// The render distance of a new player, in chunks: Minecraft's, in release. A debug build
/// generates and meshes too slowly for more than 2.
pub const DEFAULT_CHUNK_RENDER_DISTANCE_RADIUS: u32 = if cfg!(debug_assertions) { 2 } else { 12 };
/// The largest render distance the player may choose, in chunks: the chunks within 64 are
/// 129² columns of 17 chunks (`shared::world::MAX_VERTICAL_RENDER_DISTANCE`), 282897 chunks. The
/// server of a world grants it.
pub const MAX_CHUNK_RENDER_DISTANCE_RADIUS: u32 = 64;

pub const MAX_HOTBAR_SLOTS: u32 = shared::HOTBAR_SLOTS;

pub const SAVE_PATH: &str = "saves/";
pub const SERVER_LIST_SAVE_NAME: &str = "servers.ron";
/// The signed-in account of the hub: its session token and device key, so it is private.
pub const ACCOUNT_PATH: &str = "account.ron";
pub const BINDS_PATH: &str = "keybindings.ron";
pub const KEY_NAMES_PATH: &str = "key_names.ron";
pub const AUDIO_SETTINGS_PATH: &str = "audio.ron";
pub const INTERFACE_SETTINGS_PATH: &str = "interface.ron";
pub const VIEW_SETTINGS_PATH: &str = "view.ron";
pub const VIDEO_SETTINGS_PATH: &str = "video.ron";
pub const ITEM_BROWSER_PATH: &str = "item_browser.ron";
pub const PLAYER_NAME_PATH: &str = "player.ron";
/// The skin the player chose (`player::skin`).
pub const SKIN_SETTINGS_PATH: &str = "skin.ron";
/// The folder of the skins the player imported, in the game folder.
pub const CUSTOM_SKINS_PATH: &str = "skins/";

pub const GRASS_COLOR: [f32; 4] = [0.1, 1.0, 0.3, 1.0];
/// The tint of the grey texture of the water: Minecraft's default water colour, #3F76E4, in
/// linear space as a vertex colour is.
pub const WATER_COLOR: [f32; 4] = [0.05, 0.181, 0.776, 1.0];

pub const TEXTURE_PATH_BASE: &str = "graphics/base_textures/";
pub const TEXTURE_PATH_CUSTOM: &str = "graphics/custom_textures/";
