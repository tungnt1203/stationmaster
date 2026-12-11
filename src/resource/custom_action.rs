//! Buttons that run your own code on chosen records.

use std::{collections::HashMap, future::Future, pin::Pin, sync::Arc};

use loco_rs::app::AppContext;
use serde_json::{Map, Value};

use super::{Action, Field, Resource};
use crate::Id;

type Outcome = Result<String, String>;
type Handler = dyn Fn(ActionContext) -> Pin<Box<dyn Future<Output = Outcome> + Send>> + Send + Sync;

/// Everything about one run of an action, as [`CustomAction::with_context`]
/// gets it.
#[non_exhaustive]
pub struct ActionContext {
    pub ctx: AppContext,
    /// Who pressed the button.
    pub user_pid: String,
    /// The language they see the panel in, such as `en`.
    pub locale: String,
    /// The request's headers, names in lower case, without its credentials.
    pub headers: HashMap<String, String>,
    /// The chosen records, which all exist.
    pub ids: Vec<Id>,
    /// What was typed into the action's form, by field key.
    pub input: Map<String, Value>,
}

/// Something to do with one or more records, beyond editing them.
///
/// ```ignore
/// CustomAction::new("publish", "Publish", |ctx, ids| async move {
///     publish(&ctx.db, &ids).await.map_err(|e| e.to_string())?;
///     Ok(format!("Published {}", ids.len()))
/// })
/// .confirm()
/// ```
#[derive(Clone)]
pub struct CustomAction {
    pub(crate) key: String,
    pub(crate) label: String,
    pub(crate) confirm: bool,
    pub(crate) requires: Action,
    /// What to ask for before running.
    pub(crate) fields: Vec<Field>,
    handler: Arc<Handler>,
}

impl CustomAction {
    /// `key` appears in URLs, `label` on the button. `run` gets the ids of the
    /// chosen records, which all exist. The text it returns is shown to the
    /// user, as success for `Ok` and as an error for `Err`.
    pub fn new<F, Fut>(key: &str, label: &str, run: F) -> Self
    where
        F: Fn(AppContext, Vec<Id>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, String>> + Send + 'static,
    {
        Self::with_input(key, label, move |ctx, ids, _| run(ctx, ids))
    }

    /// Like [`CustomAction::new`], but `run` also gets what the user typed
    /// into the action's form, by field key. Add the inputs with
    /// [`CustomAction::field`].
    ///
    /// ```ignore
    /// CustomAction::with_input("reject", "Reject", |ctx, ids, input| async move {
    ///     let reason = input["reason"].as_str().unwrap_or_default();
    ///     reject(&ctx.db, &ids, reason).await.map_err(|e| e.to_string())?;
    ///     Ok("Rejected".into())
    /// })
    /// .field(Field::textarea("reason").required())
    /// ```
    pub fn with_input<F, Fut>(key: &str, label: &str, run: F) -> Self
    where
        F: Fn(AppContext, Vec<Id>, Map<String, Value>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, String>> + Send + 'static,
    {
        Self::with_context(key, label, move |a| run(a.ctx, a.ids, a.input))
    }

    /// Like [`CustomAction::new`], but `run` also learns who is running it,
    /// among the rest of [`ActionContext`].
    ///
    /// ```ignore
    /// CustomAction::with_context("approve", "Approve", |action| async move {
    ///     approve(&action.ctx.db, &action.ids, &action.user_pid)
    ///         .await
    ///         .map_err(|e| e.to_string())?;
    ///     Ok("Approved".into())
    /// })
    /// ```
    pub fn with_context<F, Fut>(key: &str, label: &str, run: F) -> Self
    where
        F: Fn(ActionContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, String>> + Send + 'static,
    {
        Self {
            key: key.to_string(),
            label: label.to_string(),
            confirm: false,
            requires: Action::Update,
            fields: Vec::new(),
            handler: Arc::new(move |action| Box::pin(run(action))),
        }
    }

    /// Ask for a value before running. Any field kind but `belongs_to` and
    /// computed ones, with the same `required`, `default`, `help` and
    /// `validate` as on a resource.
    #[must_use]
    pub fn field(mut self, field: Field) -> Self {
        self.fields.push(field);
        self
    }

    /// Ask "are you sure?" before running.
    #[must_use]
    pub fn confirm(mut self) -> Self {
        self.confirm = true;
        self
    }

    /// The permission needed to run it. [`Action::Update`] unless changed.
    #[must_use]
    pub fn requires(mut self, action: Action) -> Self {
        self.requires = action;
        self
    }

    pub(crate) async fn run(&self, action: ActionContext) -> Outcome {
        (self.handler)(action).await
    }
}

impl Resource {
    /// Add a button that runs your code on the records the user picks.
    #[must_use]
    pub fn action(mut self, action: CustomAction) -> Self {
        self.actions.push(action);
        self
    }
}
