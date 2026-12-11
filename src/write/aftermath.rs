//! What follows a change: writing it down, and clearing out files nothing
//! holds any more.
//!
//! The change is already saved, so a failure here is logged, not returned.

use std::collections::HashSet;

use serde_json::{Map, Value};

use super::Actor;
use crate::{history, Id, Kind, Resource};

impl Actor<'_> {
    /// Note that they did `action` to a record, if the app keeps a history.
    pub(crate) async fn note(
        &self,
        resource: &Resource,
        id: Id,
        action: &str,
        changes: Option<Map<String, Value>>,
    ) {
        let Some(repo) = &self.station.history else {
            return;
        };
        let event = history::Event {
            table: resource.repo.table(),
            id,
            action,
            user_pid: self.pid,
            changes,
        };
        if let Err(error) = history::record(&**repo, &self.ctx.db, event).await {
            tracing::error!(target: "loco_rs::stationmaster", %error, "couldn't write to the admin history");
        }
    }

    /// Delete the files a record held `before` and no longer does `after` the
    /// change; `None` means the record is gone. Only files the panel uploaded
    /// are touched, and only once no row holds them.
    pub(super) async fn discard(&self, resource: &Resource, before: &Value, after: Option<&Value>) {
        // Every resource on this table, since each may show different columns.
        let table = resource.repo.table();
        let sharing = self
            .station
            .resources
            .iter()
            .filter(|r| r.repo.table() == table);
        let mut done = HashSet::new();
        for resource in sharing {
            for field in resource.fields.iter().filter(|f| f.kind == Kind::File) {
                let Some(path) = before[&field.key].as_str() else {
                    continue;
                };
                let kept = after.is_some_and(|row| row[&field.key].as_str() == Some(path));
                if kept || !resource.is_upload(&field.key, path) || !done.insert(path) {
                    continue;
                }
                if let Err(error) = resource.delete_if_unused(self.ctx, &field.key, path).await {
                    tracing::warn!(target: "loco_rs::stationmaster", %error, path, "couldn't delete an unused file");
                }
            }
        }
    }
}
