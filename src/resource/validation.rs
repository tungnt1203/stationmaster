//! Checking submitted values and converting them to what the columns expect.

use serde_json::{Map, Value};

use super::{rich_text, Field, Kind, Resource};
use crate::i18n::Messages;

/// Most records a many-to-many field can hold.
const MAX_LINKS: usize = 500;

/// What kind of write is being checked.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Write {
    /// A new record. Fields absent from the input take their default.
    Create,
    /// The whole record: absent fields count as blank.
    Replace,
    /// Only the fields in the input change.
    Patch,
}

impl Resource {
    /// Validate editable fields, reporting all problems at once. Keys the
    /// resource doesn't declare as editable are dropped.
    pub(crate) fn validate(
        &self,
        input: &Map<String, Value>,
        messages: &Messages,
        write: Write,
    ) -> Result<Map<String, Value>, Map<String, Value>> {
        let mut clean = Map::new();
        let mut errors = Map::new();
        for field in &self.fields {
            let default = field.default.as_ref().filter(|_| write == Write::Create);
            if !field.writable() {
                if let Some(default) = default {
                    clean.insert(field.key.clone(), default.clone());
                }
                continue;
            }
            let submitted = input.get(&field.key);
            if write == Write::Patch && submitted.is_none() {
                continue;
            }
            // A blank password on an existing record means "keep it".
            if field.kind == Kind::Password && write != Write::Create && is_blank(submitted) {
                continue;
            }
            // Nor can a form resend a file: leaving it out keeps it.
            if field.kind == Kind::File && write == Write::Replace && submitted.is_none() {
                continue;
            }
            let nullable = self.repo.nullable(&field.key).unwrap_or(false);
            let range = self.repo.integer_range(&field.key);
            let accepted = field
                .accept(submitted.or(default), nullable, range)
                .and_then(|value| match value.as_str() {
                    Some(path)
                        if field.kind == Kind::File
                            && !path.is_empty()
                            && !self.is_upload(&field.key, path) =>
                    {
                        Err("errors.invalid".to_string())
                    }
                    _ => Ok(value),
                });
            match accepted {
                Ok(value) => {
                    clean.insert(field.key.clone(), value);
                }
                Err(key) => {
                    let label = messages.field_label(self, field);
                    let message = messages.t(&key, &[("field", &label)]);
                    errors.insert(field.key.clone(), message.into());
                }
            }
        }
        if errors.is_empty() {
            Ok(clean)
        } else {
            Err(errors)
        }
    }
}

/// Reject numbers an integer column can't hold: fractions and overflows.
fn fits(value: Value, range: Option<(i128, i128)>) -> Result<Value, &'static str> {
    let (Some((min, max)), Value::Number(n)) = (range, &value) else {
        return Ok(value);
    };
    let whole = n
        .as_i64()
        .map(i128::from)
        .or_else(|| n.as_u64().map(i128::from));
    match whole {
        Some(n) if (min..=max).contains(&n) => Ok(value),
        _ => Err("errors.invalid"),
    }
}

/// Validate what was typed into an action's form. There's no column behind
/// these fields, so only `required` decides whether one may be blank.
pub(crate) fn validate_input(
    resource: &Resource,
    fields: &[Field],
    input: &Map<String, Value>,
    messages: &Messages,
) -> Result<Map<String, Value>, Map<String, Value>> {
    let mut clean = Map::new();
    let mut errors = Map::new();
    for field in fields {
        let value = input.get(&field.key).or(field.default.as_ref());
        // A checkbox is never blank: untouched means "no".
        let nullable = !field.required && field.kind != Kind::Boolean;
        match field.accept(value, nullable, None) {
            Ok(value) => {
                clean.insert(field.key.clone(), value);
            }
            Err(key) => {
                let label = messages.field_label(resource, field);
                let message = messages.t(&key, &[("field", &label)]);
                errors.insert(field.key.clone(), message.into());
            }
        }
    }
    if errors.is_empty() {
        Ok(clean)
    } else {
        Err(errors)
    }
}

fn is_blank(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        Some(_) => false,
    }
}

/// `name@domain`, without spaces. Anything stricter rejects real addresses.
fn is_email(text: &str) -> bool {
    !text.contains(char::is_whitespace)
        && text.split_once('@').is_some_and(|(name, domain)| {
            !name.is_empty() && !domain.is_empty() && !domain.contains('@')
        })
}

