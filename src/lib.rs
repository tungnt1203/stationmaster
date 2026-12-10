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

mod i18n;
mod repo;
mod resource;
mod station;
mod web;

pub use resource::{Choice, Field, Kind, Resource, Target};
pub use station::Station;
