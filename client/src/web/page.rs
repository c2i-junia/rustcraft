//! What a browser does differently from a window of the desktop, and the game's answers
//! (`web/play/README.md`, "The page around the game").
//!
//! - **The pointer lock.** A browser grants it after a click on the page only, and takes it back
//!   on Escape, which it keeps for itself. A click on the game while it wants the cursor locked
//!   asks for the lock again, and is no click in the game; a lock lost while the game is played
//!   pauses it, as Escape does on the desktop (`PauseAsked`).
//! - **The focus.** The release of a key or a button while the page has not the focus never
//!   comes: when the page loses it (another window, another tab), every key and button is
//!   released.
//! - **Leaving.** In a world, the browser asks before Ctrl+W, F5 or a link closes the page.
//! - **The fullscreen** of the page (the Fullscreen API), from F11 or the Video tab. A browser
//!   grants it after a key or a click only, and leaves it on Escape: the setting follows.
//!
//! The listeners of the page write what they saw in `SEEN`, which the systems read in the next
//! frame: a page runs them on its one thread, between the frames.

use std::cell::Cell;

use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_time::{Duration, Instant};

use crate::camera::ViewSettings;
use crate::state::GameState;
use crate::ui::menus::pause::PauseAsked;

/// How long after a lost lock an Escape that reaches the game too is left out: the lock lost
/// paused the game already, and the key would resume it at once.
const ESCAPE_AFTER_LOCK: Duration = Duration::from_millis(500);

/// What the page saw since the last frame, and what the game wants of it.
#[derive(Default)]
struct Seen {
    /// The game wants the cursor locked: it is played, with no dialog open.
    wants_lock: Cell<bool>,
    /// A click on the game was taken to ask for the lock: its release is no click either.
    swallowed_click: Cell<bool>,
    /// The lock went while the game wanted it.
    lock_lost: Cell<bool>,
    /// The page lost the focus.
    focus_lost: Cell<bool>,
    /// The page went in or out of fullscreen.
    fullscreen_changed: Cell<bool>,
    /// A world is played: leaving the page asks first.
    in_world: Cell<bool>,
}

thread_local! {
    static SEEN: Seen = Seen::default();
}

fn document() -> Option<web_sys::Document> {
    web_sys::window()?.document()
}

/// The canvas of the game (`#rustcraft`).
fn canvas() -> Option<web_sys::Element> {
    document()?.get_element_by_id("rustcraft")
}

/// Whether the canvas holds the pointer lock.
fn locked() -> bool {
    let (Some(document), Some(canvas)) = (document(), canvas()) else {
        return false;
    };
    document.pointer_lock_element().as_ref() == Some(&canvas)
}

/// Calls `method` of `target`, which returns a promise or nothing, and lets the promise fail
/// quietly: a browser refuses a pointer lock or a fullscreen asked without a click, which would
/// otherwise reach the page as an uncaught error.
fn call_quietly(target: &JsValue, method: &str) {
    let Ok(function) = js_sys::Reflect::get(target, &method.into()) else {
        return;
    };
    let Ok(function) = function.dyn_into::<js_sys::Function>() else {
        return;
    };
    match function.call0(target) {
        Ok(result) => {
            if let Ok(promise) = result.dyn_into::<js_sys::Promise>() {
                thread_local! {
                    static IGNORE: Closure<dyn FnMut(JsValue)> = Closure::new(|_| {});
                }
                IGNORE.with(|ignore| {
                    let _ = promise.catch(ignore);
                });
            }
        }
        Err(err) => debug!("{method} refused: {err:?}"),
    }
}

/// Listens to `event` of `target`, for the whole life of the page.
fn listen(
    target: &web_sys::EventTarget,
    event: &str,
    capture: bool,
    handler: impl FnMut(web_sys::Event) + 'static,
) {
    let closure = Closure::<dyn FnMut(web_sys::Event)>::new(handler);
    let _ = target.add_event_listener_with_callback_and_bool(
        event,
        closure.as_ref().unchecked_ref(),
        capture,
    );
    closure.forget();
}

