//! Which rows of a resource a user may touch.

use std::{future::Future, pin::Pin, sync::Arc};

use loco_rs::app::AppContext;
use sea_orm::Condition;

use crate::resource::Resource;

/// The rows a user may see and change, as [`Resource::rows`] decides.
#[derive(Clone, Debug)]
pub enum Rows {
    /// Every row.
    All,
    /// Not a single one.
    None,
    /// Those matching a condition.
    Where(Condition),
}

impl From<Condition> for Rows {
    fn from(condition: Condition) -> Self {
        Self::Where(condition)
    }
}

pub(crate) type RowRule =
    Arc<dyn Fn(AppContext, String) -> Pin<Box<dyn Future<Output = Rows> + Send>> + Send + Sync>;

impl Resource {
    /// Limit which rows each user can reach, given their `pid`: one shop's
    /// orders, or an author's own posts. Return a [`Condition`] or [`Rows`].
    ///
    /// Rows outside it don't exist as far as that user can tell: they're left
    /// out of lists, exports and dropdowns, and can't be opened, changed,
    /// deleted or acted on. Nor can a record be saved so that it falls outside.
    ///
    /// It doesn't reach queries the app writes itself, such as dashboard cards
    /// and custom actions that look up other records.
    ///
    /// ```ignore
    /// orders::resource().rows(|ctx, pid| async move {
    ///     match shop_of(&ctx, &pid).await {
    ///         Some(shop) => Condition::all().add(orders::Column::ShopId.eq(shop)).into(),
    ///         None => Rows::None,
    ///     }
    /// })
    /// ```
    #[must_use]
    pub fn rows<F, Fut, R>(mut self, rule: F) -> Self
    where
        F: Fn(AppContext, String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = R> + Send + 'static,
        R: Into<Rows>,
    {
        self.row_rule = Some(Arc::new(move |ctx, pid| {
            let rows = rule(ctx, pid);
            Box::pin(async move { rows.await.into() })
        }));
        self
    }

    /// What user `pid` may reach here.
    pub(crate) async fn rows_for(&self, ctx: &AppContext, pid: &str) -> Rows {
        match &self.row_rule {
            Some(rule) => rule(ctx.clone(), pid.to_string()).await,
            None => Rows::All,
        }
    }
}
