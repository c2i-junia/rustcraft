//! The friends of the account the game is logged in to, and where each one is, for the side
//! bar's list: the hub's `GET /v1/friends`, with the session the game keeps in
//! `account.ron` of its folder (written by the game, or by the launcher's sign-in screen:
//! `crate::account`). It never tells the hub where its player is (`POST /v1/friends/sync` is
//! the game's), so it shows nobody online who is not.
//!
//! [`FriendsFeed`] asks on a thread when the launcher opens, then every [`REFRESH`] while it
//! stays open. Without an `account.ron`, or with a session the hub no longer knows (401), it is
//! [`Friends::NoAccount`].
//!
//! Joining a friend from the launcher needs the game to take a friend on its command line,
//! which it does not yet (`--join <ip:port>` reaches no game of the official network, no
//! hosted world and no world opened through the relay): [`Friend::joinable`] only says that
//! the game, once open, can join that friend.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::{Duration, Instant, SystemTime},
};

use serde::Deserialize;

use crate::{
    config::{Config, Installation, Language},
    net,
    paths::Layout,
};

/// How often the list is asked again while the launcher is open.
pub const REFRESH: Duration = Duration::from_secs(60);

/// The file of the game folder that holds the account (the game's `ACCOUNT_PATH`).
pub const ACCOUNT_FILE: &str = "account.ron";

/// What the friends' panel shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Friends {
    /// The game is not logged in to an account, or its session ended.
    NoAccount,
    /// The first answer has not come yet.
    Loading,
    /// The friends, in the hub's order: those the player can join first, then those online,
    /// then by name.
    Ready(Vec<Friend>),
    /// The hub could not be reached or answered something unreadable, before any list came.
    Error(String),
}

/// A friend, and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Friend {
    /// The id of its account.
    pub account: String,
    pub name: String,
    /// Playing, or in the menus of the game. A friend that appears offline is not.
    pub online: bool,
    /// What it does, in the launcher's language ("Bed Wars · en attente", "Dans le menu"):
    /// `None` when it is offline.
    pub activity: Option<String>,
    /// Whether the game, once open, can join it where it is now (the hub's word).
    pub joinable: bool,
}

/// Where the feed looks for the account and the names of the games.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// The folders that may hold the game's `account.ron`: the newest file that reads is taken.
    pub folders: Vec<PathBuf>,
    /// The `data/` folder of an installed build, whose lang files name the games.
    pub data: Option<PathBuf>,
    pub french: bool,
}

impl Source {
    /// The account of `installation` (its game folder, and the shared settings when every
    /// installation shares them), the game names of the build `version` when it is installed,
    /// in the launcher's language (`None` follows the system's).
    pub fn of(
        config: &Config,
        layout: &Layout,
        installation: &Installation,
        version: Option<&str>,
        language: Option<Language>,
    ) -> Self {
        let mut folders = vec![config.game_folder(layout, installation)];
        if config.settings.share_settings {
            folders.push(layout.shared());
        }
        Self {
            folders,
            data: version
                .map(|version| layout.version(version).join("data"))
                .filter(|data| data.is_dir()),
            french: match language {
                Some(language) => language == Language::French,
                None => sys_locale::get_locale()
                    .is_some_and(|locale| locale.to_lowercase().starts_with("fr")),
            },
        }
    }
}

/// The friends' list, asked in the background and kept fresh.
pub struct FriendsFeed {
    state: Friends,
    /// The name of the account the game is logged in to.
    player: Option<String>,
    job: Option<mpsc::Receiver<(Friends, Option<String>)>>,
    /// When the last answer came.
    read: Option<Instant>,
    /// Shows what [`show`](Self::show) gave and asks nothing: the review snapshots.
    frozen: bool,
}

impl Default for FriendsFeed {
    fn default() -> Self {
        Self::new()
    }
}

impl FriendsFeed {
    pub fn new() -> Self {
        Self {
            state: Friends::Loading,
            player: None,
            job: None,
            read: None,
            frozen: false,
        }
    }

    pub fn state(&self) -> &Friends {
        &self.state
    }

