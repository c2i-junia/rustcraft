//! A WebSocket to the hub's gateway (`network::gateway`): opened to a server, it sends the
//! session first, then carries one datagram per binary message each way once the hub accepted
//! it. The browser calls back into a shared inbox, which the game reads when it services the
//! connection; the `WebSocket` itself, a JavaScript object, stays in a registry of the page's
//! one thread, so that what holds the socket is an ordinary resource of the game.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};

use bevy::log::{debug, warn};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{BinaryType, CloseEvent, Event, MessageEvent, WebSocket};

use crate::network::gateway::{accepts_session, session_message, GatewayClose};

/// The most datagrams kept to send once the hub accepted the session: the first requests of
/// netcode, which it sends again anyway.
const MAX_QUEUED: usize = 64;
/// The most datagrams waiting to be read; past it the oldest are dropped, as UDP would. A page
/// in the background still receives, and is read about once a second (`pump`).
const MAX_INBOX: usize = 16_384;

/// What the callbacks of the browser and the game share.
#[derive(Default)]
struct Inbox {
    opened: bool,
    accepted: bool,
    closed: Option<GatewayClose>,
    datagrams: VecDeque<Vec<u8>>,
    /// The task waiting for something to come (`GatewaySocket::changed`).
    waker: Option<Waker>,
}

impl Inbox {
    fn wake(&mut self) {
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }
}

/// The JavaScript side of a socket: the `WebSocket` and its callbacks, which live as long as it.
struct Live {
    socket: WebSocket,
    _open: Closure<dyn FnMut(Event)>,
    _message: Closure<dyn FnMut(MessageEvent)>,
    _close: Closure<dyn FnMut(CloseEvent)>,
}

