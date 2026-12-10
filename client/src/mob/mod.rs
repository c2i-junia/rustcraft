use bevy::prelude::*;

use crate::state::GameState;

mod attitude;
mod culling;
mod dying;
mod fireball;
mod fishing;
mod giants;
mod hearts;
mod hurt;
mod leads;
mod models;
mod potions;
pub(crate) mod strikes;
mod sync;

pub use giants::BreakHush;
pub use hurt::MobHurt;
pub use sync::*;

/// The entity of a mob, which the maps draw.
#[derive(Debug, Component, Clone)]
pub struct MobRoot;

/// The mobs shown by the client: drawn from the server updates, moving smoothly between them,
/// playing the clip of what they do, flashing red when hurt, sparking at a special blow, and
/// falling on their side when killed.
pub fn mob_plugin(app: &mut App) {
    app.add_message::<MobHurt>()
        .add_message::<fishing::BobberBite>()
        .init_resource::<fishing::Bubbles>()
        .add_message::<potions::PotionBurst>()
        .init_resource::<potions::Drops>()
        .init_resource::<fireball::Embers>()
        .init_resource::<ClientMobs>()
        .init_resource::<MobEntities>()
        .init_resource::<models::MobAnimations>()
        .init_resource::<hurt::HurtMaterials>()
        .init_resource::<dying::Smoke>()
        .init_resource::<hearts::Hearts>()
        .init_resource::<strikes::StrikeSparks>()
        .init_resource::<giants::Booms>()
        .init_resource::<giants::BreakHush>()
        .init_resource::<giants::Dust>()
        .init_resource::<giants::BreathLook>()
        .add_message::<strikes::PlayerStruckSeen>()
        .add_observer(culling::mark_ready_models)
        .add_systems(
            Update,
            (
                (apply_mob_updates, attach_mob_models).chain(),
                (strikes::show_strikes, strikes::show_player_strikes).chain(),
                scale_mob_models,
                hearts::show_hearts,
                hurt::flash_hurt_mobs,
                hurt::flash_hurt_players,
                hurt::flash_hurt_replays,
                dying::fall_corpses,
                interpolate_mobs,
                attitude::tilt_flyers,
                place_ridden_mount,
                show_saddles,
                setup_mob_animators,
                (play_mob_clips, giants::pace_giant_clips).chain(),
                hold_struck_mobs,
                (culling::freeze_unseen_mobs, culling::shade_distant_mobs),
                fishing::show_bites,
                (potions::show_bursts, fireball::trail_fireballs),
                fishing::draw_lines,
                (
                    leads::draw_leads,
                    (
                        giants::feel_quakes,
                        giants::sound_booms,
                        giants::giant_voices,
                        giants::breathe_fire,
                    )
                        .chain(),
                ),
            )
                .chain()
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(OnExit(GameState::Game), forget_mobs)
        .add_systems(
            OnTransition {
                exited: GameState::PreGameLoading,
                entered: GameState::Menu,
            },
            forget_mobs,
        );
}
