//! Another player's game for the tests: a bare client speaking the real protocol, without an app.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bevy::prelude::Transform;
use bevy_renet::netcode::NetcodeClientTransport;
use bevy_renet::RenetClient;
use shared::messages::{
    AuthRegisterRequest, ChatMessageRequest, ClientToServerMessage, NetworkAction,
    PlayerFrameInput, ServerToClientMessage,
};
use shared::{fixed_step_ms, get_customized_server_to_client_channels, INPUT_REDUNDANCY};

use crate::network::{open_connection, SendGameMessageExtension};

/// How often the thread of a raw client updates its connection.
const PUMP: Duration = Duration::from_millis(16);

/// How long `exit` waits for the server to close the connection after `Exit`.
const EXIT_TIMEOUT: Duration = Duration::from_secs(5);

/// How far a raw client got.
#[derive(Default, Debug)]
struct Progress {
    connected: bool,
    authenticated: bool,
    /// The answers of the server to the commands of this client, in order: its lines of the
    /// chat, a line of the language files (`ModLangChat`, as a mini-game tells a vote) written
    /// `shared::markup::lang_line`.
    answers: Vec<String>,
    /// The left clicks asked (`RawClient::click`) that went out in an input.
    clicks_sent: u32,
}

/// What a raw client does at each tick of the server once it acts (`RawClient::act`): the keys
/// it holds and where it looks, as the player of a game would.
#[derive(Clone, Debug, Default)]
pub struct Acts {
    pub keys: Vec<NetworkAction>,
    /// Its camera: its eye, turned where it looks.
    pub camera: Transform,
    pub hotbar_slot: u32,
}

/// What the test asks of the thread.
enum Order {
    Exit,
    Leave,
    /// Sends this chat message.
    Say(String),
    /// Sends an input at each tick of the server from now on, doing this.
    Act(Acts),
    /// Clicks the left button once, in the next input.
    Click,
}

/// Another player's game: a bare netcode client on its own thread, pumped every 16 ms.
pub struct RawClient {
    progress: Arc<(Mutex<Progress>, Condvar)>,
    authenticates: bool,
    orders: Sender<Order>,
    thread: JoinHandle<()>,
}

impl RawClient {
    /// Connects to `server` as `client_id`; authenticates as `name` when given.
    pub fn join(server: SocketAddr, client_id: u64, name: Option<&str>) -> Self {
        let (client, transport) = open_connection(server, client_id).expect("a client socket");
        let progress = Arc::new((Mutex::new(Progress::default()), Condvar::new()));
        let (orders, received) = mpsc::channel();
        let name = name.map(str::to_string);
        let authenticates = name.is_some();
        let shared = progress.clone();
        let thread = std::thread::Builder::new()
            .name(format!("raw client {client_id}"))
            .spawn(move || pump(client, transport, name, &shared, &received))
            .expect("the thread of a raw client");
        Self {
            progress,
            authenticates,
            orders,
            thread,
        }
    }

    /// Waits until connected (and authenticated, when a name was given). Panics after `timeout`.
    #[track_caller]
    pub fn wait_ready(&self, timeout: Duration) {
        let (progress, changed) = &*self.progress;
        let (progress, waited) = changed
            .wait_timeout_while(progress.lock().unwrap(), timeout, |progress| {
                !progress.connected || (self.authenticates && !progress.authenticated)
            })
            .unwrap();
        assert!(
            !waited.timed_out(),
            "the raw client is not ready after {timeout:?}: {progress:?}"
        );
    }

    /// Runs the command `line` and returns the answer of the server. Panics after `timeout`.
    #[track_caller]
    pub fn run_command(&self, line: &str, timeout: Duration) -> String {
        let (progress, changed) = &*self.progress;
        let before = progress.lock().unwrap().answers.len();
        self.orders
            .send(Order::Say(line.to_string()))
            .expect("the raw client is running");
        let (progress, waited) = changed
            .wait_timeout_while(progress.lock().unwrap(), timeout, |progress| {
                progress.answers.len() == before
            })
            .unwrap();
        assert!(!waited.timed_out(), "no answer to {line} after {timeout:?}");
        progress.answers[before].clone()
    }

    /// Plays as a game does from now on: one numbered input at each tick of the server it is told
    /// of (`PlayerSnapshot::tick`), `INPUT_BUFFER_TARGET` ahead at first, each packet carrying
    /// again the last `INPUT_REDUNDANCY` inputs not acknowledged. Paced by the server's ticks, not
    /// by the clock of the machine, it keeps up with a server whose clock a test holds.
    pub fn act(&self, acts: Acts) {
        self.orders
            .send(Order::Act(acts))
            .expect("the raw client is running");
    }

    /// Clicks the left button once, in its next input: a blow, or a swing at the air.
    pub fn click(&self) {
        self.orders
            .send(Order::Click)
            .expect("the raw client is running");
    }

    /// The left clicks that went out in an input so far.
    pub fn clicks_sent(&self) -> u32 {
        self.progress.0.lock().unwrap().clicks_sent
    }

    /// Sends `Exit` — which stops a solo server — then disconnects.
    pub fn exit(self) {
        self.stop(Order::Exit);
    }

    /// Disconnects without a word.
    pub fn leave(self) {
        self.stop(Order::Leave);
    }

    fn stop(self, order: Order) {
        self.orders.send(order).expect("the raw client is running");
        self.thread.join().expect("the raw client stopped");
    }
}

