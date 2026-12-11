use std::{
    collections::{HashMap, HashSet},
    future::Future,
    marker::PhantomData,
    path::Path,
    pin::Pin,
    str::FromStr,
    sync::Arc,
    time::{Duration, SystemTime},
};

use crate::resource::MAX_PER_PAGE;
use loco_rs::{app::AppContext, Error, Result};
use sea_orm::{ActiveModelBehavior, ActiveModelTrait, EntityTrait, IntoActiveModel, TryIntoModel};
use serde::{de::DeserializeOwned, Serialize};

use crate::{
    history, i18n,
    repo::{Repo, SeaRepo},
    resource::relations,
    web, Card, Kind, Page, Resource,
};

type Authorize =
    Box<dyn Fn(AppContext, String) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

pub struct Station {
    pub(crate) title: String,
    /// Offered languages; the first is the default.
    pub(crate) locales: Vec<String>,
    pub(crate) translations: HashMap<String, Arc<i18n::Messages>>,
    pub(crate) resources: Vec<Resource>,
    pub(crate) cards: Vec<Card>,
    pub(crate) pages: Vec<Page>,
    /// The app's own JavaScript.
    pub(crate) scripts: Vec<String>,
    /// The table of who changed what.
    pub(crate) history: Option<Arc<dyn Repo>>,
    pub(crate) user_name: Option<history::UserName>,
    pub(crate) authorize: Authorize,
}

