//! Downloading a list as CSV.

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    http::header,
    response::IntoResponse,
};

use super::{auth::Admin, error::Error, records, StationState};
use crate::{resource::relations, Action};

/// Most rows one export holds.
const MAX_ROWS: u64 = 10_000;
/// Rows whose relations are looked up at once.
const CHUNK: usize = 500;

/// Every row the list would show with the same search, filters, scope and
/// sorting, across all its pages.
pub(super) async fn csv(
    admin: Admin,
    State(state): State<StationState>,
    Path(name): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<impl IntoResponse, Error> {
    let resource = &*admin.resource(&state, &name, Action::Read).await?;
    if !resource.exportable {
        return Err(Error::NotFound);
    }
    let reach = admin.rows(&state, resource).await;
    let mut query = records::list_query(&admin.lang, resource, &params, reach)?;
    (query.page, query.per_page) = (1, MAX_ROWS);
    let (mut rows, total) = resource.repo.list(&state.ctx.db, query).await?;
    // Better to refuse than to hand over part of the data unnoticed.
    if total > MAX_ROWS {
        return Err(Error::TooManyRows(MAX_ROWS));
    }
    for chunk in rows.chunks_mut(CHUNK) {
        relations::load_links(&state.ctx.db, resource, chunk).await?;
        records::add_labels(&admin, &state, resource, chunk).await?;
    }
    let rows: Vec<_> = rows
        .into_iter()
        .map(|row| records::present(resource, row))
        .collect();
    let headers = [
        (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
        (
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{}.csv\"", resource.name),
        ),
    ];
    Ok((headers, resource.csv(&rows, &admin.lang.messages)))
}
