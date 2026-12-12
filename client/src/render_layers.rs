//! The render layers of the engine: which camera draws what. They belong to the rendering of
//! the world, not to any optional feature; the portals (`portal`) re-export them, as they were
//! first defined there.

/// The layer of the surfaces that show the view through a portal to the player's camera, its
/// only. The views seen by the portal cameras are on layers of their own (`portal::view_layer`).
pub const SURFACE_LAYER: usize = 1;
/// The layer of the local player's body in first person: the portal cameras' only, so that the
/// player sees itself through a portal but not from inside its body.
pub const BODY_LAYER: usize = 2;
/// The layer of the chunks the player has only for what a portal shows, beyond its own reach
/// (`world::rendering::portal_chunks_layers_system`): the portal cameras' only.
pub const PORTAL_CHUNKS_LAYER: usize = 3;
/// The layer of the arm and the item the player sees in its hand in first person
/// (`player::hand`): the player's camera's only, so that no portal shows them.
pub const VIEW_MODEL_LAYER: usize = 4;
/// The layer of the buckets of solid faces the player's camera sees from behind
/// (`world::rendering::SolidView`): every camera but the player's draws them, and the sky light
/// shadows them.
pub const TURNED_AWAY_LAYER: usize = 5;
/// The layer of what shows the work of Claude in the world (`ui::hud::claude::scene`): the
/// player's camera's only, so that the pictures Claude asks for (`ui::hud::claude::picture`)
/// never show its own spark and builders, nor do the portals. Far above the layers of the portals
/// (from 6, three a portal).
pub const CLAUDE_LAYER: usize = 60;
