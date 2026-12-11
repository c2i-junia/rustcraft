use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::pbr::wireframe::{WireframeConfig, WireframePlugin};
use bevy::platform::collections::HashSet;
use bevy::prelude::*;

use crate::state::{GameSet, GameState};
use crate::ui::hud::chat::*;
use crate::ui::hud::chat_completion::chat_completion_plugin;
use crate::ui::hud::corner::{spawn_top_left_column, spawn_top_right_column};
use crate::ui::hud::debug::*;
use crate::ui::hud::fps_counter::{
    cycle_fps_counter_system, draw_fps_graph, record_frame_time, reset_frame_times,
    show_fps_counter, spawn_fps_counter, spawn_frame_bars, FrameTimes,
};
use crate::ui::hud::hotbar::{
    select_hotbar_slot_with_keys, select_hotbar_slot_with_wheel, show_selected_item_name, Hotbar,
};
use crate::ui::hud::minimap::{minimap_plugin, spawn_minimap};
use crate::ui::hud::reticle::spawn_reticle;
use crate::ui::menus::death::death_plugin;
use crate::ui::menus::pause::pause_plugin;
use crate::ui::theme;
use bevy::ui::UiSystems;

pub mod accessory_feedback;
pub mod action_bar;
pub mod active_accessory;
pub mod air;
pub mod armour;
pub mod boss;
pub mod burning;
pub mod chat;
pub mod chat_completion;
pub mod claude;
pub mod codex;
pub mod corner;
pub mod debug;
pub mod duel_bars;
pub mod effects;
pub mod experience;
pub mod first_steps;
pub mod flight;
pub mod food;
pub mod fps_counter;
pub mod gauges;
pub mod grapple_mark;
pub mod health;
pub mod highlights;
pub mod hit_marker;
pub mod hotbar;
pub mod inventory;
pub mod item_browser;
pub mod jetpack_fuel;
// Space living: the bottle of the space suit
pub mod bottle;
pub mod minimap;
pub mod mount;
pub mod party;
pub mod progress;
pub mod recharge;
pub mod reticle;
pub mod rocket_fuel;
pub mod round_hud;
pub mod round_intro;
pub mod shot;
pub mod sidebar;
pub mod sign;
pub mod sleep;
pub mod spectator;
pub mod stamina;
pub mod title;
mod ui_mode;
pub mod waiting_room;
pub mod weight;
pub mod wings;

pub use inventory::*;
pub use ui_mode::*;

