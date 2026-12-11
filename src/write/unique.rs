//! Keeping `unique` fields unique, and wording the database's own refusal.

use sea_orm::{DbErr, SqlErr};
use serde_json::{Map, Value};

use super::{Actor, Failure};
use crate::{Id, Resource};

impl Actor<'_> {
    /// Refuse values another record already holds. `values` is what's about to
    /// be written; `before` is the record being changed.
    pub(super) async fn check_unique(
        &self,
        resource: &Resource,
        values: &Map<String, Value>,
        before: Option<(Id, &Value)>,
    ) -> Result<(), Failure> {
        let mut errors = Map::new();
        for field in &resource.fields {
            let Some(unique) = &field.constraints.unique else {
                continue;
            };
            let columns = std::iter::once(&field.key).chain(&unique.within);
            // A record may keep what it has, even if that already clashes.
            let changed = columns.clone().any(|column| {
                values
                    .get(column)
                    .is_some_and(|new| before.is_none_or(|(_, old)| old[column] != *new))
            });
            if !changed {
                continue;
            }
            // What each column will hold once this is saved.
            let held: Map<String, Value> = columns
                .map(|column| {
                    let value = values
                        .get(column)
                        .or_else(|| before.map(|(_, old)| &old[column]))
                        .cloned()
                        .unwrap_or_default();
                    (column.clone(), value)
                })
                .collect();
            let value = &held[&field.key];
            if value.is_null() || value == "" {
                continue;
            }
            let except = before.map(|(id, _)| id);
            if resource.repo.exists(&self.ctx.db, held, except).await? {
                errors.insert(field.key.clone(), self.taken(resource, &field.key));
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(Failure::Invalid(errors))
        }
    }

    /// A failed write, with a unique index's refusal put under its field.
    pub(super) fn write_failed(
        &self,
        resource: &Resource,
        values: &[String],
        error: DbErr,
    ) -> Failure {
        let Some(SqlErr::UniqueConstraintViolation(said)) = error.sql_err() else {
            return Failure::Database(error);
        };
        // Which of the written columns it names: one declared unique if there
        // is such, as an index may cover its scope too.
        let mut named: Vec<_> = resource
            .fields
            .iter()
            .filter(|f| values.contains(&f.key) && names(&said, &f.key))
            .collect();
        named.sort_by_key(|f| {
            (
                f.constraints.unique.is_none(),
                std::cmp::Reverse(f.key.len()),
            )
        });
        match named.first() {
            Some(field) => {
                let mut errors = Map::new();
                errors.insert(field.key.clone(), self.taken(resource, &field.key));
                Failure::Invalid(errors)
            }
            None => Failure::Duplicate,
        }
    }

    fn taken(&self, resource: &Resource, key: &str) -> Value {
        let label = resource
            .fields
            .iter()
            .find(|f| f.key == key)
            .map(|f| self.messages.field_label(resource, f))
            .unwrap_or_default();
        self.messages.t("errors.taken", &[("field", &label)]).into()
    }
}

/// Whether a database's message mentions `column`: as `table.column` in
/// SQLite, or inside the index's name in Postgres and MySQL, such as
/// `products_sku_key` or `idx-products-sku`.
fn names(message: &str, column: &str) -> bool {
    let boundary = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    message.match_indices(column).any(|(at, _)| {
        boundary(message[..at].chars().next_back())
            && boundary(message[at + column.len()..].chars().next())
    })
}

#[cfg(test)]
mod tests {
    use super::names;

    #[test]
    fn finds_the_column_in_a_refusal() {
        for message in [
            "UNIQUE constraint failed: products.sku",
            "duplicate key value violates unique constraint \"products_sku_key\"",
            "duplicate key value violates unique constraint \"idx-products-sku-unique\"",
        ] {
            assert!(names(message, "sku"), "{message}");
            assert!(!names(message, "name"), "{message}");
        }
        assert!(!names("UNIQUE constraint failed: products.skull", "sku"));
    }
}
