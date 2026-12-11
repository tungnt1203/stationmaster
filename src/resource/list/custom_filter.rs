//! Filters the app writes itself: a condition made from what the user picks.

use std::sync::Arc;

use sea_orm::Condition;

use crate::resource::{Choice, Resource};

type Make = Arc<dyn Fn(&str) -> Condition + Send + Sync>;

/// A filter on the list that runs your own condition.
///
/// ```ignore
/// products::resource().filter(CustomFilter::select(
///     "stock",
///     "Stock",
///     &[("out", "Sold out"), ("low", "Running low")],
///     |value| match value {
///         "out" => Condition::all().add(products::Column::Stock.eq(0)),
///         _ => Condition::all().add(products::Column::Stock.between(1, 5)),
///     },
/// ))
/// ```
#[derive(Clone)]
pub struct CustomFilter {
    pub(crate) key: String,
    pub(crate) label: String,
    /// `None` when the user types the value instead of picking it.
    pub(crate) choices: Option<Vec<Choice>>,
    condition: Make,
}

impl CustomFilter {
    /// A dropdown of `(value, label)` choices. `condition` is only ever given
    /// one of these values. `key` appears in URLs, `label` beside the filter.
    pub fn select<F>(key: &str, label: &str, choices: &[(&str, &str)], condition: F) -> Self
    where
        F: Fn(&str) -> Condition + Send + Sync + 'static,
    {
        let choices = choices
            .iter()
            .map(|(value, label)| Choice {
                value: (*value).to_string(),
                label: (*label).to_string(),
            })
            .collect();
        Self {
            key: key.to_string(),
            label: label.to_string(),
            choices: Some(choices),
            condition: Arc::new(condition),
        }
    }

    /// A box to type in. `condition` is given whatever was typed, so pass it
    /// to the database as a value, never as part of a query's text.
    pub fn text<F>(key: &str, label: &str, condition: F) -> Self
    where
        F: Fn(&str) -> Condition + Send + Sync + 'static,
    {
        Self {
            key: key.to_string(),
            label: label.to_string(),
            choices: None,
            condition: Arc::new(condition),
        }
    }

    /// The condition for `value`, or `None` if it isn't one of the choices.
    pub(crate) fn condition(&self, value: &str) -> Option<Condition> {
        let known = self
            .choices
            .as_ref()
            .is_none_or(|all| all.iter().any(|c| c.value == value));
        known.then(|| (self.condition)(value))
    }
}

impl Resource {
    /// Add a filter of your own to the list. For narrowing by one column,
    /// [`Field::filterable`](crate::Field::filterable) is enough.
    #[must_use]
    pub fn filter(mut self, filter: CustomFilter) -> Self {
        self.filters.push(filter);
        self
    }
}