/// Everything drawn over the game: reticle, hotbar, inventory, chat, pause menu, minimap, FPS
/// counter and the debug overlays.
pub fn hud_plugin(app: &mut App) {
    app.add_plugins(FrameTimeDiagnosticsPlugin::default())
        .add_plugins(WireframePlugin::default())
        .add_plugins(claude::claude_threads_plugin);
    debug::blocks::check_wireframes_only_when_drawn(app);
    app.insert_resource(BlockDebugWireframeSettings { is_enabled: false })
        .insert_resource(WireframeConfig {
            // The global wireframe config enables drawing of wireframes on every mesh,
            // except those with `NoWireframe`. Meshes with `Wireframe` will always have a wireframe,
            // regardless of the global configuration.
            global: false,
            // Controls the default color of all wireframes. Used as the default color for global wireframes.
            // Can be changed per mesh using the `WireframeColor` component.
            default_color: theme::wireframe(),
            ..default()
        })
        .insert_resource(UIMode::Closed)
        .insert_resource(DebugOptions::default())
        .init_resource::<DebugMode>()
        .init_resource::<FrameTimes>()
        .init_resource::<FrameRate>()
        .init_resource::<CellGestures>()
        .init_resource::<GridGhost>()
        .init_resource::<OpenTrade>()
        .add_message::<TradeUpdated>()
        .add_message::<accessory_feedback::BuckleUsed>()
        .add_systems(OnEnter(GameState::Game), reset_trade)
        // The chat keeps its lines when the HUD is spawned again: it stays out of `SpawnHud`.
        // Both are spawned under the loading card, hidden, and shown with the game
        .add_systems(
            Update,
            spawn_hud_under_the_card
                .run_if(in_state(GameState::PreGameLoading))
                .run_if(not(resource_exists::<HudUnderTheCard>)),
        )
        .add_systems(OnEnter(GameState::Game), show_the_hud)
        .add_systems(
            OnTransition {
                exited: GameState::PreGameLoading,
                entered: GameState::Menu,
            },
            forget_the_hud_under_the_card,
        )
        .add_systems(
            SpawnHud,
            (
                spawn_reticle,
                grapple_mark::spawn_grapple_mark,
                recharge::spawn_recharge_gauge,
                // The column first, then what it holds, in order from the top
                spawn_top_left_column,
                setup_hud,
                effects::spawn_effects_column,
                weight::spawn_weight_cue,
                party::spawn_party_panel,
            )
                .chain(),
        )
        .init_resource::<recharge::LocalRecharge>()
        .add_message::<crate::player::blows::LocalSwing>()
        .init_resource::<recharge::ModCooldowns>()
        .add_systems(
            OnEnter(GameState::Game),
            |mut recharge: ResMut<recharge::LocalRecharge>,
             mut cooldowns: ResMut<recharge::ModCooldowns>| {
                *recharge = default();
                *cooldowns = default();
            },
        )
        .add_systems(
            Update,
            (
                recharge::track_recharge
                    .after(GameSet::Input)
                    .before(GameSet::Reconciliation)
                    .run_if(crate::player::local_player_is_simulated),
                recharge::update_recharge_gauge.after(GameSet::Reconciliation),
                recharge::update_posture_gauge.after(GameSet::Reconciliation),
            )
                .chain()
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            SpawnHud,
            (
                setup_inventory,
                experience::spawn_experience_bar,
                health::spawn_health_bar,
                armour::spawn_armour_bar,
                food::spawn_food_bar,
                air::spawn_air_bar,
                wings::spawn_flaps_bar,
                stamina::spawn_stamina_gauge,
                rocket_fuel::spawn_rocket_fuel_gauge,
                jetpack_fuel::spawn_jetpack_fuel_gauge,
                bottle::spawn_bottle_gauge,
                active_accessory::spawn_active_accessory,
            )
                .chain(),
        )
        .add_systems(SpawnHud, setup_chunk_ghost)
        .add_systems(SpawnHud, burning::spawn_burning_flames)
        .add_systems(SpawnHud, sleep::spawn_sleep_veil)
        .add_systems(
            SpawnHud,
            (
                mount::spawn_mount_line,
                flight::spawn_flight_panel,
                flight::marks::spawn_flight_marks,
            ),
        )
        .add_systems(SpawnHud, hit_marker::spawn_hit_marks)
        .add_systems(
            Update,
            (hit_marker::mark_hits, hit_marker::show_hit_marks)
                .chain()
                .after(GameSet::Reconciliation)
                .run_if(in_state(GameState::Game)),
        )
        .init_resource::<highlights::HighlightFeed>()
        .add_systems(SpawnHud, highlights::spawn_highlight_feed)
        .add_systems(
            OnEnter(GameState::PreGameLoading),
            highlights::forget_highlight_feed,
        )
        .add_systems(
            Update,
            (
                duel_bars::show_duel_bars,
                highlights::feed_highlights,
                highlights::draw_highlight_feed,
            )
                .chain()
                .after(crate::player::duel::see_duels)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            effects::update_effects_column
                .after(GameSet::Reconciliation)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                mount::update_mount_line,
                flight::update_flight_panel,
                flight::schematic::update_schematic,
            )
                .after(GameSet::Reconciliation)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(OnEnter(GameState::Game), reset_frame_times)
        .add_systems(
            SpawnHud,
            (spawn_top_right_column, spawn_minimap, spawn_fps_counter).chain(),
        )
        .add_systems(
            Update,
            set_ui_mode
                .in_set(GameSet::UiMode)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                (
                    toggle_chat_system,
                    open_chat_on_slash,
                    display_chat_messages_system,
                )
                    .chain(),
                // Before the simulation, which predicts the clicks of the frame
                (
                    toggle_inventory_system,
                    follow_trade,
                    close_inventory_system,
                    (lay_out_inventory_root, sync_inventory_focus).chain(),
                    // Before a press on a cell cancels a drag, and before the drawer closes
                    throw_held_stack_system.before(item_browser::drawer_keys),
                    click_inventory_cells_system,
                    throw_carried_stack_system,
                    drag_inventory_cells_system,
                    shift_drag_inventory_cells_system,
                    wheel_inventory_cells_system,
                    display_inventory_system.run_if(inventory_display_stale),
                    (display_crafting_system, display_ejector_slots_system).chain(),
                    (show_armour_outlines, show_accessory_slots),
                    clear_grid_ghost,
                    show_grid_ghost,
                    (display_furnace_system, display_room_line_system),
                    display_engraving,
                    spawn_anvil_name_field,
                    display_anvil,
                    style_inventory_panel,
                )
                    .chain()
                    .before(GameSet::Simulation),
            )
                .after(GameSet::UiMode)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            PostUpdate,
            (
                // Idle but for the frame a trade closes
                display_trade
                    .before(UiSystems::Content)
                    .run_if(|trade: Res<OpenTrade>| trade.0.is_some() || trade.is_changed()),
                // before Bevy reads the font of the field and applies its edits
                match_the_field_font.before(UiSystems::Content),
                // the inventory opened or closed after `style_inventory_panel`
                lay_out_inventory_root.before(UiSystems::Layout),
                fit_chat_width.before(UiSystems::Layout),
                settle_chat_scroll.after(UiSystems::Layout),
                // after Bevy lays the lines out, which empties their selection
                show_the_log_selection.after(bevy::ui::widget::text_system),
            )
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            // `update_frame_inputs_system` sends the selected slot to the server
            (
                select_hotbar_slot_with_keys,
                select_hotbar_slot_with_wheel,
                crate::player::pick_block_system
                    .run_if(not(crate::camera::staging::camera_is_away)),
                // From the slot selected in this frame
                drop_selected_item_system,
                swap_hands_system,
                show_selected_item_name,
            )
                .chain()
                .after(GameSet::UiMode)
                .before(GameSet::Input)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            (
                fps_text_update_system.run_if(fps_text_shown),
                show_fps_counter,
                (record_frame_time, spawn_frame_bars, draw_fps_graph).chain(),
                average_frame_rate.before(fps_text_update_system),
                // The texts of the overlay are written only while it is shown
                spawn_graph_bars.before(write_performance),
                (
                    write_performance.after(record_frame_time),
                    write_adaptive_quality,
                    write_position,
                    write_world,
                    // Aimed from the camera as the game knows it, before it may be drawn
                    // through a portal (`draw_the_eye_through_portals`), as the hand aims
                    write_target.before(GameSet::Camera),
                    write_network,
                    show_debug_mode.after(toggle_hud_system),
                )
                    .run_if(debug_overlay_shown),
                chunk_ghost_update_system,
                raycast_debug_update_system.before(GameSet::Camera),
            )
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            // The game keys wait while a dialog is open or the player types
            (
                toggle_chunk_debug_mode_system,
                toggle_raycast_debug_mode_system,
                toggle_hud_system,
                cycle_fps_counter_system,
                toggle_wireframe_system,
            )
                .after(GameSet::UiMode)
                .run_if(in_state(GameState::Game).and_then(in_gameplay)),
        )
        .add_systems(
            PostUpdate,
            lay_out_debug_overlay
                .before(UiSystems::Layout)
                .run_if(in_state(GameState::Game)),
        );
    app.add_systems(
        Update,
        // The prediction of the frame knows what was refused; the audio hears it after
        report_refused_actions
            .after(GameSet::Simulation)
            .before(GameSet::Reconciliation)
            .run_if(in_state(GameState::Game)),
    );
    app.add_systems(
        Update,
        (
            experience::update_experience_bar,
            health::update_health_bar,
            armour::update_armour_bar,
            health::raise_item_name_over_the_hearts,
            food::update_food_bar,
            air::update_air_bar,
            wings::update_flaps_bar,
            stamina::update_stamina_gauge,
            rocket_fuel::update_rocket_fuel_gauge,
            jetpack_fuel::update_jetpack_fuel_gauge,
            bottle::update_bottle_gauge,
            weight::update_weight_cue,
            active_accessory::update_active_accessory,
            accessory_feedback::tell_new_moves,
            accessory_feedback::tell_buckles,
            burning::update_burning_flames,
            sleep::update_sleep_veil,
        )
            .chain()
            .after(GameSet::Reconciliation)
            .run_if(in_state(GameState::Game)),
    );
    // Once the camera moved, and before the layout: the mark stays on its point as it turns
    grapple_mark::grapple_mark_plugin(app);
    app.add_systems(
        PostUpdate,
        (
            grapple_mark::show_grapple_mark,
            flight::marks::show_flight_marks,
        )
            .before(bevy::ui::UiSystems::Prepare)
            .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate)
            .run_if(in_state(GameState::Game)),
    );
    app.init_resource::<title::ModTitle>().add_systems(
        Update,
        (title::show_title, title::fade_title)
            .chain()
            .run_if(in_state(GameState::Game)),
    );
    app.init_resource::<sidebar::ModSidebar>()
        .add_systems(SpawnHud, sidebar::spawn_sidebar)
        .add_systems(
            Update,
            (
                sidebar::draw_sidebar,
                sidebar::keep_sidebar_below_the_corner,
            )
                .run_if(in_state(GameState::Game)),
        );
    app.init_resource::<waiting_room::WaitingRoom>()
        .add_message::<waiting_room::WaitingRoomCommand>()
        .add_message::<waiting_room::WaitingRoomOption>()
        .add_systems(SpawnHud, waiting_room::spawn_waiting_room)
        .add_systems(
            Update,
            (
                waiting_room::draw_waiting_room,
                waiting_room::toggle_ready_with_the_key
                    .after(GameSet::UiMode)
                    .run_if(waiting_room::in_waiting_room),
                waiting_room::back_to_lobby_with_the_key.after(GameSet::UiMode),
                waiting_room::cycle_options_with_the_keys.after(GameSet::UiMode),
                waiting_room::send_waiting_room_commands,
                waiting_room::send_waiting_room_options,
            )
                .chain()
                .run_if(in_state(GameState::Game)),
        );
    app.init_resource::<party::PartyPanel>().add_systems(
        Update,
        party::draw_party_panel.run_if(in_state(GameState::Game)),
    );
    app.init_resource::<round_intro::RoundIntro>()
        .init_resource::<round_hud::RoundHud>()
        .init_resource::<round_hud::RoundSeries>()
        .init_resource::<crate::ui::menus::round_results::RoundResults>()
        .init_resource::<crate::ui::menus::game_night::GameNight>()
        .add_systems(
            SpawnHud,
            (
                round_intro::spawn_round_intro,
                round_hud::spawn_round_hud,
                spectator::spawn_spectator_hint,
                shot::spawn_shot_bands,
            ),
        )
        .add_systems(
            Update,
            (
                round_intro::draw_round_intro,
                round_intro::strike_the_beats,
                round_hud::draw_round_hud,
                spectator::draw_spectator_hint,
                shot::draw_shot_bands,
                // the results wait for the shot that plays, taken in the same frame
                (
                    crate::ui::menus::round_results::show_round_results,
                    crate::ui::menus::round_results::show_round_progress,
                    crate::ui::menus::round_results::roll_round_progress,
                    crate::ui::menus::round_results::play_again_with_the_key.after(GameSet::UiMode),
                )
                    .chain()
                    .after(crate::camera::shot::take_the_shot)
                    .run_if(not(crate::camera::shot::shot_plays))
                    .run_if(not(crate::replay::view::replay_holds_the_results)),
                crate::ui::menus::game_night::show_game_night,
                crate::ui::menus::game_night::game_night_keys.after(GameSet::UiMode),
            )
                .run_if(in_state(GameState::Game)),
        );
    app.init_resource::<action_bar::ModActionBar>().add_systems(
        Update,
        (
            action_bar::show_action_bar,
            action_bar::fade_action_bar,
            action_bar::raise_action_bar_over_the_item_name
                .after(health::raise_item_name_over_the_hearts),
        )
            .chain()
            .run_if(in_state(GameState::Game)),
    );
    app.init_resource::<boss::NearBoss>()
        .init_resource::<boss::ModBossBar>()
        .add_systems(
            Update,
            (
                (
                    boss::show_boss_bar,
                    boss::lower_boss_bar_under_the_round_hud,
                )
                    .chain(),
                boss::boss_music,
            )
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(OnExit(GameState::Game), boss::forget_boss);
    // Told while a world loads, these outlive a loading that is cancelled
    app.add_systems(
        OnEnter(GameState::PreGameLoading),
        (
            boss::forget_boss,
            title::forget_title,
            sidebar::forget_sidebar,
            waiting_room::forget_waiting_room,
            party::forget_party,
            round_intro::forget_round_intro,
            round_hud::forget_round_hud,
            round_hud::forget_round_series,
            crate::ui::menus::round_results::forget_round_results,
            crate::ui::menus::profile::forget_progression,
            crate::player::cosmetics::forget_looks,
            crate::player::forget_teams,
            crate::player::figures::forget_figures,
            crate::ui::menus::workshop::forget_workshop,
            crate::ui::menus::shop::forget_shop,
            crate::ui::menus::game_night::forget_game_night,
            action_bar::forget_action_bar,
            progress::forget_progress,
            crate::ui::credits::forget_credits,
        ),
    );
    gate_ui_pointer(app);
    crate::ui::credits::credits_plugin(app);
    progress::progress_plugin(app);
    first_steps::first_steps_plugin(app);
    pause_plugin(app);
    crate::ui::menus::progress::progress_screen_plugin(app);
    crate::ui::menus::profile::profile_plugin(app);
    crate::ui::menus::workshop::workshop_plugin(app);
    crate::ui::menus::shop::shop_plugin(app);
    death_plugin(app);
    chat_completion_plugin(app);
    minimap_plugin(app);
    item_browser::item_browser_plugin(app);
    codex::codex_plugin(app);
    sign::sign_plugin(app);
}

