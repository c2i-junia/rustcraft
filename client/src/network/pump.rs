//! The connection to the server kept alive while the app runs no frames.
//!
//! Bevy runs a frame of the app when the window is redrawn, and a window that is minimized or
//! hidden behind others may not be redrawn at all: Windows sends no paint to a minimized window,
//! macOS none to an occluded one, and a present that waits for the compositor holds the frame
//! while the window is hidden. Without frames, nothing read the socket nor sent the keep-alives
//! of netcode: after its 15 s without a packet, the server dropped the player, and the client
//! dropped the server as soon as its next frame counted the time gone by.
//!
//! On Wayland the last case is the rule, with vertical sync: where the compositor has no
//! `wp_fifo_manager_v1` (Sway, wlroots 0.20), Mesa's `vkQueuePresentKHR` waits, with no limit of
//! time, for the frame callback of the image before, which a window on a hidden workspace never
//! gets. The render thread is held there, and the main thread at the end of its frame, where it
//! waits for the render thread to extract: the loss of the focus waits unread behind it.
//!
//! So the connection (`RenetClient` and `ClientTransport`) is serviced here instead of
//! by the plugins of bevy_renet: each frame takes it out of the world once over (`LendSchedule`,
//! after `Last`, before the render world extracts) and puts it back first thing
//! (`TakeBackSchedule`, before `First`), and in between a thread services it whenever no frame
//! did for `PUMP_AFTER`. Whether the window has the focus says nothing: the frame that is held
//! began while it had it. The reliable messages it receives wait in the client for the next
//! frame, with the room of `connection_config`; the snapshots are dropped past `STALE_AFTER`,
//! each replaced by the next. A frame and the thread count the time from the last
//! service, whoever made it, so that none of it is counted twice. A frame without a connection
//! forgets the last service: the next connection counts its time from its own first frame, not
//! from the last service of the one before.
//!
//! A page has no thread, and gets no frames while its tab is hidden: there a timer of the page
//! services the connection lent, and so does each datagram that comes (`network::web`).

use std::sync::{Arc, Mutex, Weak};
use web_time::{Duration, Instant};

use bevy::app::MainScheduleOrder;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_renet::netcode::NetcodeErrorEvent;
use bevy_renet::renet::{ConnectionConfig, SendType};
use bevy_renet::{RenetClient, RenetReceive, RenetSend};
use shared::{get_shared_renet_config, STC_SNAPSHOT_CHANNEL};

use super::transport::ClientTransport;

/// How long the app may go without a frame before the thread services the connection: well
/// above the time of a slow frame, well below the timeouts of netcode and of the resends.
const PUMP_AFTER: Duration = Duration::from_millis(100);

/// How often the thread looks whether the connection needs it.
const PUMP_INTERVAL: Duration = Duration::from_millis(20);

/// How long the app may go without a frame before the snapshots that wait for it are dropped:
/// a frame that comes back hours later would read them all, the oldest first, and the channel,
/// once full, drops the new ones.
const STALE_AFTER: Duration = Duration::from_secs(1);

/// The most bytes of the messages of a reliable channel that wait for a frame. Past it the
/// client leaves the server, as none may be lost: far above what a server sends a player who is
/// away for a day, without taking all the memory of the machine.
const MOST_WAITING_BYTES: usize = 1024 * 1024 * 1024;

/// The channels of the game, with the room for what a client receives while it runs no frames.
pub fn connection_config() -> ConnectionConfig {
    let mut config = get_shared_renet_config();
    for channel in &mut config.server_channels_config {
        if !matches!(channel.send_type, SendType::Unreliable) {
            channel.max_memory_usage_bytes = MOST_WAITING_BYTES;
        }
    }
    config
}

/// The connection between two frames, when it was lent, and when it was last serviced.
#[derive(Default)]
struct Pumped {
    link: Option<(RenetClient, ClientTransport)>,
    lent: Option<Instant>,
    serviced: Option<Instant>,
}

