//! The panel through its HTTP API, against an in-memory SQLite database.
//!
//! One module per feature; what they share is in `support`.

mod support;

mod access;
mod actions;
mod bulk;
mod conflicts;
mod export;
mod field_rules;
mod fields;
mod files;
mod filters;
mod history;
mod hooks;
mod interface;
mod lists;
mod pages;
mod record_rules;
mod records;
mod relations;
mod rich_text;
mod rows;
mod search;
mod trash;
mod validations;
