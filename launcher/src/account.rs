//! The player's Rustcraft account, from the launcher: log in (`POST /v1/sessions`), create an
//! account (`POST /v1/accounts`) and log out (`DELETE /v1/sessions/current`) on the hub, and keep
//! the session in the game's own `account.ron`, written as the game writes it
//! (`client/src/account/file.rs`), so that the game the launcher starts is signed in and the
//! friends' list works.
//!
//! Where: the account is the launcher's, not an installation's. It goes to every game folder
//! the launcher runs (each installation's, the game's default folder included when one uses it)
//! and to the shared settings when they are shared, since the launcher copies `account.ron`
//! between those before and after each game (`launch::SHARED_FILES`). Logging out deletes it
//! from all of them: a copy left in one would come back through the shared settings.
//!
//! The requests are built and read by pure functions; [`Transport`] sends them, ureq in the
//! launcher and a fake in the tests.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    config::Config,
    friends::ACCOUNT_FILE,
    launch, official,
    paths::{self, Layout},
};

/// The username lengths the hub accepts, in characters (the game's `USERNAME_LENGTHS`).
pub const USERNAME_LENGTHS: std::ops::RangeInclusive<usize> = 3..=20;
/// The shortest password the hub accepts, in characters (the game's `MIN_PASSWORD`).
pub const MIN_PASSWORD: usize = 10;
/// The longest password the hub accepts.
pub const MAX_PASSWORD: usize = 128;

/// The page of rustcraft.dev where the player manages their account.
pub const MANAGE_URL: &str = "https://rustcraft.dev/account/";

/// The hub accounts are made on: the official one, or the one of `RUSTCRAFT_LAUNCHER_HUB` when
/// it is an `https://` address, or `http://` to this computer (a hub of one's own). Not a folder:
/// the variable may name one for the status, which has no accounts.
pub fn hub_url() -> String {
    std::env::var(official::HUB_VARIABLE)
        .ok()
        .filter(|hub| usable_hub(hub))
        .unwrap_or_else(|| official::HUB_URL.to_string())
        .trim_end_matches('/')
        .to_string()
}

/// Whether the secrets of an account may go to `url`: `https://`, or `http://` to this computer
/// only, as the game's `check_hub_url`.
fn usable_hub(url: &str) -> bool {
    if url.starts_with("https://") {
        return true;
    }
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    if host.contains('@') {
        return false;
    }
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(v6),
        None => host.rsplit_once(':').map_or(host, |(name, _)| name),
    };
    name == "localhost" || name == "::1" || name.starts_with("127.")
}

/// The host of a hub's URL, to name it to the player: `hub.rustcraft.dev`.
pub fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// The two forms of the sign-in screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    LogIn,
    SignUp,
}

/// A field of the forms, for an error to go under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Username,
    Password,
    Confirm,
}

/// What is wrong with a field as typed, before asking the hub (the game's `check`). The hub is
/// the authority: this only answers at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    EnterUsername,
    EnterPassword,
    UsernameRules,
    PasswordShort,
    PasswordLong,
    PasswordsDiffer,
}

/// The problems of the typed fields, each with its field. Empty when the form can be sent.
pub fn check(form: Form, username: &str, password: &str, confirm: &str) -> Vec<(Field, Problem)> {
    let mut problems = Vec::new();
    match form {
        Form::LogIn => {
            if username.trim().is_empty() {
                problems.push((Field::Username, Problem::EnterUsername));
            }
            if password.is_empty() {
                problems.push((Field::Password, Problem::EnterPassword));
            }
        }
        Form::SignUp => {
            let name = username.trim();
            if name.is_empty() {
                problems.push((Field::Username, Problem::EnterUsername));
            } else if !USERNAME_LENGTHS.contains(&name.chars().count())
                || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                problems.push((Field::Username, Problem::UsernameRules));
            }
            let length = password.chars().count();
            if length < MIN_PASSWORD {
                problems.push((Field::Password, Problem::PasswordShort));
            } else if length > MAX_PASSWORD {
                problems.push((Field::Password, Problem::PasswordLong));
            }
            if password != confirm {
                problems.push((Field::Confirm, Problem::PasswordsDiffer));
            }
        }
    }
    problems
}

