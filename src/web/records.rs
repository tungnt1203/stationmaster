//! CRUD on the rows of a resource.

use crate::Id;
use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use sea_orm::TransactionTrait;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::{auth::Admin, error::Error, files, history, locale::Lang, StationState};
use crate::{
    repo::Written,
    resource::{
        relations::{self, Wanted},
        Link, Write,
    },
    Action, Resource, Rows,
};

type Input = Json<Map<String, Value>>;

/// Validate a submitted record, including what its foreign keys point to.
/// `before` is the record being changed.
async fn checked(
    admin: &Admin,
    state: &StationState,
    resource: &Resource,
    input: &Map<String, Value>,
    write: Write,
    before: Option<&Value>,
) -> Result<Map<String, Value>, Error> {
    let lang: &Lang = &admin.lang;
    let mut input = resource
        .validate(input, &lang.messages, write)
        .map_err(Error::Invalid)?;
    let targets = admin.target_rows(state, resource).await;
    let missing = relations::missing_references(
        &state.ctx.db,
        &state.station.resources,
        resource,
        &input,
        &targets,
        before,
        &lang.messages,
    )
    .await?;
    if !missing.is_empty() {
        return Err(Error::Invalid(missing));
    }
    if let Some(before) = before {
        let all = &state.station.resources;
        relations::keep_unseen(&state.ctx.db, all, resource, &targets, before, &mut input).await?;
    }
    Ok(input)
}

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
    let resource = &*admin.resource(&state, &name, Action::Create).await?;
    let whole = whole(&state, resource)?;
    let mut input = checked(&admin, &state, resource, &input, Write::Create, None).await?;
    let links = take_links(resource, &mut input);
    let input = resource.saving(&state.ctx, &admin.pid, None, input).await?;
    let reach = admin.rows(&state, resource).await;
    let row = resource
        .repo
        .create(&state.ctx.db, input, &reach)
        .await?
        .ok_or(Error::OutsideRows)?;
    let mut row = save_links(&state, whole, row, links).await?;
    if let Some(id) = Id::from_json(&row["id"]) {
        history::record(&state, &admin, resource, id, "create", None).await;
    }
    resource.saved(&state.ctx, &admin.pid, None, &row).await;
    add_labels(&admin, &state, resource, std::slice::from_mut(&mut row)).await?;
    Ok((StatusCode::CREATED, Json(resource.present(row))))
}

/// `PUT`: the body describes the whole record.
pub(super) async fn replace(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, String)>,
    Json(input): Input,
) -> Result<Json<Value>, Error> {
    update(&admin, &state, &name, &id, &input, Write::Replace).await
}

/// `PATCH`: only the fields in the body change.
pub(super) async fn modify(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, String)>,
    Json(input): Input,
) -> Result<Json<Value>, Error> {
    update(&admin, &state, &name, &id, &input, Write::Patch).await
}

async fn update(
    admin: &Admin,
    state: &StationState,
    name: &str,
    id: &str,
    input: &Map<String, Value>,
    write: Write,
) -> Result<Json<Value>, Error> {
    let resource = &*admin.resource(state, name, Action::Update).await?;
    // History and clean-up cover every field: a hook may write one the user
    // can't.
    let whole = whole(state, resource)?;
    let id = resource.id(id).ok_or(Error::NotFound)?;
    let reach = admin.rows(state, resource).await;
    // What the record held before: to note what changed, and to clear out
    // files it lets go of.
    let mut before = resource
        .repo
        .find(&state.ctx.db, id, &reach)
        .await?
        .ok_or(Error::NotFound)?;
    relations::load_links(&state.ctx.db, whole, std::slice::from_mut(&mut before)).await?;
    let mut input = checked(admin, state, resource, input, write, Some(&before)).await?;
    let links = take_links(resource, &mut input);
    let input = resource
        .saving(&state.ctx, &admin.pid, Some(&before), input)
        .await?;
    // A patch with nothing to change just returns the record.
    let row = if input.is_empty() {
        resource
            .repo
            .find(&state.ctx.db, id, &reach)
            .await?
            .ok_or(Error::NotFound)?
    } else {
        match resource
            .repo
            .update(&state.ctx.db, id, input, &reach)
            .await?
        {
            Written::Saved(row) => row,
            Written::NotFound => return Err(Error::NotFound),
            Written::Outside => return Err(Error::OutsideRows),
        }
    };
    let mut row = save_links(state, whole, row, links).await?;
    files::discard(state, whole, &before, Some(&row)).await;
    let changes = whole.changes(&before, &row);
    if !changes.is_empty() {
        history::record(state, admin, resource, id, "update", Some(changes)).await;
    }
    resource
        .saved(&state.ctx, &admin.pid, Some(before), &row)
        .await;
    add_labels(admin, state, resource, std::slice::from_mut(&mut row)).await?;
    Ok(Json(resource.present(row)))
}

/// The resource with all its fields, whoever is asking.
fn whole<'a>(state: &'a StationState, resource: &Resource) -> Result<&'a Resource, Error> {
    relations::find(&state.station.resources, &resource.name).ok_or(Error::NotFound)
}

/// Pull the many-to-many ids out of validated input: they aren't columns.
fn take_links<'a>(
    resource: &'a Resource,
    input: &mut Map<String, Value>,
) -> Vec<(&'a Link, Vec<Id>)> {
    resource
        .fields
        .iter()
        .filter_map(|field| {
            let link = field.link.as_ref()?;
            let value = input.remove(&field.key)?;
            let ids = value.as_array()?.iter().filter_map(Id::from_json).collect();
            Some((link, ids))
        })
        .collect()
}

/// Write the links of a just-saved row, and return it with them.
async fn save_links(
    state: &StationState,
    resource: &Resource,
    mut row: Value,
    links: Vec<(&Link, Vec<Id>)>,
) -> Result<Value, Error> {
    if let Some(id) = Id::from_json(&row["id"]) {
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
    Path((name, id)): Path<(String, String)>,
) -> Result<StatusCode, Error> {
    // Deleting takes every link and file along, seen or not.
    let target = admin.resource(&state, &name, Action::Delete).await?;
    let target = whole(&state, &target)?;
    let id = target.id(&id).ok_or(Error::NotFound)?;
    let reach = admin.rows(&state, target).await;
    let before = target
        .repo
        .find(&state.ctx.db, id, &reach)
        .await?
        .ok_or(Error::NotFound)?;
    // Refuse to leave other rows pointing at nothing.
    let used = relations::used_by(&state.ctx.db, &state.station.resources, target, id).await?;
    if let Some((by, count)) = used {
        // The count covers every row, so only say it to someone who sees them all.
        let sees_all = matches!(admin.rows(&state, by).await, Rows::All);
        return Err(if sees_all && admin.may(&state, by, Action::Read).await {
            Error::InUse {
                by: Box::new(by.clone()),
                count,
            }
        } else {
            Error::InUseHidden
        });
    }
    target
        .deleting(&state.ctx, &admin.pid, &before)
        .await
        .map_err(Error::ActionFailed)?;
    // Together: if the database refuses the delete, the links stay.
    let transaction = state.ctx.db.begin().await?;
    relations::unlink(&transaction, &state.station.resources, target, id).await?;
    let deleted = target.repo.delete(&transaction, id, &reach).await?;
    transaction.commit().await?;
    if deleted {
        files::discard(&state, target, &before, None).await;
        history::record(&state, &admin, target, id, "delete", None).await;
        target.deleted(&state.ctx, &admin.pid, &before).await;
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::NotFound)
    }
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
