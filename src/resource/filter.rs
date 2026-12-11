//! Narrowing the list to rows where a column equals a chosen value.
//!
//! To make another kind of field filterable, give it an arm in [`parser`] and
//! a choice list in the interface (`ui/src/Filters.tsx`).

use std::collections::HashMap;

use sea_orm::Value;
use serde_json::Map;

use super::{Field, Kind, Resource};
use crate::i18n::Messages;

/// A filter's query parameter is this followed by the column: `f.status=draft`.
const PREFIX: &str = "f.";

/// Reads a filter's text as a column value, or `None` if it makes no sense.
type Parser = fn(&Field, &str) -> Option<Value>;

/// `None` for kinds that can't be filtered.
fn parser(kind: Kind) -> Option<Parser> {
    match kind {
        Kind::Select => Some(|field, text| {
            let known = field.options.iter().any(|o| o.value == text);
            known.then(|| text.into())
        }),
        Kind::Boolean => Some(|_, text| text.parse::<bool>().ok().map(Value::from)),
        Kind::BelongsTo => Some(|_, text| text.parse::<i64>().ok().map(Value::from)),
        Kind::Text
        | Kind::Textarea
        | Kind::Number
        | Kind::Datetime
        | Kind::Computed
        | Kind::Date
        | Kind::Email
        | Kind::Password
        | Kind::Json
        | Kind::ManyToMany
        | Kind::File => None,
    }
}

impl Field {
    pub(crate) fn can_filter(&self) -> bool {
        parser(self.kind).is_some()
    }
}

impl Resource {
    /// Read the filters in the list page's parameters. Blank ones are skipped.
    ///
    /// A filter that can't be applied is an error, so that nobody mistakes
    /// every row for the filtered ones.
    pub(crate) fn filters(
        &self,
        params: &HashMap<String, String>,
        messages: &Messages,
    ) -> Result<Vec<(String, Value)>, Map<String, serde_json::Value>> {
        let mut filters = Vec::new();
        let mut errors = Map::new();
        for (name, text) in params {
            let Some(key) = name.strip_prefix(PREFIX) else {
                continue;
            };
            if text.is_empty() {
                continue;
            }
            let field = self.fields.iter().find(|f| f.key == key);
            let value = field
                .filter(|f| f.filterable)
                .and_then(|f| parser(f.kind).and_then(|parse| parse(f, text)));
            if let Some(value) = value {
                filters.push((key.to_string(), value));
            } else {
                let label =
                    field.map_or_else(|| key.to_string(), |f| messages.field_label(self, f));
                let message = messages.t("errors.invalid", &[("field", &label)]);
                errors.insert(key.to_string(), message.into());
            }
        }
        if errors.is_empty() {
            Ok(filters)
        } else {
            Err(errors)
        }
    }
}
