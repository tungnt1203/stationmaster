//! What the panel manages. Nothing in here knows about HTTP.

mod field;
pub(crate) mod relations;
mod validation;

use std::{collections::HashMap, marker::PhantomData, str::FromStr, sync::Arc};

use sea_orm::{ActiveModelBehavior, ActiveModelTrait, EntityTrait, IntoActiveModel, TryIntoModel};
use serde::{de::DeserializeOwned, Serialize};

use crate::repo::{Query, Repo, SeaRepo};

pub use field::{Choice, Field, Kind, Target};

const PER_PAGE: u64 = 20;
/// Keeps the row offset within what the database can take.
const MAX_PAGE: u64 = 1_000_000_000;

/// A database table managed by the station. It must have an integer `id` column.
#[derive(Clone)]
pub struct Resource {
    pub(crate) name: String,
    pub(crate) label: String,
    pub(crate) fields: Vec<Field>,
    pub(crate) repo: Arc<dyn Repo>,
}

impl Resource {
    /// `name` appears in URLs, `label` in the interface.
    ///
    /// ```ignore
    /// Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
    ///     .field(Field::text("name", "Name").required().searchable())
    /// ```
    pub fn new<E, A>(name: &str, label: &str) -> Self
    where
        E: EntityTrait,
        E::Column: FromStr,
        E::Model: Serialize + DeserializeOwned + IntoActiveModel<A> + Send + Sync,
        A: ActiveModelTrait<Entity = E>
            + ActiveModelBehavior
            + TryIntoModel<E::Model>
            + Send
            + 'static,
    {
        Self {
            name: name.to_string(),
            label: label.to_string(),
            fields: Vec::new(),
            repo: Arc::new(SeaRepo::<E, A>(PhantomData)),
        }
    }

    #[must_use]
    pub fn field(mut self, field: Field) -> Self {
        self.fields.push(field);
        self
    }

    /// Turn the list page's `page`, `q`, `sort` and `dir` parameters into a
    /// query, using only the columns declared searchable or sortable.
    pub(crate) fn query(&self, params: &HashMap<String, String>) -> Query {
        let page = params
            .get("page")
            .and_then(|p| p.parse().ok())
            .unwrap_or(1)
            .clamp(1, MAX_PAGE);

        let searchable: Vec<String> = self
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

        // Newest first unless asked otherwise.
        let sort = params
            .get("sort")
            .filter(|s| self.fields.iter().any(|f| f.sortable && f.key == **s))
            .map_or_else(
                || ("id".to_string(), true),
                |s| (s.clone(), params.get("dir").is_some_and(|d| d == "desc")),
            );

        Query {
            page,
            per_page: PER_PAGE,
            search,
            sort,
        }
    }
}