impl Pumped {
    /// The time since the connection was last serviced, `fallback` the first time, and now as
    /// the time of the last service.
    fn elapsed(&mut self, fallback: Duration) -> Duration {
        let now = Instant::now();
        let elapsed = self.serviced.map_or(fallback, |at| now - at);
        self.serviced = Some(now);
        elapsed
    }
}

/// The connection shared with the thread that services it while the app runs no frames.
#[derive(Resource, Clone, Default)]
pub struct NetworkPump(Arc<Mutex<Pumped>>);

impl NetworkPump {
    fn lock(&self) -> std::sync::MutexGuard<'_, Pumped> {
        // A panic of the thread leaves nothing half done that matters: the next frame goes on
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Runs after `Last`: the connection is lent to the thread until the next frame.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub struct LendSchedule;

/// Runs before `First`: the connection is taken back from the thread.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TakeBackSchedule;

/// Receives in `RenetReceive` and sends in `RenetSend` as the plugins of bevy_renet do, and
/// lends the connection to the thread between frames.
pub fn pump_plugin(app: &mut App) {
    let pump = NetworkPump::default();
    #[cfg(not(target_arch = "wasm32"))]
    spawn_pump_thread(Arc::downgrade(&pump.0));
    #[cfg(target_arch = "wasm32")]
    start_page_pump(Arc::downgrade(&pump.0));
    app.insert_resource(pump)
        .init_schedule(LendSchedule)
        .init_schedule(TakeBackSchedule)
        .add_systems(LendSchedule, lend_connection)
        .add_systems(TakeBackSchedule, take_back_connection)
        .add_systems(
            PreUpdate,
            (
                receive_system
                    .in_set(RenetReceive)
                    .run_if(resource_exists::<RenetClient>),
                forget_the_last_service.run_if(not(resource_exists::<RenetClient>)),
            ),
        )
        .add_systems(
            PostUpdate,
            send_system
                .in_set(RenetSend)
                .run_if(resource_exists::<ClientTransport>)
                .run_if(resource_exists::<RenetClient>),
        )
        .add_systems(
            Last,
            disconnect_on_exit
                .run_if(resource_exists::<ClientTransport>)
                .run_if(on_message::<AppExit>),
        );
    let mut order = app.world_mut().resource_mut::<MainScheduleOrder>();
    order.insert_after(Last, LendSchedule);
    order.insert_before(First, TakeBackSchedule);
}

/// Advances the client and its transport by the time since the last service, and reads what the
/// server sent: `RenetClientPlugin::update_system` and `NetcodeClientPlugin::update_system`.
fn receive_system(
    mut commands: Commands,
    mut client: ResMut<RenetClient>,
    transport: Option<ResMut<ClientTransport>>,
    pump: Res<NetworkPump>,
    time: Res<Time<Real>>,
) {
    let elapsed = pump.lock().elapsed(time.delta());
    client.update(elapsed);
    if let Some(mut transport) = transport {
        if let Err(err) = transport.update(elapsed, &mut client) {
            commands.trigger(NetcodeErrorEvent(err));
        }
    }
}

/// Forgets when the last connection was serviced, once there is none. Counted on a new
/// connection, the time spent in the menus since the last one ended would make its first
/// update expire its connect token (60 s for those of the hub) or time its request out (15 s)
/// before a packet left: the session ended on "Cannot reach" at once.
fn forget_the_last_service(pump: Res<NetworkPump>) {
    let mut pumped = pump.lock();
    if pumped.link.is_none() {
        pumped.serviced = None;
    }
}

/// Sends what the frame queued: `NetcodeClientPlugin::send_packets`.
fn send_system(
    mut commands: Commands,
    mut client: ResMut<RenetClient>,
    mut transport: ResMut<ClientTransport>,
) {
    if let Err(err) = transport.send_packets(&mut client) {
        commands.trigger(NetcodeErrorEvent(err));
    }
}

/// Tells the server the client leaves, as the app exits: `NetcodeClientPlugin::disconnect_on_exit`.
pub fn disconnect_on_exit(mut transport: ResMut<ClientTransport>) {
    transport.disconnect();
}

/// Lends the connection to the thread until the next frame, when there is one, focused or not:
/// the window may be hidden before the next frame, and then no frame comes to lend it. In an app
/// without a window, whose frames nothing holds, it stays in the world between frames.
fn lend_connection(world: &mut World) {
    let windowed = world
        .query_filtered::<(), (With<Window>, With<PrimaryWindow>)>()
        .iter(world)
        .next()
        .is_some();
    if !windowed
        || !world.contains_resource::<RenetClient>()
        || !world.contains_resource::<ClientTransport>()
    {
        return;
    }
    let pump = world.resource::<NetworkPump>().clone();
    let client = world.remove_resource::<RenetClient>();
    let transport = world.remove_resource::<ClientTransport>();
    let mut pumped = pump.lock();
    pumped.link = client.zip(transport);
    pumped.lent = Some(Instant::now());
}

/// Takes back the connection the last frame lent, serviced or not since.
fn take_back_connection(world: &mut World) {
    let Some(pump) = world.get_resource::<NetworkPump>().cloned() else {
        return;
    };
    let Some((client, transport)) = pump.lock().link.take() else {
        return;
    };
    world.insert_resource(client);
    world.insert_resource(transport);
}

/// Services the connection lent by the last frame when no frame did for `PUMP_AFTER`: reads the
/// socket, acknowledges, resends and keeps the session alive. Ends with the app.
#[cfg(not(target_arch = "wasm32"))]
fn spawn_pump_thread(pump: Weak<Mutex<Pumped>>) {
    let spawned = std::thread::Builder::new()
        .name("network pump".to_string())
        .spawn(move || loop {
            std::thread::sleep(PUMP_INTERVAL);
            let Some(pump) = pump.upgrade() else {
                return;
            };
            NetworkPump(pump).service();
        });
    if let Err(err) = spawned {
        warn!("The connection will not be kept alive while the window gets no frames: {err}");
    }
}

/// Services the connection lent by the last frame when no frame did for `PUMP_AFTER`, in a page:
/// every `PUMP_INTERVAL` on a timer, which a hidden tab still runs about once a second, and as
/// each datagram comes.
#[cfg(target_arch = "wasm32")]
fn start_page_pump(pump: Weak<Mutex<Pumped>>) {
    let leaving = pump.clone();
    let service = move || {
        if let Some(pump) = pump.upgrade() {
            NetworkPump(pump).service();
        }
    };
    super::web::on_datagram(service.clone());
    super::web::every(PUMP_INTERVAL, service);
    // A reload would otherwise find the server still holding the player, for its timeout: the
    // new connection, under the same name, waits for it
    super::web::on_leave(move || {
        if let Some(pump) = leaving.upgrade() {
            NetworkPump(pump).leave();
        }
    });
}

impl NetworkPump {
    /// Services the lent connection if no frame did for `PUMP_AFTER`.
    fn service(&self) {
        let mut pumped = self.lock();
        let due = pumped.serviced.is_none_or(|at| at.elapsed() >= PUMP_AFTER);
        if pumped.link.is_none() || !due {
            return;
        }
        let elapsed = pumped.elapsed(PUMP_AFTER);
        let stale = pumped.lent.is_some_and(|at| at.elapsed() >= STALE_AFTER);
        let Some((client, transport)) = pumped.link.as_mut() else {
            return;
        };
        client.update(elapsed);
        // An error disconnects the transport, which the next frame reports
        if transport.update(elapsed, client).is_ok() {
            let _ = transport.send_packets(client);
        }
        if stale {
            while client.receive_message(STC_SNAPSHOT_CHANNEL).is_some() {}
        }
    }

