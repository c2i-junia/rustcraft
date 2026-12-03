//! The configuration of the official network in the database, versioned: its games, seasons and
//! forced whims ([`Catalogue`]), kept in TOML as `network.toml` writes them
//! (`network_config_versions`). The hub uses the last version, which it holds in
//! `Hosting::games`: publishing one puts it in use at once, for the instances that start after
//! it, the queue, the rewards of the rounds reported and the seasons, without a restart. The
//! first version is made from `--network-config` (or the built-in example) when the database has
//! none; after that the file is not read again.
//!
//! The web admin edits one draft (`network_config_draft`), always valid, publishes it with a note,
//! or goes back to an old version by publishing a copy of it. A quick change (a game turned off,
//! the whim of the week forced) publishes at once, and is made to the draft too. Every
//! publication is audited with its diff, and tells the admin's pages.

use std::fmt::Write as _;

use rustcraft_protocol::api::ErrorCode;
use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use time::OffsetDateTime;

use super::catalogue::{Catalogue, Problem};
use crate::{admin::Actor, error::AppError, live::Topic, AppState};

/// The advisory lock under which versions and the draft are written.
const CONFIG_LOCK: i64 = 0x4e45_5443_4f4e_4649;
/// The author of the first version, made from the file.
pub const FROM_FILE: &str = "hub";
/// The longest note of a publication, in `char`s.
pub const NOTE_LENGTH: usize = 200;

/// A published version.
#[derive(Clone, Debug)]
pub struct Version {
    pub number: i32,
    pub content: String,
    pub catalogue: Catalogue,
    pub author: String,
    pub note: String,
    pub created_at: OffsetDateTime,
}

/// The draft of the next version.
#[derive(Clone, Debug)]
pub struct Draft {
    pub content: String,
    pub catalogue: Catalogue,
    pub base_version: i32,
    pub author: String,
    pub updated_at: OffsetDateTime,
}

/// A version in the history, without its content.
#[derive(Clone, Debug, Serialize)]
pub struct VersionSummary {
    pub version: i32,
    pub author: String,
    pub note: String,
    /// Unix seconds.
    pub created_at: i64,
}

/// Why a configuration is refused: what is wrong with it, field by field.
#[derive(Debug)]
pub enum Refusal {
    Invalid(Vec<Problem>),
    Error(AppError),
}

impl From<AppError> for Refusal {
    fn from(error: AppError) -> Self {
        Self::Error(error)
    }
}

impl From<sqlx::Error> for Refusal {
    fn from(error: sqlx::Error) -> Self {
        Self::Error(error.into())
    }
}

type VersionRow = (i32, String, String, String, OffsetDateTime);

fn version_of(row: VersionRow) -> Result<Version, AppError> {
    let (number, content, author, note, created_at) = row;
    let catalogue = Catalogue::parse(&content).map_err(|error| {
        tracing::error!(number, %error, "a version of the network's configuration does not parse");
        AppError::new(
            ErrorCode::Internal,
            format!("The version {number} of the configuration does not read: {error:#}"),
        )
    })?;
    Ok(Version {
        number,
        content,
        catalogue,
        author,
        note,
        created_at,
    })
}

const VERSION_ROW: &str =
    "SELECT version, content, author, note, created_at FROM network_config_versions";

async fn lock(tx: &mut Transaction<'_, Postgres>) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(CONFIG_LOCK)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn latest_row(conn: &mut PgConnection) -> Result<Option<VersionRow>, sqlx::Error> {
    sqlx::query_as(&format!("{VERSION_ROW} ORDER BY version DESC LIMIT 1"))
        .fetch_optional(conn)
        .await
}

/// The last version, made from the catalogue in use when there is none yet, in `tx`, which
/// holds the lock.
async fn ensure(tx: &mut Transaction<'_, Postgres>, state: &AppState) -> Result<Version, AppError> {
    if let Some(row) = latest_row(tx).await? {
        return version_of(row);
    }
    let catalogue = state.realms.games.get();
    let row: VersionRow = sqlx::query_as(
        "INSERT INTO network_config_versions (version, content, author, note) \
         VALUES (1, $1, $2, 'From the configuration file') \
         RETURNING version, content, author, note, created_at",
    )
    .bind(catalogue.to_toml())
    .bind(FROM_FILE)
    .fetch_one(&mut **tx)
    .await?;
    version_of(row)
}