thread_local! {
    /// The sockets open, by `GatewaySocket::id`.
    static LIVE: RefCell<HashMap<u64, Live>> = RefCell::default();
    /// Called after a datagram came, outside of any borrow (`on_datagram`).
    static WAKE: RefCell<Option<Rc<dyn Fn()>>> = RefCell::default();
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Has `wake` called each time a datagram comes on any socket: the pump services the connection
/// then, also while the page gets no frames (a hidden tab).
pub fn on_datagram(wake: impl Fn() + 'static) {
    WAKE.with(|slot| *slot.borrow_mut() = Some(Rc::new(wake)));
}

/// A connection of the gateway to one server. Dropped, it closes.
pub struct GatewaySocket {
    id: u64,
    inbox: Arc<Mutex<Inbox>>,
    /// The datagrams sent before the hub accepted the session.
    queued: Vec<Vec<u8>>,
}

fn lock(inbox: &Mutex<Inbox>) -> MutexGuard<'_, Inbox> {
    inbox
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl GatewaySocket {
    /// Opens the gateway at `url` (`gateway::gateway_url`) with the session `session`.
    pub fn open(url: &str, session: &str) -> Result<Self, String> {
        let socket = WebSocket::new(url).map_err(|err| format!("{err:?}"))?;
        socket.set_binary_type(BinaryType::Arraybuffer);
        let inbox: Arc<Mutex<Inbox>> = Arc::default();

        let open = {
            let (inbox, socket, first) = (inbox.clone(), socket.clone(), session_message(session));
            Closure::<dyn FnMut(Event)>::new(move |_: Event| {
                if let Err(err) = socket.send_with_str(&first) {
                    warn!("The gateway was not sent the session: {err:?}");
                }
                lock(&inbox).opened = true;
            })
        };
        let message = {
            let inbox = inbox.clone();
            Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
                let data = event.data();
                let mut inbox = lock(&inbox);
                if let Some(buffer) = data.dyn_ref::<js_sys::ArrayBuffer>() {
                    if inbox.datagrams.len() >= MAX_INBOX {
                        inbox.datagrams.pop_front();
                    }
                    inbox
                        .datagrams
                        .push_back(js_sys::Uint8Array::new(buffer).to_vec());
                } else if let Some(text) = data.as_string() {
                    if accepts_session(&text) {
                        inbox.accepted = true;
                    } else {
                        debug!("The gateway said {text:?}");
                    }
                }
                inbox.wake();
                drop(inbox);
                let wake = WAKE.with(|slot| slot.borrow().clone());
                if let Some(wake) = wake {
                    wake();
                }
            })
        };
        let close = {
            let inbox = inbox.clone();
            Closure::<dyn FnMut(CloseEvent)>::new(move |event: CloseEvent| {
                let mut inbox = lock(&inbox);
                let closed = GatewayClose {
                    code: event.code(),
                    reason: event.reason(),
                    opened: inbox.opened,
                };
                debug!("The gateway closed: {closed:?}");
                inbox.closed.get_or_insert(closed);
                inbox.wake();
            })
        };
        socket.set_onopen(Some(open.as_ref().unchecked_ref()));
        socket.set_onmessage(Some(message.as_ref().unchecked_ref()));
        socket.set_onclose(Some(close.as_ref().unchecked_ref()));

        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        LIVE.with(|live| {
            live.borrow_mut().insert(
                id,
                Live {
                    socket,
                    _open: open,
                    _message: message,
                    _close: close,
                },
            )
        });
        Ok(Self {
            id,
            inbox,
            queued: Vec::new(),
        })
    }

    /// Sends `datagram` to the server, once the hub accepted the session; nothing once closed.
    pub fn send(&mut self, datagram: &[u8]) {
        let (accepted, closed) = {
            let inbox = lock(&self.inbox);
            (inbox.accepted, inbox.closed.is_some())
        };
        if closed {
            return;
        }
        if !accepted {
            if self.queued.len() < MAX_QUEUED {
                self.queued.push(datagram.to_vec());
            }
            return;
        }
        self.flush();
        self.send_now(datagram);
    }

    fn send_now(&self, datagram: &[u8]) {
        LIVE.with(|live| {
            if let Some(live) = live.borrow().get(&self.id) {
                // a socket closing refuses: a datagram lost
                let _ = live.socket.send_with_u8_array(datagram);
            }
        });
    }

    /// Sends what waited for the hub to accept the session, once it did.
    fn flush(&mut self) {
        if self.queued.is_empty() || !lock(&self.inbox).accepted {
            return;
        }
        for datagram in std::mem::take(&mut self.queued) {
            self.send_now(&datagram);
        }
    }

    /// The datagrams the server sent since the last call.
    pub fn receive(&mut self) -> Vec<Vec<u8>> {
        self.flush();
        lock(&self.inbox).datagrams.drain(..).collect()
    }

    /// How the connection ended, once it did.
    pub fn closed(&self) -> Option<GatewayClose> {
        lock(&self.inbox).closed.clone()
    }

    /// Whether the hub accepted the session.
    pub fn accepted(&self) -> bool {
        lock(&self.inbox).accepted
    }

    /// Closes the connection, after what was sent.
    pub fn close(&self) {
        LIVE.with(|live| {
            if let Some(live) = live.borrow().get(&self.id) {
                let _ = live.socket.close_with_code(1000);
            }
        });
    }

    /// Resolves once a message came or the connection closed, since the last time it did.
    pub fn changed(&self) -> impl Future<Output = ()> + '_ {
        Changed {
            inbox: &self.inbox,
            first: true,
        }
    }
}

impl Drop for GatewaySocket {
    fn drop(&mut self) {
        let live = LIVE.with(|live| live.borrow_mut().remove(&self.id));
        if let Some(live) = live {
            live.socket.set_onopen(None);
            live.socket.set_onmessage(None);
            live.socket.set_onclose(None);
            let _ = live.socket.close_with_code(1000);
        }
    }
}

struct Changed<'a> {
    inbox: &'a Mutex<Inbox>,
    first: bool,
}

impl Future for Changed<'_> {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        let mut inbox = lock(self.inbox);
        if !inbox.datagrams.is_empty() || inbox.closed.is_some() || !self.first {
            return Poll::Ready(());
        }
        inbox.waker = Some(context.waker().clone());
        drop(inbox);
        self.first = false;
        Poll::Pending
    }
}
