//! Changing records. Every create, edit and delete goes through here, so each
//! one is checked and recorded the same way, whatever asked for it.
//!
//! Like `resource`, nothing in here knows about HTTP.

mod aftermath;
mod delete;
mod save;
mod unique;

use std::{borrow::Cow, collections::HashSet};

use loco_rs::app::AppContext;
use sea_orm::DbErr;
use serde_json::{Map, Value};

use crate::{
    i18n::Messages,
    resource::{
        relations::{self, Targets},
        Refused,
    },
    Action, Resource, Rows, Station,
};

/// Someone the panel has let in, and what they may do.
pub(crate) struct Actor<'a> {
    pub ctx: &'a AppContext,
    pub station: &'a Station,
    pub pid: &'a str,
    /// For what they're told, in their language.
    pub messages: &'a Messages,
}

/// Why something couldn't be done.
pub(crate) enum Failure {
    /// Not allowed to do this to this resource.
    NotAllowed,
    /// No such thing, as far as the user can tell.
    NotFound,
    /// Allowed in general, but not for this record.
    RecordNotAllowed,
    /// Messages by field, already translated.
    Invalid(Map<String, Value>),
    /// Saving would put the record outside the rows the user may reach.
    OutsideRows,
    /// The record was changed after the user last saw it.
    Stale,
    /// The database already has such a record, and doesn't say which field.
    Duplicate,
    /// A `before_` hook said no, with this message.
    Rejected(String),
    /// Can't delete: `count` rows of `by` point at the record.
    InUse {
        by: Box<Resource>,
        count: u64,
    },
    /// Same, but the user may not know what points at it.
    InUseHidden,
    Database(DbErr),
}

impl From<DbErr> for Failure {
    fn from(error: DbErr) -> Self {
        Self::Database(error)
    }
}

impl From<Refused> for Failure {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::ByApp(message) => Self::Rejected(message),
            // A bug in the app: logged like any other the database finds.
            Refused::UnknownColumn(column) => Self::Database(DbErr::Custom(format!(
                "before_save set `{column}`, which isn't a column"
            ))),
        }
    }
}

impl<'a> Actor<'a> {
    pub(crate) async fn may(&self, resource: &Resource, action: Action) -> bool {
        resource.allows(self.ctx, self.pid, action).await
    }

    /// The resource called `name`, if they may do `action` with it, with only
    /// the fields they may see.
    pub(crate) async fn resource(
        &self,
        name: &str,
        action: Action,
    ) -> Result<Cow<'a, Resource>, Failure> {
        let resource = relations::find(&self.station.resources, name).ok_or(Failure::NotFound)?;
        if self.may(resource, action).await {
            Ok(resource.for_user(self.ctx, self.pid).await)
        } else {
            Err(Failure::NotAllowed)
        }
    }

    /// Refuse if the resource's rule says this record is off limits.
    pub(crate) async fn check_record(
        &self,
        resource: &Resource,
        action: Action,
        record: &Value,
    ) -> Result<(), Failure> {
        if resource
            .allows_record(self.ctx, self.pid, action, record)
            .await
        {
            Ok(())
        } else {
            Err(Failure::RecordNotAllowed)
        }
    }

    /// The resource with all its fields, whoever is asking.
    fn whole(&self, resource: &Resource) -> Result<&'a Resource, Failure> {
        relations::find(&self.station.resources, &resource.name).ok_or(Failure::NotFound)
    }

    /// The rows of `resource` they may reach.
    pub(crate) async fn rows(&self, resource: &Resource) -> Rows {
        resource.rows_for(self.ctx, self.pid).await
    }

    /// The same, for each resource `owner` points to.
    pub(crate) async fn target_rows<'o>(&self, owner: &'o Resource) -> Targets<'o> {
        let mut targets = Targets::new();
        for target in owner.fields.iter().filter_map(|f| f.target.as_ref()) {
            if let Some(other) = relations::find(&self.station.resources, &target.resource) {
                targets.insert(target.resource.as_str(), self.rows(other).await);
            }
        }
        targets
    }

    /// Names of the resources `owner` points to that they may not read.
    pub(crate) async fn hidden_targets<'o>(&self, owner: &'o Resource) -> HashSet<&'o str> {
        let mut hidden = HashSet::new();
        for target in owner.fields.iter().filter_map(|f| f.target.as_ref()) {
            if let Some(other) = relations::find(&self.station.resources, &target.resource) {
                if !self.may(other, Action::Read).await {
                    hidden.insert(target.resource.as_str());
                }
            }
        }
        hidden
    }
}