/// As the hub starts: makes the first version from the catalogue it read from its file when
/// the database has none, else puts the last version in use. A last version that does not read
/// (written by a later hub) leaves the file's in use, with a warning.
pub async fn init(state: &AppState) -> anyhow::Result<()> {
    let mut tx = state.db.begin().await?;
    lock(&mut tx).await?;
    match ensure(&mut tx, state).await {
        Ok(version) => {
            tx.commit().await?;
            tracing::info!(
                version = version.number,
                "the network's configuration is in use"
            );
            state.realms.games.set(version.number, version.catalogue);
        }
        Err(error) => {
            tracing::warn!(
                error = error.message,
                "the network keeps the configuration of its file"
            );
        }
    }
    Ok(())
}

/// The version in use, made first when there is none.
pub async fn current(state: &AppState) -> Result<Version, AppError> {
    let mut conn = state.db.acquire().await?;
    if let Some(row) = latest_row(&mut conn).await? {
        return version_of(row);
    }
    drop(conn);
    let mut tx = state.db.begin().await?;
    lock(&mut tx).await?;
    let version = ensure(&mut tx, state).await?;
    tx.commit().await?;
    Ok(version)
}

/// Every version, the newest first.
pub async fn history(db: &PgPool) -> Result<Vec<VersionSummary>, sqlx::Error> {
    let rows: Vec<(i32, String, String, OffsetDateTime)> = sqlx::query_as(
        "SELECT version, author, note, created_at FROM network_config_versions \
         ORDER BY version DESC",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(version, author, note, at)| VersionSummary {
            version,
            author,
            note,
            created_at: at.unix_timestamp(),
        })
        .collect())
}

/// The version `number`.
pub async fn version(db: &PgPool, number: i32) -> Result<Option<Version>, AppError> {
    let row: Option<VersionRow> = sqlx::query_as(&format!("{VERSION_ROW} WHERE version = $1"))
        .bind(number)
        .fetch_optional(db)
        .await?;
    row.map(version_of).transpose()
}

type DraftRow = (String, i32, String, OffsetDateTime);

async fn draft_in(conn: &mut PgConnection) -> Result<Option<Draft>, AppError> {
    let row: Option<DraftRow> = sqlx::query_as(
        "SELECT content, base_version, author, updated_at FROM network_config_draft",
    )
    .fetch_optional(conn)
    .await?;
    let Some((content, base_version, author, updated_at)) = row else {
        return Ok(None);
    };
    let catalogue = Catalogue::parse(&content).map_err(|error| {
        AppError::new(
            ErrorCode::Internal,
            format!("The draft does not read: {error:#}"),
        )
    })?;
    Ok(Some(Draft {
        content,
        catalogue,
        base_version,
        author,
        updated_at,
    }))
}

/// The draft, if there is one.
pub async fn draft(db: &PgPool) -> Result<Option<Draft>, AppError> {
    draft_in(&mut *db.acquire().await?).await
}

async fn write_draft(
    tx: &mut Transaction<'_, Postgres>,
    catalogue: &Catalogue,
    base_version: i32,
    author: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO network_config_draft (id, content, base_version, author) \
         VALUES (true, $1, $2, $3) \
         ON CONFLICT (id) DO UPDATE SET content = EXCLUDED.content, \
             base_version = EXCLUDED.base_version, author = EXCLUDED.author, updated_at = now()",
    )
    .bind(catalogue.to_toml())
    .bind(base_version)
    .bind(author)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Checks `catalogue`: refused with its problems.
pub fn check(catalogue: &Catalogue) -> Result<(), Refusal> {
    let problems = catalogue.problems();
    if problems.is_empty() {
        Ok(())
    } else {
        Err(Refusal::Invalid(problems))
    }
}

/// Writes the draft, as `actor`; refused with its problems when it is not valid. A draft made
/// anew is based on the version in use.
pub async fn save_draft(
    state: &AppState,
    actor: &Actor,
    catalogue: Catalogue,
) -> Result<Draft, Refusal> {
    check(&catalogue)?;
    let mut tx = state.db.begin().await?;
    lock(&mut tx).await?;
    let base = match draft_in(&mut tx).await? {
        Some(draft) => draft.base_version,
        None => ensure(&mut tx, state).await?.number,
    };
    write_draft(&mut tx, &catalogue, base, actor.name()).await?;
    actor
        .record(
            &mut tx,
            "network_config_draft_saved",
            None,
            json!({"base_version": base}),
        )
        .await?;
    let draft = draft_in(&mut tx)
        .await?
        .ok_or_else(crate::realms::internal)?;
    tx.commit().await?;
    state.notify(Topic::Config);
    Ok(draft)
}

/// Throws the draft away; false when there was none.
pub async fn discard_draft(state: &AppState, actor: &Actor) -> Result<bool, AppError> {
    let mut tx = state.db.begin().await?;
    lock(&mut tx).await?;
    let gone = sqlx::query("DELETE FROM network_config_draft")
        .execute(&mut *tx)
        .await?
        .rows_affected()
        > 0;
    if gone {
        actor
            .record(&mut tx, "network_config_draft_discarded", None, json!({}))
            .await?;
    }
    tx.commit().await?;
    if gone {
        state.notify(Topic::Config);
    }
    Ok(gone)
}

