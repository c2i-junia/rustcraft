//! The tables of the guide `giants`.

use super::{item, mob, words, Table};
use crate::markup::Block;
use shared::world::giants::Giant;
use shared::world::ItemId;

pub fn table(t: &Table) -> Result<Vec<Block>, String> {
    match t.name {
        // `| Giant | Egg | Size | Health`: each spawn egg of a giant, by family then size, with the
        // health of the giant it brings (`Giant::health`).
        "eggs" => {
            let mut eggs: Vec<(usize, f32, ItemId)> = ItemId::all()
                .filter_map(|egg| {
                    let kind = egg.spawned_mob().filter(|kind| kind.is_giant())?;
                    let family = shared::world::giants::FAMILIES
                        .iter()
                        .position(|&(_, of)| of == kind)?;
                    let size = egg.spawned_size().or(kind.native_size())?;
                    Some((family, size, egg))
                })
                .collect();
            eggs.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
            let rows = eggs
                .into_iter()
                .filter_map(|(_, size, egg)| {
                    let kind = egg.spawned_mob()?;
                    let health = Giant::new(size).health(kind);
                    Some(vec![
                        mob(kind),
                        item(egg, 1),
                        words(t.number(f64::from(size), 0)),
                        words(health.to_string()),
                    ])
                })
                .collect();
            Ok(vec![super::table(
                t.head(4)?,
                &[false, false, true, true],
                rows,
            )])
        }
        _ => t.unknown(),
    }
}