    /// The name of the account the game is logged in to, `None` without one.
    pub fn player(&self) -> Option<&str> {
        self.player.as_deref()
    }

    /// Shows `state` and `player` from now on, without asking the hub: the review snapshots.
    pub fn show(&mut self, state: Friends, player: Option<String>) {
        self.state = state;
        self.player = player;
        self.job = None;
        self.frozen = true;
    }

    /// To call each frame: takes the answer that came, and asks again when the list is
    /// [`REFRESH`] old (at once the first time). `source` is called only when a request goes.
    pub fn update(&mut self, ctx: &egui::Context, source: impl FnOnce() -> Source) {
        if self.frozen {
            return;
        }
        if let Some((answer, player)) = self.job.as_ref().and_then(|job| job.try_recv().ok()) {
            self.job = None;
            self.read = Some(Instant::now());
            self.state = next_state(&self.state, answer);
            // A session the hub no longer knows signs the player out, whatever the file says
            self.player = match self.state {
                Friends::NoAccount => None,
                _ => player,
            };
        }
        let due = self.read.is_none_or(|read| read.elapsed() >= REFRESH);
        if self.job.is_none() && due {
            let source = source();
            let (sender, receiver) = mpsc::channel();
            let ctx = ctx.clone();
            thread::spawn(move || {
                let player = read_account(&source.folders).map(|a| a.username);
                let _ = sender.send((fetch(&source), player));
                ctx.request_repaint();
            });
            self.job = Some(receiver);
        }
        if let Some(read) = self.read {
            ctx.request_repaint_after(REFRESH.saturating_sub(read.elapsed()));
        }
    }

    /// Asks again at the next [`update`](Self::update): after a game ended, which may have
    /// logged in or out.
    pub fn refresh_soon(&mut self) {
        self.read = None;
    }

    /// The launcher logged in as `name`: shown at once, and the friends asked again. An answer
    /// still on its way read the file of before, and is dropped.
    pub fn signed_in(&mut self, name: &str) {
        self.player = Some(name.to_string());
        self.state = Friends::Loading;
        self.job = None;
        self.read = None;
    }

    /// The launcher logged out: no account from now on, whatever an answer on its way says.
    pub fn signed_out(&mut self) {
        self.player = None;
        self.state = Friends::NoAccount;
        self.job = None;
        self.read = Some(Instant::now());
    }
}

/// What the panel shows after `answer`: a list already shown stays when the hub cannot be
/// reached for a while.
fn next_state(current: &Friends, answer: Friends) -> Friends {
    match (current, answer) {
        (Friends::Ready(list), Friends::Error(_)) => Friends::Ready(list.clone()),
        (_, answer) => answer,
    }
}

/// Asks the hub of the account for its friends.
fn fetch(source: &Source) -> Friends {
    let Some(account) = read_account(&source.folders) else {
        return Friends::NoAccount;
    };
    let url = format!("{}/v1/friends", account.hub.trim_end_matches('/'));
    match net::get_text_authorized(&url, &account.session) {
        Err(e) if net::is_unauthorized(&e) => Friends::NoAccount,
        Err(e) => Friends::Error(e.to_string()),
        Ok(text) => match parse_view(&text) {
            Ok(view) => {
                let names = GameNames::load(source.data.as_deref(), source.french, &view);
                Friends::Ready(friends_of(view, &names, source.french))
            }
            Err(e) => Friends::Error(e.to_string()),
        },
    }
}

/// The account the game is logged in to: what the launcher needs of `account.ron`.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(rename = "AccountFile")]
pub(crate) struct Account {
    /// The base URL of the hub the account is on.
    pub hub: String,
    pub username: String,
    /// The bearer token of the session.
    pub session: String,
}

/// Prints no secret: the session must not reach a log.
impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("hub", &self.hub)
            .field("username", &self.username)
            .field("session", &"<redacted>")
            .finish()
    }
}

