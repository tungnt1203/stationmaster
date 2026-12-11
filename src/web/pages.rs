//! The data behind the app's own pages.

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde_json::{json, Value};

use super::{auth::Admin, error::Error, StationState};
use crate::PageRequest;

pub(super) async fn show(
    admin: Admin,
    State(state): State<StationState>,
    Path(key): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, Error> {
    let page = state
        .station
        .pages
        .iter()
        .find(|p| p.key == key)
        .ok_or(Error::NotFound)?;
    if !page.visible_to(&state.ctx, &admin.pid).await {
        return Err(Error::NotAllowed);
    }
    let request = PageRequest {
        ctx: state.ctx.clone(),
        user_pid: admin.pid.clone(),
        locale: admin.lang.code.to_string(),
        params,
    };
    let data = page.data(request).await.map_err(|error| {
        // The details may name tables or hosts: log, don't show.
        tracing::error!(target: "loco_rs::stationmaster", page = %key, %error, "admin panel page failed");
        Error::PageFailed
    })?;
    Ok(Json(json!({ "data": data })))
}