/// A real calendar day written `YYYY-MM-DD`.
pub(super) fn is_date(text: &str) -> bool {
    let parts: Vec<_> = text.split('-').collect();
    let [year, month, day] = parts[..] else {
        return false;
    };
    let number = |part: &str, length: usize| {
        (part.len() == length && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse::<u32>().ok())
            .flatten()
    };
    let (Some(year), Some(month), Some(day)) = (number(year, 4), number(month, 2), number(day, 2))
    else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

impl Field {
    /// Everything a submitted value goes through: conversion, the column's
    /// limits, the app's own rules, then hashing. On failure, returns the
    /// message or its key.
    fn accept(
        &self,
        value: Option<&Value>,
        nullable: bool,
        range: Option<(i128, i128)>,
    ) -> Result<Value, String> {
        let value = self.coerce(value, nullable)?;
        let value = fits(value, range)?;
        if !value.is_null() && value != "" {
            self.rules.check(&value)?;
        }
        Ok(self.hashed(value)?)
    }

    /// A list of ids, without repeats. Nothing at all means an empty list.
    fn coerce_ids(&self, value: Option<&Value>) -> Result<Value, &'static str> {
        let items = match value {
            None | Some(Value::Null) => &[][..],
            Some(Value::Array(items)) => items,
            Some(_) => return Err("errors.invalid"),
        };
        let mut ids = Vec::new();
        for item in items {
            let id = match item {
                Value::Number(n) => n.as_i64(),
                Value::String(s) => s.parse().ok(),
                _ => None,
            };
            let id = id.ok_or("errors.invalid")?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if ids.len() > MAX_LINKS {
            Err("errors.invalid")
        } else if ids.is_empty() && self.required {
            Err("errors.required")
        } else {
            Ok(ids.into())
        }
    }

    /// Run a password through its hash function. Other values pass through.
    fn hashed(&self, value: Value) -> Result<Value, &'static str> {
        match (&self.hasher, &value) {
            (Some(hasher), Value::String(plain)) => hasher
                .hash(plain)
                .map(Value::from)
                .map_err(|_| "errors.invalid"),
            _ => Ok(value),
        }
    }

    /// Check a submitted value and convert it to what the column expects.
    /// On failure, returns the message key.
    fn coerce(&self, value: Option<&Value>, nullable: bool) -> Result<Value, &'static str> {
        if self.kind == Kind::ManyToMany {
            return self.coerce_ids(value);
        }
        // Formatted text is judged by what's left once it's cleaned: markup
        // around nothing is blank.
        let cleaned;
        let value = match (self.kind, value) {
            (Kind::RichText, Some(Value::String(html))) => {
                let safe = rich_text::clean(html);
                cleaned = Value::String(if rich_text::plain_text(&safe).is_empty() {
                    String::new()
                } else {
                    safe
                });
                Some(&cleaned)
            }
            _ => value,
        };
        let blank = is_blank(value);
        // An untouched checkbox sends nothing: that's "no".
        if blank && self.kind == Kind::Boolean && !nullable {
            return Ok(Value::Bool(false));
        }
        if blank {
            let text = matches!(
                self.kind,
                Kind::Text | Kind::Textarea | Kind::Email | Kind::RichText
            );
            return match (self.required, nullable) {
                (false, true) => Ok(Value::Null),
                (false, false) if text => Ok(Value::String(String::new())),
                _ => Err("errors.required"),
            };
        }
        let value = value.expect("not blank");
        let converted = match self.kind {
            Kind::Text
            | Kind::Textarea
            | Kind::Datetime
            | Kind::Password
            | Kind::File
            | Kind::RichText => value.is_string().then(|| value.clone()),
            Kind::Email => value
                .as_str()
                .map(str::trim)
                .filter(|v| is_email(v))
                .map(Value::from),
            Kind::Date => value.as_str().filter(|v| is_date(v)).map(Value::from),
            // The form sends text; API clients may send JSON itself.
            Kind::Json => match value {
                Value::String(text) => serde_json::from_str(text).ok(),
                other => Some(other.clone()),
            },
            // Computed is never submitted; lists of ids are handled above.
            Kind::Computed | Kind::ManyToMany => None,
            Kind::Number => match value {
                Value::Number(_) => Some(value.clone()),
                Value::String(s) => s.trim().parse::<i64>().ok().map(Value::from).or_else(|| {
                    s.trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|n| n.is_finite())
                        .map(Value::from)
                }),
                _ => None,
            },
            Kind::BelongsTo => match value {
                Value::Number(n) => n.as_i64().map(Value::from),
                Value::String(s) => s.parse::<i64>().ok().map(Value::from),
                _ => None,
            },
            Kind::Boolean => value.is_boolean().then(|| value.clone()),
            Kind::Select => value
                .as_str()
                .filter(|v| self.options.iter().any(|o| o.value == *v))
                .map(Value::from),
        };
        converted.ok_or("errors.invalid")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_untouched_checkbox_is_false() {
        let field = Field::boolean("active");
        assert_eq!(field.coerce(None, false), Ok(Value::Bool(false)));
        assert_eq!(field.coerce(None, true), Ok(Value::Null));
    }

    #[test]
    fn knows_a_real_date() {
        for good in ["2026-01-31", "2024-02-29", "2000-02-29"] {
            assert!(is_date(good), "{good}");
        }
        for bad in [
            "2026-02-29",
            "1900-02-29",
            "2026-13-01",
            "2026-04-31",
            "2026-1-1",
            "+026-01-01",
        ] {
            assert!(!is_date(bad), "{bad}");
        }
    }

    #[test]
    fn knows_what_looks_like_an_email() {
        assert!(is_email("a@b.co"));
        assert!(is_email("root@localhost"));
        for bad in ["a", "@b", "a@", "a@b@c", "a b@c"] {
            assert!(!is_email(bad), "{bad}");
        }
    }
}