/// Installs the listeners of the page.
fn listen_to_the_page() {
    let (Some(window), Some(document)) = (web_sys::window(), document()) else {
        return;
    };
    // Before the canvas sees them (the capture of the window): a click on the game while it
    // wants the cursor locked, and does not have it, asks for the lock, with the focus
    listen(&window, "pointerdown", true, |event| {
        let Some(canvas) = canvas() else {
            return;
        };
        let on_canvas = event
            .target()
            .and_then(|target| target.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|target| target == canvas);
        if !on_canvas || !SEEN.with(|seen| seen.wants_lock.get()) || locked() {
            return;
        }
        if let Some(canvas) = canvas.dyn_ref::<web_sys::HtmlElement>() {
            let _ = canvas.focus();
        }
        call_quietly(&canvas, "requestPointerLock");
        event.stop_propagation();
        SEEN.with(|seen| seen.swallowed_click.set(true));
    });
    listen(&window, "pointerup", true, |event| {
        if SEEN.with(|seen| seen.swallowed_click.replace(false)) {
            event.stop_propagation();
        }
    });
    listen(&document, "pointerlockchange", false, |_| {
        if !locked() && SEEN.with(|seen| seen.wants_lock.get()) {
            SEEN.with(|seen| seen.lock_lost.set(true));
        }
    });
    listen(&window, "blur", false, |_| {
        SEEN.with(|seen| seen.focus_lost.set(true));
    });
    listen(&document, "visibilitychange", false, |_| {
        if self::document().is_some_and(|document| document.hidden()) {
            SEEN.with(|seen| seen.focus_lost.set(true));
        }
    });
    listen(&document, "fullscreenchange", false, |_| {
        SEEN.with(|seen| seen.fullscreen_changed.set(true));
    });
    // in a world, the browser asks before the page closes or reloads
    listen(&window, "beforeunload", false, |event| {
        if SEEN.with(|seen| seen.in_world.get()) {
            event.prevent_default();
            // what older browsers read instead
            let _ = js_sys::Reflect::set(&event, &"returnValue".into(), &"".into());
        }
    });
}

/// Whether the page fills the screen.
fn fullscreen() -> bool {
    document().is_some_and(|document| document.fullscreen_element().is_some())
}

/// Makes the whole page fill the screen, or not: the page, not the canvas alone, for the cards
/// of the page to show over the game.
pub fn set_fullscreen(on: bool) {
    let Some(document) = document() else {
        return;
    };
    if on == fullscreen() {
        return;
    }
    if on {
        if let Some(root) = document.document_element() {
            call_quietly(&root, "requestFullscreen");
        }
    } else {
        call_quietly(&document, "exitFullscreen");
    }
}

/// Notes what the game wants of the page: the cursor locked, a world played.
fn follow_the_game(
    cursors: Query<&CursorOptions, With<PrimaryWindow>>,
    state: Res<State<GameState>>,
) {
    let wants_lock = cursors
        .single()
        .is_ok_and(|cursor| cursor.grab_mode == CursorGrabMode::Locked);
    SEEN.with(|seen| {
        seen.wants_lock.set(wants_lock);
        seen.in_world.set(*state.get() == GameState::Game);
    });
}

/// Pauses the game when the lock went, and leaves out an Escape that comes with it.
fn pause_on_lost_lock(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut pause: MessageWriter<PauseAsked>,
    mut lost_at: Local<Option<Instant>>,
) {
    if SEEN.with(|seen| seen.lock_lost.replace(false)) {
        *lost_at = Some(Instant::now());
        pause.write(PauseAsked);
    }
    if lost_at.is_some_and(|at| at.elapsed() < ESCAPE_AFTER_LOCK) {
        keys.clear_just_pressed(KeyCode::Escape);
    }
}

/// Releases every key and button once the page lost the focus: their releases went elsewhere.
fn release_on_lost_focus(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut logical: ResMut<ButtonInput<bevy::input::keyboard::Key>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
) {
    if SEEN.with(|seen| seen.focus_lost.replace(false)) {
        keys.release_all();
        logical.release_all();
        buttons.release_all();
    }
}

/// F11 fills the screen or leaves it, as the Video tab does; the setting follows the page, which
/// the browser takes out of fullscreen on Escape.
fn toggle_fullscreen(keys: Res<ButtonInput<KeyCode>>, mut view: ResMut<ViewSettings>) {
    if SEEN.with(|seen| seen.fullscreen_changed.replace(false)) {
        let on = fullscreen();
        if view.fullscreen != on {
            view.fullscreen = on;
        }
    }
    if keys.just_pressed(KeyCode::F11) {
        view.fullscreen = !fullscreen();
    }
}

pub fn plugin(app: &mut App) {
    listen_to_the_page();
    app.add_systems(
        PreUpdate,
        (
            release_on_lost_focus,
            pause_on_lost_lock,
            toggle_fullscreen.run_if(resource_exists::<ViewSettings>),
        )
            .after(InputSystems),
    )
    .add_systems(Last, follow_the_game);
}
