//! The Workshop of the official network (L'Atelier): the cosmetics of
//! [`rustcraft_protocol::cosmetics`], bought with shards or earned by a level, a trophy or a tier
//! of a season, and what each account wears, one of each kind. Only the bought ones are stored
//! (`network_cosmetics`): those earned follow from the experience, the trophies and the
//! experience of each season (`network_seasons`), so that a player has them as soon as it earned
//! them. What a player wears (`network_equipped`) comes to
//! the servers with the presence of their players (`parties::presence`), for the others to see.
//!
//! An action that cannot be done (too few shards, a cosmetic not owned) is not an error: the
//! answer is the Workshop as it is, with the reason (`workshop.refused.*`, keys of the language
//! files), which the player is told.

use std::collections::{HashMap, HashSet};

use rustcraft_protocol::{
    api::{ErrorCode, WorkshopAction, WorkshopView},
    cosmetics::{cosmetic_of, CosmeticKind, Looks, Unlock, COSMETICS},
    progression::level_of,
    season::tier_of,
};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{progression, seasons};
use crate::error::AppError;

/// The ids of the cosmetics `account` owns, in the order of the catalogue: those it bought, and
/// those its `level`, its trophies `unlocked` and the tiers its experience of each season reached
/// (`seasons`, by number) earned it.
pub fn owned(
    bought: &HashSet<String>,
    level: u32,
    unlocked: &HashSet<String>,
    seasons: &HashMap<u32, u64>,
) -> Vec<String> {
    COSMETICS
        .iter()
        .filter(|cosmetic| match cosmetic.unlock {
            Unlock::Shards(_) => bought.contains(cosmetic.id),
            Unlock::Level(at) => level >= at,
            Unlock::Trophy(trophy) => unlocked.contains(trophy),
            Unlock::Season { season, tier } => {
                seasons.get(&season).is_some_and(|&xp| tier_of(xp) >= tier)
            }
        })
        .map(|cosmetic| cosmetic.id.to_string())
        .collect()
}

/// The shards and the experience of `account`.
async fn totals(db: &mut PgConnection, account: Uuid) -> Result<(u64, u64), sqlx::Error> {
    let (coins, xp): (i64, i64) =
        sqlx::query_as("SELECT coins, xp FROM network_profiles WHERE account_id = $1")
            .bind(account)
            .fetch_optional(&mut *db)
            .await?
            .unwrap_or_default();
    Ok((
        u64::try_from(coins).unwrap_or(0),
        u64::try_from(xp).unwrap_or(0),
    ))
}

/// The cosmetics `account` owns now.
pub async fn owned_by(
    db: &mut PgConnection,
    account: Uuid,
    xp: u64,
) -> Result<Vec<String>, sqlx::Error> {
    let bought: HashSet<String> =
        sqlx::query_scalar("SELECT cosmetic FROM network_cosmetics WHERE account_id = $1")
            .bind(account)
            .fetch_all(&mut *db)
            .await?
            .into_iter()
            .collect();
    let unlocked = progression::unlocked(&mut *db, account).await?;
    let seasons = seasons::xp_by_season(&mut *db, account).await?;
    Ok(owned(&bought, level_of(xp), &unlocked, &seasons))
}

/// What each account of `accounts` wears; those that wear nothing are left out.
pub async fn looks(
    db: &mut PgConnection,
    accounts: &[Uuid],
) -> Result<HashMap<Uuid, Looks>, sqlx::Error> {
    let rows: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT account_id, kind, cosmetic FROM network_equipped WHERE account_id = ANY($1)",
    )
    .bind(accounts)
    .fetch_all(db)
    .await?;
    let mut looks: HashMap<Uuid, Looks> = HashMap::new();
    for (account, kind, cosmetic) in rows {
        if let Some(kind) = CosmeticKind::parse(&kind) {
            looks.entry(account).or_default().set(kind, Some(cosmetic));
        }
    }
    Ok(looks)
}

/// The Workshop as `account` sees it.
async fn view(db: &mut PgConnection, account: Uuid) -> Result<WorkshopView, sqlx::Error> {
    let (coins, xp) = totals(&mut *db, account).await?;
    let owned = owned_by(&mut *db, account, xp).await?;
    let looks = looks(&mut *db, &[account])
        .await?
        .remove(&account)
        .unwrap_or_default();
    Ok(WorkshopView {
        coins,
        owned,
        looks,
        refused: None,
    })
}

