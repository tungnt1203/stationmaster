//! Foreign keys: naming what they point to, keeping them valid, and following
//! them backwards.

mod many;

pub(crate) use many::Link;

use std::collections::{HashMap, HashSet};

use sea_orm::{DatabaseConnection, DatabaseTransaction, DbErr};
use serde::Serialize;
use serde_json::{json, Map, Value};

use crate::resource::{Field, Resource, Rows, Target};
use crate::{i18n::Messages, Id};

/// Choices offered at once. With more records than this, the interface asks
/// the user to type. `ui/src/choices.ts` knows the number too.
const CHOICES: u64 = 50;
/// Most choices that can be asked for by id.
pub(crate) const MAX_NAMED: usize = 500;

/// Which choices are asked for.
pub(crate) enum Wanted {
    /// The newest ones whose name holds this text; all of them if it's empty.
    Matching(String),
    /// These ones, to name what's already chosen.
    These(Vec<Id>),
}

/// For each resource a record points to, by name, the rows the user may reach.
pub(crate) type Targets<'a> = HashMap<&'a str, Rows>;

fn reachable<'a>(targets: &'a Targets, name: &str) -> &'a Rows {
    // Everything pointed at is listed; if not, give away nothing.
    targets.get(name).unwrap_or(&Rows::None)
}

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
    reach: &Rows,
    wanted: Wanted,
) -> Result<Vec<Value>, DbErr> {
    let Some(other) = find(resources, &target.resource) else {
        return Ok(Vec::new());
    };
    let rows = match wanted {
        Wanted::Matching(text) => {
            let column = &target.display;
            let offered = other.live(reach);
            other
                .repo
                .matching(db, column, &text, CHOICES, &offered)
                .await?
        }
        Wanted::These(ids) => other.repo.pick(db, Some(ids), CHOICES, reach).await?,
    };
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
    let ids: Vec<Id> = rows.iter().filter_map(id_of).collect();
    if ids.is_empty() {
        return Ok(());
    }
    for field in &owner.fields {
        let Some(link) = &field.link else {
            continue;
        };
        let pairs = link.0.of(db, &ids).await?;
        for row in rows.iter_mut() {
            let id = id_of(row);
            let others: Vec<Id> = pairs
                .iter()
                .filter(|p| Some(p.0) == id)
                .map(|p| p.1)
                .collect();
            row[&field.key] = json!(others);
        }
    }
    Ok(())
}

/// A row's own id.
fn id_of(row: &Value) -> Option<Id> {
    Id::from_json(&row["id"])
}

/// The ids a row holds in `field`: one for a foreign key, several for a
/// many-to-many.
fn ids_in(value: &Value) -> Vec<Id> {
    match value {
        Value::Array(items) => items.iter().filter_map(Id::from_json).collect(),
        other => Id::from_json(other).into_iter().collect(),
    }
}

/// Give each row a `_labels` object naming what its foreign keys point to,
/// leaving out targets in `hidden`. Links to rows the user can't reach are
/// taken off many-to-many fields.
pub(crate) async fn add_labels(
    db: &DatabaseConnection,
    resources: &[Resource],
    owner: &Resource,
    hidden: &HashSet<&str>,
    targets: &Targets<'_>,
    rows: &mut [Value],
) -> Result<(), DbErr> {
    for field in &owner.fields {
        let Some(target) = &field.target else {
            continue;
        };
        let reach = reachable(targets, &target.resource);
        let unlimited = matches!(reach, Rows::All);
        let hidden = hidden.contains(target.resource.as_str());
        if hidden && (unlimited || field.link.is_none()) {
            continue;
        }
        let Some(other) = find(resources, &target.resource) else {
            continue;
        };
        let mut ids: Vec<Id> = rows.iter().flat_map(|r| ids_in(&r[&field.key])).collect();
        if ids.is_empty() {
            continue;
        }
        ids.sort_unstable();
        ids.dedup();
        let wanted = ids.len() as u64;
        let found = other.repo.pick(db, Some(ids), wanted, reach).await?;
        if field.link.is_some() && !unlimited {
            let reached: HashSet<Id> = found.iter().filter_map(id_of).collect();
            for row in rows.iter_mut() {
                if let Some(links) = row[&field.key].as_array_mut() {
                    links.retain(|id| Id::from_json(id).is_some_and(|id| reached.contains(&id)));
                }
            }
        }
        if hidden {
            continue;
        }
        let label = |id: Id| {
            let hit = found.iter().find(|o| id_of(o) == Some(id))?;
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
                Id::from_json(value).and_then(label)
            };
            if let Some(named) = named {
                row["_labels"][&field.key] = named;
            }
        }
    }
    Ok(())
}

/// Add back to `input` the links `before` holds that the user can't reach, so
/// that saving the form doesn't drop what they were never shown.
pub(crate) async fn keep_unseen(
    db: &DatabaseConnection,
    resources: &[Resource],
    owner: &Resource,
    targets: &Targets<'_>,
    before: &Value,
    input: &mut Map<String, Value>,
) -> Result<(), DbErr> {
    for field in owner.fields.iter().filter(|f| f.link.is_some()) {
        let Some(target) = &field.target else {
            continue;
        };
        let reach = reachable(targets, &target.resource);
        let held = ids_in(&before[&field.key]);
        let Some(other) = find(resources, &target.resource) else {
            continue;
        };
        let Some(Value::Array(links)) = input.get_mut(&field.key) else {
            continue;
        };
        if matches!(reach, Rows::All) || held.is_empty() {
            continue;
        }
        let wanted = held.len() as u64;
        let seen = other
            .repo
            .pick(db, Some(held.clone()), wanted, reach)
            .await?;
        for id in held {
            let unseen = !seen.iter().any(|row| id_of(row) == Some(id));
            if unseen && !links.iter().any(|link| Id::from_json(link) == Some(id)) {
                links.push(id.into());
            }
        }
    }
    Ok(())
}

/// Messages, by field, for foreign keys in `input` that point at nothing the
/// user can reach, or at what's in the trash. What the record already pointed
/// at `before` may stay.
pub(crate) async fn missing_references(
    db: &DatabaseConnection,
    resources: &[Resource],
    owner: &Resource,
    input: &Map<String, Value>,
    targets: &Targets<'_>,
    before: Option<&Value>,
    messages: &Messages,
) -> Result<Map<String, Value>, DbErr> {
    let mut errors = Map::new();
    for field in &owner.fields {
        let (Some(target), Some(value)) = (&field.target, input.get(&field.key)) else {
            continue;
        };
        let reach = reachable(targets, &target.resource);
        let Some(other) = find(resources, &target.resource) else {
            continue;
        };
        let mut ids = ids_in(value);
        let limited = !matches!(reach, Rows::All) || other.trash.is_some();
        if let (Some(before), true) = (before, limited) {
            let held = ids_in(&before[&field.key]);
            ids.retain(|id| !held.contains(id));
        }
        if ids.is_empty() {
            continue;
        }
        let wanted = ids.len();
        // A number can't be looked up among UUIDs, nor the other way round.
        let found = if ids.iter().all(|id| other.takes(*id)) {
            let offered = other.live(reach);
            other
                .repo
                .pick(db, Some(ids), CHOICES, &offered)
                .await?
                .len()
        } else {
            0
        };
        if found < wanted {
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
    id: Id,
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
    id: Id,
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
