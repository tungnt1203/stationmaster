use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Textarea,
    Number,
    Boolean,
    Select,
    Datetime,
    BelongsTo,
}

#[derive(Clone, Debug, Serialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

/// Where a `belongs_to` field points.
#[derive(Clone, Debug, Serialize)]
pub struct Target {
    /// Name of the other resource.
    pub resource: String,
    /// Its column to show instead of the id.
    pub display: String,
}

/// One column of a resource, and how the panel shows it.
#[derive(Clone, Debug, Serialize)]
pub struct Field {
    pub key: String,
    pub label: String,
    pub kind: Kind,
    pub options: Vec<Choice>,
    pub target: Option<Target>,
    pub required: bool,
    pub readonly: bool,
    pub sortable: bool,
    pub searchable: bool,
    pub on_index: bool,
}

impl Field {
    fn new(key: &str, label: &str, kind: Kind) -> Self {
        Self {
            key: key.to_string(),
            label: label.to_string(),
            kind,
            options: Vec::new(),
            target: None,
            required: false,
            readonly: false,
            sortable: false,
            searchable: false,
            on_index: true,
        }
    }

    pub fn text(key: &str, label: &str) -> Self {
        Self::new(key, label, Kind::Text)
    }

    /// Long text. Hidden from the table.
    pub fn textarea(key: &str, label: &str) -> Self {
        Self::new(key, label, Kind::Textarea).hide_on_index()
    }

    pub fn number(key: &str, label: &str) -> Self {
        Self::new(key, label, Kind::Number)
    }

    pub fn boolean(key: &str, label: &str) -> Self {
        Self::new(key, label, Kind::Boolean)
    }

    /// A fixed set of `(value, label)` choices.
    pub fn select(key: &str, label: &str, options: &[(&str, &str)]) -> Self {
        let mut field = Self::new(key, label, Kind::Select);
        field.options = options
            .iter()
            .map(|(value, label)| Choice {
                value: (*value).to_string(),
                label: (*label).to_string(),
            })
            .collect();
        field
    }

    /// A timestamp. Always read-only.
    pub fn datetime(key: &str, label: &str) -> Self {
        Self::new(key, label, Kind::Datetime).readonly()
    }

    /// A foreign key: `key` holds the id of a row in `resource`, shown by its
    /// `display` column.
    ///
    /// ```ignore
    /// Field::belongs_to("category_id", "Category", "categories", "name")
    /// ```
    pub fn belongs_to(key: &str, label: &str, resource: &str, display: &str) -> Self {
        let mut field = Self::new(key, label, Kind::BelongsTo);
        field.target = Some(Target {
            resource: resource.to_string(),
            display: display.to_string(),
        });
        field
    }

    #[must_use]
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }

    #[must_use]
    pub fn readonly(mut self) -> Self {
        self.readonly = true;
        self
    }

    #[must_use]
    pub fn sortable(mut self) -> Self {
        self.sortable = true;
        self
    }

    /// Include this field in the search box. Use on text columns.
    #[must_use]
    pub fn searchable(mut self) -> Self {
        self.searchable = true;
        self
    }

    #[must_use]
    pub fn hide_on_index(mut self) -> Self {
        self.on_index = false;
        self
    }

    /// Check a submitted value and convert it to what the column expects.
    /// On failure, returns the message key.
    pub(crate) fn coerce(
        &self,
        value: Option<&Value>,
        nullable: bool,
    ) -> Result<Value, &'static str> {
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
