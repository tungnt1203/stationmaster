//! Grouping a record's fields on its page and form.

use serde::Serialize;

use super::{Field, Resource};

/// A named group of fields.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Section {
    pub label: String,
    /// Behind a tab, rather than always shown.
    pub tab: bool,
}

impl Resource {
    /// Add fields under their own heading, on a record's page and in its form.
    ///
    /// ```ignore
    /// .field(Field::text("name"))
    /// .panel("Pricing", [Field::number("price"), Field::number("cost")])
    /// ```
    #[must_use]
    pub fn panel(self, label: &str, fields: impl IntoIterator<Item = Field>) -> Self {
        self.section(label, false, fields)
    }

    /// Add fields behind a tab. All of a resource's tabs share one tab bar,
    /// below its other fields.
    ///
    /// ```ignore
    /// .tab("Description", [Field::textarea("description")])
    /// .tab("Media", [Field::file("photo")])
    /// ```
    #[must_use]
    pub fn tab(self, label: &str, fields: impl IntoIterator<Item = Field>) -> Self {
        self.section(label, true, fields)
    }

    fn section(mut self, label: &str, tab: bool, fields: impl IntoIterator<Item = Field>) -> Self {
        let index = self.sections.len();
        self.sections.push(Section {
            label: label.to_string(),
            tab,
        });
        fields.into_iter().fold(self, |resource, mut field| {
            field.section = Some(index);
            resource.field(field)
        })
    }
}
