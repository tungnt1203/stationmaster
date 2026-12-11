//! Named slices of a list, shown as tabs above it.

use std::sync::Arc;

use sea_orm::Condition;

use crate::resource::Resource;

#[derive(Clone)]
pub(crate) struct Scope {
    pub(crate) key: String,
    pub(crate) label: String,
    condition: Arc<dyn Fn() -> Condition + Send + Sync>,
}

impl Resource {
    /// Add a tab that lists only the rows matching `condition`, which is
    /// worked out on each request. `key` appears in URLs, `label` on the tab.
    ///
    /// A scope is a shortcut, not a permission: the "All" tab still shows
    /// every row.
    ///
    /// ```ignore
    /// .scope("published", "Published", || {
    ///     Condition::all().add(products::Column::Status.eq("published"))
    /// })
    /// ```
    #[must_use]
    pub fn scope<F>(mut self, key: &str, label: &str, condition: F) -> Self
    where
        F: Fn() -> Condition + Send + Sync + 'static,
    {
        self.scopes.push(Scope {
            key: key.to_string(),
            label: label.to_string(),
            condition: Arc::new(condition),
        });
        self
    }

    /// The condition of the scope called `key`.
    pub(crate) fn condition_of(&self, key: &str) -> Option<Condition> {
        let scope = self.scopes.iter().find(|s| s.key == key)?;
        Some((scope.condition)())
    }
}
