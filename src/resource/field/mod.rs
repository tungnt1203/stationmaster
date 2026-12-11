//! One column of a resource: its kind, how its values are checked, and what
//! some kinds need besides.

mod computed;
mod constraints;
mod password;
pub(crate) mod picture;
pub(crate) mod rich_text;
mod rules;
mod upload;
mod validation;

pub(crate) use upload::safe_name;
pub(super) use validation::is_date;
pub(crate) use validation::{validate_input, Write};

use serde::Serialize;
use serde_json::Value;

use crate::resource::{access::Gate, Link};
use computed::Computer;
use constraints::Constraints;
use password::Hasher;
use rules::Rules;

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
    Date,
    Email,
    Password,
    Json,
    ManyToMany,
    File,
    RichText,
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
    pub on_show: bool,
    pub on_form: bool,
    /// A hint under the input.
    pub help: Option<String>,
    /// Greyed-out text in an empty input.
    pub placeholder: Option<String>,
    /// The value a new record starts with.
    pub default: Option<Value>,
    #[serde(skip)]
    pub(crate) compute: Option<Computer>,
    #[serde(skip)]
    pub(crate) hasher: Option<Hasher>,
    #[serde(skip)]
    pub(crate) rules: Rules,
    #[serde(skip)]
    pub(crate) constraints: Constraints,
    #[serde(skip)]
    pub(crate) link: Option<Link>,
    /// Which of the resource's panels or tabs it's in.
    pub(crate) section: Option<usize>,
    /// Set by [`Field::component`].
    pub(crate) component: Option<String>,
    /// Set by [`Field::pictures`].
    pub(crate) pictures: bool,
    /// Set by [`Field::visible_if`].
    #[serde(skip)]
    pub(crate) see: Option<Gate>,
    /// Set by [`Field::editable_if`].
    #[serde(skip)]
    pub(crate) edit: Option<Gate>,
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
            on_show: true,
            on_form: true,
            help: None,
            placeholder: None,
            default: None,
            compute: None,
            hasher: None,
            rules: Rules::default(),
            constraints: Constraints::default(),
            link: None,
            section: None,
            component: None,
            pictures: false,
            see: None,
            edit: None,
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

    /// A day without a time, as `2026-01-31`.
    pub fn date(key: &str) -> Self {
        Self::new(key, Kind::Date)
    }

    /// Text that must look like an email address.
    pub fn email(key: &str) -> Self {
        Self::new(key, Kind::Email)
    }

    /// Any JSON, edited as text. Hidden from the table.
    pub fn json(key: &str) -> Self {
        Self::new(key, Kind::Json).hide_on_index()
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

    /// Let the list be narrowed by this field: to one value of a `select`,
    /// `boolean` or `belongs_to`, or to a range of a `number`, `date` or
    /// `datetime`.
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

    /// Leave it off the record's own page.
    #[must_use]
    pub fn hide_on_show(mut self) -> Self {
        self.on_show = false;
        self
    }

    /// Leave it off the new and edit forms. The panel then never writes it,
    /// except for its [`Field::default`] on new records.
    #[must_use]
    pub fn hide_on_form(mut self) -> Self {
        self.on_form = false;
        self
    }

    /// A hint shown under the input.
    #[must_use]
    pub fn help(mut self, text: &str) -> Self {
        self.help = Some(text.to_string());
        self
    }

    /// Greyed-out text shown while the input is empty.
    #[must_use]
    pub fn placeholder(mut self, text: &str) -> Self {
        self.placeholder = Some(text.to_string());
        self
    }

    /// What a new record starts with.
    ///
    /// ```ignore
    /// Field::boolean("active").default(true)
    /// ```
    #[must_use]
    pub fn default(mut self, value: impl Into<Value>) -> Self {
        self.default = Some(value.into());
        self
    }

    /// Draw it with your own JavaScript, registered under this name with
    /// `stationmaster.field(name, { show, edit })` in a [`Station::script`].
    /// The field's kind still decides what may be saved.
    ///
    /// ```ignore
    /// Field::number("rating").component("stars")
    /// ```
    ///
    /// [`Station::script`]: crate::Station::script
    #[must_use]
    pub fn component(mut self, name: &str) -> Self {
        self.component = Some(name.to_string());
        self
    }

    /// Whether the resource's own table has a column for it.
    pub(crate) fn stored(&self) -> bool {
        !matches!(self.kind, Kind::Computed | Kind::ManyToMany)
    }

    /// Whether a submitted value may be saved.
    pub(crate) fn writable(&self) -> bool {
        !self.readonly && self.on_form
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
