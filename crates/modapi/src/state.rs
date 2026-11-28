//! The state a mod keeps across reloads, as `postcard` over `serde`.

use serde::{de::DeserializeOwned, Serialize};

/// `value` as bytes, for [`Gameplay::save`](crate::Gameplay::save).
pub fn to_bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a state serializes to postcard")
}

/// The value `bytes` hold, for [`Gameplay::load`](crate::Gameplay::load). Bytes that do not
/// decode, written by another layout of the state, give none and a warning in the log: the
/// mod then keeps the value of its `init`.
pub fn from_bytes<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    match postcard::from_bytes(bytes) {
        Ok(value) => Some(value),
        Err(error) => {
            crate::log::warn(&format!(
                "the state was dropped: it does not decode ({error})"
            ));
            None
        }
    }
}
