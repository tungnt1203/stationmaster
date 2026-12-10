use std::{collections::HashMap, sync::Arc};

use axum::{
    extract::{FromRef, FromRequestParts, Path, Query as Params, State},
    http::{header, request::Parts, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use include_dir::{include_dir, Dir};
use loco_rs::{app::AppContext, controller::extractor::auth::JWT};
use sea_orm::DbErr;
use serde_json::{json, Map, Value};

use crate::{repo::Query, Resource, Station};

/// The built interface (`cd ui && npm run build`).
static UI: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/ui/dist");

const PER_PAGE: u64 = 20;

#[derive(Clone)]
pub(crate) struct StationState {
    pub ctx: AppContext,
    pub station: Arc<Station>,
}

// Lets Loco's `JWT` extractor read its config from our state.
impl FromRef<StationState> for AppContext {
    fn from_ref(state: &StationState) -> Self {
        state.ctx.clone()
    }
}

/// Proof that the request comes from a signed-in user the app allows in.
struct Admin;

impl FromRequestParts<StationState> for Admin {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &StationState,
    ) -> Result<Self, Self::Rejection> {
        let jwt = JWT::from_request_parts(parts, state)
            .await
            .map_err(|_| error(StatusCode::UNAUTHORIZED, "Bạn chưa đăng nhập"))?;
        if (state.station.authorize)(state.ctx.clone(), jwt.claims.pid).await {
            Ok(Self)
        } else {
            Err(error(
                StatusCode::FORBIDDEN,
                "Tài khoản này không có quyền quản trị",
            ))
        }
    }
}

pub(crate) fn router(state: StationState) -> Router {
    let api = Router::new()
        .route("/meta", get(meta))
        .route("/resources/{name}", get(list).post(create))
        .route("/resources/{name}/options/{field}", get(options))
        .route(
            "/resources/{name}/{id}",
            get(show).put(update).delete(remove),
        );
    Router::new()
        .nest("/admin/api", api)
        .route("/admin", get(ui))
        .route("/admin/", get(ui))
        .route("/admin/static/{*path}", get(ui))
        .with_state(state)
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "message": message }))).into_response()
}

fn database_error(err: &DbErr) -> Response {
    // Logged under `loco_rs` because Loco's default filter hides other crates.
    tracing::error!(target: "loco_rs::stationmaster", error = %err, "admin panel database error");
    error(StatusCode::INTERNAL_SERVER_ERROR, "Lỗi cơ sở dữ liệu")
}

fn not_found() -> Response {
    error(StatusCode::NOT_FOUND, "Không tìm thấy")
}

fn resource<'a>(state: &'a StationState, name: &str) -> Result<&'a Resource, Response> {
    state
        .station
        .resources
        .iter()
        .find(|r| r.name == name)
        .ok_or_else(not_found)
}

/// Most choices a `belongs_to` dropdown offers.
const MAX_CHOICES: u64 = 500;

/// The `{id, label}` choices a `belongs_to` field can point to.
async fn options(
    _: Admin,
    State(state): State<StationState>,
    Path((name, field)): Path<(String, String)>,
) -> Result<Response, Response> {
    let target = resource(&state, &name)?
        .fields
        .iter()
        .find(|f| f.key == field)
        .and_then(|f| f.target.as_ref())
        .ok_or_else(not_found)?;
    let rows = resource(&state, &target.resource)?
        .repo
        .pick(&state.ctx.db, None, MAX_CHOICES)
        .await
        .map_err(|e| database_error(&e))?;
    let choices: Vec<_> = rows
        .iter()
        .map(|row| json!({ "id": row["id"], "label": row[&target.display] }))
        .collect();
    Ok(Json(choices).into_response())
}

/// Give each row a `_labels` object naming what its foreign keys point to.
async fn add_labels(
    state: &StationState,
    owner: &Resource,
    rows: &mut [Value],
) -> Result<(), Response> {
    for field in &owner.fields {
        let Some(target) = &field.target else {
            continue;
        };
        let ids: Vec<i64> = rows.iter().filter_map(|r| r[&field.key].as_i64()).collect();
        if ids.is_empty() {
            continue;
        }
        let found = resource(state, &target.resource)?
            .repo
            .pick(&state.ctx.db, Some(ids), MAX_CHOICES)
            .await
            .map_err(|e| database_error(&e))?;
        for row in rows.iter_mut() {
            let Some(id) = row[&field.key].as_i64() else {
                continue;
            };
            if let Some(other) = found.iter().find(|o| o["id"].as_i64() == Some(id)) {
                row["_labels"][&field.key] = other[&target.display].clone();
            }
        }
    }
    Ok(())
}

