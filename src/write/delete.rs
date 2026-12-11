//! Deleting, and bringing back what's in the trash.

use sea_orm::TransactionTrait;
use serde_json::{Map, Value};

use super::{Actor, Failure};
use crate::{repo::Written, resource::relations, Action, Id, Resource, Rows};

impl<'a> Actor<'a> {
    /// Delete record `id` of the resource called `name`. With a trash, it goes
    /// there, unless `forever`.
    pub(crate) async fn delete(&self, name: &str, id: &str, forever: bool) -> Result<(), Failure> {
        let (target, id, reach, before) = self.doomed(name, id, Action::Delete).await?;
        if target.trash.is_some() && !forever {
            // It's there already.
            if target.trashed(&before) {
                return Err(Failure::NotFound);
            }
            target
                .deleting(self.ctx, self.pid, &before)
                .await
                .map_err(Failure::Rejected)?;
            self.mark(target, id, &reach, &before, true).await?;
            self.note(target, id, "delete", None).await;
            target.deleted(self.ctx, self.pid, &before).await;
            return Ok(());
        }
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
        let done = if target.trash.is_some() {
            "force_delete"
        } else {
            "delete"
        };
        self.note(target, id, done, None).await;
        target.deleted(self.ctx, self.pid, &before).await;
        Ok(())
    }

    /// Take record `id` of the resource called `name` out of the trash.
    pub(crate) async fn restore(&self, name: &str, id: &str) -> Result<(), Failure> {
        let (target, id, reach, before) = self.doomed(name, id, Action::Update).await?;
        if !target.trashed(&before) {
            return Err(Failure::NotFound);
        }
        self.mark(target, id, &reach, &before, false).await?;
        self.note(target, id, "restore", None).await;
        Ok(())
    }

    /// The record to delete or restore, if they may do `action` with it: its
    /// resource with every field, since this takes along what they can't see.
    async fn doomed(
        &self,
        name: &str,
        id: &str,
        action: Action,
    ) -> Result<(&'a Resource, Id, Rows, Value), Failure> {
        let seen = self.resource(name, action).await?;
        let target = self.whole(&seen)?;
        let id = target.id(id).ok_or(Failure::NotFound)?;
        let reach = self.rows(target).await;
        let record = target
            .repo
            .find(&self.ctx.db, id, &reach)
            .await?
            .ok_or(Failure::NotFound)?;
        self.check_record(target, action, &record).await?;
        Ok((target, id, reach, record))
    }

    /// Put a record in the trash, or take it out.
    async fn mark(
        &self,
        target: &Resource,
        id: Id,
        reach: &Rows,
        before: &Value,
        trashed: bool,
    ) -> Result<(), Failure> {
        let Some(column) = &target.trash else {
            return Err(Failure::NotFound);
        };
        let mut values = Map::new();
        let value = if trashed {
            target.now(column)
        } else {
            Value::Null
        };
        values.insert(column.clone(), value);
        // Whoever has it open for editing is looking at an old version.
        if let Some(lock) = &target.lock {
            values.insert(lock.clone(), target.next_version(lock, Some(before)));
        }
        match target
            .repo
            .update(&self.ctx.db, id, values, reach, None)
            .await?
        {
            Written::Saved(_) => Ok(()),
            Written::Outside => Err(Failure::OutsideRows),
            Written::NotFound | Written::Stale => Err(Failure::NotFound),
        }
    }
}
