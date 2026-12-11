//! CRUD on the rows of a resource.

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use sea_orm::TransactionTrait;
use serde_json::{json, Map, Value};

use super::{auth::Admin, error::Error, files, history, locale::Lang, StationState};
use crate::{
    resource::{relations, Link, Write},
    Action, Resource,
};

type Input = Json<Map<String, Value>>;

/// Validate a submitted record, including what its foreign keys point to.
async fn checked(
    state: &StationState,
    lang: &Lang,
    resource: &Resource,
    input: &Map<String, Value>,
    write: Write,
) -> Result<Map<String, Value>, Error> {
    let input = resource
        .validate(input, &lang.messages, write)
        .map_err(Error::Invalid)?;
    let missing = relations::missing_references(
        &state.ctx.db,
        &state.station.resources,
        resource,
        &input,
        &lang.messages,
    )
    .await?;
    if missing.is_empty() {
        Ok(input)
    } else {
        Err(Error::Invalid(missing))
    }
}

pub(super) async fn list(
    admin: Admin,
    State(state): State<StationState>,
    Path(name): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, Error> {
    let resource = admin.resource(&state, &name, Action::Read).await?;
    let query = list_query(&admin.lang, resource, &params)?;
    page_of(&admin, &state, resource, query).await
}

/// The rows of `child` that point at record `id` of `name`.
pub(super) async fn related(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id, child, key)): Path<(String, i64, String, String)>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, Error> {
    let parent = admin.resource(&state, &name, Action::Read).await?;
    if !parent
        .has_many
        .iter()
        .any(|m| m.resource == child && m.key == key)
    {
        return Err(Error::NotFound);
    }
    let child = admin.resource(&state, &child, Action::Read).await?;
    parent
        .repo
        .find(&state.ctx.db, id)
        .await?
        .ok_or(Error::NotFound)?;
    let mut query = list_query(&admin.lang, child, &params)?;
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
) -> Result<crate::repo::Query, Error> {
    let mut query = resource.query(params);
    query.filters = resource
        .filters(params, &lang.messages)
        .map_err(Error::Invalid)?;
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
    relations::load_links(&state.ctx.db, resource, &mut rows).await?;
    add_labels(admin, state, resource, &mut rows).await?;
    let rows: Vec<_> = rows.into_iter().map(|row| present(resource, row)).collect();
    Ok(Json(json!({
        "rows": rows,
        "total": total,
        "page": page,
        "total_pages": total.div_ceil(per_page).max(1),
    })))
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
    let all = &state.station.resources;
    relations::add_labels(&state.ctx.db, all, resource, &hidden, rows).await?;
    Ok(())
}

pub(super) async fn show(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, i64)>,
) -> Result<Json<Value>, Error> {
    let resource = admin.resource(&state, &name, Action::Read).await?;
    let mut row = resource
        .repo
        .find(&state.ctx.db, id)
        .await?
        .ok_or(Error::NotFound)?;
    relations::load_links(&state.ctx.db, resource, std::slice::from_mut(&mut row)).await?;
    add_labels(&admin, &state, resource, std::slice::from_mut(&mut row)).await?;
    Ok(Json(present(resource, row)))
}

pub(super) async fn create(
    admin: Admin,
    State(state): State<StationState>,
    Path(name): Path<String>,
    Json(input): Input,
) -> Result<(StatusCode, Json<Value>), Error> {
    let resource = admin.resource(&state, &name, Action::Create).await?;
    let mut input = checked(&state, &admin.lang, resource, &input, Write::Create).await?;
    let links = take_links(resource, &mut input);
    let row = resource.repo.create(&state.ctx.db, input).await?;
    let row = save_links(&state, resource, row, links).await?;
    if let Some(id) = row["id"].as_i64() {
        history::record(&state, &admin, resource, id, "create", None).await;
    }
    Ok((StatusCode::CREATED, Json(resource.present(row))))
}

/// `PUT`: the body describes the whole record.
pub(super) async fn replace(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, i64)>,
    Json(input): Input,
) -> Result<Json<Value>, Error> {
    update(&admin, &state, &name, id, &input, Write::Replace).await
}

