//! What the device the client runs on is played with. `web::IS_WEB` says what a page lacks (files,
//! a server of its own, quitting); this says how the player holds the game.

/// Whether the client runs on Android, a phone or a tablet (`crates/android`).
pub const IS_ANDROID: bool = cfg!(target_os = "android");

/// Whether the fingers are the input the device is played with first: the touch controls show
/// from the start, before any touch, and the hints of keyboard keys are left out.
pub const TOUCH_FIRST: bool = IS_ANDROID;
