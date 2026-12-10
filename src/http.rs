use std::{collections::HashMap, sync::Arc};

use axum::{
    extract::{FromRef, FromRequestParts, Path, Query as Params, State},
    http::{header, request::Parts, HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use include_dir::{include_dir, Dir};
use loco_rs::{app::AppContext, controller::extractor::auth::JWT};
use sea_orm::DbErr;
use serde_json::{json, Map, Value};

use crate::{
    i18n::{self, Messages},
    repo::Query,
    Resource, Station,
};

/// The built interface (`cd ui && npm run build`).
static UI: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/ui/dist");

const PER_PAGE: u64 = 20;
/// Keeps the row offset within what the database can take.
const MAX_PAGE: u64 = 1_000_000_000;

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

/// The language of one request.
struct Lang {
    code: String,
    messages: Arc<Messages>,
}

impl Lang {
    fn of(state: &StationState, headers: &HeaderMap) -> Self {
        let text = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
        let code = i18n::pick(
            &state.station.locales,
            text("x-locale"),
            text("accept-language"),
        );
        Self {
            code: code.to_string(),
            messages: state.station.translations[code].clone(),
        }
    }

    fn t(&self, key: &str, values: &[(&str, &str)]) -> String {
        self.messages.t(key, values)
    }

    fn error(&self, status: StatusCode, key: &str) -> Response {
        error(status, &self.t(key, &[]))
    }

    fn database_error(&self, err: &DbErr) -> Response {
        // Logged under `loco_rs` because Loco's default filter hides other
        // crates.
        tracing::error!(target: "loco_rs::stationmaster", error = %err, "admin panel database error");
        self.error(StatusCode::INTERNAL_SERVER_ERROR, "errors.database")
    }

    fn not_found(&self) -> Response {
        self.error(StatusCode::NOT_FOUND, "errors.not_found")
    }
}

/// Proof that the request comes from a signed-in user the app allows in,
/// carrying the language to answer in.
struct Admin(Lang);

impl FromRequestParts<StationState> for Admin {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &StationState,
    ) -> Result<Self, Self::Rejection> {
        let lang = Lang::of(state, &parts.headers);
        let jwt = JWT::from_request_parts(parts, state)
            .await
            .map_err(|_| lang.error(StatusCode::UNAUTHORIZED, "errors.unauthorized"))?;
        if (state.station.authorize)(state.ctx.clone(), jwt.claims.pid).await {
            Ok(Self(lang))
        } else {
            Err(lang.error(StatusCode::FORBIDDEN, "errors.forbidden"))
        }
    }
}

pub(crate) fn router(state: StationState) -> Router {
    let api = Router::new()
        .route("/meta", get(meta))
        .route("/locale", get(locale))
        .route("/resources/{name}", get(list).post(create))
        .route("/resources/{name}/options/{field}", get(options))
        .route(
            "/resources/{name}/{id}",
            get(show).put(replace).patch(modify).delete(remove),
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

fn resource<'a>(
    state: &'a StationState,
    lang: &Lang,
    name: &str,
) -> Result<&'a Resource, Response> {
    state
        .station
        .resources
        .iter()
        .find(|r| r.name == name)
        .ok_or_else(|| lang.not_found())
}

/// Most choices a `belongs_to` dropdown offers.
const MAX_CHOICES: u64 = 500;

/// The `{id, label}` choices a `belongs_to` field can point to.
async fn options(
    Admin(lang): Admin,
    State(state): State<StationState>,
    Path((name, field)): Path<(String, String)>,
) -> Result<Response, Response> {
    let target = resource(&state, &lang, &name)?
        .fields
        .iter()
        .find(|f| f.key == field)
        .and_then(|f| f.target.as_ref())
        .ok_or_else(|| lang.not_found())?;
    let rows = resource(&state, &lang, &target.resource)?
        .repo
        .pick(&state.ctx.db, None, MAX_CHOICES)
        .await
        .map_err(|e| lang.database_error(&e))?;
    let choices: Vec<_> = rows
        .iter()
        .map(|row| json!({ "id": row["id"], "label": row[&target.display] }))
        .collect();
    Ok(Json(choices).into_response())
}

/// Give each row a `_labels` object naming what its foreign keys point to.
async fn add_labels(
    state: &StationState,
    lang: &Lang,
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
        let found = resource(state, lang, &target.resource)?
            .repo
            .pick(&state.ctx.db, Some(ids), MAX_CHOICES)
            .await
            .map_err(|e| lang.database_error(&e))?;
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
    lang: &Lang,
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
        let found = resource(state, lang, &target.resource)?
            .repo
            .find(&state.ctx.db, id)
            .await
            .map_err(|e| lang.database_error(&e))?;
        if found.is_none() {
            let label = lang.messages.field_label(owner, field);
            let message = lang.t("errors.missing_reference", &[("field", &label)]);
            errors.insert(field.key.clone(), message.into());
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(invalid(errors))
    }
}

/// The panel's text. Public: the sign-in page needs it.
async fn locale(State(state): State<StationState>, headers: HeaderMap) -> Response {
    let lang = Lang::of(&state, &headers);
    let offered: Vec<_> = state
        .station
        .locales
        .iter()
        .map(|code| {
            let name = state.station.translations[code].t("language.name", &[]);
            json!({ "code": code, "name": name })
        })
        .collect();
    Json(json!({
        "title": state.station.title,
        "locale": lang.code,
        "locales": offered,
        "messages": lang.messages.0,
    }))
    .into_response()
}

async fn meta(Admin(lang): Admin, State(state): State<StationState>) -> Response {
    let resources: Vec<_> = state
        .station
        .resources
        .iter()
        .map(|r| {
            let fields: Vec<_> = r.fields.iter().map(|f| lang.messages.field(r, f)).collect();
            json!({ "name": r.name, "label": lang.messages.resource_label(r), "fields": fields })
        })
        .collect();
    Json(json!({ "title": state.station.title, "resources": resources })).into_response()
}

async fn list(
    Admin(lang): Admin,
    State(state): State<StationState>,
    Path(name): Path<String>,
    Params(params): Params<HashMap<String, String>>,
) -> Result<Response, Response> {
    let resource = resource(&state, &lang, &name)?;
    let page = params
        .get("page")
        .and_then(|p| p.parse().ok())
        .unwrap_or(1)
        .clamp(1, MAX_PAGE);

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
        .map_err(|e| lang.database_error(&e))?;
    add_labels(&state, &lang, resource, &mut rows).await?;
    Ok(Json(json!({
        "rows": rows,
        "total": total,
        "page": page,
        "total_pages": total.div_ceil(PER_PAGE).max(1),
    }))
    .into_response())
}

async fn show(
    Admin(lang): Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, i64)>,
) -> Result<Response, Response> {
    let resource = resource(&state, &lang, &name)?;
    let mut row = resource
        .repo
        .find(&state.ctx.db, id)
        .await
        .map_err(|e| lang.database_error(&e))?
        .ok_or_else(|| lang.not_found())?;
    add_labels(&state, &lang, resource, std::slice::from_mut(&mut row)).await?;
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
    Admin(lang): Admin,
    State(state): State<StationState>,
    Path(name): Path<String>,
    Json(input): Json<Map<String, Value>>,
) -> Result<Response, Response> {
    let resource = resource(&state, &lang, &name)?;
    let input = resource
        .validate(&input, &lang.messages, false)
        .map_err(invalid)?;
    check_references(&state, &lang, resource, &input).await?;
    let row = resource
        .repo
        .create(&state.ctx.db, input)
        .await
        .map_err(|e| lang.database_error(&e))?;
    Ok((StatusCode::CREATED, Json(row)).into_response())
}

