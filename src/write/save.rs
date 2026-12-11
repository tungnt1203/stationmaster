//! Creating and editing.

use serde_json::{Map, Value};

use super::{Actor, Failure};
use crate::{
    repo::Written,
    resource::{relations, Link, Write},
    Action, Id, Resource,
};

/// Many-to-many ids taken out of the input, by the link that stores them.
type Links<'a> = Vec<(&'a Link, Vec<Id>)>;

impl Actor<'_> {
    /// Create a record of the resource called `name`, and return it as stored.
    pub(crate) async fn create(
        &self,
        name: &str,
        input: &Map<String, Value>,
    ) -> Result<Value, Failure> {
        let resource = &*self.resource(name, Action::Create).await?;
        let whole = self.whole(resource)?;
        let mut input = self.checked(resource, input, Write::Create, None).await?;
        let links = take_links(resource, &mut input);
        let input = resource.saving(self.ctx, self.pid, None, input).await?;
        self.check_unique(whole, &input, None).await?;
        let mut input = input;
        if let Some(column) = &whole.lock {
            input.insert(column.clone(), whole.next_version(column, None));
        }
        let reach = self.rows(resource).await;
        let columns: Vec<String> = input.keys().cloned().collect();
        let row = resource
            .repo
            .create(&self.ctx.db, input, &reach)
            .await
            .map_err(|e| self.write_failed(whole, &columns, e))?
            .ok_or(Failure::OutsideRows)?;
        let row = self.save_links(whole, row, links).await?;
        if let Some(id) = Id::from_json(&row["id"]) {
            self.note(resource, id, "create", None).await;
        }
        resource.saved(self.ctx, self.pid, None, &row).await;
        Ok(row)
    }

    /// Edit record `id`, replacing it or patching it as `write` says, and
    /// return it as stored. A `_version` in the input is the version the user
    /// was looking at.
    pub(crate) async fn update(
        &self,
        name: &str,
        id: &str,
        input: &Map<String, Value>,
        write: Write,
    ) -> Result<Value, Failure> {
        let resource = &*self.resource(name, Action::Update).await?;
        // History and clean-up cover every field: a hook may write one the
        // user can't.
        let whole = self.whole(resource)?;
        let id = resource.id(id).ok_or(Failure::NotFound)?;
        let reach = self.rows(resource).await;
        // What the record held before: to note what changed, and to clear out
        // files it lets go of.
        let mut before = resource
            .repo
            .find(&self.ctx.db, id, &reach)
            .await?
            .ok_or(Failure::NotFound)?;
        // What's in the trash is restored before it's changed.
        if whole.trashed(&before) {
            return Err(Failure::RecordNotAllowed);
        }
        self.check_record(resource, Action::Update, &before).await?;
        relations::load_links(&self.ctx.db, whole, std::slice::from_mut(&mut before)).await?;
        let expected = whole.lock.as_deref().and_then(|column| {
            let seen = input.get("_version").filter(|v| !v.is_null())?;
            Some((column, seen.clone()))
        });
        // Said before anything else: what's wrong with the input may not be,
        // once they've seen the record as it is now.
        if matches!(&expected, Some((column, seen)) if before[*column] != *seen) {
            return Err(Failure::Stale);
        }
        let mut input = self.checked(resource, input, write, Some(&before)).await?;
        let links = take_links(resource, &mut input);
        let input = resource
            .saving(self.ctx, self.pid, Some(&before), input)
            .await?;
        self.check_unique(whole, &input, Some((id, &before)))
            .await?;
        let mut input = input;
        if let Some(column) = &whole.lock {
            if !input.is_empty() || !links.is_empty() {
                input.insert(column.clone(), whole.next_version(column, Some(&before)));
            }
        }
        // A patch with nothing to change just returns the record.
        let row = if input.is_empty() {
            resource
                .repo
                .find(&self.ctx.db, id, &reach)
                .await?
                .ok_or(Failure::NotFound)?
        } else {
            let columns: Vec<String> = input.keys().cloned().collect();
            let expected = expected.as_ref().map(|(column, seen)| (*column, seen));
            match resource
                .repo
                .update(&self.ctx.db, id, input, &reach, expected)
                .await
                .map_err(|e| self.write_failed(whole, &columns, e))?
            {
                Written::Saved(row) => row,
                Written::NotFound => return Err(Failure::NotFound),
                Written::Outside => return Err(Failure::OutsideRows),
                Written::Stale => return Err(Failure::Stale),
            }
        };
        let row = self.save_links(whole, row, links).await?;
        self.discard(whole, &before, Some(&row)).await;
        let changes = whole.changes(&before, &row);
        if !changes.is_empty() {
            self.note(resource, id, "update", Some(changes)).await;
        }
        resource.saved(self.ctx, self.pid, Some(before), &row).await;
        Ok(row)
    }

    /// Validate a submitted record, including what its foreign keys point to.
    /// `before` is the record being changed.
    async fn checked(
        &self,
        resource: &Resource,
        input: &Map<String, Value>,
        write: Write,
        before: Option<&Value>,
    ) -> Result<Map<String, Value>, Failure> {
        let mut input = resource
            .validate(input, self.messages, write)
            .map_err(Failure::Invalid)?;
        let targets = self.target_rows(resource).await;
        let all = &self.station.resources;
        let missing = relations::missing_references(
            &self.ctx.db,
            all,
            resource,
            &input,
            &targets,
            before,
            self.messages,
        )
        .await?;
        if !missing.is_empty() {
            return Err(Failure::Invalid(missing));
        }
        if let Some(before) = before {
            relations::keep_unseen(&self.ctx.db, all, resource, &targets, before, &mut input)
                .await?;
        }
        Ok(input)
    }

    /// Write the links of a just-saved row, and return it with them.
    async fn save_links(
        &self,
        resource: &Resource,
        mut row: Value,
        links: Links<'_>,
    ) -> Result<Value, Failure> {
        if let Some(id) = Id::from_json(&row["id"]) {
            for (link, ids) in links {
                link.0.set(&self.ctx.db, id, &ids).await?;
            }
        }
        relations::load_links(&self.ctx.db, resource, std::slice::from_mut(&mut row)).await?;
        Ok(row)
    }
}

/// Pull the many-to-many ids out of validated input: they aren't columns.
fn take_links<'a>(resource: &'a Resource, input: &mut Map<String, Value>) -> Links<'a> {
    resource
        .fields
        .iter()
        .filter_map(|field| {
            let link = field.link.as_ref()?;
            let value = input.remove(&field.key)?;
            let ids = value.as_array()?.iter().filter_map(Id::from_json).collect();
            Some((link, ids))
        })
        .collect()
}
