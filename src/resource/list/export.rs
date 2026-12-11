//! A resource's rows as CSV.

use serde_json::Value;

use crate::i18n::Messages;
use crate::resource::{rich_text, Field, Kind, Resource};

impl Resource {
    /// Let those who may read the list download it as CSV.
    #[must_use]
    pub fn exportable(mut self) -> Self {
        self.exportable = true;
        self
    }

    /// `rows`, as the panel shows them, written as CSV: the id, then every
    /// field shown in the list or on a record's page, in words where the
    /// stored value is a key.
    pub(crate) fn csv(&self, rows: &[Value], messages: &Messages) -> String {
        let fields: Vec<Field> = self
            .fields
            .iter()
            .filter(|f| (f.on_index || f.on_show) && f.kind != Kind::Password)
            .map(|f| messages.field(self, f))
            .collect();
        // The mark tells Excel the file is UTF-8.
        let mut csv = String::from("\u{feff}");
        let header =
            std::iter::once("ID".to_string()).chain(fields.iter().map(|f| cell(&f.label, true)));
        push_line(&mut csv, header);
        for row in rows {
            let id = std::iter::once(row["id"].to_string());
            let values = fields.iter().map(|f| {
                let value = &row[&f.key];
                cell(
                    &words(f, value, &row["_labels"][&f.key], messages),
                    !value.is_number(),
                )
            });
            push_line(&mut csv, id.chain(values));
        }
        csv
    }
}

/// A value as a person would read it.
fn words(field: &Field, value: &Value, label: &Value, messages: &Messages) -> String {
    let plain = |v: &Value| match v {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    match (field.kind, value) {
        (_, Value::Null) => String::new(),
        (Kind::BelongsTo, _) if !label.is_null() => plain(label),
        // Without labels, the ids themselves.
        (Kind::ManyToMany, Value::Array(ids)) => label
            .as_array()
            .unwrap_or(ids)
            .iter()
            .map(plain)
            .collect::<Vec<_>>()
            .join("; "),
        (Kind::Select, Value::String(key)) => field
            .options
            .iter()
            .find(|o| &o.value == key)
            .map_or_else(|| key.clone(), |o| o.label.clone()),
        (Kind::Boolean, Value::Bool(yes)) => messages.t(
            if *yes {
                "values.true_label"
            } else {
                "values.false_label"
            },
            &[],
        ),
        (Kind::File, Value::String(path)) => {
            path.rsplit('/').next().unwrap_or_default().to_string()
        }
        (Kind::RichText, Value::String(html)) => rich_text::plain_text(html),
        _ => plain(value),
    }
}

/// Quote as CSV needs. A spreadsheet runs text starting like a formula, so
/// such text gets an apostrophe in front.
fn cell(text: &str, is_text: bool) -> String {
    let formula = is_text && text.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let text = if formula {
        format!("'{text}")
    } else {
        text.to_string()
    };
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

fn push_line(csv: &mut String, cells: impl Iterator<Item = String>) {
    csv.push_str(&cells.collect::<Vec<_>>().join(","));
    csv.push_str("\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_and_defuses_cells() {
        assert_eq!(cell("plain", true), "plain");
        assert_eq!(cell("a,b", true), "\"a,b\"");
        assert_eq!(cell("say \"hi\"", true), "\"say \"\"hi\"\"\"");
        assert_eq!(cell("two\nlines", true), "\"two\nlines\"");
        assert_eq!(cell("=1+1", true), "'=1+1");
        assert_eq!(cell("@SUM(A1)", true), "'@SUM(A1)");
        // A negative number is just a number.
        assert_eq!(cell("-5", false), "-5");
    }
}
