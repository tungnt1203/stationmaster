//! Kinds of field, and how a record is laid out.

use axum::{http::StatusCode, Router};
use loco_rs::app::AppContext;
use sea_orm::{ConnectionTrait, DbBackend, EntityTrait, Schema};
use serde_json::{json, Value};
use stationmaster::{Field, Resource, Station};

use crate::support::{
    accounts, app_with, categories, context, documents, page, products, products_resource,
    renamable, station, App, DOCUMENTS, PRODUCTS,
};

#[tokio::test]
async fn computed_fields_are_worked_out_and_never_written() {
    let resource = products_resource().field(Field::computed("double", |record| {
        (record["price"].as_i64().unwrap_or(0) * 2).into()
    }));
    let app = app_with(resource).await;
    let (status, created) = app
        .post(
            PRODUCTS,
            json!({ "name": "Mouse", "price": 21, "status": "draft", "double": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["double"], 42);
    let url = format!("{PRODUCTS}/{}", created["id"]);
    assert_eq!(app.get(&url).await.1["double"], 42);
    assert_eq!(app.get(PRODUCTS).await.1["rows"][0]["double"], 42);
    let (_, patched) = app.patch(&url, json!({ "price": 5 })).await;
    assert_eq!(patched["double"], 10);
}

#[tokio::test]
async fn undeclared_columns_never_leave_the_server() {
    // Only the name is declared; `price` and `status` stay private.
    let narrow = Resource::new::<products::Entity, products::ActiveModel>("narrow", "Narrow")
        .field(Field::text("name"));
    let ctx = context().await;
    let router = station()
        .resource(narrow)
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    let id = app.product("Mouse", 1).await;
    let url = "/admin/api/resources/narrow";
    let expected = json!({ "id": id, "name": "Mouse" });

    assert_eq!(app.get(url).await.1["rows"][0], expected);
    assert_eq!(app.get(&format!("{url}/{id}")).await.1, expected);
    let (_, patched) = app.patch(&format!("{url}/{id}"), json!({})).await;
    assert_eq!(patched, expected);
}

const ACCOUNTS: &str = "/admin/api/resources/accounts";

fn accounts_resource() -> Resource {
    Resource::new::<accounts::Entity, accounts::ActiveModel>("accounts", "Accounts")
        .field(Field::email("email").help("Used to sign in"))
        .field(Field::password("password", |plain| {
            Ok(format!("hashed:{plain}"))
        }))
        .field(Field::text("role").default("member").hide_on_form())
        .field(Field::date("born_on"))
        .field(Field::json("settings"))
}

/// The app, and its database to look at what was really saved.
async fn accounts_app() -> (App, AppContext) {
    let ctx = context().await;
    ctx.db
        .execute(&Schema::new(DbBackend::Sqlite).create_table_from_entity(accounts::Entity))
        .await
        .unwrap();
    let router = Station::new("Test")
        .resource(accounts_resource())
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    (App { router }, ctx)
}

async fn stored(ctx: &AppContext, id: &Value) -> accounts::Model {
    accounts::Entity::find_by_id(id.as_i64().unwrap())
        .one(&ctx.db)
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn passwords_are_hashed_and_never_sent_back() {
    let (app, ctx) = accounts_app().await;
    let (status, created) = app
        .post(ACCOUNTS, json!({ "email": "a@b.co", "password": "first" }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let url = format!("{ACCOUNTS}/{}", created["id"]);
    assert_eq!(stored(&ctx, &created["id"]).await.password, "hashed:first");
    for body in [
        created.clone(),
        app.get(&url).await.1,
        app.get(ACCOUNTS).await.1["rows"][0].clone(),
    ] {
        assert_eq!(body.get("password"), None, "{body}");
    }

    // Blank or absent keeps the old one.
    for body in [
        json!({ "email": "a@b.co", "password": "" }),
        json!({ "email": "a@b.co" }),
    ] {
        let (status, row) = app.put(&url, body).await;
        assert_eq!(status, StatusCode::OK, "{row}");
        assert_eq!(stored(&ctx, &created["id"]).await.password, "hashed:first");
    }
    app.patch(&url, json!({ "password": "second" })).await;
    assert_eq!(stored(&ctx, &created["id"]).await.password, "hashed:second");

    // A new record needs one.
    let (status, body) = app.post(ACCOUNTS, json!({ "email": "c@d.co" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["errors"]["password"], "Password can't be blank");
}

#[tokio::test]
async fn dates_emails_and_json_are_checked_and_saved() {
    let (app, _) = accounts_app().await;
    let (status, body) = app
        .post(
            ACCOUNTS,
            json!({ "email": "nobody", "password": "x", "born_on": "2026-02-30", "settings": "{oops" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let mut wrong: Vec<_> = body["errors"].as_object().unwrap().keys().collect();
    wrong.sort();
    assert_eq!(wrong, ["born_on", "email", "settings"]);

    let (status, row) = app
        .post(
            ACCOUNTS,
            json!({ "email": " a@b.co ", "password": "x", "born_on": "2000-02-29", "settings": "{\"dark\": true}" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    let saved = app.get(&format!("{ACCOUNTS}/{}", row["id"])).await.1;
    assert_eq!(saved["email"], "a@b.co");
    assert_eq!(saved["born_on"], "2000-02-29");
    assert_eq!(saved["settings"], json!({ "dark": true }));

    // A patch that leaves the date and JSON alone keeps them.
    let url = format!("{ACCOUNTS}/{}", row["id"]);
    let (status, patched) = app.patch(&url, json!({ "email": "e@f.co" })).await;
    assert_eq!(status, StatusCode::OK, "{patched}");
    assert_eq!(patched["born_on"], "2000-02-29");
    assert_eq!(patched["settings"], json!({ "dark": true }));
}

#[tokio::test]
async fn defaults_fill_new_records_and_hidden_inputs_cannot_be_written() {
    let (app, _) = accounts_app().await;
    let (status, row) = app
        .post(
            ACCOUNTS,
            json!({ "email": "a@b.co", "password": "x", "role": "owner" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    assert_eq!(row["role"], "member");
    let url = format!("{ACCOUNTS}/{}", row["id"]);
    let (_, patched) = app.patch(&url, json!({ "role": "owner" })).await;
    assert_eq!(patched["role"], "member");

    let (_, meta) = app.get("/admin/api/meta").await;
    assert_eq!(meta["resources"][0]["fields"][0]["help"], "Used to sign in");
}

#[tokio::test]
async fn refuses_to_search_or_sort_secrets() {
    let ctx = context().await;
    let password = || Field::password("name", |p| Ok(p.to_string()));
    for field in [
        password().searchable(),
        password().sortable(),
        password().filterable(),
        Field::json("name").searchable(),
    ] {
        let resource =
            Resource::new::<categories::Entity, categories::ActiveModel>("categories", "C")
                .field(field);
        let station = Station::new("Test").resource(resource);
        assert!(station.mount(Router::new(), &ctx).is_err());
    }
}

#[tokio::test]
async fn own_rules_refuse_values_with_their_message() {
    let resource = Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
        .field(Field::text("name").validate(|name| match name.as_str() {
            Some(n) if n.len() >= 3 => Ok(()),
            _ => Err("Name is too short".to_string()),
        }))
        .field(Field::number("price").validate(|price| {
            // A translation key works too.
            (price.as_i64() > Some(0))
                .then_some(())
                .ok_or_else(|| "errors.invalid".to_string())
        }))
        .field(Field::select("status", &[("draft", "Draft")]))
        .field(
            Field::textarea("description").validate(|_| Err("never for blank values".to_string())),
        );
    let app = app_with(resource).await;

    let (status, body) = app
        .post(
            PRODUCTS,
            json!({ "name": "ab", "price": "0", "status": "draft", "description": "" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["errors"],
        json!({ "name": "Name is too short", "price": "Price is invalid" })
    );

    let (status, row) = app
        .post(
            PRODUCTS,
            json!({ "name": "abc", "price": "5", "status": "draft" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    let url = format!("{PRODUCTS}/{}", row["id"]);
    let (status, _) = app.patch(&url, json!({ "price": -1 })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn records_carry_their_title() {
    let app = app_with(renamable()).await;
    let id = app.product("Mouse", 1).await;
    assert_eq!(
        app.get(&format!("{PRODUCTS}/{id}")).await.1["_title"],
        "Mouse"
    );
    assert_eq!(app.get(PRODUCTS).await.1["rows"][0]["_title"], "Mouse");
}

fn grouped_categories() -> Resource {
    Resource::new::<categories::Entity, categories::ActiveModel>("categories", "Categories")
        .panel("Basics", [Field::text("name")])
}

#[tokio::test]
async fn panels_and_tabs_group_fields() {
    let resource = Resource::new::<documents::Entity, documents::ActiveModel>("documents", "Docs")
        .panel("Basics", [Field::text("name")])
        .tab("Files", [Field::file("attachment")]);
    let ctx = context().await;
    ctx.db
        .execute(&Schema::new(DbBackend::Sqlite).create_table_from_entity(documents::Entity))
        .await
        .unwrap();
    let router = Station::new("Test")
        .resource(resource)
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };

    let meta = app.get("/admin/api/meta").await.1;
    let docs = &meta["resources"][0];
    assert_eq!(
        docs["sections"],
        json!([{ "label": "Basics", "tab": false }, { "label": "Files", "tab": true }])
    );
    assert_eq!(docs["fields"][0]["section"], 0);
    assert_eq!(docs["fields"][1]["section"], 1);
    // A grouped field behaves like any other: `name` is NOT NULL.
    assert_eq!(docs["fields"][0]["required"], true);
    let (status, body) = app.post(DOCUMENTS, json!({})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body["errors"]["name"].is_string(), "{body}");
}

#[tokio::test]
async fn refuses_two_sections_with_one_name() {
    let ctx = context().await;
    let station = Station::new("Test").resource(grouped_categories().tab("Basics", []));
    assert!(station.mount(Router::new(), &ctx).is_err());
}

#[tokio::test]
async fn a_field_can_be_drawn_by_the_apps_script() {
    let ctx = context().await;
    let router = Station::new("Test")
        .resource(
            Resource::new::<categories::Entity, categories::ActiveModel>("categories", "C")
                .field(Field::text("name").component("shout")),
        )
        .script("stationmaster.field('shout', {})")
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };

    let meta = app.get("/admin/api/meta").await.1;
    assert_eq!(meta["resources"][0]["fields"][0]["component"], "shout");
    let (status, script) = page(&app, "/admin/custom.js").await;
    assert_eq!(status, StatusCode::OK);
    assert!(script.starts_with("window.stationmaster"), "{script}");
    assert!(script.contains("stationmaster.field('shout', {})"));
    // Loaded ahead of the panel's own script.
    let html = page(&app, "/admin").await.1;
    let custom = html.find("/admin/custom.js").unwrap();
    assert!(custom < html.find("/admin/static/js/").unwrap(), "{html}");
}

#[tokio::test]
async fn without_a_script_the_page_loads_none_and_components_are_refused() {
    let app = app_with(products_resource()).await;
    assert!(!page(&app, "/admin").await.1.contains("custom.js"));

    let ctx = context().await;
    let station = Station::new("Test").resource(
        Resource::new::<categories::Entity, categories::ActiveModel>("categories", "C")
            .field(Field::text("name").component("shout")),
    );
    assert!(station.mount(Router::new(), &ctx).is_err());
}
