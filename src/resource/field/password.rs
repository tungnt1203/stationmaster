//! Passwords: written through a hash function, never read back.

use std::{fmt, sync::Arc};

use crate::resource::{Field, Kind};

type Hash = dyn Fn(&str) -> Result<String, String> + Send + Sync;

#[derive(Clone)]
pub(crate) struct Hasher(Arc<Hash>);

impl Hasher {
    pub(crate) fn hash(&self, password: &str) -> Result<String, String> {
        (self.0)(password)
    }
}

impl fmt::Debug for Hasher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Hasher")
    }
}

impl Field {
    /// A password. What the user types goes through `hash` before it's saved,
    /// and the stored value is never sent back. Leaving it blank while editing
    /// keeps the old one.
    ///
    /// ```ignore
    /// Field::password("password", |plain| {
    ///     loco_rs::hash::hash_password(plain).map_err(|e| e.to_string())
    /// })
    /// ```
    pub fn password<F>(key: &str, hash: F) -> Self
    where
        F: Fn(&str) -> Result<String, String> + Send + Sync + 'static,
    {
        let mut field = Self::new(key, Kind::Password)
            .hide_on_index()
            .hide_on_show();
        field.hasher = Some(Hasher(Arc::new(hash)));
        field
    }
}