/// An HTTP request to the hub, as it goes. No `Debug`: it holds a password or a session.
pub struct Request {
    pub method: &'static str,
    /// After the hub's base URL: `/v1/sessions`.
    pub path: &'static str,
    /// The bearer token, for the calls of an account.
    pub session: Option<String>,
    /// A JSON body.
    pub body: Option<String>,
}

/// The hub's answer, read whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: String,
}

/// What sends a [`Request`]: `Err` when no answer came (no connection, a timeout).
pub trait Transport {
    fn send(&self, hub: &str, request: &Request) -> Result<Response, String>;
}

/// The hub's API over HTTP, with the launcher's client. The error statuses are answers too:
/// their body says why.
pub struct Http;

impl Transport for Http {
    fn send(&self, hub: &str, request: &Request) -> Result<Response, String> {
        let url = format!("{hub}{}", request.path);
        let agent = crate::net::agent();
        let bearer = request.session.as_ref().map(|s| format!("Bearer {s}"));
        let response = match request.method {
            "DELETE" => {
                let mut call = agent
                    .delete(&url)
                    .config()
                    .http_status_as_error(false)
                    .build();
                if let Some(bearer) = &bearer {
                    call = call.header("Authorization", bearer);
                }
                call.call()
            }
            _ => {
                let mut call = agent
                    .post(&url)
                    .config()
                    .http_status_as_error(false)
                    .build()
                    .content_type("application/json");
                if let Some(bearer) = &bearer {
                    call = call.header("Authorization", bearer);
                }
                call.send(request.body.as_deref().unwrap_or("").as_bytes())
            }
        };
        let mut response = response.map_err(|e| e.to_string())?;
        Ok(Response {
            status: response.status().as_u16(),
            body: response
                .body_mut()
                .with_config()
                .limit(1024 * 1024)
                .read_to_string()
                .unwrap_or_default(),
        })
    }
}

#[derive(Serialize)]
struct Credentials<'a> {
    username: &'a str,
    password: &'a str,
}

/// The request that logs in, or creates the account, with these credentials. The username is
/// sent trimmed, as the game sends it; the password as typed.
pub fn credentials_request(form: Form, username: &str, password: &str) -> Request {
    Request {
        method: "POST",
        path: match form {
            Form::LogIn => "/v1/sessions",
            Form::SignUp => "/v1/accounts",
        },
        session: None,
        body: Some(
            serde_json::to_string(&Credentials {
                username: username.trim(),
                password,
            })
            .expect("two strings make JSON"),
        ),
    }
}

/// The request that ends `session` on the hub.
pub fn log_out_request(session: &str) -> Request {
    Request {
        method: "DELETE",
        path: "/v1/sessions/current",
        session: Some(session.to_string()),
        body: None,
    }
}

/// An account as the hub's answers carry it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Summary {
    pub id: String,
    pub username: String,
}

/// What the hub gives for a log-in or a new account. Its `Debug` hides the secrets.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct Session {
    pub account: Summary,
    pub session: String,
    /// Only for a new account: the code that recovers it, shown once.
    #[serde(default)]
    pub recovery_code: Option<String>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("account", &self.account)
            .field("session", &"<redacted>")
            .field(
                "recovery_code",
                &self.recovery_code.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

/// Why a call to the hub failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The hub refused: its error code (`bad_credentials`, `username_taken`...) and its English
    /// sentence.
    Refused { code: String, message: String },
    /// No answer: the connection failed or timed out.
    Unreachable,
    /// An answer that is not what the API says.
    Malformed,
}

