//! Many-to-many: records tied to each other through a join table.

use std::{fmt, marker::PhantomData, str::FromStr, sync::Arc};

use sea_orm::{ActiveModelBehavior, ActiveModelTrait, EntityTrait, IntoActiveModel, TryIntoModel};
use serde::{de::DeserializeOwned, Serialize};

use crate::repo::{Links, SeaLinks};
use crate::resource::{Field, Kind, Target};

/// A field's join table.
#[derive(Clone)]
pub(crate) struct Link(pub(crate) Arc<dyn Links>);

impl fmt::Debug for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Link")
    }
}

impl Field {
    /// Any number of rows of `resource`, shown by their `display` column and
    /// stored in a join table. `columns` are the join table's two foreign
    /// keys: the one for this record, then the one for the other. `key` only
    /// names the field; there's no such column.
    ///
    /// ```ignore
    /// // In the `products` resource, through the `product_tags` table.
    /// Field::many_to_many::<product_tags::Entity, product_tags::ActiveModel>(
    ///     "tags", "tags", "name", ("product_id", "tag_id"),
    /// )
    /// ```
    pub fn many_to_many<E, A>(
        key: &str,
        resource: &str,
        display: &str,
        columns: (&str, &str),
    ) -> Self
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
        let mut field = Self::new(key, Kind::ManyToMany).hide_on_index();
        field.target = Some(Target {
            resource: resource.to_string(),
            display: display.to_string(),
        });
        field.link = Some(Link(Arc::new(SeaLinks::<E, A> {
            owner: columns.0.to_string(),
            other: columns.1.to_string(),
            entity: PhantomData,
        })));
        field
    }
}
