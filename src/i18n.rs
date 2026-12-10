//! Text shown by the panel, in the app's chosen language.

use std::{collections::BTreeMap, path::Path};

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
    /// `locale`, then the app's `config/locales/{locale}.yml`.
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
        let file = app_dir.join(format!("{locale}.yml"));
        if file.exists() {
            messages.merge(&std::fs::read_to_string(&file)?)?;
        } else if !built_in {
            return Err(Error::Message(format!(
                "no translation for locale `{locale}`: create {}",
                file.display()
            )));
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

    /// `resources.{resource}.fields.{field}`, else the label written in code.
    pub fn field_label(&self, resource: &Resource, field: &Field) -> String {
        let key = format!("resources.{}.fields.{}", resource.name, field.key);
        self.get_or(&key, &field.label)
    }

    /// A copy of `field` with its label and choices translated.
    pub fn field(&self, resource: &Resource, field: &Field) -> Field {
        let mut translated = field.clone();
        translated.label = self.field_label(resource, field);
        for choice in &mut translated.options {
            let key = format!(
                "resources.{}.options.{}.{}",
                resource.name, field.key, choice.value
            );
            choice.label = self.get_or(&key, &choice.label);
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
}
