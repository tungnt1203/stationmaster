# Roadmap

The goal is the ideas of Rails' Avo for Loco: describe resources in code, get a
complete admin panel, and extend it without forking. No new release until this
list is done.

## Done

- Resources with create, read, update and delete
- Search, sorting, pagination, filters
- `belongs_to` and `has_many`
- Computed fields
- Your own validations
- Scopes
- Field types: text, number, boolean, select, date, email, password, JSON
- Field options: help, placeholder, default, show or hide per page
- Custom actions, on one record or many, with a form if they need input
- Record titles
- Menu groups and icons
- Dashboard with number and bar chart cards
- Many-to-many
- File uploads
- Per-resource permissions
- Translations
- Generators

## Before a release

- Try it in a real Loco app, with PostgreSQL and local file storage
- Clean up files left behind when a record is deleted or its file replaced
