//! The audit log: who did what to which account.

use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

/// The actor of what an account does itself.
pub const SELF: &str = "self";
/// The actor of the `rustcraft-hub admin` commands.
pub const ADMIN_CLI: &str = "admin-cli";
/// The actor of a request with no account behind it, such as a failed login.
pub const ANONYMOUS: &str = "anonymous";

/// What the web admin's Log files an action under, as its filter "About" names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Area {
    /// The official server: its configuration, its lobby, its announcements, its records.
    Official,
    /// The realms: started, stopped, archived.
    Realms,
    /// The friend invites and their relay.
    Invites,
    /// What players do to their own account: sign up, log in, passwords, certificates.
    Players,
    /// Sanctions and reports.
    Moderation,
    /// The rights of accounts and the logins of the web admin.
    Staff,
    /// The hub's deployments.
    Machine,
    /// The performance telemetry: its API tokens.
    Performance,
}

impl Area {
    pub const ALL: [Area; 8] = [
        Area::Official,
        Area::Realms,
        Area::Invites,
        Area::Players,
        Area::Moderation,
        Area::Staff,
        Area::Machine,
        Area::Performance,
    ];

    /// Its name in the API: `official`, `realms`, `invites`, `players`, `moderation`, `staff`,
    /// `machine`, `performance`.
    pub fn name(self) -> &'static str {
        match self {
            Area::Official => "official",
            Area::Realms => "realms",
            Area::Invites => "invites",
            Area::Players => "players",
            Area::Moderation => "moderation",
            Area::Staff => "staff",
            Area::Machine => "machine",
            Area::Performance => "performance",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|area| area.name() == name)
    }

    /// The actions filed under it.
    pub fn actions(self) -> Vec<&'static str> {
        ACTIONS
            .iter()
            .filter(|(_, area)| *area == self)
            .map(|(action, _)| *action)
            .collect()
    }
}

/// Every action the hub writes to the log, and its area. An action written but missing here
/// fails the tests ([`record`] checks it in debug builds): add it with its area.
pub const ACTIONS: &[(&str, Area)] = &[
    // players, on their own account
    ("signup", Area::Players),
    ("login", Area::Players),
    ("account_web_login", Area::Players),
    ("login_failed", Area::Players),
    ("password_changed", Area::Players),
    ("recovery_used", Area::Players),
    ("certificate_issued", Area::Players),
    ("account_deleted", Area::Players),
    ("password_reset", Area::Players),
    ("sessions_ended", Area::Players),
    // the staff
    ("admin_login", Area::Staff),
    ("admin_login_refused", Area::Staff),
    ("admin_logout", Area::Staff),
    ("admin_session_ended", Area::Staff),
    ("role_granted", Area::Staff),
    ("role_revoked", Area::Staff),
    ("realm_quota_set", Area::Staff),
    // moderation
    ("suspended", Area::Moderation),
    ("unsuspended", Area::Moderation),
    ("network_warned", Area::Moderation),
    ("network_warning_withdrawn", Area::Moderation),
    ("network_muted", Area::Moderation),
    ("network_unmuted", Area::Moderation),
    ("network_report_resolved", Area::Moderation),
    ("network_reports_resolved", Area::Moderation),
    // the official server
    ("network_config_draft_saved", Area::Official),
    ("network_config_draft_discarded", Area::Official),
    ("network_config_published", Area::Official),
    ("network_lobby_woken", Area::Official),
    ("network_lobby_slept", Area::Official),
    ("network_sleep_set", Area::Official),
    ("network_announcement_created", Area::Official),
    ("network_announcement_stopped", Area::Official),
    ("network_record_removed", Area::Official),
    ("habitants_set", Area::Official),
    // realms
    ("realm_started", Area::Realms),
    ("realm_stopped", Area::Realms),
    ("realm_archived", Area::Realms),
    ("realm_member_invited", Area::Realms),
    // friend invites
    ("relay_limits_set", Area::Invites),
    ("relay_paused", Area::Invites),
    ("relay_resumed", Area::Invites),
    ("invite_ended", Area::Invites),
    // the hub
    ("hub_update_requested", Area::Machine),
    ("hub_rollback_requested", Area::Machine),
    // the performance telemetry
    ("telemetry_token_created", Area::Performance),
    ("telemetry_token_revoked", Area::Performance),
];

/// The area of `action`; none for an action the hub does not know (one written by an older
/// or newer version).
pub fn area(action: &str) -> Option<Area> {
    ACTIONS
        .iter()
        .find(|(known, _)| *known == action)
        .map(|(_, area)| *area)
}

pub async fn record(
    conn: &mut PgConnection,
    actor: &str,
    action: &str,
    account_id: Option<Uuid>,
    details: Value,
) -> Result<(), sqlx::Error> {
    debug_assert!(
        area(action).is_some(),
        "the action {action:?} has no area in audit::ACTIONS: add it there"
    );
    sqlx::query(
        "INSERT INTO audit_log (actor, action, account_id, details) VALUES ($1, $2, $3, $4)",
    )
    .bind(actor)
    .bind(action)
    .bind(account_id)
    .bind(details)
    .execute(conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn each_action_has_one_area() {
        let mut seen = HashSet::new();
        for (action, _) in ACTIONS {
            assert!(seen.insert(*action), "{action} is listed twice");
        }
        for area in Area::ALL {
            assert_eq!(Area::parse(area.name()), Some(area));
            assert!(!area.actions().is_empty(), "{area:?} files nothing");
        }
    }

    /// The actions written in the code, as string literals passed to a `record`: each must be
    /// in [`ACTIONS`]. The actions given through a variable (the updater's, the relay's
    /// limits) are checked by [`record`] in the tests that write them.
    #[test]
    fn every_action_the_code_writes_has_an_area() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![root];
        let mut missing = Vec::new();
        let mut found = 0;
        while let Some(path) = files.pop() {
            if path.is_dir() {
                files.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            if path.extension().is_none_or(|ext| ext != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for (at, _) in text.match_indices("record(") {
                // a call, not a function named so: `.record(` or `audit::record(`
                let before = &text[..at];
                if !(before.ends_with('.') || before.ends_with("audit::")) {
                    continue;
                }
                // the action is the first string literal of the call (the actor is a variable
                // or a constant); the keys of the details come after it
                let call = &text[at..(at + 300).min(text.len())];
                let call = call.split(".await").next().unwrap_or(call);
                // the details come after the action
                let call = call.split("json!").next().unwrap_or(call);
                if let Some(literal) = call.split('"').nth(1) {
                    let looks_like_action = literal.len() > 2
                        && literal.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
                    found += usize::from(looks_like_action);
                    if looks_like_action && area(literal).is_none() {
                        missing.push(format!("{}: {literal}", path.display()));
                    }
                }
            }
        }
        assert!(
            found > 30,
            "the scan found only {found} actions: it no longer reads the calls"
        );
        assert!(missing.is_empty(), "actions without an area: {missing:#?}");
    }
}
