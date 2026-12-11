//! A resource's list: what it asks the database for, and the ways to narrow,
//! order, page and download it.

mod bulk;
mod custom_filter;
mod export;
mod filter;
mod paging;
mod query;
mod scope;

pub use custom_filter::CustomFilter;
pub(crate) use paging::MAX_PER_PAGE;
pub(super) use scope::Scope;
