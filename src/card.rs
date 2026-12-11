//! The dashboard's cards: numbers and charts you compute.

use std::{future::Future, pin::Pin, sync::Arc};

use loco_rs::app::AppContext;
use serde::Serialize;
use serde_json::Value;

type Boxed<T> = Pin<Box<dyn Future<Output = T> + Send>>;
type Load = dyn Fn(AppContext) -> Boxed<Result<Data, String>> + Send + Sync;
type Rule = dyn Fn(AppContext, String) -> Boxed<bool> + Send + Sync;

/// What a card shows.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Data {
    Value(Value),
    Bars(Vec<Bar>),
}

#[derive(Serialize)]
pub(crate) struct Bar {
    label: String,
    value: f64,
}

/// One box on the dashboard.
///
/// ```ignore
/// Station::new("My App").card(Card::value("users", "Users", |ctx| async move {
///     users::Entity::find().count(&ctx.db).await.map_err(|e| e.to_string())
/// }))
/// ```
#[derive(Clone)]
pub struct Card {
    pub(crate) key: String,
    pub(crate) label: String,
    load: Arc<Load>,
    /// `None` shows it to everyone let into the panel.
    rule: Option<Arc<Rule>>,
}

impl Card {
    /// A single number or short text. An `Err` is logged, and the card says it
    /// couldn't load.
    pub fn value<F, Fut, V>(key: &str, label: &str, load: F) -> Self
    where
        F: Fn(AppContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<V, String>> + Send + 'static,
        V: Into<Value>,
    {
        Self::new(key, label, move |ctx| {
            let loading = load(ctx);
            Box::pin(async move { loading.await.map(|v| Data::Value(v.into())) })
        })
    }

    /// A bar chart of `(label, value)` pairs, drawn in the order given.
    ///
    /// ```ignore
    /// Card::bars("by_status", "Products by status", |ctx| async move {
    ///     Ok(vec![("Draft".into(), 3.0), ("Published".into(), 12.0)])
    /// })
    /// ```
    pub fn bars<F, Fut>(key: &str, label: &str, load: F) -> Self
    where
        F: Fn(AppContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Vec<(String, f64)>, String>> + Send + 'static,
    {
        Self::new(key, label, move |ctx| {
            let loading = load(ctx);
            Box::pin(async move {
                let pairs = loading.await?;
                let bars = pairs
                    .into_iter()
                    .map(|(label, value)| Bar { label, value })
                    .collect();
                Ok(Data::Bars(bars))
            })
        })
    }

    fn new(
        key: &str,
        label: &str,
        load: impl Fn(AppContext) -> Boxed<Result<Data, String>> + Send + Sync + 'static,
    ) -> Self {
        Self {
            key: key.to_string(),
            label: label.to_string(),
            load: Arc::new(load),
            rule: None,
        }
    }

    /// Show the card only to some users, given their `pid`. A card runs your
    /// own query, so resource permissions don't apply to it by themselves.
    #[must_use]
    pub fn authorize<F, Fut>(mut self, rule: F) -> Self
    where
        F: Fn(AppContext, String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = bool> + Send + 'static,
    {
        self.rule = Some(Arc::new(move |ctx, pid| Box::pin(rule(ctx, pid))));
        self
    }

    pub(crate) async fn visible_to(&self, ctx: &AppContext, pid: &str) -> bool {
        match &self.rule {
            Some(rule) => rule(ctx.clone(), pid.to_string()).await,
            None => true,
        }
    }

    pub(crate) async fn load(&self, ctx: AppContext) -> Result<Data, String> {
        (self.load)(ctx).await
    }
}