/// The inputs of a raw client that acts (`RawClient::act`).
#[derive(Default)]
struct Player {
    acts: Option<Acts>,
    /// The left clicks asked and not sent yet.
    clicks: u32,
    /// Whether the last input sent clicked: a click is a press then a release.
    clicked: bool,
    /// The last tick of the server an input was sent for.
    tick: Option<u64>,
    /// The inputs sent and not acknowledged yet, the newest last.
    sent: VecDeque<PlayerFrameInput>,
    acknowledged: u32,
    /// The left clicks that went out in an input.
    clicks_sent: u32,
}

impl Player {
    /// The inputs of the ticks of the server from the last one to `tick`, as one packet.
    fn inputs_for(&mut self, tick: u64) -> Option<Vec<PlayerFrameInput>> {
        let acts = self.acts.clone()?;
        let new = match self.tick {
            // a lead of `INPUT_BUFFER_TARGET` inputs at first, as the clock of a game runs ahead
            None => 1 + server::testing::INPUT_BUFFER_TARGET,
            Some(last) if tick > last => 1,
            Some(_) => return None,
        };
        self.tick = Some(tick);
        let acknowledged = self.acknowledged;
        self.sent.retain(|input| input.seq > acknowledged);
        let mut packet: Vec<PlayerFrameInput> = self
            .sent
            .iter()
            .rev()
            .take(INPUT_REDUNDANCY)
            .rev()
            .cloned()
            .collect();
        for _ in 0..new {
            let seq = self.sent.back().map_or(acknowledged, |last| last.seq) + 1;
            let clicks = self.clicks > 0 && !self.clicked;
            if clicks {
                self.clicks -= 1;
                self.clicks_sent += 1;
            }
            self.clicked = clicks;
            let click = clicks.then_some(NetworkAction::LeftClick);
            let inputs = acts.keys.iter().cloned().chain(click).collect();
            let input = PlayerFrameInput {
                seq,
                time_ms: u64::from(seq) * 1000 / shared::REALTIME_TICKS_PER_SECOND,
                delta_ms: fixed_step_ms(u64::from(seq)),
                inputs,
                camera: acts.camera,
                hotbar_slot: acts.hotbar_slot,
                ..Default::default()
            };
            self.sent.push_back(input.clone());
            packet.push(input);
        }
        Some(packet)
    }
}

/// Updates the connection every `PUMP` until an order ends it: authenticates as `name` once
/// connected, and drops what the server sends but the ticks of its snapshots, which an acting
/// client sends an input at each of.
fn pump(
    mut client: RenetClient,
    mut transport: NetcodeClientTransport,
    name: Option<String>,
    progress: &(Mutex<Progress>, Condvar),
    orders: &Receiver<Order>,
) {
    let mut asked = false;
    // set once `Exit` is asked: the server closes the connection by this time
    let mut exit_deadline = None;
    let mut exit_sent = false;
    let mut last = Instant::now();
    let mut player = Player::default();
    loop {
        let delta = last.elapsed();
        last = Instant::now();
        client.update(delta);
        // a refused or closed connection is read from `is_disconnected`
        let _ = transport.update(delta, &mut client);

        if client.is_connected() && !asked {
            if let Some(username) = name.clone() {
                let request = AuthRegisterRequest {
                    username,
                    render_distance: shared::MIN_RENDER_DISTANCE,
                    skin: Default::default(),
                    proof: None,
                    chunk_cache: false,
                };
                client.send_game_message(request.into());
            }
            asked = true;
        }
        let mut authenticated = false;
        let mut answers = Vec::new();
        for channel in get_customized_server_to_client_channels() {
            while let Some(message) = client.receive_game_message_by_channel(channel.channel_id) {
                match message {
                    Ok(ServerToClientMessage::AuthRegisterResponse(_)) => authenticated = true,
                    Ok(ServerToClientMessage::ChatMessage(message))
                        if message.author == "Server" =>
                    {
                        answers.push(message.content);
                    }
                    Ok(ServerToClientMessage::ModLangChat(text)) => {
                        let args: Vec<&str> = text.args.iter().map(String::as_str).collect();
                        answers.push(shared::markup::lang_line(&text.key, &args));
                    }
                    Ok(ServerToClientMessage::PlayerSnapshot(snapshot)) => {
                        if let Some(own) = snapshot.own {
                            player.acknowledged = player.acknowledged.max(own.last_ack_seq);
                        }
                        if let Some(packet) = player.inputs_for(snapshot.tick) {
                            client.send_game_message(ClientToServerMessage::PlayerInputs(packet));
                        }
                    }
                    _ => (),
                }
            }
        }
        {
            let (state, changed) = progress;
            let mut state = state.lock().unwrap();
            state.connected = client.is_connected();
            state.authenticated |= authenticated;
            state.answers.append(&mut answers);
            state.clicks_sent = player.clicks_sent;
            changed.notify_all();
        }

        match orders.try_recv() {
            // asked to leave, or the test is gone
            Ok(Order::Leave) | Err(TryRecvError::Disconnected) => break,
            Ok(Order::Exit) => exit_deadline = Some(Instant::now() + EXIT_TIMEOUT),
            Ok(Order::Say(content)) => {
                let message = ClientToServerMessage::ChatMessage(ChatMessageRequest { content });
                client.send_game_message(message);
            }
            Ok(Order::Act(acts)) => player.acts = Some(acts),
            Ok(Order::Click) => player.clicks += 1,
            Err(TryRecvError::Empty) => (),
        }
        if let Some(deadline) = exit_deadline {
            if client.is_disconnected() || Instant::now() >= deadline {
                break;
            }
            // `Exit` can only leave once connected
            if client.is_connected() && !exit_sent {
                client.send_game_message(ClientToServerMessage::Exit);
                exit_sent = true;
            }
        }
        let _ = transport.send_packets(&mut client);
        std::thread::sleep(PUMP);
    }
    transport.disconnect();
}
