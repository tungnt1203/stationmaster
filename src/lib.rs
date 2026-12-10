//! A declarative admin panel for Loco, in the spirit of Rails' Avo.
//!
//! Describe your tables, mount the panel, and open `/admin`:
//!
//! ```ignore
//! // in `impl Hooks for App`
//! async fn after_routes(router: axum::Router, ctx: &AppContext) -> Result<axum::Router> {
//!     let station = Station::new("My App")
//!         .resource(
//!             Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
//!                 .field(Field::text("name", "Name").required().searchable())
//!                 .field(Field::number("price", "Price").sortable()),
//!         )
//!         .authorize(|ctx, user_pid| async move { is_admin(&ctx, &user_pid).await });
//!     station.mount(router, ctx)
//! }
//! ```
//!
//! Sign-in uses the app's `POST /api/auth/login`. Until [`Station::authorize`]
//! is set, nobody is let in.

mod field;
mod http;
mod repo;
mod resource;

use std::{future::Future, pin::Pin, sync::Arc};

use loco_rs::{app::AppContext, Error, Result};

pub use field::{Choice, Field, Kind, Target};
pub use resource::Resource;

type Authorize =
    Box<dyn Fn(AppContext, String) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

pub struct Station {
    title: String,
    resources: Vec<Resource>,
    authorize: Authorize,
}

impl Station {
    pub fn new(title: &str) -> Self {
        Self {
            title: title.to_string(),
            resources: Vec::new(),
            authorize: Box::new(|_, _| Box::pin(async { false })),
        }
    }

    #[must_use]
    pub fn resource(mut self, resource: Resource) -> Self {
        self.resources.push(resource);
        self
    }

    /// Decide who may use the panel, given the signed-in user's `pid`.
    #[must_use]
    pub fn authorize<F, Fut>(mut self, check: F) -> Self
    where
        F: Fn(AppContext, String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = bool> + Send + 'static,
    {
        self.authorize = Box::new(move |ctx, pid| Box::pin(check(ctx, pid)));
        self
    }

    /// Add the panel's routes under `/admin`.
    ///
    /// Fails if a field names a column its table doesn't have, or a
    /// `belongs_to` field names a resource that isn't registered.
    pub fn mount(self, router: axum::Router, ctx: &AppContext) -> Result<axum::Router> {
        for resource in &self.resources {
            let columns = std::iter::once("id").chain(resource.fields.iter().map(|f| &*f.key));
            for column in columns {
                if resource.repo.nullable(column).is_none() {
                    return Err(Error::Message(format!(
                        "admin resource `{}`: no column `{column}`",
                        resource.name
                    )));
                }
            }
            for target in resource.fields.iter().filter_map(|f| f.target.as_ref()) {
                let found = self.resources.iter().any(|r| {
                    r.name == target.resource && r.repo.nullable(&target.display).is_some()
                });
                if !found {
                    return Err(Error::Message(format!(
                        "admin resource `{}`: no resource `{}` with column `{}`",
                        resource.name, target.resource, target.display
                    )));
                }
            }
        }
        let state = http::StationState {
            ctx: ctx.clone(),
            station: Arc::new(self),
        };
        Ok(router.merge(http::router(state)))
    }
}
