//! Running a resource's custom actions.

use axum::{
    extract::{Path, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{auth::Admin, error::Error, StationState};
use crate::Action;

/// Most records one run may cover.
const MAX_RECORDS: usize = 500;

#[derive(Deserialize)]
pub(super) struct Chosen {
    ids: Vec<i64>,
}

pub(super) async fn run(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, key)): Path<(String, String)>,
    Json(Chosen { mut ids }): Json<Chosen>,
) -> Result<Json<Value>, Error> {
    let resource = admin.resource(&state, &name, Action::Read).await?;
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
    if ids.is_empty() || ids.len() > MAX_RECORDS {
        return Err(Error::BadSelection);
    }
    let found = resource
        .repo
        .pick(&state.ctx.db, Some(ids.clone()), MAX_RECORDS as u64)
        .await?;
    if found.len() != ids.len() {
        return Err(Error::NotFound);
    }
    let message = action
        .run(state.ctx.clone(), ids)
        .await
        .map_err(Error::ActionFailed)?;
    Ok(Json(json!({ "message": message })))
}
