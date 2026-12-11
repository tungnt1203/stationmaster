//! The primary key of a record, which may be a number or a UUID.

use std::{fmt, str::FromStr};

use sea_orm::prelude::Uuid;
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// A record's `id`, as a [`CustomAction`](crate::CustomAction) gets it.
///
/// It goes straight into a query: `Column::Id.is_in(ids)`. To use it
/// otherwise, take what's inside with [`Id::as_i64`] or [`Id::as_uuid`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Id {
    Int(i64),
    Uuid(Uuid),
}

impl Id {
    #[must_use]
    pub fn as_i64(self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(n),
            Self::Uuid(_) => None,
        }
    }

    #[must_use]
    pub fn as_uuid(self) -> Option<Uuid> {
        match self {
            Self::Int(_) => None,
            Self::Uuid(id) => Some(id),
        }
    }

    pub(crate) fn is_uuid(self) -> bool {
        matches!(self, Self::Uuid(_))
    }

    /// Read an id from JSON: a number, or either kind written as text.
    pub(crate) fn from_json(value: &Value) -> Option<Self> {
        match value {
            Value::Number(n) => n.as_i64().map(Self::Int),
            Value::String(text) => text.parse().ok(),
            _ => None,
        }
    }
}

impl FromStr for Id {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if let Ok(number) = text.parse() {
            return Ok(Self::Int(number));
        }
        Uuid::parse_str(text)
            .map(Self::Uuid)
            .map_err(|_| "neither a number nor a UUID")
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Int(n) => n.fmt(f),
            Self::Uuid(id) => id.fmt(f),
        }
    }
}

impl From<i64> for Id {
    fn from(n: i64) -> Self {
        Self::Int(n)
    }
}

impl From<Uuid> for Id {
    fn from(id: Uuid) -> Self {
        Self::Uuid(id)
    }
}

impl From<Id> for sea_orm::Value {
    fn from(id: Id) -> Self {
        match id {
            Id::Int(n) => n.into(),
            Id::Uuid(id) => id.into(),
        }
    }
}

impl From<Id> for Value {
    fn from(id: Id) -> Self {
        match id {
            Id::Int(n) => n.into(),
            Id::Uuid(id) => id.to_string().into(),
        }
    }
}

impl Serialize for Id {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Value::from(*self).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Self::from_json(&value).ok_or_else(|| de::Error::custom("not an id"))
    }
}