/// Whether the pointer can point at the UI: not while the player plays, the cursor locked and
/// hidden in the middle of the window (`handle_mouse_system`), where no button is.
pub fn pointer_on_ui(state: Option<Res<State<GameState>>>, ui_mode: Option<Res<UIMode>>) -> bool {
    let playing = state.is_some_and(|state| *state.get() == GameState::Game)
        && ui_mode.is_some_and(|mode| *mode == UIMode::Closed);
    !playing
}

/// Stops Bevy looking for the nodes under the pointer while the player plays
/// (`pointer_on_ui`): it walked every node of the HUD each frame for a cursor that points at
/// none. The picking backends then find nothing, so that what was hovered is left as the
/// cursor leaves it; the interactions of the buttons, which `UiSystems::Focus` keeps, are let
/// go likewise.
fn gate_ui_pointer(app: &mut App) {
    use bevy::picking::PickingSystems;
    app.configure_sets(PreUpdate, PickingSystems::Backend.run_if(pointer_on_ui))
        .configure_sets(PreUpdate, UiSystems::Focus.run_if(pointer_on_ui))
        .add_systems(
            PreUpdate,
            let_go_of_the_buttons
                .before(UiSystems::Focus)
                .run_if(not(pointer_on_ui)),
        );
}

/// Lets go of the buttons hovered or pressed when the player went back to playing.
fn let_go_of_the_buttons(mut interactions: Query<&mut Interaction>) {
    for mut interaction in &mut interactions {
        interaction.set_if_neq(Interaction::None);
    }
}

