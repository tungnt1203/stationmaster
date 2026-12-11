use std::{borrow::Cow, collections::HashSet};

use axum::{extract::FromRequestParts, http::request::Parts};
use loco_rs::controller::extractor::auth::JWT;

use super::{error::Error, locale::Lang, StationState};
use crate::{
    resource::relations::{self, Targets},
    Action, Resource, Rows,
};

/// Proof that the request comes from a signed-in user the app allows in.
pub(super) struct Admin {
    pub pid: String,
    /// The language to answer in.
    pub lang: Lang,
}

impl Admin {
    pub(super) async fn may(
        &self,
        state: &StationState,
        resource: &Resource,
        action: Action,
    ) -> bool {
        resource.allows(&state.ctx, &self.pid, action).await
    }

    /// The resource called `name`, if this user may do `action` with it, with
    /// only the fields they may see.
    pub(super) async fn resource<'a>(
        &self,
        state: &'a StationState,
        name: &str,
        action: Action,
    ) -> Result<Cow<'a, Resource>, Error> {
        let resource = relations::find(&state.station.resources, name).ok_or(Error::NotFound)?;
        if self.may(state, resource, action).await {
            Ok(resource.for_user(&state.ctx, &self.pid).await)
        } else {
            Err(Error::NotAllowed)
        }
    }

    /// The rows of `resource` this user may reach.
    pub(super) async fn rows(&self, state: &StationState, resource: &Resource) -> Rows {
        resource.rows_for(&state.ctx, &self.pid).await
    }

    /// The same, for each resource `owner` points to.
    pub(super) async fn target_rows<'a>(
        &self,
        state: &StationState,
        owner: &'a Resource,
    ) -> Targets<'a> {
        let mut targets = Targets::new();
        for target in owner.fields.iter().filter_map(|f| f.target.as_ref()) {
            if let Some(other) = relations::find(&state.station.resources, &target.resource) {
                targets.insert(target.resource.as_str(), self.rows(state, other).await);
            }
        }
        targets
    }

    /// Names of the resources `owner` points to that this user may not read.
    pub(super) async fn hidden_targets<'a>(
        &self,
        state: &StationState,
        owner: &'a Resource,
    ) -> HashSet<&'a str> {
        let mut hidden = HashSet::new();
        for target in owner.fields.iter().filter_map(|f| f.target.as_ref()) {
            if let Some(other) = relations::find(&state.station.resources, &target.resource) {
                if !self.may(state, other, Action::Read).await {
                    hidden.insert(target.resource.as_str());
                }
            }
        }
        hidden
    }
}

impl FromRequestParts<StationState> for Admin {
    type Rejection = Error;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &StationState,
    ) -> Result<Self, Self::Rejection> {
        let jwt = JWT::from_request_parts(parts, state)
            .await
            .map_err(|_| Error::Unauthorized)?;
        let pid = jwt.claims.pid;
        if (state.station.authorize)(state.ctx.clone(), pid.clone()).await {
            let lang = Lang::of(state, &parts.headers);
            Ok(Self { pid, lang })
        } else {
            Err(Error::Forbidden)
        }
    }
}
