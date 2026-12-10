//! Checking submitted values and converting them to what the columns expect.

use serde_json::{Map, Value};

use super::{Field, Kind, Resource};
use crate::i18n::Messages;

impl Resource {
    /// Validate editable fields, reporting all problems at once. Keys the
    /// resource doesn't declare as editable are dropped.
    ///
    /// With `partial`, fields absent from `input` are left alone; otherwise
    /// they count as blank.
    pub(crate) fn validate(
        &self,
        input: &Map<String, Value>,
        messages: &Messages,
        partial: bool,
    ) -> Result<Map<String, Value>, Map<String, Value>> {
        let mut clean = Map::new();
        let mut errors = Map::new();
        let wanted = self
            .fields
            .iter()
            .filter(|f| !f.readonly && (!partial || input.contains_key(&f.key)));
        for field in wanted {
            let nullable = self.repo.nullable(&field.key).unwrap_or(false);
            match field.coerce(input.get(&field.key), nullable) {
                Ok(value) => {
                    clean.insert(field.key.clone(), value);
                }
                Err(key) => {
                    let label = messages.field_label(self, field);
                    let message = messages.t(key, &[("field", &label)]);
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

impl Field {
    /// Check a submitted value and convert it to what the column expects.
    /// On failure, returns the message key.
    fn coerce(&self, value: Option<&Value>, nullable: bool) -> Result<Value, &'static str> {
        let blank = match value {
            None | Some(Value::Null) => true,
            Some(Value::String(s)) => s.trim().is_empty(),
            Some(_) => false,
        };
        // An untouched checkbox sends nothing: that's "no".
        if blank && self.kind == Kind::Boolean && !nullable {
            return Ok(Value::Bool(false));
        }
        if blank {
            let text = matches!(self.kind, Kind::Text | Kind::Textarea);
            return match (self.required, nullable) {
                (false, true) => Ok(Value::Null),
                (false, false) if text => Ok(Value::String(String::new())),
                _ => Err("errors.required"),
            };
        }
        let value = value.expect("not blank");
        let converted = match self.kind {
            Kind::Text | Kind::Textarea | Kind::Datetime => {
                value.is_string().then(|| value.clone())
            }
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
        let field = Field::boolean("active", "Active");
        assert_eq!(field.coerce(None, false), Ok(Value::Bool(false)));
        assert_eq!(field.coerce(None, true), Ok(Value::Null));
    }
}
