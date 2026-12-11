//! Deleting that can be undone: the record is marked, not removed.

use sea_orm::{
    sea_query::{Alias, Expr, ExprTrait},
    Condition,
};
use serde_json::Value;

use super::{Resource, Rows};

impl Resource {
    /// Deleting a record moves it to the trash, from which it can be restored
    /// or deleted forever. `column` is a nullable timestamp, set to the time a
    /// record was deleted.
    ///
    /// ```ignore
    /// products::resource().soft_delete("deleted_at")
    /// ```
    ///
    /// Records in the trash are left out of lists, search, exports, `has_many`
    /// lists and dropdowns, and can't be edited or acted on. What already
    /// points at one keeps doing so. Their files stay until they're deleted
    /// forever, and their values still count for `unique` and for what can't
    /// be deleted because it's in use.
    ///
    /// Restoring needs [`Action::Update`](crate::Action::Update), deleting
    /// forever [`Action::Delete`](crate::Action::Delete). The delete hooks run
    /// both when a record goes to the trash and when it's deleted forever.
    ///
    /// It doesn't reach queries the app writes itself, such as dashboard cards.
    #[must_use]
    pub fn soft_delete(mut self, column: &str) -> Self {
        self.trash = Some(column.to_string());
        self
    }

    /// What's wrong with the declared trash column, if anything.
    pub(crate) fn bad_trash(&self) -> Option<String> {
        let column = self.trash.as_deref()?;
        if self.repo.time_zoned(column).is_none() || self.repo.nullable(column) != Some(true) {
            return Some(format!(
                "`{column}` can't mark deleted records, it needs a nullable timestamp column"
            ));
        }
        if self.lock.as_deref() == Some(column) {
            return Some(format!("`{column}` is its version already"));
        }
        self.fields
            .iter()
            .any(|f| f.key == column && f.writable())
            .then(|| format!("`{column}` marks deleted records, so no field may edit it"))
    }

    /// Whether `record` is in the trash.
    pub(crate) fn trashed(&self, record: &Value) -> bool {
        self.trash
            .as_ref()
            .is_some_and(|column| record[column] != Value::Null)
    }

    /// The condition a record meets when it is in the trash, or isn't. `None`
    /// if this resource has no trash.
    pub(crate) fn in_trash(&self, trashed: bool) -> Option<Condition> {
        let column = Expr::col(Alias::new(self.trash.as_ref()?));
        let test = if trashed {
            column.is_not_null()
        } else {
            column.is_null()
        };
        Some(Condition::all().add(test))
    }

    /// The rows among `rows` that aren't in the trash.
    pub(crate) fn live(&self, rows: &Rows) -> Rows {
        let Some(live) = self.in_trash(false) else {
            return rows.clone();
        };
        match rows {
            Rows::All => Rows::Where(live),
            Rows::None => Rows::None,
            Rows::Where(condition) => Rows::Where(live.add(condition.clone())),
        }
    }
}
