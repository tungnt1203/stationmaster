//! Uploading to the app's storage, downloading from it, and clearing out what
//! no record holds any more.

use std::{collections::HashSet, fmt::Write as _, path::Path as StoragePath};

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::IntoResponse,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{auth::Admin, error::Error, StationState};
use crate::{resource::safe_name, Action, Kind, Resource};

/// Biggest file that can be uploaded.
pub(super) const MAX_BYTES: usize = 10 * 1024 * 1024;

#[derive(Deserialize)]
pub(super) struct Named {
    filename: String,
}

fn is_file_field(resource: &Resource, key: &str) -> bool {
    resource
        .fields
        .iter()
        .any(|f| f.key == key && f.kind == Kind::File)
}

/// Store the request body, and return the path to save in the record.
pub(super) async fn upload(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, field)): Path<(String, String)>,
    Query(Named { filename }): Query<Named>,
    content: Bytes,
) -> Result<(StatusCode, Json<Value>), Error> {
    let resource = admin.resource(&state, &name, Action::Read).await?;
    // Whoever may write records here may upload for them.
    if !admin.may(&state, resource, Action::Create).await
        && !admin.may(&state, resource, Action::Update).await
    {
        return Err(Error::NotAllowed);
    }
    if !is_file_field(resource, &field) {
        return Err(Error::NotFound);
    }
    let path = format!(
        "{}{}/{}",
        resource.upload_folder(&field),
        uuid::Uuid::new_v4(),
        safe_name(&filename)
    );
    state
        .ctx
        .storage
        .upload(StoragePath::new(&path), &content)
        .await
        .map_err(|e| Error::Storage(e.to_string()))?;
    Ok((StatusCode::CREATED, Json(json!({ "path": path }))))
}

/// The file a record holds in `field`.
pub(super) async fn download(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id, field)): Path<(String, i64, String)>,
) -> Result<impl IntoResponse, Error> {
    let resource = admin.resource(&state, &name, Action::Read).await?;
    if !is_file_field(resource, &field) {
        return Err(Error::NotFound);
    }
    let row = resource
        .repo
        .find(&state.ctx.db, id)
        .await?
        .ok_or(Error::NotFound)?;
    let path = row[&field]
        .as_str()
        .filter(|p| !p.is_empty())
        .ok_or(Error::NotFound)?;
    let content: Vec<u8> = state
        .ctx
        .storage
        .download(StoragePath::new(path))
        .await
        .map_err(|e| Error::Storage(e.to_string()))?;
    let filename = path.rsplit('/').next().unwrap_or("file");
    // Always a download, never something the browser renders: an uploaded
    // page must not run as part of the panel.
    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream".to_string()),
        (
            header::CONTENT_DISPOSITION,
            format!("attachment; filename*=UTF-8''{}", percent_encode(filename)),
        ),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
    ];
    Ok((headers, content))
}

/// Delete the files a record held `before` and no longer does `after` the
/// change; `None` means the record is gone. Only files the panel uploaded are
/// touched, and only once no row holds them.
///
/// The change is already saved, so a failure here is logged, not returned.
pub(super) async fn discard(
    state: &StationState,
    resource: &Resource,
    before: &Value,
    after: Option<&Value>,
) {
    // Every resource on this table, since each may show different columns.
    let table = resource.repo.table();
    let sharing = state
        .station
        .resources
        .iter()
        .filter(|r| r.repo.table() == table);
    let mut done = HashSet::new();
    for resource in sharing {
        for field in resource.fields.iter().filter(|f| f.kind == Kind::File) {
            let Some(path) = before[&field.key].as_str() else {
                continue;
            };
            let kept = after.is_some_and(|row| row[&field.key].as_str() == Some(path));
            if kept || !resource.is_upload(&field.key, path) || !done.insert(path) {
                continue;
            }
            if let Err(error) = delete_unused(state, resource, &field.key, path).await {
                tracing::warn!(target: "loco_rs::stationmaster", %error, path, "couldn't delete an unused file");
            }
        }
    }
}

async fn delete_unused(
    state: &StationState,
    resource: &Resource,
    field: &str,
    path: &str,
) -> Result<(), String> {
    let holders = resource
        .repo
        .count_where(&state.ctx.db, field, path.into())
        .await
        .map_err(|e| e.to_string())?;
    if holders > 0 {
        return Ok(());
    }
    state
        .ctx
        .storage
        .delete(StoragePath::new(path))
        .await
        .map_err(|e| e.to_string())
}

fn percent_encode(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, byte| {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
        out
    })
}
