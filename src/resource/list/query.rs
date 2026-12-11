//! What a list asks the database for.

use std::collections::HashMap;

use crate::{repo::Query, resource::Resource, Rows};

/// Keeps the row offset within what the database can take.
const MAX_PAGE: u64 = 1_000_000_000;

impl Resource {
    /// Turn the list page's `page`, `per_page`, `q`, `sort` and `dir`
    /// parameters into a query, using only the columns declared searchable or
    /// sortable.
    pub(crate) fn query(&self, params: &HashMap<String, String>) -> Query {
        let page = params
            .get("page")
            .and_then(|p| p.parse().ok())
            .unwrap_or(1)
            .clamp(1, MAX_PAGE);

        let searchable: Vec<String> = self
            .fields
            .iter()
            .filter(|f| f.searchable)
            .map(|f| f.key.clone())
            .collect();
        let search = params
            .get("q")
            .map(|q| q.trim())
            .filter(|q| !q.is_empty() && !searchable.is_empty())
            .map(|q| (q.to_string(), searchable));

        let sort = params
            .get("sort")
            .filter(|s| self.fields.iter().any(|f| f.sortable && f.key == **s))
            .map_or_else(
                || self.starting_sort(),
                |s| (s.clone(), params.get("dir").is_some_and(|d| d == "desc")),
            );
        let per_page = params
            .get("per_page")
            .and_then(|n| n.parse().ok())
            .filter(|n| self.page_sizes().contains(n))
            .unwrap_or_else(|| self.page_size());

        Query {
            page,
            per_page,
            search,
            sort,
            filters: Vec::new(),
            scope: None,
            // Whoever runs the query says what the user may reach.
            rows: Rows::None,
        }
    }
}