/// `PUT`: the body describes the whole record.
async fn replace(
    Admin(lang): Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, i64)>,
    Json(input): Json<Map<String, Value>>,
) -> Result<Response, Response> {
    update(&state, &lang, &name, id, &input, false).await
}

/// `PATCH`: only the fields in the body change.
async fn modify(
    Admin(lang): Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, i64)>,
    Json(input): Json<Map<String, Value>>,
) -> Result<Response, Response> {
    update(&state, &lang, &name, id, &input, true).await
}

async fn update(
    state: &StationState,
    lang: &Lang,
    name: &str,
    id: i64,
    input: &Map<String, Value>,
    partial: bool,
) -> Result<Response, Response> {
    let resource = resource(state, lang, name)?;
    let input = resource
        .validate(input, &lang.messages, partial)
        .map_err(invalid)?;
    check_references(state, lang, resource, &input).await?;
    // A patch with nothing to change just returns the record.
    let row = if input.is_empty() {
        resource.repo.find(&state.ctx.db, id).await
    } else {
        resource.repo.update(&state.ctx.db, id, input).await
    };
    row.map_err(|e| lang.database_error(&e))?
        .map(|row| Json(row).into_response())
        .ok_or_else(|| lang.not_found())
}

async fn remove(
    Admin(lang): Admin,
    State(state): State<StationState>,
    Path((name, id)): Path<(String, i64)>,
) -> Result<Response, Response> {
    let target = resource(&state, &lang, &name)?;

    // Refuse to leave other rows pointing at nothing.
    for other in &state.station.resources {
        for field in &other.fields {
            if field.target.as_ref().is_some_and(|t| t.resource == name) {
                let used = other
                    .repo
                    .count_where(&state.ctx.db, &field.key, id)
                    .await
                    .map_err(|e| lang.database_error(&e))?;
                if used > 0 {
                    let label = lang.messages.resource_label(other);
                    let message = lang.t(
                        "errors.in_use",
                        &[("count", &used.to_string()), ("resource", &label)],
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
        .map_err(|e| lang.database_error(&e))?;
    if deleted {
        Ok(StatusCode::NO_CONTENT.into_response())
    } else {
        Err(lang.not_found())
    }
}

async fn ui(State(state): State<StationState>, headers: HeaderMap, uri: Uri) -> Response {
    let path = uri
        .path()
        .trim_start_matches("/admin")
        .trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let Some(file) = UI.get_file(path) else {
        return Lang::of(&state, &headers).not_found();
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
