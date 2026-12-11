//! Searching every resource at once.

use std::collections::HashMap;

use axum::{
    extract::{Query, State},
    Json,
};
use futures_util::future::try_join_all;
use serde_json::{json, Value};

use super::{auth::Admin, error::Error, records, StationState};
use crate::{resource::rich_text, Action, Id, Kind, Resource};

/// Most results shown for one resource; its own list has the rest.
const SHOWN: u64 = 5;

/// What matches `q`, by resource, among what this user may read. Resources
/// with nothing to show are left out.
pub(super) async fn search(
    admin: Admin,
    State(state): State<StationState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, Error> {
    let text = params.get("q").map_or("", |q| q.trim());
    if text.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let searched = state.station.resources.iter().filter(|r| r.global_search);
    let found = try_join_all(searched.map(|r| within(&admin, &state, r, text))).await?;
    Ok(Json(found.into_iter().flatten().collect()))
}

/// What matches in one resource, if the user may search it and anything does.
async fn within(
    admin: &Admin,
    state: &StationState,
    resource: &Resource,
    text: &str,
) -> Result<Option<Value>, Error> {
    if !admin.may(state, resource, Action::Read).await {
        return Ok(None);
    }
    // Only the columns this user sees are searched.
    let resource = &*resource.for_user(&state.ctx, &admin.pid).await;
    if !resource.fields.iter().any(|f| f.searchable) {
        return Ok(None);
    }
    let reach = admin.rows(state, resource).await;
    let params = HashMap::from([("q".to_string(), text.to_string())]);
    let mut query = records::list_query(&admin.lang, resource, &params, reach.clone())?;
    query.per_page = SHOWN;
    let (mut rows, total) = resource.repo.list(&state.ctx.db, query).await?;

    // A number may be an id: that record comes first.
    let typed = text.trim_start_matches('#').parse::<Id>();
    if let Some(id) = typed.ok().filter(|id| resource.takes(*id)) {
        let live = resource.live(&reach);
        if let Some(row) = resource.repo.find(&state.ctx.db, id, &live).await? {
            rows.retain(|other| other["id"] != row["id"]);
            rows.insert(0, row);
            rows.truncate(SHOWN as usize);
        }
    }
    if rows.is_empty() {
        return Ok(None);
    }
    let results: Vec<Value> = rows
        .iter()
        .map(|row| json!({ "id": row["id"], "title": name_of(resource, row) }))
        .collect();
    Ok(Some(json!({
        "resource": resource.name,
        "label": admin.lang.messages.resource_label(resource),
        "results": results,
        "more": total > SHOWN,
    })))
}

/// What to call a record: its title column, else the first thing searched.
fn name_of(resource: &Resource, row: &Value) -> Option<String> {
    let searched = resource.fields.iter().find(|f| f.searchable);
    let column = resource
        .title
        .as_ref()
        .or_else(|| searched.map(|f| &f.key))?;
    let formatted = resource
        .fields
        .iter()
        .any(|f| &f.key == column && f.kind == Kind::RichText);
    let name = match &row[column] {
        Value::Null => return None,
        Value::String(html) if formatted => rich_text::plain_text(html),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    Some(name).filter(|n| !n.trim().is_empty())
}
