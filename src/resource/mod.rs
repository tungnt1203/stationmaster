//! What the panel manages. Nothing in here knows about HTTP.

mod access;
mod changes;
mod custom_action;
mod field;
mod hooks;
mod list;
mod lock;
pub(crate) mod relations;
mod section;
mod trash;

use std::{marker::PhantomData, str::FromStr, sync::Arc};

use sea_orm::{ActiveModelBehavior, ActiveModelTrait, EntityTrait, IntoActiveModel, TryIntoModel};
use serde::{de::DeserializeOwned, Serialize};

use crate::{
    repo::{Repo, SeaRepo},
    Id,
};

pub use access::{Action, Rows};
pub use custom_action::{ActionContext, CustomAction};
pub(crate) use field::{picture, rich_text, safe_name, validate_input, Write};
pub use field::{Choice, Field, Kind, Target};
pub(crate) use hooks::Refused;
pub use hooks::{Deletion, Saved, Saving};
pub use list::CustomFilter;
pub(crate) use list::MAX_PER_PAGE;
pub(crate) use relations::{HasMany, Link};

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
    pub(crate) scopes: Vec<list::Scope>,
    /// Filters the app wrote, besides the filterable fields.
    pub(crate) filters: Vec<CustomFilter>,
    /// Set by [`Resource::bulk_editable`].
    bulk: Vec<String>,
    /// Whether the search over every resource looks here.
    pub(crate) global_search: bool,
    /// Whether its list can be downloaded.
    pub(crate) exportable: bool,
    /// Set by [`Resource::default_sort`]: a column, and whether it descends.
    pub(crate) sort: Option<(String, bool)>,
    per_page: Option<u64>,
    /// Set by [`Resource::lock_version`]: the column that tells versions apart.
    pub(crate) lock: Option<String>,
    /// Set by [`Resource::soft_delete`]: the column that marks deleted records.
    pub(crate) trash: Option<String>,
    /// `None` allows everything.
    rule: Option<access::Rule>,
    /// Set by [`Resource::authorize_record`].
    record_rule: Option<access::RecordRule>,
    /// Set by [`Resource::rows`]; `None` means every row.
    row_rule: Option<access::RowRule>,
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
            bulk: Vec::new(),
            global_search: true,
            exportable: false,
            sort: None,
            per_page: None,
            lock: None,
            trash: None,
            rule: None,
            record_rule: None,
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

    /// Leave it out of the search over every resource. Its own list keeps its
    /// search box.
    #[must_use]
    pub fn hide_from_global_search(mut self) -> Self {
        self.global_search = false;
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
}
