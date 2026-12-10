//! The network of the game in a browser page, which has no UDP socket, no DNS and no thread:
//! the connection crosses the hub's gateway (`network::gateway`) over a WebSocket
//! (`WebClientTransport`), the status of a server too (`status`), and what waits does so on
//! the page's event loop (`sleep`, `InFlight::spawn_async`).

mod socket;
pub mod status;
mod transport;

use std::sync::Mutex;
use web_time::Duration;

use bevy::prelude::*;

pub use socket::on_datagram;
pub use transport::WebClientTransport;

use crate::account::{Account, HubUrl};

/// The hub whose gateway the page reaches the servers through, and the session it lets in:
/// the account's when logged in, else the hub of `--hub` with no session, which only a gateway
/// of a test takes (`rustcraft-web-gateway`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gateway {
    pub hub: String,
    pub session: String,
}

/// The gateway of the account, kept up to date by `follow_the_account`: the connections and
/// the status probes, opened deep in the join, read it here.
static GATEWAY: Mutex<Option<Gateway>> = Mutex::new(None);

/// The gateway the page reaches the servers through, once the account is known.
pub fn gateway() -> Option<Gateway> {
    GATEWAY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// What the network of a page needs besides the desktop's.
pub fn plugin(app: &mut App) {
    app.add_systems(First, follow_the_account);
}

/// Notes the gateway of the account, when it or the hub changed.
fn follow_the_account(account: Option<Res<Account>>, hub: Option<Res<HubUrl>>) {
    let changed = account.as_ref().is_some_and(|a| a.is_changed())
        || hub.as_ref().is_some_and(|h| h.is_changed());
    if !changed {
        return;
    }
    let gateway = match account.as_deref() {
        Some(Account::LoggedIn(file)) => Some(Gateway {
            hub: file.hub.clone(),
            session: file.session.clone(),
        }),
        _ => hub.map(|hub| Gateway {
            hub: hub.0.clone(),
            session: String::new(),
        }),
    };
    *GATEWAY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = gateway;
}

/// Waits `duration` on the page's event loop (`setTimeout`).
pub async fn sleep(duration: Duration) {
    let millis = duration.as_millis().min(i32::MAX as u128) as i32;
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(window) = web_sys::window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, millis);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

/// Calls `tick` every `every` on the page's event loop, whether it draws frames or not (a tab
/// in the background gets none, and its timers about once a second), for the life of the page.
pub fn every(every: Duration, tick: impl FnMut() + 'static) {
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;
    let Some(window) = web_sys::window() else {
        return;
    };
    let tick = Closure::<dyn FnMut()>::new(tick);
    let millis = every.as_millis().min(i32::MAX as u128) as i32;
    let _ = window.set_interval_with_callback_and_timeout_and_arguments_0(
        tick.as_ref().unchecked_ref(),
        millis,
    );
    // the timer runs as long as the page
    tick.forget();
}

/// Calls `leave` as the page goes away, closed, reloaded or left for another address
/// (`pagehide`): it runs no frame after.
pub fn on_leave(leave: impl FnMut() + 'static) {
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;
    let Some(window) = web_sys::window() else {
        return;
    };
    let leave = Closure::<dyn FnMut()>::new(leave);
    let _ = window.add_event_listener_with_callback("pagehide", leave.as_ref().unchecked_ref());
    // listens as long as the page
    leave.forget();
}