/// `PATCH`: only the fields in the body change.
pub(super) async fn modify(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, i64)>,
    Json(input): Input,
) -> Result<Json<Value>, Error> {
    update(&admin, &state, &name, id, &input, Write::Patch).await
}

async fn update(
    admin: &Admin,
    state: &StationState,
    name: &str,
    id: i64,
    input: &Map<String, Value>,
    write: Write,
) -> Result<Json<Value>, Error> {
    let resource = admin.resource(state, name, Action::Update).await?;
    let mut input = checked(state, &admin.lang, resource, input, write).await?;
    let links = take_links(resource, &mut input);
    // What the record held before: to note what changed, and to clear out
    // files it lets go of.
    let mut before = resource.repo.find(&state.ctx.db, id).await?;
    if let Some(before) = &mut before {
        relations::load_links(&state.ctx.db, resource, std::slice::from_mut(before)).await?;
    }
    // A patch with nothing to change just returns the record.
    let row = if input.is_empty() {
        resource.repo.find(&state.ctx.db, id).await?
    } else {
        resource.repo.update(&state.ctx.db, id, input).await?
    };
    let row = row.ok_or(Error::NotFound)?;
    let row = save_links(state, resource, row, links).await?;
    if let Some(before) = before {
        files::discard(state, resource, &before, Some(&row)).await;
        let changes = resource.changes(&before, &row);
        if !changes.is_empty() {
            history::record(state, admin, resource, id, "update", Some(changes)).await;
        }
    }
    Ok(Json(resource.present(row)))
}

/// Pull the many-to-many ids out of validated input: they aren't columns.
fn take_links<'a>(
    resource: &'a Resource,
    input: &mut Map<String, Value>,
) -> Vec<(&'a Link, Vec<i64>)> {
    resource
        .fields
        .iter()
        .filter_map(|field| {
            let link = field.link.as_ref()?;
            let value = input.remove(&field.key)?;
            let ids = value.as_array()?.iter().filter_map(Value::as_i64).collect();
            Some((link, ids))
        })
        .collect()
}

/// Write the links of a just-saved row, and return it with them.
async fn save_links(
    state: &StationState,
    resource: &Resource,
    mut row: Value,
    links: Vec<(&Link, Vec<i64>)>,
) -> Result<Value, Error> {
    if let Some(id) = row["id"].as_i64() {
        for (link, ids) in links {
            link.0.set(&state.ctx.db, id, &ids).await?;
        }
    }
    relations::load_links(&state.ctx.db, resource, std::slice::from_mut(&mut row)).await?;
    Ok(row)
}

pub(super) async fn remove(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, i64)>,
) -> Result<StatusCode, Error> {
    let target = admin.resource(&state, &name, Action::Delete).await?;
    // Refuse to leave other rows pointing at nothing.
    let used = relations::used_by(&state.ctx.db, &state.station.resources, target, id).await?;
    if let Some((by, count)) = used {
        return Err(if admin.may(&state, by, Action::Read).await {
            Error::InUse {
                by: Box::new(by.clone()),
                count,
            }
        } else {
            Error::InUseHidden
        });
    }
    let before = target
        .repo
        .find(&state.ctx.db, id)
        .await?
        .ok_or(Error::NotFound)?;
    // Together: if the database refuses the delete, the links stay.
    let transaction = state.ctx.db.begin().await?;
    relations::unlink(&transaction, &state.station.resources, target, id).await?;
    let deleted = target.repo.delete(&transaction, id).await?;
    transaction.commit().await?;
    if deleted {
        files::discard(&state, target, &before, None).await;
        history::record(&state, &admin, target, id, "delete", None).await;
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::NotFound)
    }
}

/// The choices for a `belongs_to` field's dropdown.
pub(super) async fn options(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, field)): Path<(String, String)>,
) -> Result<Json<Vec<Value>>, Error> {
    let owner = admin.resource(&state, &name, Action::Read).await?;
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
    let choices = relations::choices(&state.ctx.db, &state.station.resources, target).await?;
    Ok(Json(choices))
}