impl Failure {
    /// The field the failure goes under, `None` for the whole form.
    pub fn field(&self) -> Option<Field> {
        match self {
            Failure::Refused { code, .. } => match code.as_str() {
                "invalid_username" | "username_taken" => Some(Field::Username),
                "bad_credentials" | "invalid_password" | "weak_password" => Some(Field::Password),
                _ => None,
            },
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct ErrorBody {
    error: String,
    #[serde(default)]
    message: String,
}

/// Reads the hub's answer to a log-in or a sign-up.
pub fn read_session(answer: Result<Response, String>) -> Result<Session, Failure> {
    let response = answer.map_err(|_| Failure::Unreachable)?;
    if (200..300).contains(&response.status) {
        let session: Session =
            serde_json::from_str(&response.body).map_err(|_| Failure::Malformed)?;
        if session.session.is_empty() || session.account.username.is_empty() {
            return Err(Failure::Malformed);
        }
        return Ok(session);
    }
    match serde_json::from_str::<ErrorBody>(&response.body) {
        Ok(body) => Err(Failure::Refused {
            code: body.error,
            message: body.message,
        }),
        // A proxy's page of error: the hub behind it is not there
        Err(_) if response.status >= 500 => Err(Failure::Unreachable),
        Err(_) => Err(Failure::Malformed),
    }
}

/// Logs in, or creates the account, on `hub`.
pub fn sign_in(
    transport: &dyn Transport,
    hub: &str,
    form: Form,
    username: &str,
    password: &str,
) -> Result<Session, Failure> {
    let request = credentials_request(form, username, password);
    read_session(transport.send(hub, &request))
}

/// Tells `hub` the session ends. What the hub answers changes nothing: the session is
/// forgotten on this computer anyway, as the game does.
pub fn log_out(transport: &dyn Transport, hub: &str, session: &str) {
    let _ = transport.send(hub, &log_out_request(session));
}

/// `account.ron`, field for field and in the same order as the game's `AccountFile`
/// (`client/src/account/file.rs`). It holds secrets: no `Debug` that prints them.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountFile {
    /// The base URL of the hub the account is on.
    pub hub: String,
    pub username: String,
    /// The account's id, a UUID as text (how the game's `Uuid` reads and writes in RON).
    pub account: String,
    /// The bearer token of the session.
    pub session: String,
    /// The seed of the Ed25519 device key, 32 bytes in hex, made with the file.
    pub device_key: String,
    /// The certificate the game asks for at its start, when it has none.
    #[serde(default)]
    pub certificate: Option<String>,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default)]
    pub expires_at: Option<u64>,
}

impl std::fmt::Debug for AccountFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountFile")
            .field("hub", &self.hub)
            .field("username", &self.username)
            .field("account", &self.account)
            .field("session", &"<redacted>")
            .field("device_key", &"<redacted>")
            .finish_non_exhaustive()
    }
}

impl AccountFile {
    /// A signed-in account on `hub` with a new device key and no certificate yet, as the game
    /// makes it after a log-in (`AccountFile::new`).
    pub fn new(hub: &str, session: &Session) -> io::Result<Self> {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).map_err(io::Error::other)?;
        Ok(Self {
            hub: hub.to_string(),
            username: session.account.username.clone(),
            account: session.account.id.clone(),
            session: session.session.clone(),
            device_key: hex::encode(seed),
            certificate: None,
            signature: None,
            expires_at: None,
        })
    }

    /// The text of the file, as the game's `save` writes it: pretty RON.
    pub fn to_ron(&self) -> String {
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::new())
            .expect("strings and numbers make RON")
    }

    /// Writes the file atomically, readable by its owner only on Unix, as the game's
    /// `write_atomically`.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let _ = fs::remove_file(&tmp);
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        file.write_all(self.to_ron().as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    }
}

