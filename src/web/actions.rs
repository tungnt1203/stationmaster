//! Running a resource's custom actions.

use crate::Id;
use axum::{
    extract::{Path, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::{auth::Admin, error::Error, history, StationState};
use crate::{resource::validate_input, Action};

/// Most records one run may cover.
const MAX_RECORDS: usize = 500;

#[derive(Deserialize)]
pub(super) struct Chosen {
    ids: Vec<Id>,
    /// What was typed into the action's form.
    #[serde(default)]
    input: Map<String, Value>,
}

pub(super) async fn run(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, key)): Path<(String, String)>,
    Json(Chosen { mut ids, input }): Json<Chosen>,
) -> Result<Json<Value>, Error> {
    let resource = &*admin.resource(&state, &name, Action::Read).await?;
    let action = resource
        .actions
        .iter()
        .find(|a| a.key == key)
        .ok_or(Error::NotFound)?;
    if !admin.may(&state, resource, action.requires).await {
        return Err(Error::NotAllowed);
    }
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() || ids.len() > MAX_RECORDS || !ids.iter().all(|id| resource.takes(*id)) {
        return Err(Error::BadSelection);
    }
    let reach = admin.rows(&state, resource).await;
    let found = resource
        .repo
        .pick(&state.ctx.db, Some(ids.clone()), MAX_RECORDS as u64, &reach)
        .await?;
    if found.len() != ids.len() {
        return Err(Error::NotFound);
    }
    let input = validate_input(resource, &action.fields, &input, &admin.lang.messages)
        .map_err(Error::Invalid)?;
    let message = action
        .run(state.ctx.clone(), ids.clone(), input)
        .await
        .map_err(Error::ActionFailed)?;
    let done = format!("action:{key}");
    for id in ids {
        history::record(&state, &admin, resource, id, &done, None).await;
    }
    Ok(Json(json!({ "message": message })))
}
