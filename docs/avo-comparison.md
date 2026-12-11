# stationmaster compared with Avo

Read from the Avo 4.0 documentation and pricing page in December 2026, and
checked against this code. "Paid" means Avo sells it as an add-on.

## What matches

CRUD, search, sorting, filters (including custom ones), scopes, `belongs_to`,
`has_many`, many-to-many, computed fields, validations, custom actions with
forms, panels and tabs, file uploads, rich text, CSV export, history, dashboard
cards, menu groups, per-resource permissions, translations, custom field
components, generators.

## Gaps that stop real use

| Gap | Today | Avo |
|---|---|---|
| Limit which **rows** a user sees (tenant, owner) | Permissions are per resource: whoever may read a resource reads every row | Policy scopes, `index_query`, multitenancy |
| Pick among many records | `belongs_to` and many-to-many offer only the newest 500; older ones can't be chosen | 1,000 by default; search as you type (paid) |
| Create a related record from its parent | The `has_many` list on a record's page has no "New" button | Create and attach from the panel |
| Set values from the signed-in user on save | Only SeaORM's `before_save`, which doesn't know the user | Controller hooks |

## Gaps that limit what can be built

| Gap | Today | Avo |
|---|---|---|
| Hide or lock **fields** per user | A field is the same for everyone | `visible`, `disabled`, field policies (paid) |
| Primary keys | Integer `id` only | Any, including UUIDs and slugs |
| Default sort and page size | Newest first, 20 a page, fixed | Per resource, user-selectable page size |
| Custom pages | None | Custom tools |
| Display formatting | Only by writing a JavaScript component | `format_using` in Ruby |

## Gaps in convenience

- Search across all resources at once (paid in Avo)
- Field types: time, radio, badge, tags, key-value, code, Markdown, money,
  progress, several files in one field
- Warn before leaving a form with unsaved changes
- Dark mode

## Left out on purpose

Kanban, calendar and map views, notifications, comments, AI chat and MCP. They
are products of their own rather than part of administering records.

## Where stationmaster differs

Everything above that Avo sells separately (authorization, scopes, search) would
be part of the library. Declarations are checked when the app boots.

## Sources

- <https://docs.avohq.io/4.0/> (fields, field options, associations, actions,
  authorization, resources, controllers, search, filters, multitenancy,
  custom tools)
- <https://avohq.io/pricing>
