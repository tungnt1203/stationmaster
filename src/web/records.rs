//! CRUD on the rows of a resource.

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Map, Value};

use super::{auth::Admin, error::Error, locale::Lang, StationState};
use crate::{resource::relations, Resource};

type Input = Json<Map<String, Value>>;

fn resource<'a>(state: &'a StationState, name: &str) -> Result<&'a Resource, Error> {
    relations::find(&state.station.resources, name).ok_or(Error::NotFound)
}

/// Validate a submitted record, including what its foreign keys point to.
async fn checked(
    state: &StationState,
    lang: &Lang,
    resource: &Resource,
    input: &Map<String, Value>,
    partial: bool,
) -> Result<Map<String, Value>, Error> {
    let input = resource
        .validate(input, &lang.messages, partial)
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
    Admin(lang): Admin,
    State(state): State<StationState>,
    Path(name): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, Error> {
    let resource = resource(&state, &name)?;
    let query = list_query(&lang, resource, &params)?;
    page_of(&state, resource, query).await
}

/// The rows of `child` that point at record `id` of `name`.
pub(super) async fn related(
    Admin(lang): Admin,
    State(state): State<StationState>,
    Path((name, id, child, key)): Path<(String, i64, String, String)>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, Error> {
    let parent = resource(&state, &name)?;
    if !parent
        .has_many
        .iter()
        .any(|m| m.resource == child && m.key == key)
    {
        return Err(Error::NotFound);
    }
    parent
        .repo
        .find(&state.ctx.db, id)
        .await?
        .ok_or(Error::NotFound)?;
    let child = resource(&state, &child)?;
    let mut query = list_query(&lang, child, &params)?;
    query.filters.push((key, id.into()));
    page_of(&state, child, query).await
}

/// What a list page asks for: page, search, sorting and filters.
fn list_query(
    lang: &Lang,
    resource: &Resource,
    params: &HashMap<String, String>,
) -> Result<crate::repo::Query, Error> {
    let mut query = resource.query(params);
    query.filters = resource
        .filters(params, &lang.messages)
        .map_err(Error::Invalid)?;
    Ok(query)
}

async fn page_of(
    state: &StationState,
    resource: &Resource,
    query: crate::repo::Query,
) -> Result<Json<Value>, Error> {
    let (page, per_page) = (query.page, query.per_page);
    let (mut rows, total) = resource.repo.list(&state.ctx.db, query).await?;
    relations::add_labels(&state.ctx.db, &state.station.resources, resource, &mut rows).await?;
    Ok(Json(json!({
        "rows": rows,
        "total": total,
        "page": page,
        "total_pages": total.div_ceil(per_page).max(1),
    })))
}

pub(super) async fn show(
    _: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, i64)>,
) -> Result<Json<Value>, Error> {
    let resource = resource(&state, &name)?;
    let mut row = resource
        .repo
        .find(&state.ctx.db, id)
        .await?
        .ok_or(Error::NotFound)?;
    relations::add_labels(
        &state.ctx.db,
        &state.station.resources,
        resource,
        std::slice::from_mut(&mut row),
    )
    .await?;
    Ok(Json(row))
}

pub(super) async fn create(
    Admin(lang): Admin,
    State(state): State<StationState>,
    Path(name): Path<String>,
    Json(input): Input,
) -> Result<(StatusCode, Json<Value>), Error> {
    let resource = resource(&state, &name)?;
    let input = checked(&state, &lang, resource, &input, false).await?;
    let row = resource.repo.create(&state.ctx.db, input).await?;
    Ok((StatusCode::CREATED, Json(row)))
}

/// `PUT`: the body describes the whole record.
pub(super) async fn replace(
    Admin(lang): Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, i64)>,
    Json(input): Input,
) -> Result<Json<Value>, Error> {
    update(&state, &lang, &name, id, &input, false).await
}

/// `PATCH`: only the fields in the body change.
pub(super) async fn modify(
    Admin(lang): Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, i64)>,
    Json(input): Input,
) -> Result<Json<Value>, Error> {
    update(&state, &lang, &name, id, &input, true).await
}

async fn update(
    state: &StationState,
    lang: &Lang,
    name: &str,
    id: i64,
    input: &Map<String, Value>,
    partial: bool,
) -> Result<Json<Value>, Error> {
    let resource = resource(state, name)?;
    let input = checked(state, lang, resource, input, partial).await?;
    // A patch with nothing to change just returns the record.
    let row = if input.is_empty() {
        resource.repo.find(&state.ctx.db, id).await?
    } else {
        resource.repo.update(&state.ctx.db, id, input).await?
    };
    row.map(Json).ok_or(Error::NotFound)
}

pub(super) async fn remove(
    _: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, i64)>,
) -> Result<StatusCode, Error> {
    let target = resource(&state, &name)?;
    // Refuse to leave other rows pointing at nothing.
    let used = relations::used_by(&state.ctx.db, &state.station.resources, target, id).await?;
    if let Some((by, count)) = used {
        return Err(Error::InUse {
            by: by.clone(),
            count,
        });
    }
    if target.repo.delete(&state.ctx.db, id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::NotFound)
    }
}

/// The choices for a `belongs_to` field's dropdown.
pub(super) async fn options(
    _: Admin,
    State(state): State<StationState>,
    Path((name, field)): Path<(String, String)>,
) -> Result<Json<Vec<Value>>, Error> {
    let target = resource(&state, &name)?
        .fields
        .iter()
        .find(|f| f.key == field)
        .and_then(|f| f.target.as_ref())
        .ok_or(Error::NotFound)?;
    let choices = relations::choices(&state.ctx.db, &state.station.resources, target).await?;
    Ok(Json(choices))
}