/// The schedule that spawns the HUD: the reticle, the panel at the bottom with the hotbar and the
/// inventory, the bars over it, the item browser, the top right column with the minimap and the
/// FPS counter, and the debug overlays. Run on entering a world by `spawn_hud`; the hot patching
/// runs it again to rebuild the HUD with the patched code (`client/src/hot.rs`). Its systems only
/// spawn: what must be reset for a new world is reset in `OnEnter(GameState::Game)`.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SpawnHud;

/// The roots `SpawnHud` spawned last: the entities without a parent that leave with the world
/// (`DespawnOnExit(GameState::Game)`). Despawning them takes the whole HUD away (`respawn_hud`);
/// the resources its systems insert, which are entities too, are not among them.
#[derive(Resource, Default)]
pub struct SpawnedHud(pub Vec<Entity>);

/// Spawns the HUD (`SpawnHud`) and notes the roots it spawned in `SpawnedHud`.
pub fn spawn_hud(world: &mut World) {
    let mut roots =
        world.query_filtered::<Entity, (Without<ChildOf>, With<DespawnOnExit<GameState>>)>();
    let before: HashSet<Entity> = roots.iter(world).collect();
    world.run_schedule(SpawnHud);
    let spawned = roots
        .iter(world)
        .filter(|root| !before.contains(root))
        .collect();
    world.insert_resource(SpawnedHud(spawned));
}

