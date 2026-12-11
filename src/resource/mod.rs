//! What the panel manages. Nothing in here knows about HTTP.

mod changes;
mod computed;
mod custom_action;
mod custom_filter;
mod export;
mod field;
mod field_rules;
mod filter;
mod hooks;
mod listing;
mod many;
mod password;
mod permission;
pub(crate) mod picture;
pub(crate) mod relations;
pub(crate) mod rich_text;
mod rows;
mod rules;
mod scope;
mod section;
mod upload;
mod validation;

use std::{collections::HashMap, marker::PhantomData, str::FromStr, sync::Arc};

use sea_orm::{ActiveModelBehavior, ActiveModelTrait, EntityTrait, IntoActiveModel, TryIntoModel};
use serde::{de::DeserializeOwned, Serialize};

use crate::{
    repo::{Query, Repo, SeaRepo},
    Id,
};

pub use custom_action::{ActionContext, CustomAction};
pub use custom_filter::CustomFilter;
pub use field::{Choice, Field, Kind, Target};
pub(crate) use hooks::Refused;
pub use hooks::{Deletion, Saved, Saving};
pub(crate) use listing::MAX_PER_PAGE;
pub(crate) use many::Link;
pub use permission::Action;
pub(crate) use relations::HasMany;
pub use rows::Rows;
pub(crate) use upload::safe_name;
pub(crate) use validation::{validate_input, Write};

/// Keeps the row offset within what the database can take.
const MAX_PAGE: u64 = 1_000_000_000;

/// One admin page over a database table, which must have an `id` column: an
/// integer or a UUID. Several resources may share a table.
#[derive(Clone)]
pub struct Resource {
    pub(crate) name: String,
    pub(crate) label: String,
    /// The column that names a record.
    pub(crate) title: Option<String>,
    /// The menu heading it sits under.
    pub(crate) group: Option<String>,
    pub(crate) icon: Option<String>,
    pub(crate) fields: Vec<Field>,
    pub(crate) sections: Vec<section::Section>,
    pub(crate) has_many: Vec<HasMany>,
    pub(crate) actions: Vec<CustomAction>,
    pub(crate) scopes: Vec<scope::Scope>,
    /// Filters the app wrote, besides the filterable fields.
    pub(crate) filters: Vec<CustomFilter>,
    /// Whether its list can be downloaded.
    pub(crate) exportable: bool,
    /// Set by [`Resource::default_sort`]: a column, and whether it descends.
    pub(crate) sort: Option<(String, bool)>,
    per_page: Option<u64>,
    /// `None` allows everything.
    rule: Option<permission::Rule>,
    /// Set by [`Resource::rows`]; `None` means every row.
    row_rule: Option<rows::RowRule>,
    before_save: Option<hooks::BeforeSave>,
    after_save: Option<hooks::AfterSave>,
    before_delete: Option<hooks::DeleteHook>,
    after_delete: Option<hooks::DeleteHook>,
    pub(crate) repo: Arc<dyn Repo>,
}

impl Resource {
    /// `name` appears in URLs, `label` in the interface.
    ///
    /// ```ignore
    /// Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
    ///     .field(Field::text("name").searchable())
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
            title: None,
            group: None,
            icon: None,
            fields: Vec::new(),
            sections: Vec::new(),
            has_many: Vec::new(),
            actions: Vec::new(),
            scopes: Vec::new(),
            filters: Vec::new(),
            exportable: false,
            sort: None,
            per_page: None,
            rule: None,
            row_rule: None,
            before_save: None,
            after_save: None,
            before_delete: None,
            after_delete: None,
            repo: Arc::new(SeaRepo::<E, A>(PhantomData)),
        }
    }

    /// Call each record by this column on its pages, instead of `#12`.
    ///
    /// ```ignore
    /// .title("name")
    /// ```
    #[must_use]
    pub fn title(mut self, column: &str) -> Self {
        self.title = Some(column.to_string());
        self
    }

    /// Put it under a heading in the menu, with others of the same group.
    #[must_use]
    pub fn group(mut self, group: &str) -> Self {
        self.group = Some(group.to_string());
        self
    }

    /// An emoji shown before its name in the menu.
    ///
    /// ```ignore
    /// .icon("📦")
    /// ```
    #[must_use]
    pub fn icon(mut self, icon: &str) -> Self {
        self.icon = Some(icon.to_string());
        self
    }

    /// Add a field. It's required if its column is `NOT NULL`, unless it's
    /// a checkbox, read-only, or marked [`Field::optional`].
    #[must_use]
    pub fn field(mut self, mut field: Field) -> Self {
        let not_null = self.repo.nullable(&field.key) == Some(false);
        if not_null && !field.optional && !field.readonly && field.kind != Kind::Boolean {
            field.required = true;
        }
        self.fields.push(field);
        self
    }

    /// On a record's page, list the rows of `resource` that point at it
    /// through `key`. That resource must declare `key` as a `belongs_to`
    /// field.
    ///
    /// ```ignore
    /// // in the `categories` resource
    /// .has_many("products", "category_id")
    /// ```
    #[must_use]
    pub fn has_many(mut self, resource: &str, key: &str) -> Self {
        self.has_many.push(HasMany {
            resource: resource.to_string(),
            key: key.to_string(),
        });
        self
    }

    /// Whether `id` is the kind this table's ids are.
    pub(crate) fn takes(&self, id: Id) -> bool {
        id.is_uuid() == self.repo.is_uuid("id")
    }

    /// An id of this resource, as written in an address.
    pub(crate) fn id(&self, text: &str) -> Option<Id> {
        text.parse().ok().filter(|id| self.takes(*id))
    }

    /// Turn the list page's `page`, `per_page`, `q`, `sort` and `dir`
    /// parameters into a query, using only the columns declared searchable or
    /// sortable.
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

        let sort = params
            .get("sort")
            .filter(|s| self.fields.iter().any(|f| f.sortable && f.key == **s))
            .map_or_else(
                || self.starting_sort(),
                |s| (s.clone(), params.get("dir").is_some_and(|d| d == "desc")),
            );
        let per_page = params
            .get("per_page")
            .and_then(|n| n.parse().ok())
            .filter(|n| self.page_sizes().contains(n))
            .unwrap_or_else(|| self.page_size());

        Query {
            page,
            per_page,
            search,
            sort,
            filters: Vec::new(),
            scope: None,
            // Whoever runs the query says what the user may reach.
            rows: Rows::None,
        }
    }
}