/// Reject foreign keys that point at nothing.
async fn check_references(
    state: &StationState,
    owner: &Resource,
    input: &Map<String, Value>,
) -> Result<(), Response> {
    let mut errors = Map::new();
    for field in &owner.fields {
        let (Some(target), Some(id)) =
            (&field.target, input.get(&field.key).and_then(Value::as_i64))
        else {
            continue;
        };
        let found = resource(state, &target.resource)?
            .repo
            .find(&state.ctx.db, id)
            .await
            .map_err(|e| database_error(&e))?;
        if found.is_none() {
            errors.insert(
                field.key.clone(),
                format!("{} không tồn tại", field.label).into(),
            );
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(invalid(errors))
    }
}

async fn meta(_: Admin, State(state): State<StationState>) -> Response {
    let resources: Vec<_> = state
        .station
        .resources
        .iter()
        .map(|r| json!({ "name": r.name, "label": r.label, "fields": r.fields }))
        .collect();
    Json(json!({ "title": state.station.title, "resources": resources })).into_response()
}

async fn list(
    _: Admin,
    State(state): State<StationState>,
    Path(name): Path<String>,
    Params(params): Params<HashMap<String, String>>,
) -> Result<Response, Response> {
    let resource = resource(&state, &name)?;
    let page = params
        .get("page")
        .and_then(|p| p.parse().ok())
        .unwrap_or(1)
        .max(1);

    let searchable: Vec<String> = resource
        .fields
        .iter()
        .filter(|f| f.searchable)
        .map(|f| f.key.clone())
        .collect();
    let search = params
        .get("q")
        .map(|q| q.trim())
        .filter(|q| !q.is_empty() && !searchable.is_empty())
        .map(|q| (q.to_string(), searchable));

    // Only declared sortable columns; newest first otherwise.
    let sort = params
        .get("sort")
        .filter(|s| resource.fields.iter().any(|f| f.sortable && f.key == **s))
        .map_or_else(
            || ("id".to_string(), true),
            |s| (s.clone(), params.get("dir").is_some_and(|d| d == "desc")),
        );

    let query = Query {
        page,
        per_page: PER_PAGE,
        search,
        sort,
    };
    let (mut rows, total) = resource
        .repo
        .list(&state.ctx.db, query)
        .await
        .map_err(|e| database_error(&e))?;
    add_labels(&state, resource, &mut rows).await?;
    Ok(Json(json!({
        "rows": rows,
        "total": total,
        "page": page,
        "total_pages": total.div_ceil(PER_PAGE).max(1),
    }))
    .into_response())
}

async fn show(
    _: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, i64)>,
) -> Result<Response, Response> {
    let resource = resource(&state, &name)?;
    let mut row = resource
        .repo
        .find(&state.ctx.db, id)
        .await
        .map_err(|e| database_error(&e))?
        .ok_or_else(not_found)?;
    add_labels(&state, resource, std::slice::from_mut(&mut row)).await?;
    Ok(Json(row).into_response())
}

fn invalid(errors: Map<String, Value>) -> Response {
    let message = errors
        .values()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "message": message, "errors": errors })),
    )
        .into_response()
}

async fn create(
    _: Admin,
    State(state): State<StationState>,
    Path(name): Path<String>,
    Json(input): Json<Map<String, Value>>,
) -> Result<Response, Response> {
    let resource = resource(&state, &name)?;
    let input = resource.validate(&input).map_err(invalid)?;
    check_references(&state, resource, &input).await?;
    let row = resource
        .repo
        .create(&state.ctx.db, input)
        .await
        .map_err(|e| database_error(&e))?;
    Ok((StatusCode::CREATED, Json(row)).into_response())
}

async fn update(
    _: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, i64)>,
    Json(input): Json<Map<String, Value>>,
) -> Result<Response, Response> {
    let resource = resource(&state, &name)?;
    let input = resource.validate(&input).map_err(invalid)?;
    check_references(&state, resource, &input).await?;
    resource
        .repo
        .update(&state.ctx.db, id, input)
        .await
        .map_err(|e| database_error(&e))?
        .map(|row| Json(row).into_response())
        .ok_or_else(not_found)
}

async fn remove(
    _: Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, i64)>,
) -> Result<Response, Response> {
    let target = resource(&state, &name)?;

    // Refuse to leave other rows pointing at nothing.
    for other in &state.station.resources {
        for field in &other.fields {
            if field.target.as_ref().is_some_and(|t| t.resource == name) {
                let used = other
                    .repo
                    .count_where(&state.ctx.db, &field.key, id)
                    .await
                    .map_err(|e| database_error(&e))?;
                if used > 0 {
                    let message = format!(
                        "Không thể xoá: đang được dùng bởi {used} mục trong \"{}\"",
                        other.label
                    );
                    return Err(error(StatusCode::CONFLICT, &message));
                }
            }
        }
    }

    let deleted = target
        .repo
        .delete(&state.ctx.db, id)
        .await
        .map_err(|e| database_error(&e))?;
    if deleted {
        Ok(StatusCode::NO_CONTENT.into_response())
    } else {
        Err(not_found())
    }
}

async fn ui(uri: Uri) -> Response {
    let path = uri
        .path()
        .trim_start_matches("/admin")
        .trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let Some(file) = UI.get_file(path) else {
        return not_found();
    };
    let content_type = match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    };
    ([(header::CONTENT_TYPE, content_type)], file.contents()).into_response()
}
