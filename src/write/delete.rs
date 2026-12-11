//! Deleting.

use sea_orm::TransactionTrait;

use super::{Actor, Failure};
use crate::{resource::relations, Action, Rows};

impl Actor<'_> {
    /// Delete record `id` of the resource called `name`.
    pub(crate) async fn delete(&self, name: &str, id: &str) -> Result<(), Failure> {
        // Deleting takes every link and file along, seen or not.
        let seen = self.resource(name, Action::Delete).await?;
        let target = self.whole(&seen)?;
        let id = target.id(id).ok_or(Failure::NotFound)?;
        let reach = self.rows(target).await;
        let before = target
            .repo
            .find(&self.ctx.db, id, &reach)
            .await?
            .ok_or(Failure::NotFound)?;
        self.check_record(target, Action::Delete, &before).await?;
        // Refuse to leave other rows pointing at nothing.
        let all = &self.station.resources;
        let used = relations::used_by(&self.ctx.db, all, target, id).await?;
        if let Some((by, count)) = used {
            // The count covers every row, so only say it to someone who sees
            // them all.
            let sees_all = matches!(self.rows(by).await, Rows::All);
            return Err(if sees_all && self.may(by, Action::Read).await {
                Failure::InUse {
                    by: Box::new(by.clone()),
                    count,
                }
            } else {
                Failure::InUseHidden
            });
        }
        target
            .deleting(self.ctx, self.pid, &before)
            .await
            .map_err(Failure::Rejected)?;
        // Together: if the database refuses the delete, the links stay.
        let transaction = self.ctx.db.begin().await?;
        relations::unlink(&transaction, all, target, id).await?;
        let deleted = target.repo.delete(&transaction, id, &reach).await?;
        transaction.commit().await?;
        if !deleted {
            return Err(Failure::NotFound);
        }
        self.discard(target, &before, None).await;
        self.note(target, id, "delete", None).await;
        target.deleted(self.ctx, self.pid, &before).await;
        Ok(())
    }
}
