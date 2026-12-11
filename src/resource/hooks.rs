//! The app's own code around saving and deleting a record.

use std::{future::Future, pin::Pin, sync::Arc};

use loco_rs::app::AppContext;
use serde_json::{Map, Value};

use super::Resource;

/// A record about to be saved, as [`Resource::before_save`] gets it.
#[non_exhaustive]
pub struct Saving {
    pub ctx: AppContext,
    /// Who is saving it.
    pub user_pid: String,
    /// Every column as stored now, or `None` for a new record.
    pub before: Option<Value>,
    /// The columns about to be written. Add to them or change them; they
    /// needn't be fields of the resource.
    pub values: Map<String, Value>,
}

impl Saving {
    #[must_use]
    pub fn is_new(&self) -> bool {
        self.before.is_none()
    }

    /// Write `value` to `column`.
    pub fn set(&mut self, column: &str, value: impl Into<Value>) {
        self.values.insert(column.to_string(), value.into());
    }
}

/// A record just saved, as [`Resource::after_save`] gets it.
#[non_exhaustive]
pub struct Saved {
    pub ctx: AppContext,
    /// Who saved it.
    pub user_pid: String,
    /// Every column as it was, or `None` if the record is new.
    pub before: Option<Value>,
    /// Every column as stored now.
    pub record: Value,
}

/// A record being deleted, as [`Resource::before_delete`] and
/// [`Resource::after_delete`] get it.
#[non_exhaustive]
pub struct Deletion {
    pub ctx: AppContext,
    /// Who is deleting it.
    pub user_pid: String,
    /// Every column as stored.
    pub record: Value,
}

type Boxed<T> = Pin<Box<dyn Future<Output = T> + Send>>;

pub(crate) type DeleteHook = Arc<dyn Fn(Deletion) -> Boxed<Result<(), String>> + Send + Sync>;

pub(crate) type BeforeSave = Arc<dyn Fn(Saving) -> Boxed<Result<Saving, String>> + Send + Sync>;
pub(crate) type AfterSave = Arc<dyn Fn(Saved) -> Boxed<Result<(), String>> + Send + Sync>;

impl Resource {
    /// Run your code before a record is created or edited through the panel,
    /// after the form has been checked. Return what to save, or a message
    /// saying why not.
    ///
    /// ```ignore
    /// posts::resource().before_save(|mut post| async move {
    ///     if post.is_new() {
    ///         let author = author_id(&post.ctx, &post.user_pid).await?;
    ///         post.set("author_id", author);
    ///     }
    ///     Ok(post)
    /// })
    /// ```
    #[must_use]
    pub fn before_save<F, Fut>(mut self, hook: F) -> Self
    where
        F: Fn(Saving) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Saving, String>> + Send + 'static,
    {
        self.before_save = Some(Arc::new(move |saving| Box::pin(hook(saving))));
        self
    }

    /// Run your code once a record has been created or edited through the
    /// panel: to send an email, or clear a cache. The record is saved by then,
    /// so an error is only logged.
    ///
    /// ```ignore
    /// posts::resource().after_save(|post| async move {
    ///     clear_cache(&post.ctx, &post.record["slug"]).await
    /// })
    /// ```
    #[must_use]
    pub fn after_save<F, Fut>(mut self, hook: F) -> Self
    where
        F: Fn(Saved) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), String>> + Send + 'static,
    {
        self.after_save = Some(Arc::new(move |saved| Box::pin(hook(saved))));
        self
    }

    /// Run your code before a record is deleted through the panel. Return a
    /// message to keep it.
    ///
    /// ```ignore
    /// orders::resource().before_delete(|order| async move {
    ///     if order.record["status"] == "paid" {
    ///         return Err("A paid order can't be deleted".into());
    ///     }
    ///     Ok(())
    /// })
    /// ```
    #[must_use]
    pub fn before_delete<F, Fut>(mut self, hook: F) -> Self
    where
        F: Fn(Deletion) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), String>> + Send + 'static,
    {
        self.before_delete = Some(Arc::new(move |deletion| Box::pin(hook(deletion))));
        self
    }

    /// Run your code once a record has been deleted through the panel. It's
    /// gone by then, so an error is only logged.
    #[must_use]
    pub fn after_delete<F, Fut>(mut self, hook: F) -> Self
    where
        F: Fn(Deletion) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), String>> + Send + 'static,
    {
        self.after_delete = Some(Arc::new(move |deletion| Box::pin(hook(deletion))));
        self
    }

    /// Whether the app lets `record` be deleted, and if not, why.
    pub(crate) async fn deleting(
        &self,
        ctx: &AppContext,
        user_pid: &str,
        record: &Value,
    ) -> Result<(), String> {
        match &self.before_delete {
            Some(hook) => hook(deletion(ctx, user_pid, record)).await,
            None => Ok(()),
        }
    }

    pub(crate) async fn deleted(&self, ctx: &AppContext, user_pid: &str, record: &Value) {
        let Some(hook) = &self.after_delete else {
            return;
        };
        if let Err(error) = hook(deletion(ctx, user_pid, record)).await {
            tracing::error!(target: "loco_rs::stationmaster", resource = %self.name, %error, "after_delete failed");
        }
    }

    /// What to write, once the app's hook has had its say.
    pub(crate) async fn saving(
        &self,
        ctx: &AppContext,
        user_pid: &str,
        before: Option<&Value>,
        values: Map<String, Value>,
    ) -> Result<Map<String, Value>, Refused> {
        let Some(hook) = &self.before_save else {
            return Ok(values);
        };
        let saving = Saving {
            ctx: ctx.clone(),
            user_pid: user_pid.to_string(),
            before: before.cloned(),
            values,
        };
        let values = hook(saving).await.map_err(Refused::ByApp)?.values;
        // The database layer would drop a misspelled column without a word.
        match values.keys().find(|c| self.repo.nullable(c).is_none()) {
            Some(column) => Err(Refused::UnknownColumn(column.clone())),
            None => Ok(values),
        }
    }

    pub(crate) async fn saved(
        &self,
        ctx: &AppContext,
        user_pid: &str,
        before: Option<Value>,
        record: &Value,
    ) {
        let Some(hook) = &self.after_save else {
            return;
        };
        let saved = Saved {
            ctx: ctx.clone(),
            user_pid: user_pid.to_string(),
            before,
            record: record.clone(),
        };
        if let Err(error) = hook(saved).await {
            tracing::error!(target: "loco_rs::stationmaster", resource = %self.name, %error, "after_save failed");
        }
    }
}

fn deletion(ctx: &AppContext, user_pid: &str, record: &Value) -> Deletion {
    Deletion {
        ctx: ctx.clone(),
        user_pid: user_pid.to_string(),
        record: record.clone(),
    }
}

/// Why `before_save` stopped a save.
pub(crate) enum Refused {
    /// The app said no, with this message.
    ByApp(String),
    /// The app set a column the table doesn't have.
    UnknownColumn(String),
}
