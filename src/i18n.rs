//! Text shown by the panel, in the app's chosen language.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use loco_rs::{Error, Result};
use serde_yaml_ng::Value;

use crate::{Field, Resource};

const ENGLISH: &str = include_str!("../locales/en.yml");
const VIETNAMESE: &str = include_str!("../locales/vi.yml");

/// Flat `section.key` to text.
#[derive(Default)]
pub(crate) struct Messages(pub BTreeMap<String, String>);

impl Messages {
    /// Layers, later ones winning: English, the built-in translation for
    /// `locale`, the app's `{locale}.yml`, then its `*.{locale}.yml` files in
    /// name order.
    pub fn load(locale: &str, app_dir: &Path) -> Result<Self> {
        let mut messages = Self::default();
        messages.merge(ENGLISH)?;
        let built_in = match locale {
            "en" => true,
            "vi" => {
                messages.merge(VIETNAMESE)?;
                true
            }
            _ => {
                // Don't let a new language introduce itself as "English".
                messages.0.insert("language.name".into(), locale.into());
                false
            }
        };
        let files = app_files(locale, app_dir)?;
        if files.is_empty() && !built_in {
            return Err(Error::Message(format!(
                "no translation for locale `{locale}`: create {}",
                app_dir.join(format!("{locale}.yml")).display()
            )));
        }
        for file in files {
            messages
                .merge(&std::fs::read_to_string(&file)?)
                .map_err(|e| Error::Message(format!("{}: {e}", file.display())))?;
        }
        Ok(messages)
    }

    fn get_or(&self, key: &str, fallback: &str) -> String {
        self.0.get(key).map_or(fallback, String::as_str).to_string()
    }

    /// `resources.{resource}.label`, else the label written in code.
    pub fn resource_label(&self, resource: &Resource) -> String {
        let key = format!("resources.{}.label", resource.name);
        self.get_or(&key, &resource.label)
    }

    /// `groups.{group}`, else the name written in code.
    pub fn group_label(&self, group: &str) -> String {
        self.get_or(&format!("groups.{group}"), group)
    }

    /// `cards.{key}`, else the label written in code.
    pub fn card_label(&self, key: &str, label: &str) -> String {
        self.get_or(&format!("cards.{key}"), label)
    }

    /// `pages.{key}`, else the label written in code.
    pub fn page_label(&self, key: &str, label: &str) -> String {
        self.get_or(&format!("pages.{key}"), label)
    }

    /// `resources.{resource}.fields.{field}`, else the label written in code.
    pub fn field_label(&self, resource: &Resource, field: &Field) -> String {
        let key = format!("resources.{}.fields.{}", resource.name, field.key);
        self.get_or(&key, &field.label)
    }

    /// `resources.{resource}.sections.{label}`, else the name written in code.
    pub fn section_label(&self, resource: &Resource, label: &str) -> String {
        let path = format!("resources.{}.sections.{label}", resource.name);
        self.get_or(&path, label)
    }

    /// `resources.{resource}.actions.{key}`, else the label written in code.
    pub fn action_label(&self, resource: &Resource, key: &str, label: &str) -> String {
        let path = format!("resources.{}.actions.{key}", resource.name);
        self.get_or(&path, label)
    }

    /// `resources.{resource}.filters.{key}`, else the label written in code.
    pub fn filter_label(&self, resource: &Resource, key: &str, label: &str) -> String {
        let path = format!("resources.{}.filters.{key}", resource.name);
        self.get_or(&path, label)
    }

    /// `resources.{resource}.options.{key}.{value}`, else the label written in
    /// code.
    pub fn option_label(&self, resource: &Resource, key: &str, value: &str, label: &str) -> String {
        let path = format!("resources.{}.options.{key}.{value}", resource.name);
        self.get_or(&path, label)
    }

    /// `resources.{resource}.scopes.{key}`, else the label written in code.
    pub fn scope_label(&self, resource: &Resource, key: &str, label: &str) -> String {
        let path = format!("resources.{}.scopes.{key}", resource.name);
        self.get_or(&path, label)
    }

    /// A copy of `field` with its label and choices translated.
    pub fn field(&self, resource: &Resource, field: &Field) -> Field {
        let mut translated = field.clone();
        translated.label = self.field_label(resource, field);
        let text = |section: &str, written: &Option<String>| {
            let key = format!("resources.{}.{section}.{}", resource.name, field.key);
            self.0.get(&key).cloned().or_else(|| written.clone())
        };
        translated.help = text("help", &field.help);
        translated.placeholder = text("placeholders", &field.placeholder);
        for choice in &mut translated.options {
            choice.label = self.option_label(resource, &field.key, &choice.value, &choice.label);
        }
        translated
    }

