//! Changing the same fields of many records at once.

use axum::{
    extract::{Path, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::{actions::MAX_RECORDS, auth::Admin, error::Error, StationState};
use crate::{resource::Write, Action, Id};

#[derive(Deserialize)]
pub(super) struct Edit {
    ids: Vec<Id>,
    /// What to set, by field.
    changes: Map<String, Value>,
}

/// Apply the same changes to each record, and say which couldn't take them.
pub(super) async fn edit(
    admin: Admin,
    State(state): State<StationState>,
    Path(name): Path<String>,
    Json(Edit { mut ids, changes }): Json<Edit>,
) -> Result<Json<Value>, Error> {
    let resource = &*admin.resource(&state, &name, Action::Update).await?;
    let offered: Vec<&str> = resource.bulk_fields().collect();
    if offered.is_empty() {
        return Err(Error::NotFound);
    }
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() || ids.len() > MAX_RECORDS || !ids.iter().all(|id| resource.takes(*id)) {
        return Err(Error::BadSelection);
    }
    // Refuse the whole request for what's wrong with it, rather than say the
    // same of every record.
    let messages = &admin.lang.messages;
    let unknown: Map<String, Value> = changes
        .keys()
        .filter(|key| !offered.contains(&key.as_str()))
        .map(|key| {
            let message = messages.t("errors.invalid", &[("field", key)]);
            (key.clone(), message.into())
        })
        .collect();
    if !unknown.is_empty() || changes.is_empty() {
        return Err(Error::Invalid(unknown));
    }
    resource
        .validate(&changes, messages, Write::Patch)
        .map_err(Error::Invalid)?;

    let actor = admin.actor(&state);
    let mut saved = 0;
    let mut failed = Vec::new();
    for id in ids {
        match actor
            .update(&name, &id.to_string(), &changes, Write::Patch)
            .await
        {
            Ok(_) => saved += 1,
            Err(failure) => {
                let reason = Error::from(failure).reason(&admin.lang);
                failed.push(json!({ "id": id, "message": reason }));
            }
        }
    }
    Ok(Json(json!({ "saved": saved, "failed": failed })))
}