/// Every text under the first entity with `T`, depth first, in order; none without one. For the
/// tests of the panels.
#[cfg(test)]
pub(crate) fn texts_under<T: Component>(world: &mut World) -> Vec<String> {
    let Some(root) = world.query_filtered::<Entity, With<T>>().iter(world).next() else {
        return Vec::new();
    };
    let mut texts = Vec::new();
    let mut stack = vec![root];
    while let Some(entity) = stack.pop() {
        if let Some(text) = world.get::<Text>(entity) {
            texts.push(text.0.clone());
        }
        if let Some(children) = world.get::<Children>(entity) {
            stack.extend(children.iter().rev());
        }
    }
    texts
}

/// The HUD and the chat spawned while the game loads, hidden until it is entered
/// (`show_the_hud`): their roots, each with its visibility.
#[derive(Resource)]
pub struct HudUnderTheCard(Vec<(Entity, Visibility)>);

/// Spawns the HUD and the chat under the loading card once the textures they show are made and
/// the local player is there, hidden: entering the game took a frame of about 200 ms to spawn
/// them and lay them out, the world kept hidden under the card meanwhile.
fn spawn_hud_under_the_card(world: &mut World) {
    let ready = world
        .get_resource::<crate::state::PreLoadingCompletion>()
        .is_some_and(|loading| loading.textures_loaded);
    let player = world
        .query_filtered::<(), With<crate::player::CurrentPlayerMarker>>()
        .iter(world)
        .next()
        .is_some();
    if !ready || !player {
        return;
    }
    let roots = spawn_hud_and_chat(world);
    let hidden = roots
        .into_iter()
        .map(|root| {
            let mut root = world.entity_mut(root);
            let visibility = root.get::<Visibility>().copied().unwrap_or_default();
            root.insert(Visibility::Hidden);
            (root.id(), visibility)
        })
        .collect();
    world.insert_resource(HudUnderTheCard(hidden));
}

