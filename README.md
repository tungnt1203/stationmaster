# stationmaster

A declarative admin panel for Loco, in the spirit of Rails' Avo.

## Use it

1. Add the dependency:

```toml
stationmaster = { git = "https://github.com/tungnt1203/stationmaster" }
```

   The app needs Loco's `auth` and database features, and a `users` table with
   sign-in (Loco's SaaS starter has both).
2. Describe a resource (any SeaORM entity with an integer `id`):

```rust
Resource::new::<Entity, ActiveModel>("products", "Products")
    .field(Field::text("name", "Name").required().searchable().sortable())
    .field(Field::number("price", "Price").required().sortable())
    .field(Field::select("status", "Status", &[("draft", "Draft")]))
    .field(Field::textarea("description", "Description"))
    .field(Field::datetime("created_at", "Created").sortable())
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

## Fields

`text`, `textarea`, `number`, `boolean`, `select`, `datetime` (read-only),
`belongs_to`:

```rust
Field::belongs_to("category_id", "Category", "categories", "name")
```

The target must also be a registered resource. The panel refuses to delete a
row that another resource still points to.

Modifiers: `required`, `readonly`, `sortable`, `searchable`, `hide_on_index`.

## Not yet

`has_many`, filters, custom actions, file uploads, dashboards, per-resource
permissions.

## Working on the interface

`ui/dist` is committed and embedded in the crate. After editing `ui/src`:

```sh
cd ui && npm install && npm run build
```

See [loco_admin](https://github.com/tungnt1203/loco_admin) for a working app.
