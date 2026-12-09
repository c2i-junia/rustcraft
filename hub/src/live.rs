//! The live feed of the web admin, `GET /v1/admin/stream`: Server-Sent Events that only tell a
//! page what to read again. Each event is a [`Topic`], `event: <topic>` with `data: {}`; the page
//! makes the GET of that topic again. A `: keepalive` comment goes every 25 s.
//!
//! What changes the state calls [`AppState::notify`] once it is committed. What changes it
//! outside the hub's routes is seen by [`Watch`], which the realm monitor runs at each of its
//! checks (the worlds' states and players, the feed of the network, the open reports), and by
//! [`spawn_update_watch`] (the updater's status file).

use std::{convert::Infallible, future::Future, time::Duration};

use axum::{
    extract::State,
    response::sse::{Event, KeepAlive, Sse},
};
use futures_util::{stream, Stream, StreamExt};
use tokio::sync::{
    broadcast::{self, error::RecvError},
    watch,
};

use crate::{feed, sessions::StaffSession, update::UpdaterRecord, AppState};

/// What a page of the web admin reads again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topic {
    /// `GET /v1/admin/pulse`: the bricks, what needs attention, the feed.
    Pulse,
    /// The official server: its lobbies and games.
    Network,
    /// The hosted worlds.
    Realms,
    /// The reports and the mutes.
    Reports,
    /// The accounts, as an admin changed them.
    Accounts,
    /// The status of an update of the hub.
    Update,
    /// The configuration of the network.
    Config,
    /// The friend invites: one opened, ended, or a friend came or left; or their limits.
    Invites,
    /// The habitants: which run where, as the servers report them, or their settings.
    Habitants,
}

impl Topic {
    pub const ALL: [Topic; 9] = [
        Topic::Pulse,
        Topic::Network,
        Topic::Realms,
        Topic::Reports,
        Topic::Accounts,
        Topic::Update,
        Topic::Config,
        Topic::Invites,
        Topic::Habitants,
    ];

    /// Its name, the `event:` of the stream.
    pub fn name(self) -> &'static str {
        match self {
            Topic::Pulse => "pulse",
            Topic::Network => "network",
            Topic::Realms => "realms",
            Topic::Reports => "reports",
            Topic::Accounts => "accounts",
            Topic::Update => "update",
            Topic::Config => "config",
            Topic::Invites => "invites",
            Topic::Habitants => "habitants",
        }
    }
}

/// How often the stream says it is alive, under the 30 s or more that proxies wait.
pub const KEEPALIVE: Duration = Duration::from_secs(25);
/// How long a stream lasts: the browser opens it again at once, through the session check, so
/// that a session ended since does not keep listening.
pub const STREAM_LIFETIME: Duration = Duration::from_secs(15 * 60);

/// The channel the topics go through to every open stream.
pub struct Live {
    sender: broadcast::Sender<Topic>,
    /// Set once the hub stops ([`Live::close`]).
    closing: watch::Sender<bool>,
}

impl Default for Live {
    fn default() -> Self {
        Self {
            sender: broadcast::channel(64).0,
            closing: watch::channel(false).0,
        }
    }
}

