//! Writing down what users do, and showing it.

use crate::Id;
use axum::{
    extract::{Path, State},
    Json,
};
use serde_json::{json, Map, Value};

use super::{auth::Admin, error::Error, StationState};
use crate::{
    history,
    resource::{relations, rich_text},
    Action, Field, Kind, Resource, Rows,
};

/// Note that `admin` did `action` to a record, if the app keeps a history.
///
/// The change is already saved, so a failure here is logged, not returned.
pub(super) async fn record(
    state: &StationState,
    admin: &Admin,
    resource: &Resource,
    id: Id,
    action: &str,
    changes: Option<Map<String, Value>>,
) {
    let Some(repo) = &state.station.history else {
        return;
    };
    let event = history::Event {
        table: resource.repo.table(),
        id,
        action,
        user_pid: &admin.pid,
        changes,
    };
    if let Err(error) = history::record(&**repo, &state.ctx.db, event).await {
        tracing::error!(target: "loco_rs::stationmaster", %error, "couldn't write to the admin history");
    }
}

/// Whether the history may mention a change to `field`: if the record's page
/// shows it, or it's a password, whose change comes without its values.
fn listed(field: &Field) -> bool {
    field.on_show || field.kind == Kind::Password
}

/// A stored change as it may be shown.
fn readable(resource: &Resource, key: &str, change: &Value) -> Value {
    let is = |kind| {
        resource
            .fields
            .iter()
            .any(|f| f.key == key && f.kind == kind)
    };
    // A column another resource shows as text may be this one's password.
    if is(Kind::Password) {
        return Value::Null;
    }
    match change {
        // Formatted text is compared by its words. When only the formatting
        // changed, two identical lines would say nothing.
        Value::Array(sides) if is(Kind::RichText) => {
            let words: Vec<Value> = sides
                .iter()
                .map(|side| match side {
                    Value::String(html) => rich_text::plain_text(html).into(),
                    other => other.clone(),
                })
                .collect();
            if words.windows(2).all(|pair| pair[0] == pair[1]) {
                Value::Null
            } else {
                words.into()
            }
        }
        _ => change.clone(),
    }
}

/// Take links to rows the user can't reach out of many-to-many changes.
async fn hide_unseen_links(
    admin: &Admin,
    state: &StationState,
    resource: &Resource,
    entries: &mut [Value],
) -> Result<(), Error> {
    let targets = admin.target_rows(state, resource).await;
    for field in &resource.fields {
        let (Some(_), Some(target)) = (&field.link, &field.target) else {
            continue;
        };
        let Some(reach) = targets.get(target.resource.as_str()) else {
            continue;
        };
        let Some(other) = relations::find(&state.station.resources, &target.resource) else {
            continue;
        };
        if matches!(reach, Rows::All) {
            continue;
        }
        for entry in entries.iter_mut() {
            let Some(sides) = entry["changes"][&field.key].as_array_mut() else {
                continue;
            };
            for side in sides.iter_mut().filter_map(Value::as_array_mut) {
                let ids: Vec<Id> = side.iter().filter_map(Id::from_json).collect();
                let wanted = ids.len() as u64;
                let seen = other
                    .repo
                    .pick(&state.ctx.db, Some(ids), wanted, reach)
                    .await?;
                side.retain(|id| seen.iter().any(|row| row["id"] == *id));
            }
        }
    }
    Ok(())
}

/// What has happened to one record, newest first.
pub(super) async fn show(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, String)>,
) -> Result<Json<Vec<Value>>, Error> {
    let resource = &*admin.resource(&state, &name, Action::Read).await?;
    let repo = state.station.history.as_ref().ok_or(Error::NotFound)?;
    let id = resource.id(&id).ok_or(Error::NotFound)?;
    let reach = admin.rows(&state, resource).await;
    resource
        .repo
        .find(&state.ctx.db, id, &reach)
        .await?
        .ok_or(Error::NotFound)?;
    let rows = history::of(&**repo, &state.ctx.db, resource.repo.table(), id).await?;
    let names = history::names(&state.ctx, state.station.user_name.as_ref(), &rows).await;

    let entries: Vec<Value> = rows
        .iter()
        .map(|row| {
            let stored = row["action"].as_str().unwrap_or_default();
            let (action, label) = match stored.strip_prefix("action:") {
                Some(key) => {
                    let written = resource.actions.iter().find(|a| a.key == key);
                    let label = written.map_or_else(
                        || key.to_string(),
                        |a| admin.lang.messages.action_label(resource, key, &a.label),
                    );
                    ("action", Some(label))
                }
                None => (stored, None),
            };
            // Only what this resource shows: the table may hold changes made
            // through another one that shows more.
            let changes: Map<String, Value> = row["changes"]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(key, _)| resource.fields.iter().any(|f| &f.key == *key && listed(f)))
                .map(|(key, change)| (key.clone(), readable(resource, key, change)))
                .collect();
            let pid = row["user_pid"].as_str().unwrap_or_default();
            json!({
                "id": row["id"],
                "action": action,
                "label": label,
                "user": names.get(pid).map_or(pid, String::as_str),
                "at": row["created_at"],
                "changes": changes,
            })
        })
        .collect();
    let mut entries = entries;
    hide_unseen_links(&admin, &state, resource, &mut entries).await?;
    Ok(Json(entries))
}