impl Station {
    pub fn new(title: &str) -> Self {
        Self {
            title: title.to_string(),
            locales: vec!["en".to_string()],
            translations: HashMap::new(),
            resources: Vec::new(),
            cards: Vec::new(),
            pages: Vec::new(),
            scripts: Vec::new(),
            history: None,
            user_name: None,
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

    /// Add a card to the dashboard, which becomes the panel's front page.
    #[must_use]
    pub fn card(mut self, card: Card) -> Self {
        self.cards.push(card);
        self
    }

    /// Add a page of your own to the menu.
    #[must_use]
    pub fn page(mut self, page: Page) -> Self {
        self.pages.push(page);
        self
    }

    /// Run your own JavaScript in the panel, before it draws anything. Use it
    /// to register your [`Page`]s and what
    /// [`Field::component`](crate::Field::component) names.
    /// It's served to anyone, so keep secrets out of it.
    ///
    /// ```ignore
    /// .script(include_str!("admin.js"))
    /// ```
    #[must_use]
    pub fn script(mut self, javascript: &str) -> Self {
        self.scripts.push(javascript.to_string());
        self
    }

    /// Keep a history of what's done through the panel, and show it on each
    /// record's page. The entity's table needs `id`, `subject_table`,
    /// `subject_id`, `action`, `user_pid`, `changes` (nullable JSON) and
    /// `created_at`; `cargo stationmaster history` creates it.
    ///
    /// ```ignore
    /// .history::<admin_changes::Entity, admin_changes::ActiveModel>()
    /// ```
    #[must_use]
    pub fn history<E, A>(mut self) -> Self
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
        self.history = Some(Arc::new(SeaRepo::<E, A>(PhantomData)));
        self
    }

    /// What the history calls a user, given their `pid`. Without it, or when
    /// it returns `None`, the `pid` itself is shown.
    #[must_use]
    pub fn user_name<F, Fut>(mut self, name: F) -> Self
    where
        F: Fn(AppContext, String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Option<String>> + Send + 'static,
    {
        self.user_name = Some(Box::new(move |ctx, pid| Box::pin(name(ctx, pid))));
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

    /// Delete uploaded files that no record holds, such as those picked in a
    /// form that was never saved, and pictures no formatted text shows any
    /// more. Only files older than `older_than` go, so one waiting in an open
    /// form is safe. Returns how many were deleted.
    ///
    /// Run it from a task or a scheduled job. Storage must not be shared with
    /// another database, whose records this one can't see.
    ///
    /// ```ignore
    /// let day = Duration::from_secs(24 * 60 * 60);
    /// station().delete_unused_uploads(&ctx, day).await?;
    /// ```
    pub async fn delete_unused_uploads(
        &self,
        ctx: &AppContext,
        older_than: Duration,
    ) -> Result<usize> {
        let Some(cutoff) = SystemTime::now().checked_sub(older_than) else {
            return Ok(0);
        };
        let mut swept = HashSet::new();
        let mut deleted = 0;
        for resource in &self.resources {
            for field in resource.fields.iter().filter(|f| f.kind == Kind::File) {
                // Resources on one table share the folder.
                if swept.insert((resource.repo.table(), &field.key)) {
                    deleted += resource
                        .sweep_uploads(ctx, &field.key, cutoff)
                        .await
                        .map_err(Error::Message)?;
                }
            }
        }
        // Pictures in formatted text may be mentioned by any column that
        // takes them.
        let pictures: Vec<(&Resource, &str)> = self
            .resources
            .iter()
            .flat_map(|r| {
                let fields = r.fields.iter().filter(|f| f.pictures);
                fields.map(move |f| (r, f.key.as_str()))
            })
            .collect();
        let mut swept = HashSet::new();
        for &(resource, field) in &pictures {
            if swept.insert((resource.repo.table(), field)) {
                deleted += resource
                    .sweep_pictures(ctx, field, &pictures, cutoff)
                    .await
                    .map_err(Error::Message)?;
            }
        }
        Ok(deleted)
    }

    /// Add the panel's routes under `/admin`.
    ///
    /// Fails if two resources share a name, a field names a column its table
    /// doesn't have, a field is `filterable` but its kind can't be, a computed
    /// field is sortable or searchable, a password is sortable or searchable,
    /// a JSON field is searchable, a `belongs_to` field names a resource that
    /// isn't registered, a `has_many` has no matching `belongs_to`, two
    /// actions, scopes, panels, tabs or cards share a key, a custom filter's key
    /// is also a field's or holds a `.`, a many-to-many names a column its
    /// join table doesn't have, an action asks for a relation, file or
    /// computed field, anything but a resource's `rich_text` takes pictures,
    /// the history table lacks a column, a field names a component or a page is
    /// added but there's no script, two pages share a key or one has a key that
    /// isn't letters, digits, `-` and `_`, or the title isn't a column that may
    /// be shown.
    pub fn mount(mut self, router: axum::Router, ctx: &AppContext) -> Result<axum::Router> {
        self.check_declarations()?;
        for locale in &self.locales {
            let messages = i18n::Messages::load(locale, Path::new("config/locales"))?;
            self.translations.insert(locale.clone(), Arc::new(messages));
        }
        Ok(router.merge(web::router(ctx.clone(), self)))
    }

    /// Catch typos at boot rather than on first use.
    fn check_declarations(&self) -> Result<()> {
        let mut cards = HashSet::new();
        if let Some(card) = self.cards.iter().find(|c| !cards.insert(&c.key)) {
            return Err(Error::Message(format!(
                "admin card `{}` is added twice",
                card.key
            )));
        }
        let mut pages = HashSet::new();
        for page in &self.pages {
            let plain = !page.key.is_empty()
                && page
                    .key
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            let wrong = if !plain {
                "needs a key of letters, digits, `-` and `_`"
            } else if !pages.insert(&page.key) {
                "is added twice"
            } else if self.scripts.is_empty() {
                "has nothing to draw it: add a script with `Station::script`"
            } else {
                continue;
            };
            return Err(Error::Message(format!("admin page `{}` {wrong}", page.key)));
        }
        if let Some(history) = &self.history {
            if let Some(column) = std::iter::once("id")
                .chain(history::COLUMNS)
                .find(|c| history.nullable(c).is_none())
            {
                return Err(Error::Message(format!(
                    "admin history: no column `{column}`"
                )));
            }
        }
        if let Some(history) = &self.history {
            let uuid = self.resources.iter().find(|r| r.repo.is_uuid("id"));
            if let Some(resource) = uuid.filter(|_| !history.is_text("subject_id")) {
                return Err(Error::Message(format!(
                    "admin history: `subject_id` must be a string column to hold the UUIDs of \
                     `{}`",
                    resource.name
                )));
            }
        }
        let mut names = HashSet::new();
        for resource in &self.resources {
            if !names.insert(&resource.name) {
                return Err(Error::Message(format!(
                    "admin resource `{}` is registered twice",
                    resource.name
                )));
            }
            let wrong = resource.bad_lock().or_else(|| resource.bad_trash());
            if let Some(wrong) = wrong.or_else(|| resource.bad_bulk()) {
                return Err(Error::Message(format!(
                    "admin resource `{}`: {wrong}",
                    resource.name
                )));
            }
            let stored = resource.fields.iter().filter(|f| f.stored());
            let columns = std::iter::once("id").chain(stored.map(|f| &*f.key));
            for column in columns {
                if resource.repo.nullable(column).is_none() {
                    return Err(Error::Message(format!(
                        "admin resource `{}`: no column `{column}`",
                        resource.name
                    )));
                }
            }
            let (sort, _) = resource.starting_sort();
            if resource.repo.nullable(&sort).is_none() {
                return Err(Error::Message(format!(
                    "admin resource `{}`: can't sort by `{sort}`, there's no such column",
                    resource.name
                )));
            }
            if !(1..=MAX_PER_PAGE).contains(&resource.page_size()) {
                return Err(Error::Message(format!(
                    "admin resource `{}`: a page holds from 1 to {MAX_PER_PAGE} rows",
                    resource.name
                )));
            }
            if let Some(field) = resource
                .fields
                .iter()
                .find(|f| f.kind == Kind::Computed && (f.sortable || f.searchable))
            {
                return Err(Error::Message(format!(
                    "admin resource `{}`: computed field `{}` can't be sortable or searchable, \
                     the database doesn't have it",
                    resource.name, field.key
                )));
            }
            let asked = resource.actions.iter().flat_map(|a| &a.fields);
            if let Some((field, wrong)) = resource
                .fields
                .iter()
                .chain(asked.clone())
                .find_map(|f| Some((f, f.bad_constraint()?)))
            {
                return Err(Error::Message(format!(
                    "admin resource `{}`: field `{}`: {wrong}",
                    resource.name, field.key
                )));
            }
            for field in &resource.fields {
                let within = field.constraints.unique.as_ref();
                if let Some(column) = within.and_then(|u| u.within.as_ref()) {
                    if resource.repo.nullable(column).is_none() {
                        return Err(Error::Message(format!(
                            "admin resource `{}`: field `{}` is unique within `{column}`, \
                             which isn't a column",
                            resource.name, field.key
                        )));
                    }
                }
            }
            if let Some(field) = asked.clone().find(|f| f.constraints.unique.is_some()) {
                return Err(Error::Message(format!(
                    "admin resource `{}`: field `{}` of an action can't be unique, there's \
                     no column behind it",
                    resource.name, field.key
                )));
            }
            if let Some(field) = resource
                .fields
                .iter()
                .find(|f| f.pictures && f.kind != Kind::RichText)
                .or_else(|| asked.clone().find(|f| f.pictures))
            {
                return Err(Error::Message(format!(
                    "admin resource `{}`: field `{}` can't take pictures, only a `rich_text` \
                     field of a resource can",
                    resource.name, field.key
                )));
            }
            for action in &resource.actions {
                if let Some(field) = action
                    .fields
                    .iter()
                    .find(|f| f.target.is_some() || matches!(f.kind, Kind::Computed | Kind::File))
                {
                    return Err(Error::Message(format!(
                        "admin resource `{}`: action `{}` can't ask for field `{}`, \
                         its kind has no input there",
                        resource.name, action.key, field.key
                    )));
                }
            }
            if let Some(title) = &resource.title {
                let secret = resource
                    .fields
                    .iter()
                    .any(|f| &f.key == title && f.kind == Kind::Password);
                if secret || resource.repo.nullable(title).is_none() {
                    return Err(Error::Message(format!(
                        "admin resource `{}`: `{title}` can't be the title",
                        resource.name
                    )));
                }
            }
            if let Some(field) = resource.fields.iter().find(|f| {
                f.link.as_ref().is_some_and(|l| !l.0.has_columns())
                    || (f.kind == Kind::ManyToMany && (f.sortable || f.searchable))
            }) {
                return Err(Error::Message(format!(
                    "admin resource `{}`: many-to-many `{}` names a column its join table \
                     doesn't have, or is sortable or searchable",
                    resource.name, field.key
                )));
            }
            // Searching or sorting a password would give away its hash.
            if let Some(field) = resource.fields.iter().find(|f| {
                (f.kind == Kind::Password && (f.sortable || f.searchable))
                    || (f.kind == Kind::Json && f.searchable)
            }) {
                return Err(Error::Message(format!(
                    "admin resource `{}`: field `{}` can't be searched or sorted that way",
                    resource.name, field.key
                )));
            }
            let actions = resource.actions.iter().flat_map(|a| &a.fields);
            if let Some(field) = resource
                .fields
                .iter()
                .chain(actions)
                .find(|f| f.component.is_some() && self.scripts.is_empty())
            {
                return Err(Error::Message(format!(
                    "admin resource `{}`: field `{}` names a component, but no script is \
                     added with `Station::script`",
                    resource.name, field.key
                )));
            }
            let mut sections = HashSet::new();
            if let Some(section) = resource
                .sections
                .iter()
                .find(|s| !sections.insert(&s.label))
            {
                return Err(Error::Message(format!(
                    "admin resource `{}`: panel or tab `{}` is added twice",
                    resource.name, section.label
                )));
            }
            // A filter's key is its query parameter, so it can't be taken by a
            // column, nor hold the `.` that marks the ends of a range.
            let mut filters = HashSet::new();
            if let Some(filter) = resource.filters.iter().find(|filter| {
                !filters.insert(&filter.key)
                    || filter.key.contains('.')
                    || resource.fields.iter().any(|f| f.key == filter.key)
            }) {
                return Err(Error::Message(format!(
                    "admin resource `{}`: filter `{}` needs a key of its own, without `.`",
                    resource.name, filter.key
                )));
            }
            let mut scopes = HashSet::new();
            if let Some(scope) = resource.scopes.iter().find(|s| !scopes.insert(&s.key)) {
                return Err(Error::Message(format!(
                    "admin resource `{}`: scope `{}` is added twice",
                    resource.name, scope.key
                )));
            }
            let mut actions = HashSet::new();
            if let Some(action) = resource.actions.iter().find(|a| !actions.insert(&a.key)) {
                return Err(Error::Message(format!(
                    "admin resource `{}`: action `{}` is added twice",
                    resource.name, action.key
                )));
            }
            if let Some(field) = resource
                .fields
                .iter()
                .find(|f| f.filterable && !f.can_filter())
            {
                return Err(Error::Message(format!(
                    "admin resource `{}`: field `{}` can't be filterable, only `select`, \
                     `boolean`, `belongs_to`, `number`, `date` and `datetime` fields can",
                    resource.name, field.key
                )));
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
            for many in &resource.has_many {
                let matched = relations::find(&self.resources, &many.resource).is_some_and(|r| {
                    r.fields.iter().any(|f| {
                        f.key == many.key
                            && f.kind == Kind::BelongsTo
                            && relations::points_at(&self.resources, f, resource)
                    })
                });
                if !matched {
                    return Err(Error::Message(format!(
                        "admin resource `{}`: `has_many` needs resource `{}` with a \
                         `belongs_to` field `{}` pointing back",
                        resource.name, many.resource, many.key
                    )));
                }
            }
        }
        Ok(())
    }
}