    /// Runs `look` on the client lent since the last frame, if any.
    #[cfg(test)]
    pub fn with_lent<R>(&self, look: impl FnOnce(Option<&mut RenetClient>) -> R) -> R {
        look(self.lock().link.as_mut().map(|(client, _)| client))
    }

    /// Tells the server the player leaves, at once, as the page goes: the connection lent by
    /// the last frame, which no frame takes back.
    #[cfg(target_arch = "wasm32")]
    fn leave(&self) {
        let Some((mut client, mut transport)) = self.lock().link.take() else {
            return;
        };
        super::cleanup::send_exit(&mut client, &mut transport);
        transport.disconnect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_renet::netcode::{
        ClientAuthentication, ConnectToken, NetcodeClientTransport, NetcodeServerTransport,
        ServerAuthentication, ServerConfig, NETCODE_KEY_BYTES,
    };
    use bevy_renet::RenetServer;
    use shared::{PROTOCOL_HASH, STC_GAMEPLAY_CHANNEL};
    use std::net::UdpSocket;
    use web_time::SystemTime;

    /// A bare server of the test, and a client app connected to it whose netcode times out
    /// after `timeout_seconds` without a packet, on both sides.
    fn connected(timeout_seconds: i32) -> (App, RenetServer, NetcodeServerTransport, u64) {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap();
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = socket.local_addr().unwrap();
        let config = ServerConfig {
            current_time: now,
            // the one of each test, and a second one after it
            max_clients: 2,
            protocol_id: PROTOCOL_HASH,
            public_addresses: vec![addr],
            authentication: ServerAuthentication::Unsecure,
        };
        let mut server = RenetServer::new(get_shared_renet_config());
        let mut server_transport = NetcodeServerTransport::new(config, socket).unwrap();
        let client_id = 7;
        let transport = client_transport(addr, client_id, 300, timeout_seconds);

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        pump_plugin(&mut app);
        // with the focus, as the frame that a hidden workspace holds still has it
        app.world_mut().spawn((
            Window {
                focused: true,
                ..default()
            },
            PrimaryWindow,
        ));
        app.insert_resource(RenetClient::new(connection_config()))
            .insert_resource(transport);
        connect(&mut app, &mut server, &mut server_transport);
        (app, server, server_transport, client_id)
    }

    /// The transport of a client `client_id` of the server at `addr`, whose token expires after
    /// `expire_seconds` and gives a silent peer `timeout_seconds`.
    fn client_transport(
        addr: std::net::SocketAddr,
        client_id: u64,
        expire_seconds: u64,
        timeout_seconds: i32,
    ) -> NetcodeClientTransport {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap();
        let connect_token = ConnectToken::generate(
            now,
            PROTOCOL_HASH,
            expire_seconds,
            client_id,
            timeout_seconds,
            vec![addr],
            None,
            &[0; NETCODE_KEY_BYTES],
        )
        .unwrap();
        let authentication = ClientAuthentication::Secure { connect_token };
        NetcodeClientTransport::new(now, authentication, UdpSocket::bind("127.0.0.1:0").unwrap())
            .unwrap()
    }

    /// Runs frames of `app` and of the server until the connection of `app` is made.
    fn connect(
        app: &mut App,
        server: &mut RenetServer,
        server_transport: &mut NetcodeServerTransport,
    ) {
        let start = Instant::now();
        loop {
            app.update();
            serve(server, server_transport);
            let client = app.world().get_resource::<RenetClient>();
            // between two frames the connection is lent: look at it in the pump
            let lent = app.world().resource::<NetworkPump>().lock();
            let connected = client
                .or(lent.link.as_ref().map(|(client, _)| client))
                .is_some_and(|client| client.is_connected());
            drop(lent);
            if connected {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "never connected");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn serve(server: &mut RenetServer, transport: &mut NetcodeServerTransport) {
        let step = Duration::from_millis(5);
        server.update(step);
        transport.update(step, server).unwrap();
        transport.send_packets(server);
    }

    /// Frames stop for three times the timeout of netcode while the window still has the focus,
    /// as when its workspace is left: the server keeps the player, and the client its connection
    /// once frames come back, with every reliable message, and of the snapshots the last ones
    /// only. A
    /// timeout of 3 s, not 1: the client counts the real time, and a thread of a machine loaded
    /// with other tests was once kept off its core long enough for the client to drop the server.
    #[test]
    fn the_connection_outlives_a_long_time_without_frames() {
        let (mut app, mut server, mut server_transport, client_id) = connected(3);

        let stalled = Instant::now();
        let mut sent = 0u32;
        while stalled.elapsed() < Duration::from_secs(9) {
            sent += 1;
            let payload = sent.to_le_bytes().to_vec();
            server.send_message(client_id, STC_GAMEPLAY_CHANNEL, payload.clone());
            server.send_message(client_id, STC_SNAPSHOT_CHANNEL, payload);
            serve(&mut server, &mut server_transport);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            server.clients_id().contains(&client_id),
            "the server dropped the player"
        );

        let received = app.world().resource::<NetworkPump>().with_lent(|client| {
            let client = client.expect("the connection is lent");
            [STC_GAMEPLAY_CHANNEL, STC_SNAPSHOT_CHANNEL].map(|channel| {
                std::iter::from_fn(|| client.receive_message(channel))
                    .map(|payload| u32::from_le_bytes(payload[..].try_into().unwrap()))
                    .collect::<Vec<_>>()
            })
        });
        let [reliable, snapshots] = received;
        assert!(!reliable.is_empty());
        assert!(
            reliable.iter().copied().eq(1..=reliable.len() as u32),
            "a reliable message was lost"
        );
        assert!(
            snapshots.iter().all(|&snapshot| snapshot > sent / 2),
            "the snapshots of the whole absence wait for the frame"
        );

        for _ in 0..3 {
            app.update();
            serve(&mut server, &mut server_transport);
        }
        // the frame took the connection back from the pump, and then lent it again
        let pump = app.world().resource::<NetworkPump>().clone();
        let lent = pump.lock();
        let (client, _) = lent.link.as_ref().expect("the connection is lent");
        assert!(client.is_connected(), "the client dropped the server");
        assert!(server.clients_id().contains(&client_id));
    }

    /// Nothing holds the frames of an app without a window: its connection stays in the world.
    #[test]
    fn the_connection_of_an_app_without_a_window_is_not_lent() {
        let (mut app, ..) = connected(15);
        let mut windows = app.world_mut().query_filtered::<Entity, With<Window>>();
        let window = windows.single(app.world()).unwrap();
        app.world_mut().despawn(window);
        app.update();
        assert!(app.world().contains_resource::<RenetClient>());
        assert!(app.world().contains_resource::<NetcodeClientTransport>());
        assert!(app.world().resource::<NetworkPump>().lock().link.is_none());
    }

    /// The connection is in the world during a frame, and lent between frames.
    #[test]
    fn a_frame_takes_the_connection_back_and_lends_it_again() {
        let (mut app, ..) = connected(15);
        assert!(!app.world().contains_resource::<RenetClient>());
        app.world_mut()
            .add_observer(|_: On<NetcodeErrorEvent>| panic!("no transport error"));
        app.add_systems(Update, |client: Option<Res<RenetClient>>| {
            assert!(client.is_some(), "the connection is in the world");
        });
        app.update();
        assert!(!app.world().contains_resource::<NetcodeClientTransport>());
        assert!(app.world().resource::<NetworkPump>().lock().link.is_some());
    }

    /// A session opened two minutes after the last one ended connects: the time in the menus
    /// is not counted on its connection, whose token of the hub would have expired after 60 s.
    #[test]
    fn a_new_connection_does_not_count_the_time_since_the_last_one() {
        let (mut app, mut server, mut server_transport, _) = connected(15);
        // the session ends: its connection leaves the world, and the pump
        let pump = app.world().resource::<NetworkPump>().clone();
        pump.lock().link = None;
        app.world_mut().remove_resource::<RenetClient>();
        app.world_mut().remove_resource::<NetcodeClientTransport>();
        app.update();
        // two minutes in the menus, as if the last service had been two minutes ago
        if let Some(at) = pump.lock().serviced.as_mut() {
            *at -= Duration::from_secs(120);
        }

        let addr = server_transport.addresses()[0];
        app.insert_resource(RenetClient::new(connection_config()))
            .insert_resource(client_transport(addr, 8, 60, 15));
        connect(&mut app, &mut server, &mut server_transport);
        assert!(server.clients_id().contains(&8));
    }
}
