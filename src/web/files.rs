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
use crate::{
    resource::{
        picture::{self, Picture},
        safe_name,
    },
    Action, Kind, Resource,
};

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

fn takes_pictures(resource: &Resource, key: &str) -> bool {
    resource.fields.iter().any(|f| f.key == key && f.pictures)
}

/// Store the request body, and return the path to save in the record, or for a
/// picture its address.
pub(super) async fn upload(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, field)): Path<(String, String)>,
    Query(Named { filename }): Query<Named>,
    content: Bytes,
) -> Result<(StatusCode, Json<Value>), Error> {
    let resource = &*admin.resource(&state, &name, Action::Read).await?;
    // Whoever may write records here may upload for them.
    if !admin.may(&state, resource, Action::Create).await
        && !admin.may(&state, resource, Action::Update).await
    {
        return Err(Error::NotAllowed);
    }
    // Nothing to upload to a field this user can't change.
    if resource.fields.iter().any(|f| f.key == field && f.readonly) {
        return Err(Error::NotAllowed);
    }
    let id = uuid::Uuid::new_v4();
    let (stored_at, path) = if takes_pictures(resource, &field) {
        let extension = picture::extension_of(&content).ok_or(Error::NotAPicture)?;
        let tail = format!("{}/{field}/{id}/image.{extension}", resource.repo.table());
        let picture = Picture::parse(&tail).ok_or(Error::NotFound)?;
        (picture.path(), picture.url())
    } else if is_file_field(resource, &field) {
        let path = format!(
            "{}{id}/{}",
            resource.upload_folder(&field),
            safe_name(&filename)
        );
        (path.clone(), path)
    } else {
        return Err(Error::NotFound);
    };
    state
        .ctx
        .storage
        .upload(StoragePath::new(&stored_at), &content)
        .await
        .map_err(|e| Error::Storage(e.to_string()))?;
    Ok((StatusCode::CREATED, Json(json!({ "path": path }))))
}

/// A picture shown in formatted text. Asks for no sign-in: see
/// [`Field::pictures`](crate::Field::pictures).
pub(super) async fn picture(
    State(state): State<StationState>,
    Path(tail): Path<String>,
) -> Result<impl IntoResponse, Error> {
    let picture = Picture::parse(&tail).ok_or(Error::NotFound)?;
    // Only for a column that still takes pictures.
    let offered = state
        .station
        .resources
        .iter()
        .any(|r| r.repo.table() == picture.table && takes_pictures(r, picture.field));
    if !offered {
        return Err(Error::NotFound);
    }
    let content: Vec<u8> = state
        .ctx
        .storage
        .download(StoragePath::new(&picture.path()))
        .await
        .map_err(|_| Error::NotFound)?;
    let headers = [
        (header::CONTENT_TYPE, picture.content_type),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        // Opened by itself, it can do nothing.
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox",
        ),
        // Each upload gets a new address, so what's at one never changes.
        (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
    ];
    Ok((headers, content))
}

/// The file a record holds in `field`.
pub(super) async fn download(
    admin: Admin,
    State(state): State<StationState>,
    Path((name, id, field)): Path<(String, String, String)>,
) -> Result<impl IntoResponse, Error> {
    let resource = &*admin.resource(&state, &name, Action::Read).await?;
    let id = resource.id(&id).ok_or(Error::NotFound)?;
    if !is_file_field(resource, &field) {
        return Err(Error::NotFound);
    }
    let reach = admin.rows(&state, resource).await;
    let row = resource
        .repo
        .find(&state.ctx.db, id, &reach)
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
            if let Err(error) = resource
                .delete_if_unused(&state.ctx, &field.key, path)
                .await
            {
                tracing::warn!(target: "loco_rs::stationmaster", %error, path, "couldn't delete an unused file");
            }
        }
    }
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
