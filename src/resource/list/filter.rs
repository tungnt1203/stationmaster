//! Narrowing the list to rows where a column equals a chosen value, or lies
//! in a range. Also reads the app's own filters (`custom_filter.rs`).
//!
//! To make another kind of field filterable, give it an arm in [`how`] and an
//! input in the interface (`ui/src/Filters.tsx`).

use crate::Id;
use std::collections::HashMap;

use sea_orm::Value;
use serde_json::{json, Map};

use crate::resource::{field::is_date, Field, Kind, Resource};
use crate::{i18n::Messages, repo};

/// A filter's query parameter is this followed by the column: `f.status=draft`.
const PREFIX: &str = "f.";

/// Reads a filter's text as a column value, or `None` if it makes no sense.
type Parser = fn(&Field, &str) -> Option<Value>;

/// How a kind of field is filtered.
enum How {
    /// `f.status=draft`
    Equals(Parser),
    /// `f.price.from=10&f.price.to=20`, either end alone.
    Range,
}

/// `None` for kinds that can't be filtered.
fn how(kind: Kind) -> Option<How> {
    match kind {
        Kind::Select => Some(How::Equals(|field, text| {
            let known = field.options.iter().any(|o| o.value == text);
            known.then(|| text.into())
        })),
        Kind::Boolean => Some(How::Equals(|_, text| {
            text.parse::<bool>().ok().map(Value::from)
        })),
        Kind::BelongsTo => Some(How::Equals(|_, text| {
            text.parse::<Id>().ok().map(Into::into)
        })),
        Kind::Number | Kind::Date | Kind::Datetime => Some(How::Range),
        Kind::Text
        | Kind::Textarea
        | Kind::Computed
        | Kind::Email
        | Kind::Password
        | Kind::Json
        | Kind::ManyToMany
        | Kind::File
        | Kind::RichText => None,
    }
}

impl Field {
    pub(crate) fn can_filter(&self) -> bool {
        how(self.kind).is_some()
    }
}

/// One end of a time range: a UTC time such as `2026-01-31T17:00:00Z`, or a
/// whole day, taken as UTC.
fn instant(text: &str, upper: bool) -> Option<String> {
    if is_date(text) {
        let time = if upper { "23:59:59.999999" } else { "00:00:00" };
        return Some(format!("{text}T{time}Z"));
    }
    let (day, time) = text.strip_suffix('Z')?.split_once('T')?;
    let (clock, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let parts: Vec<_> = clock.split(':').collect();
    let within =
        |part: &str, max: u8| part.len() == 2 && part.parse::<u8>().is_ok_and(|n| n <= max);
    let fine = is_date(day)
        && matches!(parts[..], [h, m, s] if within(h, 23) && within(m, 59) && within(s, 59))
        && (1..=9).contains(&fraction.len())
        && fraction.bytes().all(|b| b.is_ascii_digit());
    fine.then(|| text.to_string())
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
    ) -> Result<Vec<(String, repo::Filter)>, Map<String, serde_json::Value>> {
        let mut filters = Vec::new();
        let mut errors = Map::new();
        for (name, text) in params {
            let Some(rest) = name.strip_prefix(PREFIX) else {
                continue;
            };
            if text.is_empty() {
                continue;
            }
            if let Some(custom) = self.filters.iter().find(|f| f.key == rest) {
                if let Some(condition) = custom.condition(text) {
                    filters.push((rest.to_string(), repo::Filter::Matches(condition)));
                } else {
                    let label = messages.filter_label(self, &custom.key, &custom.label);
                    let message = messages.t("errors.invalid", &[("field", &label)]);
                    errors.insert(rest.to_string(), message.into());
                }
                continue;
            }
            let (key, end) = match rest.split_once('.') {
                Some((key, end)) => (key, Some(end)),
                None => (rest, None),
            };
            let field = self.fields.iter().find(|f| f.key == key);
            let filter = field
                .filter(|f| f.filterable)
                .and_then(|f| self.column_filter(f, end, text));
            if let Some(filter) = filter {
                filters.push((key.to_string(), filter));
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

    fn column_filter(&self, field: &Field, end: Option<&str>, text: &str) -> Option<repo::Filter> {
        match (how(field.kind)?, end) {
            // The id has to be of the kind the column holds.
            (How::Equals(_), None)
                if field.kind == Kind::BelongsTo
                    && text.parse::<Id>().ok()?.is_uuid() != self.repo.is_uuid(&field.key) =>
            {
                None
            }
            (How::Equals(parse), None) => parse(field, text).map(repo::Filter::Equals),
            (How::Range, Some(end @ ("from" | "to"))) => {
                let upper = end == "to";
                let bound = match field.kind {
                    Kind::Number => self.number(&field.key, text)?,
                    Kind::Date => json!(is_date(text).then_some(text)?),
                    _ => json!(instant(text, upper)?),
                };
                Some(if upper {
                    repo::Filter::To(bound)
                } else {
                    repo::Filter::From(bound)
                })
            }
            _ => None,
        }
    }

    /// A number the column can be compared with.
    fn number(&self, column: &str, text: &str) -> Option<serde_json::Value> {
        if let Some((min, max)) = self.repo.integer_range(column) {
            let n: i128 = text.parse().ok()?;
            return (min..=max)
                .contains(&n)
                .then(|| i64::try_from(n).ok())?
                .map(Into::into);
        }
        let n: f64 = text.parse().ok()?;
        n.is_finite().then(|| json!(n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_ends_of_a_time_range() {
        assert_eq!(
            instant("2026-01-31", false).as_deref(),
            Some("2026-01-31T00:00:00Z")
        );
        assert_eq!(
            instant("2026-01-31", true).as_deref(),
            Some("2026-01-31T23:59:59.999999Z")
        );
        for good in ["2026-01-30T17:00:00Z", "2026-01-30T16:59:59.999Z"] {
            assert_eq!(instant(good, false).as_deref(), Some(good));
        }
        for bad in [
            "yesterday",
            "2026-02-30",
            "2026-01-30T24:00:00Z",
            "2026-01-30T17:00Z",
            "2026-01-30T17:00:00",
            "2026-01-30T17:00:00+07:00",
        ] {
            assert_eq!(instant(bad, false), None, "{bad}");
        }
    }
}
