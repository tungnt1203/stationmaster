//! Which fields a user may see and change.

use std::{borrow::Cow, fmt, future::Future, pin::Pin, sync::Arc};

use loco_rs::app::AppContext;

use crate::resource::{Field, Resource};

type Check = dyn Fn(AppContext, String) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync;

/// The app's yes or no about one user.
#[derive(Clone)]
pub(crate) struct Gate(Arc<Check>);

impl Gate {
    fn new<F, Fut>(check: F) -> Self
    where
        F: Fn(AppContext, String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = bool> + Send + 'static,
    {
        Self(Arc::new(move |ctx, pid| Box::pin(check(ctx, pid))))
    }

    async fn passes(&self, ctx: &AppContext, pid: &str) -> bool {
        (self.0)(ctx.clone(), pid.to_string()).await
    }
}

impl fmt::Debug for Gate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Gate")
    }
}

impl Field {
    /// Show this field only to users `check` says yes to, given their `pid`.
    /// For everyone else it doesn't exist: not on any page or in an export,
    /// and it can't be searched, sorted, filtered or written.
    ///
    /// ```ignore
    /// Field::number("cost").visible_if(|ctx, pid| async move { is_manager(&ctx, &pid).await })
    /// ```
    #[must_use]
    pub fn visible_if<F, Fut>(mut self, check: F) -> Self
    where
        F: Fn(AppContext, String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = bool> + Send + 'static,
    {
        self.see = Some(Gate::new(check));
        self
    }

    /// Let only users `check` says yes to change this field. To everyone else
    /// it's [`readonly`](Field::readonly).
    ///
    /// ```ignore
    /// Field::number("price").editable_if(|ctx, pid| async move { is_manager(&ctx, &pid).await })
    /// ```
    #[must_use]
    pub fn editable_if<F, Fut>(mut self, check: F) -> Self
    where
        F: Fn(AppContext, String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = bool> + Send + 'static,
    {
        self.edit = Some(Gate::new(check));
        self
    }
}

impl Resource {
    /// This resource as user `pid` has it: without the fields they may not
    /// see, and with those they may not change made read-only.
    ///
    /// Use it for what the user reads and sends. Whatever must cover every
    /// column, such as cleaning up after a delete, needs the resource itself.
    pub(crate) async fn for_user(&self, ctx: &AppContext, pid: &str) -> Cow<'_, Resource> {
        if self
            .fields
            .iter()
            .all(|f| f.see.is_none() && f.edit.is_none())
        {
            return Cow::Borrowed(self);
        }
        let mut theirs = self.clone();
        theirs.fields.clear();
        for field in &self.fields {
            if let Some(gate) = &field.see {
                if !gate.passes(ctx, pid).await {
                    // Nor may it name the records, or order them.
                    if theirs.title.as_ref() == Some(&field.key) {
                        theirs.title = None;
                    }
                    if theirs
                        .sort
                        .as_ref()
                        .is_some_and(|(key, _)| key == &field.key)
                    {
                        theirs.sort = None;
                    }
                    continue;
                }
            }
            let mut field = field.clone();
            if let Some(gate) = &field.edit {
                field.readonly |= !gate.passes(ctx, pid).await;
            }
            theirs.fields.push(field);
        }
        Cow::Owned(theirs)
    }
}
