# Conventions

## API

- **A resource is one admin page, not one table.** Several resources may share a
  table. Their names must be unique.
- **Declare what is shown.** Only declared fields can be read in forms or
  written. The CLI may guess; the library doesn't add fields by itself.
- **Infer what is harmless to get wrong.** Labels come from column names,
  `required` from `NOT NULL`, number limits from the column type. Each can be
  overridden.
- **Declare what can't be known.** `select` choices and `belongs_to` targets.
- **Builder style.** `Field::kind(key)` followed by modifiers.
- **Closed by default.** Without a rule that allows something, it's refused.
- **Fail at boot.** A wrong declaration stops `mount`, not a later request.

## Code

- `resource/` knows nothing about HTTP, `web/` only reads requests and shapes
  responses, database access goes through `repo.rs`.
- Inside `resource/`, code sits with what it's about: `field/` (kinds,
  validation, uploads, rich text), `list/` (filters, scopes, paging, export),
  `relations/` (foreign keys, many-to-many) and `access/` (who may reach what).
- Records are created, edited and deleted only through `write/`, which checks
  permissions, rows and fields, runs hooks and keeps the history. A new way of
  changing records calls it; it doesn't repeat those steps.
- Bad input is a 422 naming the field, never a 500.
- Text shown to users goes through i18n. `en.yml` and `vi.yml` have the same
  keys.
- A new field kind comes with its constructor, validation, interface and tests.
- After editing `ui/src`, rebuild and commit `ui/dist`.
