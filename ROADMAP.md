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
- Validations: length, range, pattern, unique, and your own
- Edit conflicts: a save never silently undoes another
- Permissions per record
- Trash: restore what was deleted
- Search across resources
- Your own pages
- Edit many records at once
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
- Limit which rows each user sees
- Search as you type in `belongs_to` and many-to-many
- "New" on a `has_many` list, with the parent filled in
- Hooks before and after saving, knowing the signed-in user
- Hide or lock fields per user
- Default sort and page size
- UUID primary keys
- Hooks around deleting, and actions that know who runs them
- Lists that keep their search and filters in the address
- Translations
- Generators

## To do

In order. The reasons are in [docs/avo-comparison.md](docs/avo-comparison.md).

1. More field types
