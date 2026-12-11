//! What differs between two versions of a record.

use serde_json::{json, Map, Value};

use super::{Kind, Resource};

impl Resource {
    /// The fields the panel can write whose value differs, each as
    /// `[before, after]`. A password is only noted as changed, never quoted.
    pub(crate) fn changes(&self, before: &Value, after: &Value) -> Map<String, Value> {
        self.fields
            .iter()
            .filter(|f| f.writable() && before[&f.key] != after[&f.key])
            .map(|f| {
                let change = if f.kind == Kind::Password {
                    Value::Null
                } else {
                    json!([before[&f.key], after[&f.key]])
                };
                (f.key.clone(), change)
            })
            .collect()
    }
}