    fn merge(&mut self, yaml: &str) -> Result<()> {
        let value: Value = serde_yaml_ng::from_str(yaml)
            .map_err(|e| Error::Message(format!("invalid locale file: {e}")))?;
        flatten("", &value, &mut self.0);
        Ok(())
    }

    /// Look up `key`, filling in each `%{name}` placeholder.
    pub fn t(&self, key: &str, values: &[(&str, &str)]) -> String {
        let template = self.0.get(key).map_or(key, String::as_str);
        values
            .iter()
            .fold(template.to_string(), |text, (name, value)| {
                text.replace(&format!("%{{{name}}}"), value)
            })
    }
}

/// `{locale}.yml` followed by every `*.{locale}.yml`.
fn app_files(locale: &str, dir: &Path) -> Result<Vec<PathBuf>> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let main = format!("{locale}.yml");
    let suffix = format!(".{main}");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name == main || name.ends_with(&suffix) {
            files.push(path);
        }
    }
    // The main file first, so the more specific ones override it.
    files.sort_by_key(|p| (!p.ends_with(&main), p.clone()));
    Ok(files)
}

/// The language to answer in: the one the user chose, else the first of the
/// browser's `Accept-Language` that's offered, else the default (the first).
pub(crate) fn pick<'a>(
    offered: &'a [String],
    chosen: Option<&str>,
    accept_language: Option<&str>,
) -> &'a str {
    let find = |tag: &str| offered.iter().find(|o| o.eq_ignore_ascii_case(tag));
    chosen
        .and_then(find)
        .or_else(|| {
            accept_language?.split(',').find_map(|entry| {
                let tag = entry.split(';').next()?.trim();
                // `vi-VN` is satisfied by `vi`.
                find(tag).or_else(|| find(tag.split('-').next()?))
            })
        })
        .unwrap_or(&offered[0])
}

fn flatten(prefix: &str, value: &Value, into: &mut BTreeMap<String, String>) {
    match value {
        Value::Mapping(map) => {
            for (key, value) in map {
                let Some(key) = key.as_str() else { continue };
                let key = if prefix.is_empty() {
                    key.to_string()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten(&key, value, into);
            }
        }
        Value::String(text) => {
            into.insert(prefix.to_string(), text.clone());
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nowhere() -> &'static Path {
        Path::new("does-not-exist")
    }

    #[test]
    fn built_in_locales_have_the_same_keys() {
        let (mut en, mut vi) = (Messages::default(), Messages::default());
        en.merge(ENGLISH).unwrap();
        vi.merge(VIETNAMESE).unwrap();
        assert!(en.0.keys().eq(vi.0.keys()));
    }

    #[test]
    fn picks_choice_then_browser_then_default() {
        let offered = ["vi".to_string(), "en".to_string()];
        assert_eq!(pick(&offered, Some("en"), Some("vi")), "en");
        assert_eq!(pick(&offered, None, Some("fr, en-US;q=0.8")), "en");
        assert_eq!(pick(&offered, Some("fr"), None), "vi");
        assert_eq!(pick(&offered, None, Some("de")), "vi");
    }

    #[test]
    fn fills_placeholders() {
        let vi = Messages::load("vi", nowhere()).unwrap();
        assert_eq!(
            vi.t("errors.required", &[("field", "Tên")]),
            "Tên không được để trống"
        );
    }

    #[test]
    fn unknown_locale_needs_an_app_file() {
        assert!(Messages::load("fr", nowhere()).is_err());
    }

    #[test]
    fn app_file_overrides_and_falls_back_to_english() {
        let dir = std::env::temp_dir().join(format!("stationmaster-i18n-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("fr.yml"), "actions:\n  save: Enregistrer\n").unwrap();
        let fr = Messages::load("fr", &dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(fr.t("actions.save", &[]), "Enregistrer");
        assert_eq!(fr.t("actions.cancel", &[]), "Cancel");
    }

    #[test]
    fn reads_split_files_for_the_locale_only() {
        let dir = std::env::temp_dir().join(format!("stationmaster-split-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, yaml: &str| std::fs::write(dir.join(name), yaml).unwrap();
        write("en.yml", "actions:\n  save: Main\n  new: Create\n");
        write(
            "products.en.yml",
            "actions:\n  save: Specific\nresources:\n  products:\n    label: Goods\n",
        );
        write(
            "categories.en.yml",
            "resources:\n  categories:\n    label: Groups\n",
        );
        write("products.vi.yml", "actions:\n  cancel: Khác\n");

        let en = Messages::load("en", &dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(en.t("resources.products.label", &[]), "Goods");
        assert_eq!(en.t("resources.categories.label", &[]), "Groups");
        assert_eq!(en.t("actions.new", &[]), "Create");
        assert_eq!(en.t("actions.save", &[]), "Specific");
        assert_eq!(en.t("actions.cancel", &[]), "Cancel");
    }
}
