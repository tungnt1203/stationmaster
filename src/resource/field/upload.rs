//! File fields. The column holds the file's path in the app's storage.

use std::{path::Path, time::SystemTime};

use loco_rs::app::AppContext;

use crate::resource::{Field, Kind, Resource};

impl Field {
    /// A file kept in the app's Loco storage. The column holds its path.
    ///
    /// ```ignore
    /// Field::file("attachment")
    /// ```
    pub fn file(key: &str) -> Self {
        Self::new(key, Kind::File)
    }
}

impl Resource {
    /// Where uploads for `field` go. Only paths under here can be saved in
    /// it, so nobody can point a record at some other file and download it.
    pub(crate) fn upload_folder(&self, field: &str) -> String {
        format!("stationmaster/{}/{field}/", self.repo.table())
    }

    /// Whether `path` has the shape of one this panel made for `field`:
    /// the folder, then one directory, then the file's name.
    pub(crate) fn is_upload(&self, field: &str, path: &str) -> bool {
        path.strip_prefix(&self.upload_folder(field))
            .and_then(|rest| rest.split_once('/'))
            .is_some_and(|(id, name)| {
                !id.is_empty()
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && safe_name(name) == name
            })
    }
}

impl Resource {
    /// Delete the file at `path` unless a row holds it in `field`. Says
    /// whether it did.
    pub(crate) async fn delete_if_unused(
        &self,
        ctx: &AppContext,
        field: &str,
        path: &str,
    ) -> Result<bool, String> {
        let holders = self
            .repo
            .count_where(&ctx.db, field, path.into())
            .await
            .map_err(|e| e.to_string())?;
        if holders > 0 {
            return Ok(false);
        }
        ctx.storage
            .delete(Path::new(path))
            .await
            .map_err(|e| e.to_string())?;
        Ok(true)
    }

    /// Delete uploads for `field` that no row holds and that were stored
    /// before `cutoff`. Returns how many went.
    pub(crate) async fn sweep_uploads(
        &self,
        ctx: &AppContext,
        field: &str,
        cutoff: SystemTime,
    ) -> Result<usize, String> {
        let folder = self.upload_folder(field);
        let entries = ctx
            .storage
            .list(Path::new(&folder), true)
            .await
            .map_err(|e| e.to_string())?;
        let mut deleted = 0;
        for entry in entries {
            // A file of unknown age might be seconds old, so it stays.
            let old = entry
                .last_modified
                .is_some_and(|at| SystemTime::from(at) <= cutoff);
            if !entry.is_dir
                && old
                && self.is_upload(field, &entry.path)
                && self.delete_if_unused(ctx, field, &entry.path).await?
            {
                deleted += 1;
            }
        }
        Ok(deleted)
    }
}

/// A file name that can't climb out of its folder or upset a file system.
pub(crate) fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    // Keep the end, where the extension is.
    let skip = cleaned.chars().count().saturating_sub(80);
    let short: String = cleaned.chars().skip(skip).collect();
    let short = short.trim_start_matches('.');
    if short.is_empty() {
        "file".to_string()
    } else {
        short.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_file_names_safe() {
        assert_eq!(safe_name("report.pdf"), "report.pdf");
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name("C:\\temp\\a b.txt"), "a_b.txt");
        assert_eq!(safe_name(".."), "file");
        assert_eq!(safe_name(".env"), "env");
        assert_eq!(safe_name("ảnh.png"), "ảnh.png");
        let long = format!("{}.png", "a".repeat(200));
        assert_eq!(safe_name(&long).len(), 80);
        assert!(safe_name(&long).ends_with(".png"));
    }
}