/// Spawns the HUD (`spawn_hud`) and the chat, and returns their roots.
fn spawn_hud_and_chat(world: &mut World) -> Vec<Entity> {
    spawn_hud(world);
    if let Err(err) = world.run_system_cached(setup_chat) {
        error!("Could not spawn the chat: {err}");
    }
    let mut roots = world.resource::<SpawnedHud>().0.clone();
    roots.extend(world.query_filtered::<Entity, With<ChatRoot>>().iter(world));
    roots
}

/// Shows the HUD and the chat spawned under the loading card as they were spawned, or spawns
/// them when the game was entered before.
fn show_the_hud(world: &mut World) {
    let Some(HudUnderTheCard(hidden)) = world.remove_resource::<HudUnderTheCard>() else {
        spawn_hud_and_chat(world);
        return;
    };
    for (root, visibility) in hidden {
        if let Ok(mut root) = world.get_entity_mut(root) {
            root.insert(visibility);
        }
    }
}

/// Takes away the HUD and the chat spawned under the loading card when it is cancelled: they
/// would leave with the game.
fn forget_the_hud_under_the_card(world: &mut World) {
    let Some(HudUnderTheCard(hidden)) = world.remove_resource::<HudUnderTheCard>() else {
        return;
    };
    for (root, _) in hidden {
        if let Ok(root) = world.get_entity_mut(root) {
            root.despawn();
        }
    }
    world.resource_mut::<SpawnedHud>().0.clear();
}

/// Spawns the HUD again, without leaving the world: despawns the roots it was spawned with and
/// runs `SpawnHud` again, so that the code of its setup systems runs anew. The slot selected in
/// the hotbar is kept, which the server knows as the item held; what else lives only in its
/// entities goes back to how it starts: the inventory closed, the zoom of the minimap. The chat,
/// which is not part of it, keeps its lines. Used by the rebuild of the screens (`ui/rebuild.rs`).
pub fn respawn_hud(world: &mut World) {
    let mut hotbars = world.query::<&mut Hotbar>();
    let selected = hotbars.single(world).ok().map(|hotbar| hotbar.selected);
    let roots = std::mem::take(&mut world.resource_mut::<SpawnedHud>().0);
    for root in roots {
        if let Ok(root) = world.get_entity_mut(root) {
            root.despawn();
        }
    }
    spawn_hud(world);
    if let (Some(selected), Ok(mut hotbar)) = (selected, hotbars.single_mut(world)) {
        hotbar.selected = selected;
    }
}
