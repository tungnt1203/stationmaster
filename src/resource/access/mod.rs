//! What each user may do: with a resource, with its rows, with its fields.

mod fields;
mod permission;
mod rows;

pub(super) use fields::Gate;
pub use permission::Action;
pub(super) use permission::Rule;
pub(super) use rows::RowRule;
pub use rows::Rows;
