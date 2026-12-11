use serde::Serialize;

use super::computed::Computer;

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
    Computed,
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
    /// Set by [`Field::optional`], so `required` isn't inferred.
    #[serde(skip)]
    pub(crate) optional: bool,
    pub readonly: bool,
    pub sortable: bool,
    pub searchable: bool,
    pub filterable: bool,
    pub on_index: bool,
    #[serde(skip)]
    pub(crate) compute: Option<Computer>,
}

impl Field {
    pub(super) fn new(key: &str, kind: Kind) -> Self {
        Self {
            key: key.to_string(),
            label: humanize(key),
            kind,
            options: Vec::new(),
            target: None,
            required: false,
            optional: false,
            readonly: false,
            sortable: false,
            searchable: false,
            filterable: false,
            on_index: true,
            compute: None,
        }
    }

    pub fn text(key: &str) -> Self {
        Self::new(key, Kind::Text)
    }

    /// Long text. Hidden from the table.
    pub fn textarea(key: &str) -> Self {
        Self::new(key, Kind::Textarea).hide_on_index()
    }

    pub fn number(key: &str) -> Self {
        Self::new(key, Kind::Number)
    }

    pub fn boolean(key: &str) -> Self {
        Self::new(key, Kind::Boolean)
    }

    /// A fixed set of `(value, label)` choices.
    pub fn select(key: &str, options: &[(&str, &str)]) -> Self {
        let mut field = Self::new(key, Kind::Select);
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
    pub fn datetime(key: &str) -> Self {
        Self::new(key, Kind::Datetime).readonly()
    }

    /// A foreign key: `key` holds the id of a row in `resource`, shown by its
    /// `display` column.
    ///
    /// ```ignore
    /// Field::belongs_to("category_id", "categories", "name")
    /// ```
    pub fn belongs_to(key: &str, resource: &str, display: &str) -> Self {
        let mut field = Self::new(key, Kind::BelongsTo);
        field.target = Some(Target {
            resource: resource.to_string(),
            display: display.to_string(),
        });
        field
    }

    /// Replace the label made from the column name.
    #[must_use]
    pub fn label(mut self, label: &str) -> Self {
        self.label = label.to_string();
        self
    }

    /// Must be filled in. Already the case for `NOT NULL` columns.
    #[must_use]
    pub fn required(mut self) -> Self {
        self.required = true;
        self.optional = false;
        self
    }

    /// May be left blank even though the column is `NOT NULL`. Text is then
    /// saved as an empty string.
    #[must_use]
    pub fn optional(mut self) -> Self {
        self.required = false;
        self.optional = true;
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

    /// Let the list be narrowed to one value of this field. For `select`,
    /// `boolean` and `belongs_to` fields.
    #[must_use]
    pub fn filterable(mut self) -> Self {
        self.filterable = true;
        self
    }

    #[must_use]
    pub fn hide_on_index(mut self) -> Self {
        self.on_index = false;
        self
    }
}

/// `created_at` -> `Created at`, `category_id` -> `Category`
fn humanize(key: &str) -> String {
    let spaced = key.strip_suffix("_id").unwrap_or(key).replace('_', " ");
    let mut chars = spaced.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_a_label_from_the_column_name() {
        assert_eq!(Field::datetime("created_at").label, "Created at");
        assert_eq!(Field::number("category_id").label, "Category");
        assert_eq!(Field::text("name").label("Title").label, "Title");
    }
}