/// The newest `account.ron` of `folders` that reads and names a hub over HTTP.
pub(crate) fn read_account(folders: &[PathBuf]) -> Option<Account> {
    folders
        .iter()
        .map(|folder| folder.join(ACCOUNT_FILE))
        .filter_map(|path| {
            let modified = path.metadata().and_then(|m| m.modified()).ok()?;
            let account: Account = ron::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
            let usable = (account.hub.starts_with("https://")
                || account.hub.starts_with("http://"))
                && !account.session.is_empty();
            usable.then_some((modified, account))
        })
        .max_by_key(|(modified, _): &(SystemTime, Account)| *modified)
        .map(|(_, account)| account)
}

/// What the launcher reads of the hub's `FriendsView` (`crates/protocol/src/friends.rs`):
/// the rest (requests, invites, settings) is the game's.
#[derive(Debug, Deserialize)]
struct View {
    #[serde(default)]
    friends: Vec<HubFriend>,
}

#[derive(Debug, Deserialize)]
struct HubFriend {
    account: String,
    name: String,
    presence: Presence,
    #[serde(default)]
    joinable: bool,
}

/// Where a friend is, as the hub tells it. A place a newer hub adds reads as `Other`.
#[derive(Debug, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Presence {
    Offline,
    Menus,
    Solo,
    Lobby,
    Game {
        game: String,
        #[serde(default)]
        phase: Option<String>,
    },
    Realm {
        #[serde(default)]
        name: Option<String>,
    },
    Hosting {
        guests: u32,
        max: u32,
    },
    Guest {
        #[serde(default)]
        host: String,
    },
    Elsewhere,
    #[serde(other)]
    Other,
}

fn parse_view(text: &str) -> Result<View, serde_json::Error> {
    serde_json::from_str(text)
}

fn friends_of(view: View, names: &GameNames, french: bool) -> Vec<Friend> {
    view.friends
        .into_iter()
        .map(|friend| {
            let activity = activity(&friend.presence, names, french);
            Friend {
                account: friend.account,
                name: friend.name,
                online: activity.is_some(),
                activity,
                joinable: friend.joinable,
            }
        })
        .collect()
}

/// What a friend does, in words, as the game's friends' panel tells it; `None` offline.
fn activity(presence: &Presence, names: &GameNames, french: bool) -> Option<String> {
    let text = |fr: &str, en: &str| Some(if french { fr } else { en }.to_string());
    match presence {
        Presence::Offline => None,
        Presence::Menus => text("Dans le menu", "In the menus"),
        Presence::Solo => text("Joue en solo", "Playing alone"),
        Presence::Lobby => text("Lobby du serveur officiel", "Official server lobby"),
        Presence::Game { game, phase } => {
            let name = names.name(game);
            Some(match (phase.as_deref(), french) {
                (Some("waiting"), true) => format!("{name} · en attente"),
                (Some("waiting"), false) => format!("{name} · waiting"),
                _ => name,
            })
        }
        Presence::Realm { name: Some(name) } if french => Some(format!("Realm « {name} »")),
        Presence::Realm { name: Some(name) } => Some(format!("Realm \"{name}\"")),
        Presence::Realm { name: None } => text("Dans un realm", "In a realm"),
        Presence::Hosting { guests, max } if french => {
            Some(format!("Accueille dans son monde · {guests}/{max}"))
        }
        Presence::Hosting { guests, max } => Some(format!("Hosting their world · {guests}/{max}")),
        Presence::Guest { host } if host.is_empty() => {
            text("Dans le monde d’un ami", "In a friend's world")
        }
        Presence::Guest { host } if french => Some(format!("Dans le monde de {host}")),
        Presence::Guest { host } => Some(format!("In {host}'s world")),
        Presence::Elsewhere => text("Sur un autre serveur", "On another server"),
        Presence::Other => text("En ligne", "Online"),
    }
}

/// The names of the games of the official network, from the game's lang files (`<game>.name`).
#[derive(Debug, Default)]
struct GameNames(HashMap<String, String>);

