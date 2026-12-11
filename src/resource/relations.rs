//! Foreign keys: naming what they point to, keeping them valid, and following
//! them backwards.

use std::collections::HashSet;

use sea_orm::{DatabaseConnection, DbErr};
use serde::Serialize;
use serde_json::{json, Map, Value};

use super::{Field, Resource, Target};
use crate::i18n::Messages;

/// Most choices a `belongs_to` dropdown offers.
const MAX_CHOICES: u64 = 500;

/// The rows of another resource that point back at a record.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct HasMany {
    /// Name of the other resource.
    pub resource: String,
    /// Its foreign key.
    pub key: String,
}

/// Whether `field` is a foreign key into the table of `resource`.
pub(crate) fn points_at(resources: &[Resource], field: &Field, resource: &Resource) -> bool {
    field.target.as_ref().is_some_and(|t| {
        find(resources, &t.resource).is_some_and(|r| r.repo.table() == resource.repo.table())
    })
}

pub(crate) fn find<'a>(resources: &'a [Resource], name: &str) -> Option<&'a Resource> {
    resources.iter().find(|r| r.name == name)
}

/// The `{id, label}` choices a field pointing at `target` can take.
pub(crate) async fn choices(
    db: &DatabaseConnection,
    resources: &[Resource],
    target: &Target,
) -> Result<Vec<Value>, DbErr> {
    let Some(other) = find(resources, &target.resource) else {
        return Ok(Vec::new());
    };
    let rows = other.repo.pick(db, None, MAX_CHOICES).await?;
    Ok(rows
        .iter()
        .map(|row| json!({ "id": row["id"], "label": row[&target.display] }))
        .collect())
}

/// Give each row a `_labels` object naming what its foreign keys point to,
/// leaving out targets in `hidden`.
pub(crate) async fn add_labels(
    db: &DatabaseConnection,
    resources: &[Resource],
    owner: &Resource,
    hidden: &HashSet<&str>,
    rows: &mut [Value],
) -> Result<(), DbErr> {
    for field in &owner.fields {
        let Some(target) = &field.target else {
            continue;
        };
        if hidden.contains(target.resource.as_str()) {
            continue;
        }
        let Some(other) = find(resources, &target.resource) else {
            continue;
        };
        let ids: Vec<i64> = rows.iter().filter_map(|r| r[&field.key].as_i64()).collect();
        if ids.is_empty() {
            continue;
        }
        let found = other.repo.pick(db, Some(ids), MAX_CHOICES).await?;
        for row in rows.iter_mut() {
            let Some(id) = row[&field.key].as_i64() else {
                continue;
            };
            if let Some(hit) = found.iter().find(|o| o["id"].as_i64() == Some(id)) {
                row["_labels"][&field.key] = hit[&target.display].clone();
            }
        }
    }
    Ok(())
}

/// Messages, by field, for foreign keys in `input` that point at nothing.
pub(crate) async fn missing_references(
    db: &DatabaseConnection,
    resources: &[Resource],
    owner: &Resource,
    input: &Map<String, Value>,
    messages: &Messages,
) -> Result<Map<String, Value>, DbErr> {
    let mut errors = Map::new();
    for field in &owner.fields {
        let (Some(target), Some(id)) =
            (&field.target, input.get(&field.key).and_then(Value::as_i64))
        else {
            continue;
        };
        let Some(other) = find(resources, &target.resource) else {
            continue;
        };
        if other.repo.find(db, id).await?.is_none() {
            let label = messages.field_label(owner, field);
            let message = messages.t("errors.missing_reference", &[("field", &label)]);
            errors.insert(field.key.clone(), message.into());
        }
    }
    Ok(errors)
}

/// The first resource with rows pointing at row `id` of `target`'s table, and
/// how many. Matching by table covers every resource that shares it.
pub(crate) async fn used_by<'a>(
    db: &DatabaseConnection,
    resources: &'a [Resource],
    target: &Resource,
    id: i64,
) -> Result<Option<(&'a Resource, u64)>, DbErr> {
    for other in resources {
        for field in &other.fields {
            if points_at(resources, field, target) {
                let count = other.repo.count_where(db, &field.key, id).await?;
                if count > 0 {
                    return Ok(Some((other, count)));
                }
            }
        }
    }
    Ok(None)
}
