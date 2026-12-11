//! Who may do what with a resource.

use std::{future::Future, pin::Pin, sync::Arc};

use loco_rs::app::AppContext;

use crate::resource::Resource;

/// What someone is trying to do with a resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// See it in the menu, list it and open its records. Without this, the
    /// other actions are refused too.
    Read,
    Create,
    Update,
    Delete,
}

pub(crate) type Rule = Arc<
    dyn Fn(AppContext, String, Action) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync,
>;

impl Resource {
    /// Limit what each user may do here, given their `pid`. This only narrows
    /// [`Station::authorize`](crate::Station::authorize), which still decides
    /// who gets into the panel. Without it, everyone let in may do everything.
    ///
    /// ```ignore
    /// // Everyone may look, only owners may change things.
    /// .authorize(|ctx, pid, action| async move {
    ///     action == Action::Read || is_owner(&ctx, &pid).await
    /// })
    /// ```
    #[must_use]
    pub fn authorize<F, Fut>(mut self, rule: F) -> Self
    where
        F: Fn(AppContext, String, Action) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = bool> + Send + 'static,
    {
        self.rule = Some(Arc::new(move |ctx, pid, action| {
            Box::pin(rule(ctx, pid, action))
        }));
        self
    }

    /// Whether user `pid` may do `action`. Anything but reading also needs
    /// permission to read.
    pub(crate) async fn allows(&self, ctx: &AppContext, pid: &str, action: Action) -> bool {
        let Some(rule) = &self.rule else {
            return true;
        };
        if !rule(ctx.clone(), pid.to_string(), Action::Read).await {
            return false;
        }
        action == Action::Read || rule(ctx.clone(), pid.to_string(), action).await
    }
}
