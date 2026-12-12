use bevy::prelude::*;
use shared::features::ids;
use shared::messages::PlayerSpawnEvent;
use shared::players::{Inventory, Player, ViewMode};

use crate::features::feature_enabled;
use crate::state::{GameSet, GameState};

pub mod accessories;
mod air_moves;
pub mod armour;
pub mod blows;
pub mod burst;
pub mod compass;
mod controller;
pub mod cosmetics;
pub mod duel;
mod dust;
pub mod eating;
pub mod embers;
pub mod ether;
pub mod figures;
pub mod ghost;
pub mod grapple;
pub mod hand;
mod hurt;
mod interactions;
pub mod interpolation;
pub mod killcam;
pub(crate) mod labels;
pub mod mod_rules;
pub mod model;
pub mod off_hand;
mod pick;
pub mod sim_clock;
pub mod skin;
pub mod smoothing;
mod stance;
mod trails;
mod update;
pub mod zipline;

pub use controller::*;
pub use hurt::*;
pub use interactions::*;
pub use labels::*;
pub use pick::*;
pub use stance::*;
pub use update::*;

/// The local player and the other players: their spawn, movement, prediction and labels.
pub fn player_plugin(app: &mut App) {
    hurt_plugin(app);
    app.init_resource::<compass::LairPlace>()
        .init_resource::<compass::CompassNeedle>()
        .init_resource::<compass::HomeNeedle>()
        .init_resource::<hand::ViewModelMaterials>()
        .init_resource::<eating::Crumbs>()
        .init_resource::<dust::Dust>()
        .init_resource::<air_moves::AirAssets>()
        .init_resource::<embers::Embers>()
        .init_resource::<grapple::ChainAssets>()
        .init_resource::<ether::EtherLooks>()
        .init_resource::<zipline::CarryAssets>()
        .init_resource::<cosmetics::PlayerLooks>()
        .init_resource::<labels::PlayerTeams>()
        .init_resource::<cosmetics::MoteAssets>()
        .init_resource::<figures::Figures>()
        .init_resource::<blows::ViewHold>()
        .init_resource::<blows::LocalSwingClock>()
        .init_resource::<trails::TrailLooks>()
        .init_resource::<burst::BurstLooks>()
        .add_message::<burst::PlayerSlainSeen>()
        .add_message::<blows::LocalSwing>()
        .add_message::<blows::Swung>()
        .init_resource::<duel::Duels>()
        .init_resource::<duel::Highlights>()
        .add_message::<duel::Highlight>()
        .add_systems(OnEnter(GameState::PreGameLoading), blows::forget_held_view)
        .init_resource::<killcam::Tape>()
        .init_resource::<killcam::Killcam>()
        .add_systems(OnEnter(GameState::PreGameLoading), duel::forget_duels)
        .add_systems(
            OnEnter(GameState::PreGameLoading),
            killcam::forget_the_killcam,
        )
        .init_resource::<smoothing::DrawnVisualError>()
        // The fixed step of the local player, and the keys of the frames between two steps
        .init_resource::<sim_clock::SimClock>()
        .init_resource::<sim_clock::LatchedInput>()
        .init_resource::<smoothing::StepBack>()
        .add_systems(
            OnEnter(GameState::PreGameLoading),
            sim_clock::reset_sim_clock,
        )
        .add_systems(
            Update,
            (
                sim_clock::stamp_subtick.in_set(GameSet::Input),
                outline_aimed_block
                    .after(GameSet::Input)
                    .before(GameSet::Simulation)
                    .run_if(not(crate::camera::staging::camera_is_away)),
            )
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Last,
            sim_clock::latch_frame_input.run_if(in_state(GameState::Game)),
        )
        // The camera drawn held and kicked by the blows is given back before the others drawn
        // in `Update` are (`camera::spawn`), and before the roll of a hurt is taken off; then
        // the gap of a correction, drawn under the hold
        .add_systems(
            First,
            (
                blows::give_the_held_view_back
                    .before(untilt_camera)
                    .before(crate::camera::staging::give_the_staged_eye_back),
                smoothing::give_the_visual_error_back
                    .after(blows::give_the_held_view_back)
                    .before(crate::camera::staging::give_the_staged_eye_back),
            ),
        )
        .add_systems(
            PostUpdate,
            (
                smoothing::draw_the_visual_error
                    .before(blows::draw_the_held_view)
                    .run_if(in_state(GameState::Game)),
                blows::draw_the_held_view
                    .after(tilt_camera)
                    .run_if(in_state(GameState::Game)),
            )
                .before(bevy::transform::TransformSystems::Propagate),
        )
        .insert_resource(ViewMode::FirstPerson)
        .insert_resource(Inventory::new())
        .add_message::<PlayerSpawnEvent>()
        .init_resource::<PlayerNews>()
        .init_resource::<OwnSync>()
        .init_resource::<crate::world::prediction::BlockPredictionLedger>()
        .add_systems(
            OnEnter(GameState::PreGameLoading),
            (
                forget_player_news,
                crate::world::prediction::forget_block_predictions,
            ),
        )
        .add_message::<LocalPlayerMoved>()
        .add_message::<InventoryActionPredicted>()
        .add_message::<ghost::GhostUpdate>()
        .init_resource::<interpolation::RemoteClock>()
        .add_systems(
            OnEnter(GameState::PreGameLoading),
            interpolation::forget_remote_clock,
        )
        .add_systems(
            Update,
            spawn_players_system.run_if(in_state(GameState::PreGameLoading)),
        )
        .add_systems(
            Update,
            first_and_third_person_view_system
                .after(GameSet::UiMode)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                spawn_players_system,
                labels::label_levels_system,
                labels::label_titles_system,
                labels::label_friends_system,
            )
                .chain()
                .run_if(in_state(GameState::Game)),
        )
        // Once the camera and the bodies moved, and before the layout: a plate stands over its
        // head in the frame drawn, not one frame behind
        .add_systems(
            PostUpdate,
            (player_labels_system, labels::paint_plates_system)
                .chain()
                .before(bevy::ui::UiSystems::Prepare)
                .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                cosmetics::draw_player_cosmetics,
                cosmetics::draw_feathers,
                cosmetics::move_motes,
            )
                .chain()
                .after(GameSet::Reconciliation)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            update_frame_inputs_system
                .in_set(GameSet::Input)
                .run_if(in_state(GameState::Game)),
        )
        .init_resource::<mod_rules::ModBuildZones>()
        .add_systems(
            OnEnter(GameState::PreGameLoading),
            mod_rules::forget_build_zones,
        )
        .add_systems(
            Update,
            mod_rules::apply_mod_rules
                .after(GameSet::Input)
                .before(GameSet::Simulation)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                handle_block_interactions.run_if(not(crate::camera::staging::camera_is_away)),
                predict_inventory_system,
                player_movement_system,
            )
                .chain()
                .in_set(GameSet::Simulation)
                .run_if(in_state(GameState::Game))
                .run_if(local_player_is_simulated),
        )
        .add_systems(
            Update,
            update_players_system
                .in_set(GameSet::Reconciliation)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                detect_local_hurt,
                advance_hurt_feedback,
                update_hurt_vignette,
            )
                .chain()
                .after(GameSet::Reconciliation)
                .before(GameSet::Camera)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                // the others' crouch, swings and blows of the time they are drawn at
                crouch_bodies_system.after(interpolation::interpolate_remote_players),
                fov_system,
                interpolation::interpolate_remote_players
                    .after(crate::mob::interpolate_mobs)
                    .before(model::animate_players_system),
                (
                    blows::see_swings,
                    blows::weigh_player_blows,
                    blows::weigh_mob_blows,
                    trails::start_trails,
                    duel::see_duels,
                )
                    .chain()
                    .after(interpolation::interpolate_remote_players)
                    .before(model::animate_players_system),
                turn_bodies_to_their_gravity
                    .after(interpolation::interpolate_remote_players)
                    .before(model::animate_players_system),
                model::animate_players_system,
            )
                .after(GameSet::Reconciliation)
                .before(GameSet::Camera)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                killcam::roll_the_killcam,
                ghost::apply_ghost_updates,
                ghost::unshade_ghosts,
                ghost::move_ghosts,
                figures::stand_figures.run_if(resource_changed::<figures::Figures>),
            )
                .chain()
                .after(GameSet::Reconciliation)
                .before(GameSet::Camera)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                compass::turn_the_needle,
                hand::track_the_local_held_item,
                hand::hold_items_in_hands,
                model::turn_the_guarding_wrists.after(ghost::move_ghosts),
                model::raise_the_shields.after(model::turn_the_guarding_wrists),
                hand::spawn_view_model,
                hand::move_the_hand,
                eating::bring_the_food_to_the_mouth,
                killcam::hold_the_killers_weapon.after(off_hand::move_the_off_hand),
                hand::stretch_the_view_model,
                hand::draw_held_items,
                hand::light_the_view_model,
            )
                .chain()
                .after(model::animate_players_system)
                .after(fov_system)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                off_hand::track_the_local_off_hand,
                off_hand::hold_items_in_off_hands,
                off_hand::spawn_off_hand_view_model,
                off_hand::move_the_off_hand,
            )
                .chain()
                .after(model::animate_players_system)
                // After the right hand's, which empties the unlit materials of a session before
                .after(hand::spawn_view_model)
                .before(hand::stretch_the_view_model)
                .before(hand::draw_held_items)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                armour::track_the_local_armour,
                armour::dress_models,
                armour::spread_wings,
                armour::spread_capes,
                accessories::track_the_local_accessories,
                accessories::dress_accessories,
            )
                .chain()
                .after(GameSet::Reconciliation)
                .before(GameSet::Camera)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                model::hide_bodies,
                (burst::burst_slain_players, burst::fly_bursts).chain(),
                model::hide_the_spectators,
                eating::throw_crumbs,
                dust::kick_up_dust,
                embers::throw_wing_embers,
                embers::show_thermals,
                grapple::draw_chains.run_if(feature_enabled(ids::TRAVERSAL)),
                zipline::draw_cables.run_if(feature_enabled(ids::TRAVERSAL)),
                zipline::show_bounces.run_if(feature_enabled(ids::TRAVERSAL)),
                air_moves::show_air_moves.run_if(feature_enabled(ids::AIR_MOBILITY)),
                trails::draw_trails,
                trails::glow_charges,
            )
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                ether::fade_ether,
                ether::show_fading_slabs,
                ether::show_blinks,
                ether::draw_columns,
            )
                .chain()
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            PreUpdate,
            pre_input_update_system.run_if(in_state(GameState::Game)),
        )
        .add_systems(
            OnTransition {
                exited: GameState::PreGameLoading,
                entered: GameState::Menu,
            },
            despawn_players,
        );
}

/// The players spawn on the loading screen and live until the game is left (`DespawnOnExit`).
/// Cancelling the loading screen never enters the game, so they and their labels are despawned
/// on that transition too: the next session would take its own player for one already there.
fn despawn_players(
    mut commands: Commands,
    players: Query<Entity, Or<(With<Player>, With<PlayerLabel>)>>,
) {
    for entity in &players {
        commands.entity(entity).despawn();
    }
}
