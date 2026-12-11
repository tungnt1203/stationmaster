//! CRUD on the rows of a resource.

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::{auth::Admin, error::Error, locale::Lang, StationState};
use crate::{
    resource::{
        relations::{self, Wanted},
        Write,
    },
    Action, Resource, Rows,
};

type Input = Json<Map<String, Value>>;

pub(super) async fn list(
    admin: Admin,
    State(state): State<StationState>,
    Path(name): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, Error> {
    let resource = &*admin.resource(&state, &name, Action::Read).await?;
    let rows = admin.rows(&state, resource).await;
    let query = list_query(&admin.lang, resource, &params, rows)?;
    page_of(&admin, &state, resource, query).await
}

/// The rows of `child` that point at record `id` of `name`.
pub(super) async fn related(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id, child, key)): Path<(String, String, String, String)>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, Error> {
    let parent = &*admin.resource(&state, &name, Action::Read).await?;
    if !parent
        .has_many
        .iter()
        .any(|m| m.resource == child && m.key == key)
    {
        return Err(Error::NotFound);
    }
    let id = parent.id(&id).ok_or(Error::NotFound)?;
    let child = &*admin.resource(&state, &child, Action::Read).await?;
    // Listing by a field the user can't see would give its values away.
    if !child.fields.iter().any(|f| f.key == key) {
        return Err(Error::NotFound);
    }
    let reach = admin.rows(&state, parent).await;
    parent
        .repo
        .find(&state.ctx.db, id, &reach)
        .await?
        .ok_or(Error::NotFound)?;
    let rows = admin.rows(&state, child).await;
    let mut query = list_query(&admin.lang, child, &params, rows)?;
    query
        .filters
        .push((key, crate::repo::Filter::Equals(id.into())));
    page_of(&admin, &state, child, query).await
}

/// What a list page asks for: page, search, sorting, filters and scope.
pub(super) fn list_query(
    lang: &Lang,
    resource: &Resource,
    params: &HashMap<String, String>,
    rows: Rows,
) -> Result<crate::repo::Query, Error> {
    let mut query = resource.query(params);
    query.rows = rows;
    query.filters = resource
        .filters(params, &lang.messages)
        .map_err(Error::Invalid)?;
    // The list, or its trash.
    let trashed = params.get("trashed").is_some_and(|t| t == "1");
    match resource.in_trash(trashed) {
        Some(condition) => query
            .filters
            .push((String::new(), crate::repo::Filter::Matches(condition))),
        None if trashed => return Err(Error::NotFound),
        None => {}
    }
    if let Some(key) = params.get("scope").filter(|s| !s.is_empty()) {
        // Like a bad filter: never show every row as if it were the scope.
        query.scope = Some(resource.condition_of(key).ok_or(Error::NotFound)?);
    }
    Ok(query)
}

async fn page_of(
    admin: &Admin,
    state: &StationState,
    resource: &Resource,
    query: crate::repo::Query,
) -> Result<Json<Value>, Error> {
    let (page, per_page) = (query.page, query.per_page);
    let (mut rows, total) = resource.repo.list(&state.ctx.db, query).await?;
    let allowed = allowed(admin, state, resource, &rows).await;
    relations::load_links(&state.ctx.db, resource, &mut rows).await?;
    add_labels(admin, state, resource, &mut rows).await?;
    let mut rows: Vec<_> = rows.into_iter().map(|row| present(resource, row)).collect();
    for (row, can) in rows.iter_mut().zip(allowed) {
        row["_can"] = can;
    }
    Ok(Json(json!({
        "rows": rows,
        "total": total,
        "page": page,
        "total_pages": total.div_ceil(per_page).max(1),
    })))
}

/// What this user may do with each record, if the resource judges them one by
/// one; else nothing, and what they may do with the resource holds for all.
async fn allowed(
    admin: &Admin,
    state: &StationState,
    resource: &Resource,
    records: &[Value],
) -> Vec<Value> {
    if !resource.judges_records() {
        return Vec::new();
    }
    let update = admin.may(state, resource, Action::Update).await;
    let delete = admin.may(state, resource, Action::Delete).await;
    let mut actions = Vec::new();
    for action in &resource.actions {
        if admin.may(state, resource, action.requires).await {
            actions.push(action);
        }
    }
    let mut allowed = Vec::new();
    for record in records {
        let may = |action| resource.allows_record(&state.ctx, &admin.pid, action, record);
        let trashed = resource.trashed(record);
        let mut runs = Vec::new();
        for action in &actions {
            if !trashed && may(action.requires).await {
                runs.push(&action.key);
            }
        }
        let edit = update && may(Action::Update).await;
        let mut can = json!({
            "update": edit && !trashed,
            "delete": delete && may(Action::Delete).await,
            "actions": runs,
        });
        if trashed {
            can["restore"] = edit.into();
        }
        allowed.push(can);
    }
    allowed
}

