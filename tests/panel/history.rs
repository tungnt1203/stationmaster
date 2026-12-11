//! Who changed what.

use axum::{http::StatusCode, Router};
use sea_orm::{ConnectionTrait, DbBackend, Schema};
use serde_json::json;
use stationmaster::{CustomAction, Field, Resource, Station};

use crate::support::{
    admin_changes, app_with, categories, categories_resource, category, context, documents,
    product_tags, products_resource, tags_field, App, CATEGORIES, DOCUMENTS, PRODUCTS,
};

/// Products with tags, a history, and users named after their `pid`.
async fn app_with_history(resource: Resource) -> App {
    let ctx = context().await;
    for table in [
        Schema::new(DbBackend::Sqlite).create_table_from_entity(product_tags::Entity),
        Schema::new(DbBackend::Sqlite).create_table_from_entity(admin_changes::Entity),
    ] {
        ctx.db.execute(&table).await.unwrap();
    }
    let router = Station::new("Test")
        .resource(resource)
        .resource(categories_resource())
        .history::<admin_changes::Entity, admin_changes::ActiveModel>()
        .user_name(|_, pid| async move { Some(format!("{pid}@example.test")) })
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    App { router }
}

#[tokio::test]
async fn remembers_who_changed_what() {
    let resource = products_resource()
        .field(tags_field(("product_id", "category_id")))
        .action(CustomAction::new("ping", "Ping", |_, _| async {
            Ok("pong".to_string())
        }));
    let app = app_with_history(resource).await;
    let tag = category(&app, "Red").await;
    let (status, created) = app
        .post(
            PRODUCTS,
            json!({ "name": "Mouse", "price": 1, "status": "draft" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let id = created["id"].as_i64().unwrap();
    let url = format!("{PRODUCTS}/{id}");
    let history = format!("{url}/history");

    app.patch(&url, json!({ "price": 2, "tags": [tag] })).await;
    // Saving what's already there is not a change.
    app.patch(&url, json!({ "price": 2 })).await;
    let (status, _) = app
        .post(&format!("{PRODUCTS}/actions/ping"), json!({ "ids": [id] }))
        .await;
    assert_eq!(status, StatusCode::OK);

    let (status, entries) = app.get(&history).await;
    assert_eq!(status, StatusCode::OK, "{entries}");
    let actions: Vec<_> = entries
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap())
        .collect();
    assert_eq!(actions, ["action", "update", "create"]);
    assert_eq!(entries[0]["label"], "Ping");
    assert_eq!(entries[1]["user"], "admin@example.test");
    assert_eq!(
        entries[1]["changes"],
        json!({ "price": [1, 2], "tags": [[], [tag]] })
    );
    assert!(entries[1]["at"].is_string(), "{entries}");

    // Another record's history is its own.
    let other = app.get(&format!("{CATEGORIES}/{tag}/history")).await.1;
    assert_eq!(other.as_array().unwrap().len(), 1, "{other}");
    app.delete(&url).await;
    assert_eq!(app.get(&history).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_history_never_quotes_a_password() {
    let ctx = context().await;
    ctx.db
        .execute(&Schema::new(DbBackend::Sqlite).create_table_from_entity(admin_changes::Entity))
        .await
        .unwrap();
    ctx.db
        .execute(&Schema::new(DbBackend::Sqlite).create_table_from_entity(documents::Entity))
        .await
        .unwrap();
    let resource = Resource::new::<documents::Entity, documents::ActiveModel>("documents", "Docs")
        .field(Field::text("name"))
        .field(Field::password("attachment", |plain| {
            Ok(format!("hashed {plain}"))
        }));
    let router = Station::new("Test")
        .resource(resource)
        .history::<admin_changes::Entity, admin_changes::ActiveModel>()
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    let (_, row) = app
        .post(DOCUMENTS, json!({ "name": "A", "attachment": "first" }))
        .await;
    let url = format!("{DOCUMENTS}/{}", row["id"]);
    app.patch(&url, json!({ "attachment": "second" })).await;

    let entries = app.get(&format!("{url}/history")).await.1;
    assert_eq!(entries[0]["changes"], json!({ "attachment": null }));
    // No name was given for users, so their pid stands in.
    assert_eq!(entries[0]["user"], "admin");
    assert!(!entries.to_string().contains("hashed"), "{entries}");
}

#[tokio::test]
async fn without_a_history_there_is_none_to_show() {
    let app = app_with(products_resource()).await;
    let (_, row) = app
        .post(
            PRODUCTS,
            json!({ "name": "Mouse", "price": 1, "status": "draft" }),
        )
        .await;
    let url = format!("{PRODUCTS}/{}/history", row["id"]);
    assert_eq!(app.get(&url).await.0, StatusCode::NOT_FOUND);
    let meta = app.get("/admin/api/meta").await.1;
    assert_eq!(meta["resources"][0]["history"], false);
}

#[tokio::test]
async fn refuses_a_history_table_without_its_columns() {
    let ctx = context().await;
    let station = Station::new("Test").history::<categories::Entity, categories::ActiveModel>();
    assert!(station.mount(Router::new(), &ctx).is_err());
}
