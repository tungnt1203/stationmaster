use std::{marker::PhantomData, str::FromStr, sync::Arc};

use sea_orm::{ActiveModelBehavior, ActiveModelTrait, EntityTrait, IntoActiveModel, TryIntoModel};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{Map, Value};

use crate::{
    i18n::Messages,
    repo::{Repo, SeaRepo},
    Field,
};

/// A database table managed by the station. It must have an integer `id` column.
#[derive(Clone)]
pub struct Resource {
    pub(crate) name: String,
    pub(crate) label: String,
    pub(crate) fields: Vec<Field>,
    pub(crate) repo: Arc<dyn Repo>,
}

impl Resource {
    /// `name` appears in URLs, `label` in the interface.
    ///
    /// ```ignore
    /// Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
    ///     .field(Field::text("name", "Name").required().searchable())
    /// ```
    pub fn new<E, A>(name: &str, label: &str) -> Self
    where
        E: EntityTrait,
        E::Column: FromStr,
        E::Model: Serialize + DeserializeOwned + IntoActiveModel<A> + Send + Sync,
        A: ActiveModelTrait<Entity = E>
            + ActiveModelBehavior
            + TryIntoModel<E::Model>
            + Send
            + 'static,
    {
        Self {
            name: name.to_string(),
            label: label.to_string(),
            fields: Vec::new(),
            repo: Arc::new(SeaRepo::<E, A>(PhantomData)),
        }
    }

    #[must_use]
    pub fn field(mut self, field: Field) -> Self {
        self.fields.push(field);
        self
    }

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
