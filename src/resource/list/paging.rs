//! How a resource's list starts out: its order and the size of its pages.

use crate::resource::Resource;

/// Rows on a page unless the resource says otherwise.
const PER_PAGE: u64 = 20;
/// Sizes a user can switch between, besides the resource's own.
const PAGE_SIZES: [u64; 3] = [PER_PAGE, 50, 100];
/// Most rows a page may hold.
pub(crate) const MAX_PER_PAGE: u64 = 100;

impl Resource {
    /// List records by this column, smallest or first in the alphabet at the
    /// top, until the user sorts by another. Without it the newest come first.
    ///
    /// ```ignore
    /// .default_sort("name")
    /// ```
    #[must_use]
    pub fn default_sort(mut self, column: &str) -> Self {
        self.sort = Some((column.to_string(), false));
        self
    }

    /// The same, from the largest, latest or last.
    ///
    /// ```ignore
    /// .default_sort_desc("published_at")
    /// ```
    #[must_use]
    pub fn default_sort_desc(mut self, column: &str) -> Self {
        self.sort = Some((column.to_string(), true));
        self
    }

    /// Rows on a page of the list, from 1 to 100. It's 20 otherwise. Users can
    /// still switch to 20, 50 or 100.
    #[must_use]
    pub fn per_page(mut self, rows: u64) -> Self {
        self.per_page = Some(rows);
        self
    }

    /// The column the list is sorted by to begin with, and whether it
    /// descends.
    pub(crate) fn starting_sort(&self) -> (String, bool) {
        self.sort.clone().unwrap_or_else(|| {
            // Newest first. Random UUIDs don't say which that is.
            let dated = self.repo.is_uuid("id") && self.repo.nullable("created_at").is_some();
            let column = if dated { "created_at" } else { "id" };
            (column.to_string(), true)
        })
    }

    pub(crate) fn page_size(&self) -> u64 {
        self.per_page.unwrap_or(PER_PAGE)
    }

    /// Every size the user can pick, smallest first.
    pub(crate) fn page_sizes(&self) -> Vec<u64> {
        let mut sizes = PAGE_SIZES.to_vec();
        sizes.push(self.page_size());
        sizes.sort_unstable();
        sizes.dedup();
        sizes
    }
}
