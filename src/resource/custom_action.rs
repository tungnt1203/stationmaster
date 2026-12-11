//! Buttons that run your own code on chosen records.

use std::{future::Future, pin::Pin, sync::Arc};

use loco_rs::app::AppContext;

use super::{Action, Resource};

type Outcome = Result<String, String>;
type Handler =
    dyn Fn(AppContext, Vec<i64>) -> Pin<Box<dyn Future<Output = Outcome> + Send>> + Send + Sync;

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
    handler: Arc<Handler>,
}

impl CustomAction {
    /// `key` appears in URLs, `label` on the button. `run` gets the ids of the
    /// chosen records, which all exist. The text it returns is shown to the
    /// user, as success for `Ok` and as an error for `Err`.
    pub fn new<F, Fut>(key: &str, label: &str, run: F) -> Self
    where
        F: Fn(AppContext, Vec<i64>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, String>> + Send + 'static,
    {
        Self {
            key: key.to_string(),
            label: label.to_string(),
            confirm: false,
            requires: Action::Update,
            handler: Arc::new(move |ctx, ids| Box::pin(run(ctx, ids))),
        }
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

    pub(crate) async fn run(&self, ctx: AppContext, ids: Vec<i64>) -> Outcome {
        (self.handler)(ctx, ids).await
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
