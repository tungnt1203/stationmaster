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
mod i18n;
mod repo;
mod resource;

use std::{collections::HashMap, future::Future, path::Path, pin::Pin, sync::Arc};

use loco_rs::{app::AppContext, Error, Result};

pub use field::{Choice, Field, Kind, Target};
pub use resource::Resource;

type Authorize =
    Box<dyn Fn(AppContext, String) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

pub struct Station {
    title: String,
    /// Offered languages; the first is the default.
    locales: Vec<String>,
    translations: HashMap<String, Arc<i18n::Messages>>,
    resources: Vec<Resource>,
    authorize: Authorize,
}

impl Station {
    pub fn new(title: &str) -> Self {
        Self {
            title: title.to_string(),
            locales: vec!["en".to_string()],
            translations: HashMap::new(),
            resources: Vec::new(),
            authorize: Box::new(|_, _| Box::pin(async { false })),
        }
    }

    /// Show the panel in one language: `en` (default) or `vi`.
    #[must_use]
    pub fn locale(self, locale: &str) -> Self {
        self.locales(&[locale])
    }

    /// Offer several languages; the first is the default.
    ///
    /// Each request uses the language chosen with the switcher or `?locale=`,
    /// else the browser's `Accept-Language`, else the default.
    ///
    /// `config/locales/{locale}.yml` in your app overrides messages, adds a
    /// language, and translates resource and field labels.
    ///
    /// An empty list keeps the current setting.
    #[must_use]
    pub fn locales(mut self, locales: &[&str]) -> Self {
        if !locales.is_empty() {
            self.locales = locales.iter().map(ToString::to_string).collect();
        }
        self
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
    pub fn mount(mut self, router: axum::Router, ctx: &AppContext) -> Result<axum::Router> {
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
        for locale in &self.locales {
            let messages = i18n::Messages::load(locale, Path::new("config/locales"))?;
            self.translations.insert(locale.clone(), Arc::new(messages));
        }
        let state = http::StationState {
            ctx: ctx.clone(),
            station: Arc::new(self),
        };
        Ok(router.merge(http::router(state)))
    }
}
