# Roadmap

The goal is the ideas of Rails' Avo for Loco: describe resources in code, get a
complete admin panel, and extend it without forking. No new release until this
list is done.

## Done

- Resources with create, read, update and delete
- Search, sorting, pagination
- Filters, including ranges of numbers, dates and times
- Your own filters
- History: who changed what, and when
- Rich text editor, with pictures
- `belongs_to` and `has_many`
- Computed fields
- Your own validations
- Scopes
- Field types: text, number, boolean, select, date, email, password, JSON
- Field options: help, placeholder, default, show or hide per page
- Custom actions, on one record or many, with a form if they need input
- Record titles
- Panels and tabs
- Your own field components
- CSV export
- Clearing out uploads that were never saved
- Menu groups and icons
- Dashboard with number and bar chart cards
- Many-to-many
- File uploads, with image previews
- Per-resource permissions
- Translations
- Generators

## To do

In order. The reasons are in [docs/avo-comparison.md](docs/avo-comparison.md).

1. Limit which rows each user sees
2. Search as you type in `belongs_to` and many-to-many
3. "New" on a `has_many` list, with the parent filled in
4. Hooks before and after saving, knowing the signed-in user
5. Hide or lock fields per user
6. Default sort and page size
7. UUID primary keys
8. Your own pages
9. Search across resources
10. More field types