/// The folders the account is written to and deleted from: the shared settings when they are
/// shared, then the game folder of each installation, each once.
pub fn folders(config: &Config, layout: &Layout) -> Vec<PathBuf> {
    let mut folders = Vec::new();
    if config.settings.share_settings {
        folders.push(layout.shared());
    }
    for installation in &config.installations {
        let folder = config.game_folder(layout, installation);
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders
}

/// Keeps `file` in each of `folders`. The shared settings, made the first time from the game's
/// default folder (`launch::settings_in`), are made so before the account goes in, or the
/// player's settings would not be carried over. Fails on the first folder that cannot be
/// written.
pub fn save_everywhere(file: &AccountFile, folders: &[PathBuf], layout: &Layout) -> io::Result<()> {
    let shared = layout.shared();
    if folders.contains(&shared) && !shared.exists() {
        launch::settings_in(&shared, &paths::default_game_folder(), &shared)?;
    }
    for folder in folders {
        file.save(&folder.join(ACCOUNT_FILE))?;
    }
    Ok(())
}

/// Deletes `account.ron` from each of `folders`; fine where there is none.
pub fn forget_everywhere(folders: &[PathBuf]) -> io::Result<()> {
    let mut result = Ok(());
    for folder in folders {
        match fs::remove_file(folder.join(ACCOUNT_FILE)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => result = Err(e),
            _ => {}
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, collections::VecDeque};

    use super::*;

    /// `account.ron` as the game's `AccountFile::save` writes it: ron's pretty output, its
    /// fields in their order, the trailing commas, a certificate kept.
    const GAME_FILE: &str = "(\n    hub: \"https://hub.example\",\n    username: \"Alex\",\n    \
        account: \"01020304-0506-0708-090a-0b0c0d0e0f10\",\n    session: \"tok\",\n    \
        device_key: \"1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f\",\n    \
        certificate: Some(\"AQID\"),\n    signature: Some(\"BAUG\"),\n    \
        expires_at: Some(1800000000),\n)";

    /// A request as the fake hub saw it: base URL, method, path, bearer token, body.
    type Sent = (
        String,
        &'static str,
        &'static str,
        Option<String>,
        Option<String>,
    );

    /// A hub that answers from a list, and keeps what it was sent.
    #[derive(Default)]
    struct Fake {
        answers: RefCell<VecDeque<Result<Response, String>>>,
        sent: RefCell<Vec<Sent>>,
    }

    impl Fake {
        fn answering(status: u16, body: &str) -> Self {
            let fake = Self::default();
            fake.answers.borrow_mut().push_back(Ok(Response {
                status,
                body: body.into(),
            }));
            fake
        }
    }

    impl Transport for Fake {
        fn send(&self, hub: &str, request: &Request) -> Result<Response, String> {
            self.sent.borrow_mut().push((
                hub.to_string(),
                request.method,
                request.path,
                request.session.clone(),
                request.body.clone(),
            ));
            self.answers
                .borrow_mut()
                .pop_front()
                .unwrap_or_else(|| Err("connection refused".into()))
        }
    }

    const SESSION: &str = r#"{"account":{"id":"7b1e5c2e-0000-4000-8000-000000000001","username":"Alex"},"session":"tok"}"#;

    #[test]
    fn logging_in_posts_the_credentials_to_the_sessions_of_the_hub() {
        let hub = Fake::answering(200, SESSION);
        let session = sign_in(&hub, "https://h", Form::LogIn, "  Alex ", "pw word").unwrap();
        assert_eq!(session.account.username, "Alex");
        assert_eq!(session.session, "tok");
        assert_eq!(session.recovery_code, None);
        let sent = hub.sent.borrow();
        let (base, method, path, bearer, body) = &sent[0];
        assert_eq!(
            (base.as_str(), *method, *path),
            ("https://h", "POST", "/v1/sessions")
        );
        assert_eq!(bearer, &None);
        let body: serde_json::Value = serde_json::from_str(body.as_deref().unwrap()).unwrap();
        assert_eq!(
            body,
            serde_json::json!({"username": "Alex", "password": "pw word"})
        );
    }

    #[test]
    fn a_new_account_goes_to_the_accounts_and_brings_its_recovery_code() {
        let hub = Fake::answering(
            201,
            r#"{"account":{"id":"7b1e5c2e-0000-4000-8000-000000000001","username":"Alex"},
                "session":"tok","recovery_code":"RCV-AAAAA-BBBBB-CCCCC"}"#,
        );
        let session = sign_in(&hub, "https://h", Form::SignUp, "Alex", "long enough").unwrap();
        assert_eq!(hub.sent.borrow()[0].2, "/v1/accounts");
        assert!(session.recovery_code.is_some());
    }

    #[test]
    fn a_refusal_of_the_hub_keeps_its_code_and_goes_under_its_field() {
        let refused = |code: &str| {
            let body = format!(r#"{{"error":"{code}","message":"Because."}}"#);
            sign_in(&Fake::answering(400, &body), "h", Form::LogIn, "a", "b").unwrap_err()
        };
        assert_eq!(
            refused("bad_credentials"),
            Failure::Refused {
                code: "bad_credentials".into(),
                message: "Because.".into()
            }
        );
        assert_eq!(refused("bad_credentials").field(), Some(Field::Password));
        assert_eq!(refused("username_taken").field(), Some(Field::Username));
        assert_eq!(refused("weak_password").field(), Some(Field::Password));
        // what the form has no field for goes over the whole form
        assert_eq!(refused("rate_limited").field(), None);
        assert_eq!(refused("from_the_future").field(), None);
    }

    #[test]
    fn no_answer_or_a_proxy_error_is_an_unreachable_hub_and_nonsense_is_malformed() {
        assert_eq!(
            sign_in(&Fake::default(), "h", Form::LogIn, "a", "b").unwrap_err(),
            Failure::Unreachable
        );
        let gateway = Fake::answering(502, "<html>Bad gateway</html>");
        assert_eq!(
            sign_in(&gateway, "h", Form::LogIn, "a", "b").unwrap_err(),
            Failure::Unreachable
        );
        let nonsense = Fake::answering(200, r#"{"account":{"id":"x","username":""},"session":""}"#);
        assert_eq!(
            sign_in(&nonsense, "h", Form::LogIn, "a", "b").unwrap_err(),
            Failure::Malformed
        );
    }

    #[test]
    fn logging_out_deletes_the_current_session_with_its_token() {
        let hub = Fake::default();
        log_out(&hub, "https://h", "tok");
        let sent = hub.sent.borrow();
        assert_eq!(sent[0].1, "DELETE");
        assert_eq!(sent[0].2, "/v1/sessions/current");
        assert_eq!(sent[0].3.as_deref(), Some("tok"));
    }

    #[test]
    fn the_forms_follow_the_rules_of_the_hub() {
        use Problem::*;
        let problems = |form, u: &str, p: &str, c: &str| -> Vec<Problem> {
            check(form, u, p, c).into_iter().map(|(_, p)| p).collect()
        };
        assert_eq!(
            problems(Form::LogIn, " ", "", ""),
            [EnterUsername, EnterPassword]
        );
        // logging in asks nothing of the length: an old password is the hub's to judge
        assert!(problems(Form::LogIn, "Alex", "short", "").is_empty());

        let long = "a".repeat(MIN_PASSWORD);
        assert!(problems(Form::SignUp, "Alex_2", &long, &long).is_empty());
        let too_long_name = "a".repeat(*USERNAME_LENGTHS.end() + 1);
        let too_short_name = "a".repeat(*USERNAME_LENGTHS.start() - 1);
        for name in [
            "Al ex",
            "Alé",
            too_long_name.as_str(),
            too_short_name.as_str(),
        ] {
            assert_eq!(
                problems(Form::SignUp, name, &long, &long),
                [UsernameRules],
                "{name}"
            );
        }
        let short = "a".repeat(MIN_PASSWORD - 1);
        assert_eq!(
            problems(Form::SignUp, "Alex", &short, &short),
            [PasswordShort]
        );
        let huge = "a".repeat(MAX_PASSWORD + 1);
        assert_eq!(problems(Form::SignUp, "Alex", &huge, &huge), [PasswordLong]);
        assert_eq!(
            check(Form::SignUp, "Alex", &long, "other"),
            [(Field::Confirm, PasswordsDiffer)]
        );
    }

    #[test]
    fn the_file_the_game_wrote_reads_and_writes_back_the_same() {
        let file: AccountFile = ron::from_str(GAME_FILE).unwrap();
        assert_eq!(file.username, "Alex");
        assert_eq!(file.expires_at, Some(1_800_000_000));
        assert_eq!(file.to_ron(), GAME_FILE);
    }

    fn session() -> Session {
        serde_json::from_str(SESSION).unwrap()
    }

    #[test]
    fn a_signed_in_file_is_what_the_game_and_the_friends_list_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(ACCOUNT_FILE);
        let file = AccountFile::new("https://hub.example", &session()).unwrap();
        file.save(&path).unwrap();

        let text = fs::read_to_string(&path).unwrap();
        let back: AccountFile = ron::from_str(&text).unwrap();
        assert_eq!(back, file);
        // the game asks for a certificate at start: none yet
        assert_eq!(back.certificate, None);
        // the device key is 32 bytes of hex, as the game's `key_from_hex` reads it
        assert_eq!(hex::decode(&back.device_key).unwrap().len(), 32); // hygiene: an Ed25519 key is 32 bytes by definition, not content
        assert!(!dir.path().join("account.ron.tmp").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "readable by its owner only");
        }
        let shown = format!("{file:?}");
        assert!(!shown.contains("tok") && !shown.contains(&file.device_key));
    }

    #[test]
    fn the_friends_list_reads_the_account_the_launcher_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().join("home"));
        let folder = dir.path().join("game");
        let file = AccountFile::new("https://hub.example", &session()).unwrap();
        save_everywhere(&file, std::slice::from_ref(&folder), &layout).unwrap();
        let read = crate::friends::read_account(&[folder]).unwrap();
        assert_eq!(read.username, "Alex");
        assert_eq!(read.session, "tok");
        assert_eq!(read.hub, "https://hub.example");
    }

    #[test]
    fn every_sign_in_gets_its_own_device_key() {
        let one = AccountFile::new("h", &session()).unwrap();
        let two = AccountFile::new("h", &session()).unwrap();
        assert_ne!(one.device_key, two.device_key);
    }

    fn layout_with(dir: &Path, share: bool) -> (Config, Layout) {
        let layout = Layout::new(dir.join("home"));
        let mut config = Config::load(&layout);
        config.settings.share_settings = share;
        (config, layout)
    }

    #[test]
    fn the_account_goes_to_every_game_folder_and_the_shared_settings_once_each() {
        let dir = tempfile::tempdir().unwrap();
        let (config, layout) = layout_with(dir.path(), true);
        let folders = folders(&config, &layout);
        assert_eq!(folders.first(), Some(&layout.shared()));
        for installation in &config.installations {
            assert!(folders.contains(&config.game_folder(&layout, installation)));
        }
        let mut unique = folders.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), folders.len());

        let (config, layout) = layout_with(dir.path(), false);
        assert!(!super::folders(&config, &layout).contains(&layout.shared()));
    }

    #[test]
    fn logging_out_removes_every_copy_so_none_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b, none) = (
            dir.path().join("a"),
            dir.path().join("b"),
            dir.path().join("c"),
        );
        let layout = Layout::new(dir.path().join("home"));
        let file = AccountFile::new("https://h", &session()).unwrap();
        save_everywhere(&file, &[a.clone(), b.clone()], &layout).unwrap();
        for folder in [&a, &b] {
            let back: AccountFile =
                ron::from_str(&fs::read_to_string(folder.join(ACCOUNT_FILE)).unwrap()).unwrap();
            assert_eq!(back, file);
        }
        forget_everywhere(&[a.clone(), b.clone(), none]).unwrap();
        assert!(!a.join(ACCOUNT_FILE).exists());
        assert!(!b.join(ACCOUNT_FILE).exists());
    }

    #[test]
    fn only_a_safe_address_may_take_the_secrets_of_an_account() {
        for good in [
            "https://hub.example",
            "http://localhost:8080",
            "http://127.0.0.1:3000/",
            "http://[::1]:8080",
        ] {
            assert!(usable_hub(good), "{good}");
        }
        for bad in [
            "http://hub.example",
            "http://localhost@hub.example",
            "/tmp/hub",
            "file:///tmp/hub",
        ] {
            assert!(!usable_hub(bad), "{bad}");
        }
        assert_eq!(host_of("https://hub.rustcraft.dev/"), "hub.rustcraft.dev");
    }
}