fn check_note(note: &str) -> Result<String, AppError> {
    let note = note.trim();
    if note.chars().count() > NOTE_LENGTH || note.chars().any(char::is_control) {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            format!("A note has at most {NOTE_LENGTH} characters, on one line."),
        ));
    }
    Ok(note.to_owned())
}

/// Writes `catalogue` as the version after `previous`, in `tx`, which holds the lock, and
/// audits it with its diff and `details`.
async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    actor: &Actor,
    previous: &Version,
    catalogue: Catalogue,
    note: &str,
    mut details: serde_json::Value,
) -> Result<Version, AppError> {
    let content = catalogue.to_toml();
    let number = previous.number + 1;
    let row: VersionRow = sqlx::query_as(
        "INSERT INTO network_config_versions (version, content, author, note) \
         VALUES ($1, $2, $3, $4) RETURNING version, content, author, note, created_at",
    )
    .bind(number)
    .bind(&content)
    .bind(actor.name())
    .bind(note)
    .fetch_one(&mut **tx)
    .await?;
    details["version"] = number.into();
    details["note"] = note.into();
    details["diff"] = unified(&diff(&previous.content, &content)).into();
    actor
        .record(tx, "network_config_published", None, details)
        .await?;
    version_of(row)
}

/// Once a version is committed: puts it in use and tells the admin's pages.
fn put_in_use(state: &AppState, version: &Version) {
    state
        .realms
        .games
        .set(version.number, version.catalogue.clone());
    state.notify(Topic::Config);
    state.notify(Topic::Network);
}

/// Publishes the draft as the next version, with `note`, and throws the draft away. 400 when
/// there is no draft or it changes nothing.
pub async fn publish(state: &AppState, actor: &Actor, note: &str) -> Result<Version, AppError> {
    let note = check_note(note)?;
    let mut tx = state.db.begin().await?;
    lock(&mut tx).await?;
    let previous = ensure(&mut tx, state).await?;
    let draft = draft_in(&mut tx)
        .await?
        .ok_or_else(|| AppError::new(ErrorCode::InvalidRequest, "There is no draft to publish."))?;
    if draft.catalogue == previous.catalogue {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            "The draft is the version in use: there is nothing to publish.",
        ));
    }
    let version = insert(
        &mut tx,
        actor,
        &previous,
        draft.catalogue,
        &note,
        json!({"base_version": draft.base_version}),
    )
    .await?;
    sqlx::query("DELETE FROM network_config_draft")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    put_in_use(state, &version);
    Ok(version)
}

/// Goes back to the version `number`: publishes a copy of it. The draft stays, and tells it was
/// based on an older version.
pub async fn restore(
    state: &AppState,
    actor: &Actor,
    number: i32,
    note: &str,
) -> Result<Version, AppError> {
    let note = check_note(note)?;
    let old = version(&state.db, number)
        .await?
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "There is no such version."))?;
    let mut tx = state.db.begin().await?;
    lock(&mut tx).await?;
    let previous = ensure(&mut tx, state).await?;
    if old.catalogue == previous.catalogue {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            format!("The version {number} is the one in use."),
        ));
    }
    let note = if note.is_empty() {
        format!("Back to version {number}")
    } else {
        note
    };
    let version = insert(
        &mut tx,
        actor,
        &previous,
        old.catalogue,
        &note,
        json!({"restored_from": number}),
    )
    .await?;
    tx.commit().await?;
    put_in_use(state, &version);
    Ok(version)
}

/// Publishes the version in use changed by `change`, with `note`, at once, and makes the same
/// change to the draft when there is one (and it stays valid). `change` refuses with a message.
/// Nothing is published when it changes nothing.
pub async fn change(
    state: &AppState,
    actor: &Actor,
    note: &str,
    details: serde_json::Value,
    change: impl Fn(&mut Catalogue) -> Result<(), String>,
) -> Result<Version, Refusal> {
    let mut tx = state.db.begin().await?;
    lock(&mut tx).await?;
    let previous = ensure(&mut tx, state).await?;
    let mut catalogue = previous.catalogue.clone();
    change(&mut catalogue).map_err(|message| AppError::new(ErrorCode::InvalidRequest, message))?;
    check(&catalogue)?;
    if catalogue == previous.catalogue {
        return Ok(previous);
    }
    if let Some(mut draft) = draft_in(&mut tx).await? {
        if change(&mut draft.catalogue).is_ok() && draft.catalogue.problems().is_empty() {
            write_draft(&mut tx, &draft.catalogue, draft.base_version, &draft.author).await?;
        }
    }
    let version = insert(&mut tx, actor, &previous, catalogue, note, details).await?;
    tx.commit().await?;
    put_in_use(state, &version);
    Ok(version)
}

