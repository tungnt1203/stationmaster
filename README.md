# stationmaster

A declarative admin panel for Loco, in the spirit of Rails' Avo.

## Quick start

In a Loco app created with the SaaS starter:

```sh
cargo install --git https://github.com/tungnt1203/stationmaster stationmaster-cli

cargo stationmaster install            # add the panel to the app
cargo stationmaster resource product   # manage a table
ADMIN_EMAILS=you@example.com cargo loco start
```

Open `/admin` and sign in with that email. If you have no account yet:

```sh
curl localhost:5150/api/auth/register -H 'Content-Type: application/json' \
  -d '{"name":"You","email":"you@example.com","password":"change-me"}'
```

`resource` reads the model in `src/models/_entities/` and writes
`src/admin/<table>.rs`, guessing each field from its column type. Edit that file
to change labels or options. For a `category_id` dropdown, add `category`
first. Columns that look secret (passwords, tokens) are left out.

## Set it up by hand

1. Add the dependency:

```toml
stationmaster = { git = "https://github.com/tungnt1203/stationmaster" }
```

   The app needs Loco's `auth` and database features, and a `users` table with
   sign-in (Loco's SaaS starter has both).
2. Describe a resource (any SeaORM entity with an integer or [UUID](#uuid-ids)
   `id`):

```rust
Resource::new::<Entity, ActiveModel>("products", "Products")
    .field(Field::text("name").searchable().sortable())
    .field(Field::number("price").sortable())
    .field(Field::select("status", &[("draft", "Draft")]).filterable())
    .field(Field::textarea("description"))
    .field(Field::datetime("created_at").label("Created").sortable())
```

3. Mount it in `impl Hooks for App`:

```rust
async fn after_routes(router: axum::Router, ctx: &AppContext) -> Result<axum::Router> {
    Station::new("My App")
        .resource(products::resource())
        .authorize(is_admin) // async fn(AppContext, user_pid: String) -> bool
        .mount(router, ctx)
}
```

4. Open `/admin`. Sign-in uses the app's `POST /api/auth/login`. Without
   `authorize`, nobody is let in.

## UUID ids

A table with a UUID `id` works like any other, relations included. Nothing to
configure. Two things to know:

- Something has to make the id of a new record: a default in the database, or
  your entity's `ActiveModelBehavior`:

  ```rust
  impl ActiveModelBehavior for ActiveModel {
      fn new() -> Self {
          Self {
              id: Set(Uuid::new_v4()),
              ..ActiveModelTrait::default()
          }
      }
  }
  ```

- Random ids don't say which record is newest, so lists go by `created_at` if
  the table has it.

## Fields

`text`, `textarea`, `rich_text`, `number`, `boolean`, `select`, `date`,
`datetime` (read-only), `email`, `json`, `password` and `belongs_to`:

```rust
Field::belongs_to("category_id", "categories", "name")
```

A password needs the function that hashes it. The stored value is never sent to
the browser, and leaving the input blank keeps it:

```rust
Field::password("password", |plain| {
    loco_rs::hash::hash_password(plain).map_err(|e| e.to_string())
})
```

A `belongs_to` or many-to-many field offers a plain list while there are fewer
than 50 records to pick from, then lets the user type to search them by the
column shown, or by id.

The target must also be a registered resource. The panel refuses to delete a
row that another resource still points to.

Modifiers: `label`, `required`, `optional`, `readonly`, `sortable`,
`searchable`, `filterable`, `hide_on_index`, `hide_on_show`, `hide_on_form`,
`help`, `placeholder`, `default`:

```rust
Field::text("sku").placeholder("ABC-123").help("Printed on the box")
Field::boolean("active").default(true)
```

A field hidden from the form is never written by the panel, apart from its
default on new records. Translate hints under `resources.products.help.sku` and
`resources.products.placeholders.sku`.

Labels come from column names (`category_id` reads "Category"). Fields on
`NOT NULL` columns are required unless marked `optional`; checkboxes never are.
See [CONVENTIONS.md](CONVENTIONS.md).

To list those rows on the target's own page, add `has_many` to it:

```rust
// in the `categories` resource
.has_many("products", "category_id")
```

That list has a **New** button, which opens the form with this record already
chosen and locked, as long as the field is on the form.

## Record titles

Pages call a record `Products #12` unless you name a column for it:

```rust
products::resource().title("name")
```

## Many-to-many

Tie a record to any number of others through a join table, such as one made by
`cargo loco generate migration CreateJoinTableProductsAndTags`:

```rust
use crate::models::_entities::product_tags;

Field::many_to_many::<product_tags::Entity, product_tags::ActiveModel>(
    "tags",                       // a name for the field
    "tags",                       // the other resource
    "name",                       // its column to show
    ("product_id", "tag_id"),     // this record's key, then the other's
)
```

The form shows a checkbox per record, with a search box once there are many. A
linked record can't be deleted; deleting
the one that declares the field removes its links.

## Files

```rust
Field::file("attachment") // a text column, holding the file's path
```

Files go to your app's [Loco storage](https://loco.rs/docs/the-app/storage/),
which does nothing until you set it up in `impl Hooks for App`:

```rust
use loco_rs::storage::{self, Storage};

async fn after_context(ctx: AppContext) -> Result<AppContext> {
    let store = storage::drivers::local::new_with_prefix("uploads")?;
    Ok(ctx
        .into_builder()
        .storage(Storage::single(store).into())
        .build())
}
```

Images (PNG, JPEG, GIF, WebP, AVIF) are previewed in the list, on the record's
page and in the form. Uploads are limited to 10 MB and clicking one downloads
it rather than opening it in the browser.

When a record is deleted, or its file replaced or removed, the panel deletes
the old file, unless another record still holds it. It only deletes files it
uploaded itself.

A file is left behind if its form is never saved, or if the record is changed
outside the panel's create, edit and delete. Clear those out with a task:

```rust
// src/tasks/clean_uploads.rs
use std::time::Duration;

use loco_rs::{prelude::*, task::Vars};

pub struct CleanUploads;

#[async_trait]
impl Task for CleanUploads {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "clean_uploads".to_string(),
            detail: "Delete uploads no record holds".to_string(),
        }
    }

    async fn run(&self, ctx: &AppContext, _vars: &Vars) -> Result<()> {
        // Newer files may belong to a form that's still open.
        let day = Duration::from_secs(24 * 60 * 60);
        let deleted = crate::admin::station().delete_unused_uploads(ctx, day).await?;
        println!("Deleted {deleted} files");
        Ok(())
    }
}
```

Add `pub mod clean_uploads;` to `src/tasks/mod.rs` and
`tasks.register(tasks::clean_uploads::CleanUploads);` to `register_tasks` in
`src/app.rs`, then run `cargo loco task clean_uploads`, by hand or on a
schedule. Don't share the storage with another database: its files would look
unused.

## Panels and tabs

Group a long record into headed panels, or tabs:

```rust
Resource::new::<Entity, ActiveModel>("products", "Products")
    .field(Field::text("name"))
    .panel("Pricing", [Field::number("price"), Field::number("cost")])
    .tab("Description", [Field::textarea("description")])
    .tab("Media", [Field::file("photo")])
```

Fields outside any group come first, then panels, then the tabs. Translate their
names under `resources.products.sections.Pricing`.

## Your own components

When a field should look or behave differently, draw it with your own
JavaScript. No build step, and nothing to fork:

```rust
// In the resource. The default matches what the slider starts at.
Field::number("rating").component("stars").default(3)

Station::new("My App").script(include_str!("admin.js"))
```

```js
// admin.js
stationmaster.field('stars', {
  // In the list and on the record's page.
  show(el, value) {
    el.textContent = '★'.repeat(value);
  },
  // In the form. Call `onChange` with the new value.
  edit(el, value, onChange) {
    const input = document.createElement('input');
    input.type = 'range';
    input.min = 1;
    input.max = 5;
    input.value = value ?? 3;
    input.oninput = () => onChange(Number(input.value));
    el.append(input);
  },
});
```

Leave out `show` or `edit` to keep the built-in one. The field's kind still
decides what may be saved, so the server checks a `number` as before. A `json`
field's value is its text while being edited. Both also get a last argument with
`field`, and `show` with the whole `record`. Set text with `textContent`, not
`innerHTML`: values come from your database. The script is public, so keep
secrets out of it.

## Export

```rust
products::resource().exportable()
```

The list gets an **Export CSV** button for anyone who may read it. It downloads
every row matching the current search, filters and scope, in the current order,
up to 10,000. Foreign keys and choices are written by name, and passwords are
left out.

## Hooks

Run your own code around saving and deleting. Every hook knows who is signed
in.

```rust
use stationmaster::Resource;

posts::resource()
    // Before: fill in or change what gets written, or say why not.
    .before_save(|mut post| async move {
        let title = post.values.get("title").and_then(|t| t.as_str());
        if let (true, Some(slug)) = (post.is_new(), title.map(slugify)) {
            post.set("slug", slug);
        }
        post.set("updated_by", post.user_pid.clone());
        Ok(post)
    })
    // After: the record is saved, so an error here is only logged.
    .after_save(|post| async move {
        clear_cache(&post.ctx, &post.record["slug"]).await
    })
```

`values` holds the columns about to be written, already checked against the
form; a `PATCH` holds only the ones sent. `before` is the record as stored, or
`None` for a new one. `set` can write any column of the table, whether or not it
is a field. Returning `Err("…")` saves nothing and shows the message on the form.

Deleting has its own pair:

```rust
orders::resource()
    .before_delete(|order| async move {
        if order.record["status"] == "paid" {
            return Err("A paid order can't be deleted".into());
        }
        Ok(())
    })
    .after_delete(|order| async move { clear_cache(&order.ctx, &order.record["id"]).await })
```

Hooks run when the panel creates, edits or deletes a record, not for custom
actions. For rules that must hold however a row is written, use SeaORM's
`ActiveModelBehavior`.

## Trash

To make deleting undoable, name a nullable timestamp column:

```rust
products::resource().soft_delete("deleted_at")
```

Deleting then only sets the column. The list gets a **Trash** button, where
records can be restored or deleted forever, one at a time or many at once.

Records in the trash are left out of lists, search, exports, `has_many` lists
and dropdowns, and can't be edited or acted on. Records that already point at
one keep doing so.

Only deleting forever removes files, and is refused while other records still
use this one. Until then, a record in the trash still counts for `unique`.

Restoring needs `Update`, deleting forever needs `Delete`. The delete hooks run
both times; in `before_delete`, the column tells which it is.

Over the API: `GET ...?trashed=1` lists the trash, `POST .../{id}/restore`
restores, and `DELETE .../{id}?forever=1` deletes for good.

Queries you write yourself, such as dashboard cards, still see everything.

## Edit conflicts

Two people open the same record; both save. Without this, the second save
silently undoes the first. Name a column that tells versions apart:

```rust
products::resource().lock_version("updated_at")
```

The second person is then told what changed while they were editing, and chooses
to load that version or save theirs over it.

The column is a timestamp, set on every save, or an integer, counted up on every
save. The panel writes it, so it can't be a field the form edits.

Over the API, records come with `_version`. Send it back with a `PUT` or `PATCH`
and an out-of-date one is refused with status 409; without it nothing is
checked.

Only changes that move the column are noticed. If your own code writes the
table, custom actions included, have it move the column too.

## History

See who changed what, and when:

```sh
cargo stationmaster history   # with your database running
```

That creates an `admin_changes` table and adds it to your panel:

```rust
Station::new("My App")
    .history::<admin_changes::Entity, admin_changes::ActiveModel>()
    .user_name(user_name) // async fn(AppContext, user_pid: String) -> Option<String>
```

Each record's page then lists its last 50 events: created, edited (with the old
and new values), or an action run on it. A password is only noted as changed.
Only what's done through the panel is recorded, and deleting a record keeps its
rows in the table, though there's no page left to show them.

Records with UUID ids need `subject_id` to be a string column. The command makes
it one; a table made by an earlier version has a number there, so change its
type first.

## Rich text

```rust
Field::rich_text("body") // a text column, holding HTML
```

The form gets an editor with headings, bold, italic, strikethrough, links,
quotes, code and lists. The record's page shows the result; the list, CSV export
and history show its words.

The server keeps only that formatting, both when saving and when reading, so a
script can't hide in the column even if something else wrote it. Links must be
`http`, `https` or `mailto`, and open in a new tab. Saving a record through the
panel therefore drops any other markup the column held, such as tables.

If your own pages print this column, clean it there too: other code may write to
it.

### Pictures

```rust
Field::rich_text("body").pictures()
```

Drop, paste or pick a PNG, JPEG, GIF or WebP of up to 10 MB. It's kept in the
app's Loco storage (see [Files](#files) to set one up) and the HTML holds its
address, `/admin/pictures/…`, so your own pages can show it as it is.

**Anyone with that address can see the picture**, signed in or not. The address
holds a random id and can't be guessed. Don't turn this on for text whose
pictures must stay private.

Pictures from other sites are dropped, and so are captions. A picture no text
shows any more is deleted by `delete_unused_uploads`, like an abandoned upload.

## Order and page size

A list shows the newest records first, 20 to a page. Change either:

```rust
products::resource()
    .default_sort("name")       // or .default_sort_desc("published_at")
    .per_page(50)
```

The column needn't be a field. Users can still sort by any `sortable` column and
switch between page sizes.

What a list is showing (search, filters, scope, sorting, page) is kept in its
address, so it survives a reload and can be sent to someone else.

## Edit many at once

Say which fields may be changed on many records together:

```rust
products::resource().bulk_editable(&["status", "category_id", "price"])
```

Select rows in the list, press **Edit**, tick what to change and save. Each
record is saved as if edited by itself, so permissions, `rows`, validations,
hooks and history all apply. Records that can't take the change are listed with
the reason; the others are saved.

Fields that are read-only, `unique`, passwords, files or rich text can't be
listed. One edit covers at most 500 records.

## Search everything

Press **⌘K** (**Ctrl K**) to search every resource that has a `searchable`
field. Results are grouped by resource, a few of each, and typing a number also
finds the record with that id.

People only find what they could see anyway: their resources, their `rows`,
their fields. Records are named by the resource's `title`, else by its first
searchable field.

To leave a resource out:

```rust
logs::resource().hide_from_global_search()
```

## Menu

Group resources under headings and give them an emoji:

```rust
products::resource().group("Shop").icon("📦")
```

## Dashboard

Add cards and the panel opens on a dashboard. A card runs your own query:

```rust
use stationmaster::Card;

Station::new("My App")
    .card(Card::value("users", "Users", |ctx| async move {
        users::Entity::find().count(&ctx.db).await.map_err(|e| e.to_string())
    }))
    .card(Card::bars("by_status", "Products by status", |ctx| async move {
        Ok(vec![("Draft".into(), 3.0), ("Published".into(), 12.0)])
    }))
```

Everyone let into the panel sees every card. Limit one with
`.authorize(|ctx, user_pid| async move { ... })`. Translate headings under
`groups.Shop` and card titles under `cards.users`.

## Your own pages

For a report or a tool that isn't a table, add a page. Your server code loads
the data:

```rust
use serde_json::json;
use stationmaster::Page;

Station::new("My App")
    .page(
        Page::new("sales", "Sales report")
            .icon("📈")
            .load(|request| async move {
                let year = request.params.get("year").cloned();
                sales_in(&request.ctx, year).await.map_err(|e| e.to_string())
            }),
    )
    .script(include_str!("admin.js"))
```

and your JavaScript draws it, under the same key:

```js
// admin.js
stationmaster.page('sales', {
  render(el, data, { reload }) {
    const total = document.createElement('p');
    total.textContent = `Total: ${data.total}`;
    const lastYear = document.createElement('button');
    lastYear.className = 'btn';
    lastYear.textContent = '2025';
    // Loads again, with these as `request.params`.
    lastYear.onclick = () => reload({ year: '2025' });
    el.append(total, lastYear);
  },
});
```

`render` may return a function, called before the page is drawn again or left.
Set text with `textContent`, not `innerHTML`: your data may hold what users
typed.

Everyone let into the panel sees every page. Limit one with
`.authorize(|ctx, user_pid| async move { ... })`: a page runs your own queries,
so resource permissions don't apply to it by themselves. `.group("Shop")` puts
it under a menu heading with resources of that group, and `pages.sales` in a
locale file translates its name.

## Filters

Mark a field and the list gets a filter for it:

```rust
Field::select("status", &[("draft", "Draft")]).filterable() // a dropdown
Field::number("price").filterable()                         // from … to …
Field::datetime("created_at").filterable()                  // from … to …
```

`select`, `boolean` and `belongs_to` fields get a dropdown; `number`, `date` and
`datetime` fields get a range, either end of which may be left empty. Filters
combine with each other and with search. In the API they're `f.` parameters:
`?f.status=draft&f.price.from=10&f.created_at.to=2026-01-31`.

### Your own filters

When one column isn't enough, write the condition yourself. The user picks from
a dropdown, or types:

```rust
use sea_orm::{ColumnTrait, Condition};
use stationmaster::CustomFilter;

products::resource()
    .filter(CustomFilter::select(
        "stock",
        "Stock",
        &[("out", "Sold out"), ("low", "Running low")],
        |value| match value {
            "out" => Condition::all().add(products::Column::Stock.eq(0)),
            _ => Condition::all().add(products::Column::Stock.between(1, 5)),
        },
    ))
    .filter(CustomFilter::text("sku", "SKU starts with", |text| {
        Condition::all().add(products::Column::Sku.starts_with(text))
    }))
```

A dropdown only ever passes one of its choices. Typed text is whatever the user
wrote: give it to the database as a value, as above, never as part of raw SQL.
Translate the name with `resources.products.filters.stock`, and the choices with
`resources.products.options.stock.out`.

## Validations

The common rules are ready-made:

```rust
Field::text("sku").unique().min_len(3).max_len(20).pattern(r"^[A-Z0-9-]+$")
Field::text("slug").unique_within("shop_id")
Field::number("quantity").min(0).max(999)
```

| Rule | For | Refuses |
|---|---|---|
| `min_len`, `max_len` | text, email, password | too few or too many characters |
| `pattern` | text, email, password | text the regular expression doesn't match; anchor it with `^` and `$` to match the whole value |
| `min`, `max` | numbers | numbers outside the range (the ends are allowed) |
| `unique` | text, numbers, select, date, `belongs_to` | a value another record already has |
| `unique_within(column)` | the same | the same, counting only records that share `column` |

Errors show under the input, in the user's language. Blank values are left to
`required`. A rule that makes no sense, such as a broken pattern, stops the app
at boot.

`unique` counts every record, including ones the user can't see. It checks just
before saving, so keep a unique index in the database too: that's what stops two
people saving the same value at once. The index's refusal shows under the field
as well.

For anything else, write the rule yourself:

```rust
Field::number("price").validate(|price| {
    if price.as_i64() > Some(0) {
        Ok(())
    } else {
        Err("Price must be above zero".into())
    }
})
```

To translate a message, return a key from your locale files, such as
`errors.price_too_low`.

## Scopes

Tabs above a list, each showing the rows that match a condition:

```rust
use sea_orm::{ColumnTrait, Condition};

products::resource().scope("published", "Published", || {
    Condition::all().add(products::Column::Status.eq("published"))
})
```

Translate the tab with `resources.products.scopes.published`. A scope is a
shortcut, not a permission: the "All" tab still shows every row.

## Computed fields

A value made from the record rather than stored in it:

```rust
Field::computed("total", |record| {
    let price = record["price"].as_i64().unwrap_or(0);
    (price * record["stock"].as_i64().unwrap_or(0)).into()
})
```

It's read-only, and can't be sorted, searched or filtered.

## Actions

Buttons that run your own code on the records picked in the list, or on the one
being viewed:

```rust
use stationmaster::CustomAction;

products::resource().action(
    CustomAction::new("publish", "Publish", |ctx, ids| async move {
        publish(&ctx.db, &ids).await.map_err(|e| e.to_string())?;
        Ok(format!("Published {}", ids.len()))
    })
    .confirm(), // ask "are you sure?" first
)
```

To ask for something first, use `with_input` and add fields. They're checked
like any other, and arrive by key:

```rust
CustomAction::with_input("reject", "Reject", |ctx, ids, input| async move {
    let reason = input["reason"].as_str().unwrap_or_default();
    reject(&ctx.db, &ids, reason).await.map_err(|e| e.to_string())?;
    Ok("Rejected".into())
})
.field(Field::textarea("reason").required())
```

To know who pressed the button, use `with_context`:

```rust
CustomAction::with_context("approve", "Approve", |action| async move {
    approve(&action.ctx.db, &action.ids, &action.user_pid)
        .await
        .map_err(|e| e.to_string())?;
    Ok("Approved".into())
})
```

It also has `locale`, the request's `headers` (without its credentials) and
what was typed, as `input`.

`ids` is a list of [`Id`](#uuid-ids), which goes straight into a query:
`Column::Id.is_in(ids)`. Where you need the plain value, use `id.as_i64()` or
`id.as_uuid()`.

The returned text is shown to the user, as success for `Ok` and as an error for
`Err`. Running an action needs the `Update` permission; change that with
`.requires(Action::Delete)`. Translate its label with
`resources.products.actions.publish`.

## Permissions

`Station::authorize` decides who gets into the panel. To limit what they can do
with one resource, give it a rule:

```rust
use stationmaster::Action;

// Everyone may look, only owners may change things.
products::resource().authorize(|ctx, user_pid, action| async move {
    action == Action::Read || is_owner(&ctx, &user_pid).await
})
```

The actions are `Read`, `Create`, `Update` and `Delete`. A resource without a
rule allows all of them. Without `Read`, a resource is invisible: it leaves the
menu, other resources stop showing its names, and writing to it is refused too.

### Per record

When the answer depends on what the record holds, look at it:

```rust
orders::resource().authorize_record(|_ctx, _user_pid, action, order| async move {
    // Paid orders stay.
    action != Action::Delete || order["status"] != "paid"
})
```

It's asked before a record is edited (`Update`) or deleted (`Delete`), and
before a custom action runs on it (with what the action requires). The resource
rule above must allow it too.

The record stays visible; its buttons that wouldn't work are left out, and the
API refuses with status 403. An action run on many records skips the ones it may
not touch and says how many. To hide records altogether, use `rows`, below.

Lists ask about every row they show, so keep the rule quick.

## Rows per user

Permissions say what someone may do with a resource. `rows` says **which
records**: one shop's orders, or an author's own posts.

```rust
use sea_orm::{ColumnTrait, Condition};
use stationmaster::Rows;

orders::resource().rows(|ctx, user_pid| async move {
    match shop_of(&ctx, &user_pid).await {
        Some(shop) => Condition::all().add(orders::Column::ShopId.eq(shop)).into(),
        None => Rows::None,
    }
})
```

Return a condition, `Rows::All` or `Rows::None`. Rows outside it don't exist as
far as that user can tell:

- They're left out of lists, search, exports, dropdowns and `has_many` lists,
  and opening, editing, deleting or acting on one answers "not found".
- A record can't be created or edited so that it ends up outside.
- A record that already points at one keeps doing so when saved, without its
  name being shown.

Your own queries aren't limited: dashboard cards, and whatever a custom action
looks up besides the records it was given. Nor are
[pictures](#pictures) in rich text, which anyone with the address can see.

## Fields per user

Hide a field from some users, or let them see it without changing it:

```rust
use loco_rs::app::AppContext;
use stationmaster::Field;

async fn manager(ctx: AppContext, user_pid: String) -> bool {
    is_manager(&ctx, &user_pid).await
}

// only managers know the cost
Field::number("cost").visible_if(manager)
// everyone sees the price, only managers change it
Field::number("price").editable_if(manager)
```

To anyone else a hidden field doesn't exist: it's left off every page, export
and history entry, can't be searched, sorted or filtered by, and is ignored if
sent. A field they may not edit is like a `readonly` one.

When such a user creates a record, a column that can't be empty needs a default
from the database or from [`before_save`](#hooks).

## Languages

English by default. `en` and `vi` are built in.

```rust
Station::new("My App").locale("vi")            // one language
Station::new("My App").locales(&["vi", "en"])  // with a switcher; first is the default
```

Each request uses the language picked in the switcher or with `/admin?locale=en`,
else the browser's `Accept-Language`, else the default.

Your app's files in `config/locales/` can translate labels, change any message
from [`locales/en.yml`](locales/en.yml), or add a language. For English, the
panel reads `en.yml` and every `*.en.yml`, so you can keep one file per
resource (`products.en.yml`). There's no top-level `en:` key.

```yaml
resources:
  products:
    label: Products
    fields:
      name: Name
      price: Price
    options:
      status:
        draft: Draft
        published: Published
```

Anything not translated shows the label written in code, and missing messages
fall back to English.

## Tests

```sh
cargo test
```

## Working on the interface

`ui/dist` is committed and embedded in the crate. After editing `ui/src`:

```sh
cd ui && npm install && npm run build
```

See [loco_admin](https://github.com/tungnt1203/loco_admin) for a working app.

## License

Copyright (c) 2026 tungnt1203.

Licensed under either the [MIT license](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE), at your option.

Unless you state otherwise, any contribution you submit for inclusion in this
project is licensed the same way, without any additional terms.
