//! Your own checks on submitted values.

use std::{fmt, sync::Arc};

use serde_json::Value;

use crate::resource::Field;

type Check = dyn Fn(&Value) -> Result<(), String> + Send + Sync;

/// A field's checks, run in the order they were added.
#[derive(Clone, Default)]
pub(crate) struct Rules(Vec<Arc<Check>>);

impl Rules {
    /// The first complaint, if any.
    pub(crate) fn check(&self, value: &Value) -> Result<(), String> {
        self.0.iter().try_for_each(|check| check(value))
    }
}

impl fmt::Debug for Rules {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Rules({})", self.0.len())
    }
}

impl Field {
    /// Refuse values that break your own rule. The error is shown under the
    /// input; it may also be a translation key, with `%{field}` standing for
    /// the field's label.
    ///
    /// The check gets the value as it will be saved (a number field gives a
    /// number), except that a password isn't hashed yet. Blank values are
    /// left to `required`.
    ///
    /// ```ignore
    /// Field::number("price").validate(|price| {
    ///     if price.as_i64() > Some(0) {
    ///         Ok(())
    ///     } else {
    ///         Err("Price must be above zero".into())
    ///     }
    /// })
    /// ```
    #[must_use]
    pub fn validate<F>(mut self, check: F) -> Self
    where
        F: Fn(&Value) -> Result<(), String> + Send + Sync + 'static,
    {
        self.rules.0.push(Arc::new(check));
        self
    }
}