/// Cut a row down to what the resource shows, keeping its labels.
pub(super) fn present(resource: &Resource, mut row: Value) -> Value {
    let labels = row.as_object_mut().and_then(|r| r.remove("_labels"));
    let mut shown = resource.present(row);
    if let Some(labels) = labels {
        shown["_labels"] = labels;
    }
    shown
}

/// Name what the rows' foreign keys point to, as far as this user may see.
pub(super) async fn add_labels(
    admin: &Admin,
    state: &StationState,
    resource: &Resource,
    rows: &mut [Value],
) -> Result<(), Error> {
    let hidden = admin.hidden_targets(state, resource).await;
    let targets = admin.target_rows(state, resource).await;
    let all = &state.station.resources;
    relations::add_labels(&state.ctx.db, all, resource, &hidden, &targets, rows).await?;
    Ok(())
}

pub(super) async fn show(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, String)>,
) -> Result<Json<Value>, Error> {
    let resource = &*admin.resource(&state, &name, Action::Read).await?;
    let id = resource.id(&id).ok_or(Error::NotFound)?;
    let reach = admin.rows(&state, resource).await;
    let mut row = resource
        .repo
        .find(&state.ctx.db, id, &reach)
        .await?
        .ok_or(Error::NotFound)?;
    let can = allowed(&admin, &state, resource, std::slice::from_ref(&row))
        .await
        .pop();
    relations::load_links(&state.ctx.db, resource, std::slice::from_mut(&mut row)).await?;
    add_labels(&admin, &state, resource, std::slice::from_mut(&mut row)).await?;
    let mut row = present(resource, row);
    if let Some(can) = can {
        row["_can"] = can;
    }
    Ok(Json(row))
}

pub(super) async fn create(
    admin: Admin,
    State(state): State<StationState>,
    Path(name): Path<String>,
    Json(input): Input,
) -> Result<(StatusCode, Json<Value>), Error> {
    let row = admin.actor(&state).create(&name, &input).await?;
    Ok((
        StatusCode::CREATED,
        saved(&admin, &state, &name, row).await?,
    ))
}

/// `PUT`: the body describes the whole record.
pub(super) async fn replace(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, String)>,
    Json(input): Input,
) -> Result<Json<Value>, Error> {
    let actor = admin.actor(&state);
    let row = actor.update(&name, &id, &input, Write::Replace).await?;
    saved(&admin, &state, &name, row).await
}

/// `PATCH`: only the fields in the body change.
pub(super) async fn modify(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, String)>,
    Json(input): Input,
) -> Result<Json<Value>, Error> {
    let actor = admin.actor(&state);
    let row = actor.update(&name, &id, &input, Write::Patch).await?;
    saved(&admin, &state, &name, row).await
}

/// A record just written, as the user may see it.
async fn saved(
    admin: &Admin,
    state: &StationState,
    name: &str,
    mut row: Value,
) -> Result<Json<Value>, Error> {
    // Writing it didn't need `Read`, so don't ask for it now.
    let resource = relations::find(&state.station.resources, name).ok_or(Error::NotFound)?;
    let resource = &*resource.for_user(&state.ctx, &admin.pid).await;
    add_labels(admin, state, resource, std::slice::from_mut(&mut row)).await?;
    Ok(Json(resource.present(row)))
}

/// `DELETE`: into the trash if the resource has one, unless `?forever=1`.
pub(super) async fn remove(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, String)>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<StatusCode, Error> {
    let forever = params.get("forever").is_some_and(|f| f == "1");
    admin.actor(&state).delete(&name, &id, forever).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Out of the trash.
pub(super) async fn restore(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, String)>,
) -> Result<StatusCode, Error> {
    admin.actor(&state).restore(&name, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(super) struct Asked {
    /// Text typed to narrow the choices.
    #[serde(default)]
    q: String,
    /// Or the ids to name, separated by commas.
    ids: Option<String>,
}

/// The records a `belongs_to` or many-to-many field can point to.
pub(super) async fn options(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, field)): Path<(String, String)>,
    Query(asked): Query<Asked>,
) -> Result<Json<Vec<Value>>, Error> {
    let owner = &*admin.resource(&state, &name, Action::Read).await?;
    let target = owner
        .fields
        .iter()
        .find(|f| f.key == field)
        .and_then(|f| f.target.as_ref())
        .ok_or(Error::NotFound)?;
    if admin
        .hidden_targets(&state, owner)
        .await
        .contains(target.resource.as_str())
    {
        return Ok(Json(Vec::new()));
    }
    let targets = admin.target_rows(&state, owner).await;
    let Some(reach) = targets.get(target.resource.as_str()) else {
        return Ok(Json(Vec::new()));
    };
    let all = &state.station.resources;
    let other = relations::find(all, &target.resource).ok_or(Error::NotFound)?;
    let wanted = match asked.ids {
        Some(ids) => Wanted::These(
            ids.split(',')
                .filter_map(|id| other.id(id))
                .take(relations::MAX_NAMED)
                .collect(),
        ),
        None => Wanted::Matching(asked.q.trim().to_string()),
    };
    let choices = relations::choices(&state.ctx.db, all, target, reach, wanted).await?;
    Ok(Json(choices))
}
