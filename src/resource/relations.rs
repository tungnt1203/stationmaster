//! Foreign keys: naming what they point to, keeping them valid, and following
//! them backwards.

use std::collections::HashSet;

use sea_orm::{DatabaseConnection, DatabaseTransaction, DbErr};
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

/// Put each row's linked ids under its many-to-many fields.
pub(crate) async fn load_links(
    db: &DatabaseConnection,
    owner: &Resource,
    rows: &mut [Value],
) -> Result<(), DbErr> {
    let ids: Vec<i64> = rows.iter().filter_map(|r| r["id"].as_i64()).collect();
    if ids.is_empty() {
        return Ok(());
    }
    for field in &owner.fields {
        let Some(link) = &field.link else {
            continue;
        };
        let pairs = link.0.of(db, &ids).await?;
        for row in rows.iter_mut() {
            let id = row["id"].as_i64();
            let others: Vec<i64> = pairs
                .iter()
                .filter(|p| Some(p.0) == id)
                .map(|p| p.1)
                .collect();
            row[&field.key] = others.into();
        }
    }
    Ok(())
}

/// The ids a row holds in `field`: one for a foreign key, several for a
/// many-to-many.
fn ids_in(value: &Value) -> Vec<i64> {
    match value {
        Value::Array(items) => items.iter().filter_map(Value::as_i64).collect(),
        other => other.as_i64().into_iter().collect(),
    }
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
        let mut ids: Vec<i64> = rows.iter().flat_map(|r| ids_in(&r[&field.key])).collect();
        if ids.is_empty() {
            continue;
        }
        ids.sort_unstable();
        ids.dedup();
        let wanted = ids.len() as u64;
        let found = other.repo.pick(db, Some(ids), wanted).await?;
        let label = |id: i64| {
            let hit = found.iter().find(|o| o["id"].as_i64() == Some(id))?;
            Some(hit[&target.display].clone())
        };
        for row in rows.iter_mut() {
            let value = &row[&field.key];
            let named = if value.is_array() {
                // One label per id, in the same order.
                let labels = ids_in(value)
                    .into_iter()
                    .map(|id| label(id).unwrap_or_else(|| format!("#{id}").into()))
                    .collect();
                Some(Value::Array(labels))
            } else {
                value.as_i64().and_then(label)
            };
            if let Some(named) = named {
                row["_labels"][&field.key] = named;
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
        let (Some(target), Some(value)) = (&field.target, input.get(&field.key)) else {
            continue;
        };
        let ids = ids_in(value);
        let Some(other) = find(resources, &target.resource) else {
            continue;
        };
        if ids.is_empty() {
            continue;
        }
        let wanted = ids.len();
        if other.repo.pick(db, Some(ids), MAX_CHOICES).await?.len() < wanted {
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
                let count = match &field.link {
                    Some(link) => link.0.count_to(db, id).await?,
                    None => other.repo.count_where(db, &field.key, id.into()).await?,
                };
                if count > 0 {
                    return Ok(Some((other, count)));
                }
            }
        }
    }
    Ok(None)
}

/// Remove the links a record holds, before it's deleted. Covers every resource
/// that shares its table.
pub(crate) async fn unlink(
    db: &DatabaseTransaction,
    resources: &[Resource],
    owner: &Resource,
    id: i64,
) -> Result<(), DbErr> {
    let table = owner.repo.table();
    let sharing = resources.iter().filter(|r| r.repo.table() == table);
    for field in sharing.flat_map(|r| &r.fields) {
        if let Some(link) = &field.link {
            link.0.clear(db, id).await?;
        }
    }
    Ok(())
}