/// Why `action` of `account` cannot be done, a key of the language files; none when it was done.
async fn act(
    db: &mut PgConnection,
    account: Uuid,
    action: &WorkshopAction,
) -> Result<Option<&'static str>, AppError> {
    let unknown = || AppError::new(ErrorCode::NotFound, "No cosmetic has that id.");
    match action {
        WorkshopAction::View => Ok(None),
        WorkshopAction::Buy { cosmetic } => {
            let cosmetic = cosmetic_of(cosmetic).ok_or_else(unknown)?;
            let Unlock::Shards(price) = cosmetic.unlock else {
                return Ok(Some("workshop.refused.earned"));
            };
            let (_, xp) = totals(&mut *db, account).await?;
            if owned_by(&mut *db, account, xp)
                .await?
                .iter()
                .any(|id| id == cosmetic.id)
            {
                return Ok(Some("workshop.refused.owned"));
            }
            // the shards are taken only when there are enough, whatever else runs meanwhile
            let paid = sqlx::query(
                "UPDATE network_profiles SET coins = coins - $2, updated_at = now() \
                 WHERE account_id = $1 AND coins >= $2",
            )
            .bind(account)
            .bind(i64::from(price))
            .execute(&mut *db)
            .await?;
            if paid.rows_affected() == 0 {
                return Ok(Some("workshop.refused.shards"));
            }
            sqlx::query(
                "INSERT INTO network_cosmetics (account_id, cosmetic, price) VALUES ($1, $2, $3)",
            )
            .bind(account)
            .bind(cosmetic.id)
            .bind(price as i32)
            .execute(&mut *db)
            .await?;
            Ok(None)
        }
        WorkshopAction::Equip { cosmetic } => {
            let cosmetic = cosmetic_of(cosmetic).ok_or_else(unknown)?;
            let (_, xp) = totals(&mut *db, account).await?;
            if !owned_by(&mut *db, account, xp)
                .await?
                .iter()
                .any(|id| id == cosmetic.id)
            {
                return Ok(Some("workshop.refused.locked"));
            }
            sqlx::query(
                "INSERT INTO network_equipped (account_id, kind, cosmetic) VALUES ($1, $2, $3) \
                 ON CONFLICT (account_id, kind) DO UPDATE SET cosmetic = EXCLUDED.cosmetic",
            )
            .bind(account)
            .bind(cosmetic.kind.name())
            .bind(cosmetic.id)
            .execute(&mut *db)
            .await?;
            Ok(None)
        }
        WorkshopAction::Unequip { kind } => {
            sqlx::query("DELETE FROM network_equipped WHERE account_id = $1 AND kind = $2")
                .bind(account)
                .bind(kind.name())
                .execute(&mut *db)
                .await?;
            Ok(None)
        }
    }
}

/// Does `action` for `account`, in one transaction, and answers the Workshop as it sees it after.
pub async fn workshop(
    db: &PgPool,
    account: Uuid,
    action: &WorkshopAction,
) -> Result<WorkshopView, AppError> {
    let mut tx = db.begin().await?;
    let known: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM accounts WHERE id = $1)")
        .bind(account)
        .fetch_one(&mut *tx)
        .await?;
    if !known {
        return Err(AppError::new(
            ErrorCode::NotFound,
            "No account has that id.",
        ));
    }
    let refused = act(&mut tx, account, action).await?;
    let view = view(&mut tx, account).await?;
    tx.commit().await?;
    Ok(WorkshopView {
        refused: refused.map(str::to_string),
        ..view
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::progression::TROPHIES;

    #[test]
    fn every_trophy_a_cosmetic_asks_for_exists() {
        for cosmetic in COSMETICS {
            if let Unlock::Trophy(trophy) = cosmetic.unlock {
                assert!(
                    TROPHIES.iter().any(|known| known.id == trophy),
                    "{} asks for {trophy}",
                    cosmetic.id
                );
            }
        }
    }

    #[test]
    fn a_player_owns_what_it_bought_and_what_it_earned() {
        let bought: HashSet<String> = ["trail_frost".to_string()].into();
        let unlocked: HashSet<String> = ["night_played".to_string()].into();
        let none = HashMap::new();
        assert_eq!(
            owned(&bought, 5, &unlocked, &none),
            ["trail_frost", "trail_ash", "title_spark", "title_reveler"]
        );
        assert!(owned(&HashSet::new(), 1, &HashSet::new(), &none).is_empty());
        // the tiers of Season 1 reached, the 10th and not the 15th, for good
        let season_one = HashMap::from([(1, 2_900), (2, 9_000)]);
        assert_eq!(
            owned(&HashSet::new(), 1, &HashSet::new(), &season_one),
            ["title_stoker", "feather_cinder"]
        );
    }
}
