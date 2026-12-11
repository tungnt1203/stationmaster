//! The app's code around saving and deleting.

use axum::{http::StatusCode, Router};
use sea_orm::{ColumnTrait, Condition};
use serde_json::{json, Value};
use stationmaster::{Field, Resource, Station};
use std::{sync::Arc, sync::Mutex};

use crate::support::{
    categories_resource, context, item, products, products_resource, App, PRODUCTS,
};

/// Products whose `description` records who made and last changed them.
async fn hooked_app() -> (App, Arc<Mutex<Vec<String>>>) {
    let ctx = context().await;
    let after = Arc::new(Mutex::new(Vec::new()));
    let log = after.clone();
    let products = products_resource()
        .before_save(|mut product| async move {
            if product.values.get("name") == Some(&json!("Forbidden")) {
                return Err("That name is taken".into());
            }
            if product.values.get("name") == Some(&json!("Typo")) {
                product.set("descripton", "x");
            }
            let verb = if product.is_new() { "made" } else { "changed" };
            let note = format!("{verb} by {}", product.user_pid);
            product.set("description", note);
            Ok(product)
        })
        .after_save(move |product| {
            let log = log.clone();
            async move {
                let was = product.before.as_ref().map_or(&Value::Null, |b| &b["name"]);
                let now = &product.record["name"];
                log.lock().unwrap().push(format!("{was} -> {now}"));
                // Too late to stop anything.
                Err("the mail server is down".into())
            }
        });
    let router = Station::new("Test")
        .resource(products)
        .resource(categories_resource())
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    (App { router }, after)
}

#[tokio::test]
async fn hooks_run_around_saving() {
    let (app, after) = hooked_app().await;
    let (status, row) = app.post(PRODUCTS, item("Mouse", "draft")).await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    assert_eq!(row["description"], "made by admin");

    let url = format!("{PRODUCTS}/{}", row["id"]);
    let (status, row) = app.patch(&url, json!({ "name": "Rat" })).await;
    assert_eq!(status, StatusCode::OK, "{row}");
    assert_eq!(row["description"], "changed by admin");
    assert_eq!(
        *after.lock().unwrap(),
        ["null -> \"Mouse\"", "\"Mouse\" -> \"Rat\""]
    );
}

#[tokio::test]
async fn before_save_can_refuse() {
    let (app, after) = hooked_app().await;
    let (status, body) = app.post(PRODUCTS, item("Forbidden", "draft")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["message"], "That name is taken");
    // A column that doesn't exist is a bug, not something to ignore.
    let (status, _) = app.post(PRODUCTS, item("Typo", "draft")).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(app.get(PRODUCTS).await.1["total"], 0);
    assert!(after.lock().unwrap().is_empty());
}

/// A hook can fill in the very column that decides who sees the row.
#[tokio::test]
async fn before_save_can_put_a_new_record_within_reach() {
    let ctx = context().await;
    let resource = Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
        .field(Field::text("name"))
        .field(Field::number("price"))
        .rows(|_, pid| async move { Condition::all().add(products::Column::Status.eq(pid)) })
        .before_save(|mut product| async move {
            if product.is_new() {
                let owner = product.user_pid.clone();
                product.set("status", owner);
            }
            Ok(product)
        });
    let router = Station::new("Test")
        .resource(resource)
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    let body = json!({ "name": "Mine", "price": 1 });
    let (status, row) = app.as_user("ann", "POST", PRODUCTS, Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    assert_eq!(
        app.as_user("ann", "GET", PRODUCTS, None).await.1["total"],
        1
    );
    assert_eq!(
        app.as_user("bob", "GET", PRODUCTS, None).await.1["total"],
        0
    );
}

#[tokio::test]
async fn hooks_run_around_deleting() {
    let ctx = context().await;
    let gone = Arc::new(Mutex::new(Vec::new()));
    let log = gone.clone();
    let products = products_resource()
        .before_delete(|product| async move {
            if product.record["name"] == "Keep me" {
                return Err(format!("{} may not delete it", product.user_pid));
            }
            Ok(())
        })
        .after_delete(move |product| {
            let log = log.clone();
            async move {
                log.lock().unwrap().push(product.record["name"].clone());
                Err("the mail server is down".into())
            }
        });
    let router = Station::new("Test")
        .resource(products)
        .resource(categories_resource())
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };

    let (_, kept) = app.post(PRODUCTS, item("Keep me", "draft")).await;
    let url = format!("{PRODUCTS}/{}", kept["id"]);
    let (status, body) = app.delete(&url).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["message"], "admin may not delete it");
    assert_eq!(app.get(&url).await.0, StatusCode::OK);
    assert!(gone.lock().unwrap().is_empty());

    let (_, other) = app.post(PRODUCTS, item("Mouse", "draft")).await;
    let (status, _) = app.delete(&format!("{PRODUCTS}/{}", other["id"])).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(*gone.lock().unwrap(), [json!("Mouse")]);
}