/// A line of a diff: kept, added or removed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Line {
    /// ` `, `+` or `-`.
    pub op: char,
    pub text: String,
}

/// A run of changed lines with their context, and the game or season they are in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Hunk {
    /// `games: arena`, `seasons: 2`…, or nothing before the first one.
    pub place: Option<String>,
    pub lines: Vec<Line>,
}

/// The lines of context around a change.
const CONTEXT: usize = 3;

/// What changes from `old` to `new`, line by line, in hunks with [`CONTEXT`] lines around them.
pub fn diff(old: &str, new: &str) -> Vec<Hunk> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    // the longest common subsequence, from the ends
    let mut lcs = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lcs[i][j] = if a[i] == b[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let mut all: Vec<(char, &str)> = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            all.push((' ', a[i]));
            i += 1;
            j += 1;
        } else if i < a.len() && (j == b.len() || lcs[i + 1][j] >= lcs[i][j + 1]) {
            // what goes before what comes
            all.push(('-', a[i]));
            i += 1;
        } else {
            all.push(('+', b[j]));
            j += 1;
        }
    }
    let mut hunks: Vec<Hunk> = Vec::new();
    // the end of the last hunk
    let mut end = 0;
    for k in (0..all.len()).filter(|&k| all[k].0 != ' ') {
        let from = k.saturating_sub(CONTEXT);
        let to = (k + CONTEXT + 1).min(all.len());
        match hunks.last_mut() {
            Some(hunk) if from <= end => hunk.lines.extend(all[end..to].iter().map(line)),
            _ => hunks.push(Hunk {
                place: place(&all[..=k]),
                lines: all[from..to].iter().map(line).collect(),
            }),
        }
        end = to;
    }
    hunks
}

fn line(&(op, text): &(char, &str)) -> Line {
    Line {
        op,
        text: text.to_owned(),
    }
}

/// The game, season or week a hunk is in: the last `id = "…"`, `number = …` or `week = …` of
/// `before`, the lines up to its first change.
fn place(before: &[(char, &str)]) -> Option<String> {
    before.iter().rev().find_map(|&(_, text)| {
        let text = text.trim();
        if let Some(id) = text.strip_prefix("id = ") {
            Some(format!("games: {}", id.trim_matches('"')))
        } else if let Some(number) = text.strip_prefix("number = ") {
            Some(format!("seasons: {number}"))
        } else {
            text.strip_prefix("week = ")
                .map(|week| format!("whims: {}", week.trim_matches('"')))
        }
    })
}

/// The hunks as a unified diff: `@@ place`, then the lines after their sign.
pub fn unified(hunks: &[Hunk]) -> String {
    let mut text = String::new();
    for hunk in hunks {
        let _ = writeln!(text, "@@ {}", hunk.place.as_deref().unwrap_or(""));
        for line in &hunk.lines {
            let _ = writeln!(text, "{}{}", line.op, line.text);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_catalogue_written_in_toml_reads_back_the_same() {
        let catalogue = Catalogue::default();
        let text = catalogue.to_toml();
        assert_eq!(Catalogue::parse(&text).unwrap(), catalogue);
        assert!(text.contains("enabled = true"));
        // the games of a file written before `enabled` are on
        let old = "[[games]]\nid = \"a\"\nname = \"A\"\nmin_players = 1\nmax_players = 2\n";
        assert!(Catalogue::parse(old).unwrap().games[0].enabled);
    }

    #[test]
    fn a_diff_shows_the_changed_lines_with_their_game() {
        let mut catalogue = Catalogue::default();
        let before = catalogue.to_toml();
        catalogue.games[2].enabled = false;
        catalogue.games[5].max_players = 6;
        let hunks = diff(&before, &catalogue.to_toml());
        assert_eq!(hunks.len(), 2);
        assert_eq!(hunks[0].place.as_deref(), Some("games: arena"));
        let changes = |hunk: &Hunk| -> Vec<String> {
            hunk.lines
                .iter()
                .filter(|line| line.op != ' ')
                .map(|line| format!("{}{}", line.op, line.text))
                .collect()
        };
        assert_eq!(changes(&hunks[0]), ["-enabled = true", "+enabled = false"]);
        assert_eq!(hunks[1].place.as_deref(), Some("games: firebrand"));
        assert_eq!(changes(&hunks[1]), ["-max_players = 4", "+max_players = 6"]);
        assert!(diff(&before, &before).is_empty());
        assert!(unified(&hunks).starts_with("@@ games: arena\n"));
    }
}
