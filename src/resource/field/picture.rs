//! Pictures inside formatted text.
//!
//! An `<img>` can't send a sign-in token, so these are served to anyone who has
//! the address, which holds a random id. They're kept apart from the files of
//! [`Field::file`], which are never served that way.

use std::{path::Path, time::SystemTime};

use loco_rs::app::AppContext;

use crate::resource::{Field, Resource};

/// Where the panel serves pictures.
const URL: &str = "/admin/pictures/";
/// Where they are in the app's storage.
const FOLDER: &str = "stationmaster-pictures/";

/// The kinds a picture may be, as its extension and content type. No SVG: it
/// can carry script.
const TYPES: [(&str, &str); 4] = [
    ("gif", "image/gif"),
    ("jpg", "image/jpeg"),
    ("png", "image/png"),
    ("webp", "image/webp"),
];

/// The extension for `content`, going by how it starts rather than by what the
/// file was called.
pub(crate) fn extension_of(content: &[u8]) -> Option<&'static str> {
    match content {
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some("gif"),
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', ..] => Some("png"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}

/// A picture the panel stored: `table/field/id/image.ext`.
#[derive(Debug, PartialEq)]
pub(crate) struct Picture<'a> {
    pub table: &'a str,
    pub field: &'a str,
    tail: &'a str,
    pub content_type: &'static str,
}

impl<'a> Picture<'a> {
    /// Reads `table/field/id/image.ext`, refusing anything else, so it can't
    /// name a file outside the pictures.
    pub(crate) fn parse(tail: &'a str) -> Option<Self> {
        let plain = |part: &str| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        };
        let mut parts = tail.split('/');
        let (table, field, id, file) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() || ![table, field, id].into_iter().all(plain) {
            return None;
        }
        let extension = file.strip_prefix("image.")?;
        let (_, content_type) = TYPES.iter().find(|(known, _)| *known == extension)?;
        Some(Self {
            table,
            field,
            tail,
            content_type,
        })
    }

    /// Reads the address of a picture, as it appears in the text.
    pub(crate) fn at(url: &'a str) -> Option<Self> {
        Self::parse(url.strip_prefix(URL)?)
    }

    pub(crate) fn url(&self) -> String {
        format!("{URL}{}", self.tail)
    }

    pub(crate) fn path(&self) -> String {
        format!("{FOLDER}{}", self.tail)
    }
}

impl Field {
    /// Let pictures be put into a [`Field::rich_text`], by dropping, pasting or
    /// picking them. PNG, JPEG, GIF and WebP, up to 10 MB.
    ///
    /// **Anyone with a picture's address can see it**, signed in or not, so
    /// that your own pages can show it. The address can't be guessed.
    ///
    /// ```ignore
    /// Field::rich_text("body").pictures()
    /// ```
    #[must_use]
    pub fn pictures(mut self) -> Self {
        self.pictures = true;
        self
    }
}

impl Resource {
    /// Delete pictures uploaded for `field` before `cutoff` that none of the
    /// `used_in` columns mentions. Returns how many went.
    pub(crate) async fn sweep_pictures(
        &self,
        ctx: &AppContext,
        field: &str,
        used_in: &[(&Resource, &str)],
        cutoff: SystemTime,
    ) -> Result<usize, String> {
        let folder = format!("{FOLDER}{}/{field}/", self.repo.table());
        let entries = ctx
            .storage
            .list(Path::new(&folder), true)
            .await
            .map_err(|e| e.to_string())?;
        let mut deleted = 0;
        'files: for entry in entries {
            let old = entry
                .last_modified
                .is_some_and(|at| SystemTime::from(at) <= cutoff);
            let Some(picture) = entry.path.strip_prefix(FOLDER).and_then(Picture::parse) else {
                continue;
            };
            if entry.is_dir || !old {
                continue;
            }
            // Text can be copied from one record or field to another.
            let url = picture.url();
            for (resource, column) in used_in {
                let holders = resource
                    .repo
                    .count_containing(&ctx.db, column, &url)
                    .await
                    .map_err(|e| e.to_string())?;
                if holders > 0 {
                    continue 'files;
                }
            }
            ctx.storage
                .delete(Path::new(&picture.path()))
                .await
                .map_err(|e| e.to_string())?;
            deleted += 1;
        }
        Ok(deleted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_pictures_by_their_content() {
        assert_eq!(extension_of(b"\x89PNG\r\n\x1a\nrest"), Some("png"));
        assert_eq!(extension_of(b"\xff\xd8\xff\xe0rest"), Some("jpg"));
        assert_eq!(extension_of(b"GIF89arest"), Some("gif"));
        assert_eq!(extension_of(b"RIFF\0\0\0\0WEBPrest"), Some("webp"));
        assert_eq!(extension_of(b"<svg onload=alert(1)>"), None);
        assert_eq!(extension_of(b"<html>"), None);
        assert_eq!(extension_of(b""), None);
    }

    #[test]
    fn reads_only_the_addresses_it_made() {
        let picture = Picture::at("/admin/pictures/posts/body/ab-12/image.png").unwrap();
        assert_eq!((picture.table, picture.field), ("posts", "body"));
        assert_eq!(
            picture.path(),
            "stationmaster-pictures/posts/body/ab-12/image.png"
        );
        for other in [
            "/admin/pictures/posts/body/ab/image.svg",
            "/admin/pictures/posts/body/ab/secret.png",
            "/admin/pictures/posts/body/../image.png",
            "/admin/pictures/posts/body/ab/image.png/more",
            "/admin/pictures/posts/body/ab/image.png?x=1",
            "/admin/pictures/posts/image.png",
            "https://evil.test/admin/pictures/posts/body/ab/image.png",
            "//evil.test/image.png",
        ] {
            assert_eq!(Picture::at(other), None, "{other}");
        }
    }
}