impl Live {
    /// Tells the open streams to read `topic` again; nothing when none is open.
    pub fn notify(&self, topic: Topic) {
        let _ = self.sender.send(topic);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Topic> {
        self.sender.subscribe()
    }

    /// Ends the open streams, and those opened after: the hub stops, and would otherwise wait
    /// for them, which never end by themselves. The pages open them again on the next hub.
    pub fn close(&self) {
        self.closing.send_replace(true);
    }

    /// Resolves once [`Live::close`] was called.
    fn closed(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut closing = self.closing.subscribe();
        async move {
            let _ = closing.wait_for(|closing| *closing).await;
        }
    }
}

impl AppState {
    /// Tells the web admin's open pages that `topic` changed. Call it once the change is
    /// committed, so that what they read again has it.
    pub fn notify(&self, topic: Topic) {
        self.live.notify(topic);
    }
}

fn event(topic: Topic) -> Result<Event, Infallible> {
    Ok(Event::default().event(topic.name()).data("{}"))
}

/// The topics of `receiver` as events; a stream that fell behind gets every topic once.
fn events(receiver: broadcast::Receiver<Topic>) -> impl Stream<Item = Result<Event, Infallible>> {
    stream::unfold(receiver, |mut receiver| async move {
        let topics = match receiver.recv().await {
            Ok(topic) => vec![topic],
            Err(RecvError::Lagged(_)) => Topic::ALL.to_vec(),
            Err(RecvError::Closed) => return None,
        };
        Some((topics, receiver))
    })
    .flat_map(|topics| stream::iter(topics.into_iter().map(event)))
}

/// `GET /v1/admin/stream`
pub async fn stream(
    State(state): State<AppState>,
    _session: StaffSession,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let events = events(state.live.subscribe())
        .take_until(tokio::time::sleep(STREAM_LIFETIME))
        .take_until(state.live.closed());
    Sse::new(events).keep_alive(KeepAlive::new().interval(KEEPALIVE).text("keepalive"))
}

/// What [`Watch`] saw last.
#[derive(Clone, Debug, Default, PartialEq, Eq, sqlx::FromRow)]
struct Seen {
    hosted: String,
    network: String,
    feed: String,
    reports: i64,
}

/// Follows what changes outside the hub's routes: the states and players of the worlds, the feed
/// of the network, the open reports. It also records the peak of players of the day.
#[derive(Default)]
pub struct Watch {
    seen: Option<Seen>,
}

impl Watch {
    /// Looks once, and tells the topics that changed since the last look (none at the first).
    pub async fn look(&mut self, state: &AppState) -> Result<(), sqlx::Error> {
        let seen: Seen = sqlx::query_as(
            "SELECT \
                 md5(COALESCE(string_agg(id::text || state || players, ',' ORDER BY id) \
                     FILTER (WHERE kind = 'hosted'), '')) AS hosted, \
                 md5(COALESCE(string_agg(id::text || state || players || COALESCE(phase, ''), \
                     ',' ORDER BY id) FILTER (WHERE kind <> 'hosted'), '')) AS network, \
                 (SELECT COALESCE(max(id)::text || max(at)::text, '') FROM admin_feed) AS feed, \
                 (SELECT count(*) FROM network_reports WHERE resolved_at IS NULL) AS reports \
             FROM realms WHERE state <> 'archived'",
        )
        .fetch_one(&state.db)
        .await?;
        let online: i64 = sqlx::query_scalar(
            "SELECT COALESCE(sum(players), 0)::bigint FROM realms \
             WHERE kind <> 'hosted' AND state IN ('starting', 'running')",
        )
        .fetch_one(&state.db)
        .await?;
        if feed::record_peak(&state.db, u32::try_from(online).unwrap_or(u32::MAX)).await? {
            state.notify(Topic::Pulse);
        }
        let Some(before) = self.seen.replace(seen.clone()) else {
            return Ok(());
        };
        let mut topics = Vec::new();
        if before.hosted != seen.hosted {
            topics.push(Topic::Realms);
        }
        if before.network != seen.network {
            topics.push(Topic::Network);
        }
        if before.reports != seen.reports {
            topics.push(Topic::Reports);
        }
        if !topics.is_empty() || before.feed != seen.feed {
            topics.push(Topic::Pulse);
        }
        for topic in topics {
            state.notify(topic);
        }
        Ok(())
    }
}

/// How often the updater's status is read.
const UPDATE_EVERY: Duration = Duration::from_secs(3);

/// Reads the updater's status every few seconds, when the hub has an update folder, and tells
/// `update` and `pulse` when it changes. Its deployment is written at the first read and at
/// each change ([`crate::deployments::sync`]).
pub fn spawn_update_watch(state: AppState) {
    let Some(updates) = state.updates.clone() else {
        return;
    };
    tokio::spawn(async move {
        let mut ticks = tokio::time::interval(UPDATE_EVERY);
        let mut last: Option<String> = None;
        let mut last_record: Option<UpdaterRecord> = None;
        loop {
            ticks.tick().await;
            match updates.record() {
                Ok(Some(record)) if last_record.as_ref() != Some(&record) => {
                    match crate::deployments::sync(&state.db, &record).await {
                        Ok(_) => last_record = Some(record),
                        Err(error) => tracing::warn!(%error, "cannot write the deployment"),
                    }
                }
                _ => {}
            }
            let now = match updates.status() {
                Ok(status) => serde_json::to_string(&status).unwrap_or_default(),
                Err(_) => continue,
            };
            if last.as_ref().is_some_and(|last| *last != now) {
                state.notify(Topic::Update);
                state.notify(Topic::Pulse);
            }
            last = Some(now);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_stream_that_falls_behind_gets_every_topic() {
        let live = Live::default();
        let receiver = live.subscribe();
        for _ in 0..100 {
            live.notify(Topic::Accounts);
        }
        drop(live);
        let events: Vec<_> = events(receiver).collect().await;
        // the 64 kept, after every topic once for those lost
        assert_eq!(events.len(), Topic::ALL.len() + 64);
    }

    #[tokio::test]
    async fn the_streams_end_when_the_hub_stops() {
        let live = Live::default();
        let open = events(live.subscribe()).take_until(live.closed());
        live.close();
        let late = events(live.subscribe()).take_until(live.closed());
        // the hub, still there, would keep them open forever otherwise
        let ended = tokio::time::timeout(Duration::from_secs(5), async {
            (open.count().await, late.count().await)
        });
        assert_eq!(ended.await.ok(), Some((0, 0)));
    }
}
