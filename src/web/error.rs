use std::sync::Arc;

use axum::{
    extract::{Request, State},
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use sea_orm::DbErr;
use serde_json::{json, Map, Value};

use super::{locale::Lang, StationState};
use crate::{write::Failure, Resource};

/// Every way a request can fail. Handlers return it with `?`; [`translate`]
/// words it in the request's language.
pub(super) enum Error {
    Unauthorized,
    Forbidden,
    /// In the panel, but not allowed to do this to this resource.
    NotAllowed,
    /// Allowed in general, but not for this record.
    RecordNotAllowed,
    NotFound,
    /// Messages by field, already translated.
    Invalid(Map<String, Value>),
    /// Can't delete: `count` rows of `by` point at the record.
    InUse {
        by: Box<Resource>,
        count: u64,
    },
    /// Same, but the user may not know what points at it.
    InUseHidden,
    /// An action was asked to run on no records, or too many.
    BadSelection,
    /// An export would hold more than this many rows.
    TooManyRows(u64),
    /// A custom action or a `before_` hook returned this error.
    ActionFailed(String),
    /// Saving would put the record outside the rows the user may reach.
    OutsideRows,
    /// The database already has such a record.
    Duplicate,
    /// The record was changed after the user last saw it.
    Stale,
    /// What was uploaded as a picture isn't one the panel takes.
    NotAPicture,
    /// The app's own code couldn't load a page.
    PageFailed,
    /// The app's storage refused.
    Storage(String),
    Database(DbErr),
}

impl From<Failure> for Error {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::NotAllowed => Self::NotAllowed,
            Failure::NotFound => Self::NotFound,
            Failure::RecordNotAllowed => Self::RecordNotAllowed,
            Failure::Invalid(errors) => Self::Invalid(errors),
            Failure::OutsideRows => Self::OutsideRows,
            Failure::Duplicate => Self::Duplicate,
            Failure::Stale => Self::Stale,
            Failure::Rejected(message) => Self::ActionFailed(message),
            Failure::InUse { by, count } => Self::InUse { by, count },
            Failure::InUseHidden => Self::InUseHidden,
            Failure::Database(error) => Self::Database(error),
        }
    }
}

impl From<DbErr> for Error {
    fn from(err: DbErr) -> Self {
        Self::Database(err)
    }
}

impl Error {
    fn status(&self) -> StatusCode {
        match self {
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::Forbidden | Self::NotAllowed | Self::RecordNotAllowed => StatusCode::FORBIDDEN,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Invalid(_)
            | Self::BadSelection
            | Self::TooManyRows(_)
            | Self::ActionFailed(_)
            | Self::NotAPicture
            | Self::OutsideRows
            | Self::Duplicate => StatusCode::UNPROCESSABLE_ENTITY,
            Self::InUse { .. } | Self::InUseHidden | Self::Stale => StatusCode::CONFLICT,
            Self::Database(_) | Self::Storage(_) | Self::PageFailed => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        }
    }

    /// The message, for one failure among several in a response that
    /// otherwise succeeds.
    pub(super) fn reason(&self, lang: &Lang) -> String {
        self.log();
        let body = self.body(lang);
        body["message"].as_str().unwrap_or_default().to_string()
    }

    /// What the app's developer needs to know, that the user isn't told.
    fn log(&self) {
        if let Self::Storage(err) = self {
            tracing::error!(target: "loco_rs::stationmaster", error = %err, "admin panel storage error");
        }
        if let Self::Database(err) = self {
            // Logged under `loco_rs` because Loco's default filter hides other
            // crates.
            tracing::error!(target: "loco_rs::stationmaster", error = %err, "admin panel database error");
        }
    }

    fn body(&self, lang: &Lang) -> Value {
        let text = |key| lang.messages.t(key, &[]);
        let message = match self {
            Self::Unauthorized => text("errors.unauthorized"),
            Self::Forbidden => text("errors.forbidden"),
            Self::NotAllowed => text("errors.not_allowed"),
            Self::RecordNotAllowed => text("errors.record_not_allowed"),
            Self::NotFound => text("errors.not_found"),
            Self::InUseHidden => text("errors.in_use_hidden"),
            Self::BadSelection => text("errors.bad_selection"),
            Self::TooManyRows(max) => lang
                .messages
                .t("errors.too_many_rows", &[("max", &max.to_string())]),
            Self::ActionFailed(message) => message.clone(),
            Self::Database(_) => text("errors.database"),
            Self::Storage(_) => text("errors.storage"),
            Self::PageFailed => text("errors.page_failed"),
            Self::NotAPicture => text("errors.not_a_picture"),
            Self::OutsideRows => text("errors.outside_rows"),
            Self::Duplicate => text("errors.duplicate"),
            Self::Stale => text("errors.stale"),
            Self::InUse { by, count } => lang.messages.t(
                "errors.in_use",
                &[
                    ("count", &count.to_string()),
                    ("resource", &lang.messages.resource_label(by)),
                ],
            ),
            Self::Invalid(errors) => {
                let all: Vec<_> = errors.values().filter_map(Value::as_str).collect();
                return json!({ "message": all.join(", "), "errors": errors });
            }
        };
        json!({ "message": message })
    }
}

/// An empty response carrying the error, for [`translate`] to fill in.
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let mut response = self.status().into_response();
        response.extensions_mut().insert(Arc::new(self));
        response
    }
}

/// Middleware: write the body of failed requests.
pub(super) async fn translate(
    State(state): State<StationState>,
    request: Request,
    next: Next,
) -> Response {
    let lang = Lang::of(&state, request.headers());
    let mut response = next.run(request).await;
    let Some(error) = response.extensions_mut().remove::<Arc<Error>>() else {
        return response;
    };
    error.log();
    (error.status(), Json(error.body(&lang))).into_response()
}