impl GameNames {
    /// The names of the build's `data/lang/`, in French or English (English filling what
    /// French lacks, as the game does). Read only when a friend is in a game.
    fn load(data: Option<&Path>, french: bool, view: &View) -> Self {
        let in_a_game = view
            .friends
            .iter()
            .any(|friend| matches!(friend.presence, Presence::Game { .. }));
        let Some(data) = data.filter(|_| in_a_game) else {
            return Self::default();
        };
        let read = |language: &str| -> HashMap<String, String> {
            std::fs::read_to_string(data.join("lang").join(format!("{language}.ron")))
                .ok()
                .and_then(|text| ron::from_str(&text).ok())
                .unwrap_or_default()
        };
        let mut texts = read("en");
        if french {
            texts.extend(read("fr"));
        }
        Self(texts)
    }

    /// The name of the game `id`; without a lang file that names it, its id with a capital.
    fn name(&self, id: &str) -> String {
        if let Some(name) = self.0.get(&format!("{id}.name")) {
            return name.clone();
        }
        let mut chars = id.chars();
        chars
            .next()
            .map(|first| first.to_uppercase().chain(chars).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
    };

    use super::*;

    /// An `account.ron` as the game writes it (`ron::ser::to_string_pretty` of `AccountFile`).
    fn account_ron(hub: &str, username: &str, session: &str) -> String {
        format!(
            "(\n    hub: \"{hub}\",\n    username: \"{username}\",\n    \
             account: \"7b1e5c2e-0000-4000-8000-000000000001\",\n    session: \"{session}\",\n    \
             device_key: \"00\",\n    certificate: Some(\"Y2VydA\"),\n    signature: None,\n    \
             expires_at: Some(1800000000),\n)"
        )
    }

    fn source(folders: Vec<PathBuf>) -> Source {
        Source {
            folders,
            data: None,
            french: true,
        }
    }

    #[test]
    fn the_account_the_game_wrote_is_read_without_leaking_its_session() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(ACCOUNT_FILE),
            account_ron("https://hub.example", "Alice", "s3cret"),
        )
        .unwrap();
        let account = read_account(&[dir.path().to_path_buf()]).unwrap();
        assert_eq!(account.hub, "https://hub.example");
        assert_eq!(account.session, "s3cret");
        assert!(!format!("{account:?}").contains("s3cret"));
    }

    #[test]
    fn the_newest_account_of_the_folders_wins_and_a_broken_one_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new, broken) = (
            dir.path().join("old"),
            dir.path().join("new"),
            dir.path().join("broken"),
        );
        for folder in [&old, &new, &broken] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::write(old.join(ACCOUNT_FILE), account_ron("https://a", "Old", "1")).unwrap();
        std::fs::write(new.join(ACCOUNT_FILE), account_ron("https://a", "New", "2")).unwrap();
        std::fs::write(broken.join(ACCOUNT_FILE), "(hub: ").unwrap();
        let past = SystemTime::now() - Duration::from_secs(3600);
        std::fs::File::options()
            .write(true)
            .open(old.join(ACCOUNT_FILE))
            .unwrap()
            .set_modified(past)
            .unwrap();
        let account = read_account(&[old.clone(), broken, new]).unwrap();
        assert_eq!(account.username, "New");
        assert_eq!(read_account(&[dir.path().join("none")]), None);
    }

    #[test]
    fn no_account_file_means_no_account_without_asking_the_hub() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            fetch(&source(vec![dir.path().to_path_buf()])),
            Friends::NoAccount
        );
    }

    #[test]
    fn every_place_of_the_hub_reads_and_only_offline_friends_have_no_activity() {
        let view = parse_view(
            r#"{"friends":[
                {"account":"a","name":"A","presence":{"state":"game","game":"bedwars","phase":"waiting"},"joinable":true},
                {"account":"b","name":"B","presence":{"state":"menus"}},
                {"account":"c","name":"C","presence":{"state":"realm"}},
                {"account":"d","name":"D","presence":{"state":"hosting","guests":1,"max":4}},
                {"account":"e","name":"E","presence":{"state":"guest","host":""}},
                {"account":"f","name":"F","presence":{"state":"somewhere_new","extra":1}},
                {"account":"g","name":"G","presence":{"state":"offline","seen_secs":40}},
                {"account":"h","name":"H","presence":{"state":"offline"}}
             ],"incoming":[],"settings":{"accept_requests":true,"appear_offline":false}}"#,
        )
        .unwrap();
        let friends = friends_of(view, &GameNames::default(), true);
        let names: Vec<&str> = friends.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            ["A", "B", "C", "D", "E", "F", "G", "H"],
            "the hub's order"
        );
        for friend in &friends {
            assert_eq!(friend.online, friend.activity.is_some());
            assert_eq!(friend.online, !["G", "H"].contains(&friend.name.as_str()));
        }
        assert!(friends[0].joinable && !friends[1].joinable);
    }

    #[test]
    fn a_game_is_named_by_the_lang_file_of_the_build_and_by_its_id_without_one() {
        let dir = tempfile::tempdir().unwrap();
        let lang = dir.path().join("lang");
        std::fs::create_dir_all(&lang).unwrap();
        std::fs::write(
            lang.join("en.ron"),
            "// English\n{\n    \"bedwars.name\": \"Bed Wars\",\n    \"floor.name\": \"The Floor\",\n}\n",
        )
        .unwrap();
        std::fs::write(
            lang.join("fr.ron"),
            "{\n    \"bedwars.name\": \"Guerre des lits\",\n}\n",
        )
        .unwrap();
        let view = parse_view(
            r#"{"friends":[{"account":"a","name":"A","presence":{"state":"game","game":"floor"}}]}"#,
        )
        .unwrap();
        let french = GameNames::load(Some(dir.path()), true, &view);
        assert_eq!(french.name("bedwars"), "Guerre des lits");
        assert_eq!(french.name("floor"), "The Floor", "English fills French");
        assert_eq!(GameNames::default().name("skyway"), "Skyway");

        let in_menus =
            parse_view(r#"{"friends":[{"account":"a","name":"A","presence":{"state":"menus"}}]}"#)
                .unwrap();
        assert!(GameNames::load(Some(dir.path()), true, &in_menus)
            .0
            .is_empty());
    }

    #[test]
    fn a_list_shown_stays_while_the_hub_cannot_be_reached_but_not_after_a_log_out() {
        let shown = Friends::Ready(Vec::new());
        assert_eq!(
            next_state(&shown, Friends::Error("down".into())),
            Friends::Ready(Vec::new())
        );
        assert_eq!(next_state(&shown, Friends::NoAccount), Friends::NoAccount);
        assert!(matches!(
            next_state(&Friends::Loading, Friends::Error("down".into())),
            Friends::Error(_)
        ));
    }

    /// Answers one request on this computer with `status` and `body`; the `Authorization`
    /// header it saw is returned.
    fn hub(status: &str, body: &str) -> (String, Arc<Mutex<Option<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(None));
        let (status, body, saw) = (status.to_string(), body.to_string(), seen.clone());
        thread::spawn(move || {
            let mut stream = listener.incoming().next().unwrap().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                if let Some(value) = line.to_lowercase().strip_prefix("authorization: ") {
                    *saw.lock().unwrap() = Some(value.trim().to_string());
                }
            }
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        (url, seen)
    }

    #[test]
    fn the_friends_are_asked_with_the_games_session() {
        let (url, seen) = hub(
            "200 OK",
            r#"{"friends":[{"account":"a","name":"Bob","presence":{"state":"lobby"},"joinable":true}]}"#,
        );
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(ACCOUNT_FILE),
            account_ron(&url, "Alice", "tok"),
        )
        .unwrap();
        let Friends::Ready(friends) = fetch(&source(vec![dir.path().to_path_buf()])) else {
            panic!("no list");
        };
        assert_eq!(friends[0].name, "Bob");
        assert!(friends[0].online && friends[0].joinable);
        assert_eq!(seen.lock().unwrap().as_deref(), Some("bearer tok"));
    }

    #[test]
    fn a_session_the_hub_no_longer_knows_is_no_account() {
        let (url, _) = hub("401 Unauthorized", r#"{"code":"unauthorized"}"#);
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(ACCOUNT_FILE),
            account_ron(&url, "Alice", "old"),
        )
        .unwrap();
        assert_eq!(
            fetch(&source(vec![dir.path().to_path_buf()])),
            Friends::NoAccount
        );
    }
}
