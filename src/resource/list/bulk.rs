//! Changing the same fields of many records at once.

use crate::resource::{Kind, Resource};

impl Resource {
    /// Let these fields be changed on many records at once: select rows in the
    /// list, press Edit, and say what to set.
    ///
    /// ```ignore
    /// .bulk_editable(&["status", "category_id", "price"])
    /// ```
    ///
    /// Each record is saved as if edited by itself: the user's permissions and
    /// `rows`, validations, hooks and history all apply. Those that can't be
    /// are reported, and the rest are saved.
    #[must_use]
    pub fn bulk_editable(mut self, fields: &[&str]) -> Self {
        self.bulk = fields.iter().map(ToString::to_string).collect();
        self
    }

    /// The bulk-editable fields that this resource lets be written. On a
    /// user's view of it, those they may change.
    pub(crate) fn bulk_fields(&self) -> impl Iterator<Item = &str> {
        self.bulk
            .iter()
            .filter(|key| self.fields.iter().any(|f| &f.key == *key && f.writable()))
            .map(String::as_str)
    }

    /// What's wrong with the declared bulk-editable fields, if anything.
    pub(crate) fn bad_bulk(&self) -> Option<String> {
        self.bulk.iter().find_map(|key| {
            let Some(field) = self.fields.iter().find(|f| &f.key == key) else {
                return Some(format!("`{key}` is bulk editable but isn't a field"));
            };
            let wrong = if !field.writable() {
                "it can't be edited"
            } else if field.constraints.unique.is_some() {
                "it's unique, so records can't share a value"
            } else if matches!(field.kind, Kind::Password | Kind::File | Kind::RichText) {
                "its kind is edited one record at a time"
            } else {
                return None;
            };
            Some(format!("`{key}` can't be bulk editable: {wrong}"))
        })
    }
}
