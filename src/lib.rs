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
//!                 .field(Field::text("name").searchable())
//!                 .field(Field::number("price").sortable()),
//!         )
//!         .authorize(|ctx, user_pid| async move { is_admin(&ctx, &user_pid).await });
//!     station.mount(router, ctx)
//! }
//! ```
//!
//! Sign-in uses the app's `POST /api/auth/login`. Until [`Station::authorize`]
//! is set, nobody is let in.

mod card;
mod history;
mod i18n;
mod id;
mod page;
mod repo;
mod resource;
mod station;
mod web;
mod write;

pub use card::Card;
pub use id::Id;
pub use page::{Page, PageRequest};
pub use resource::{
    Action, ActionContext, Choice, CustomAction, CustomFilter, Deletion, Field, Kind, Resource,
    Rows, Saved, Saving, Target,
};
pub use station::Station;
