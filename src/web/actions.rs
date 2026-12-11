//! Running a resource's custom actions.

use crate::Id;
use std::collections::HashMap;

use axum::{
    extract::{Path, State},
    http::{header, HeaderMap},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::{auth::Admin, error::Error, history, StationState};
use crate::{
    resource::{validate_input, ActionContext},
    Action,
};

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
    headers: HeaderMap,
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
    let context = ActionContext {
        ctx: state.ctx.clone(),
        user_pid: admin.pid.clone(),
        locale: admin.lang.code.to_string(),
        headers: without_credentials(&headers),
        ids: ids.clone(),
        input,
    };
    let message = action.run(context).await.map_err(Error::ActionFailed)?;
    let done = format!("action:{key}");
    for id in ids {
        history::record(&state, &admin, resource, id, &done, None).await;
    }
    Ok(Json(json!({ "message": message })))
}

/// The headers an action may look at.
fn without_credentials(headers: &HeaderMap) -> HashMap<String, String> {
    headers
        .iter()
        .filter(|(name, _)| *name != header::AUTHORIZATION && *name != header::COOKIE)
        .filter_map(|(name, value)| Some((name.to_string(), value.to_str().ok()?.to_string())))
        .collect()
}
