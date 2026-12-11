//! What each user may do: with a resource, with its rows and records, with
//! its fields.

mod fields;
mod permission;
mod record;
mod rows;

pub(super) use fields::Gate;
pub use permission::Action;
pub(super) use permission::Rule;
pub(super) use record::RecordRule;
pub(super) use rows::RowRule;
pub use rows::Rows;
