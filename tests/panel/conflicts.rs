//! Two people editing the same record.

use axum::{http::StatusCode, Router};
use serde_json::{json, Value};
use stationmaster::{Field, Resource, Station};

use crate::support::{app_with, categories_resource, context, products, App, PRODUCTS};

/// Products without a `price` field, so that column is free to count versions.
fn counted() -> Resource {
    Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
        .field(Field::text("name"))
        .field(Field::select("status", &[("draft", "Draft")]))
        .field(Field::textarea("description"))
        .lock_version("price")
}

async fn created(app: &App) -> (String, Value) {
    let (status, row) = app
        .post(PRODUCTS, json!({ "name": "Mouse", "status": "draft" }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    (format!("{PRODUCTS}/{}", row["id"]), row)
}

#[tokio::test]
async fn a_save_over_unseen_changes_is_refused() {
    let app = app_with(counted()).await;
    let (url, row) = created(&app).await;
    assert_eq!(row["_version"], 0);

    let (status, first) = app
        .patch(&url, json!({ "name": "First", "_version": 0 }))
        .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["_version"], 1);

    // The second person still has the version they opened.
    for (method, input) in [
        ("PATCH", json!({ "name": "Second", "_version": 0 })),
        (
            "PUT",
            json!({ "name": "Second", "status": "draft", "_version": 0 }),
        ),
        // Told it's out of date, rather than what's wrong with their input.
        ("PATCH", json!({ "name": "", "_version": 0 })),
    ] {
        let (status, body) = app.send(method, &url, Some("a"), Some(input), None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(
            body["message"],
            "Not saved: someone else changed this record while you were editing it"
        );
    }
    let now = app.get(&url).await.1;
    assert_eq!(now["name"], "First");

    // Overwriting means saying which version is being overwritten.
    let (status, second) = app
        .patch(
            &url,
            json!({ "name": "Second", "_version": now["_version"] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["_version"], 2);
}

#[tokio::test]
async fn a_change_without_a_version_is_counted_but_not_checked() {
    let app = app_with(counted()).await;
    let (url, _) = created(&app).await;

    let (status, row) = app.patch(&url, json!({ "name": "Renamed" })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(row["_version"], 1);
    // Nothing to change, nothing to count.
    assert_eq!(app.patch(&url, json!({})).await.1["_version"], 1);
}

#[tokio::test]
async fn a_timestamp_can_tell_versions_apart() {
    let resource = counted_by_time();
    let app = app_with(resource).await;
    let (status, row) = app
        .post(
            PRODUCTS,
            json!({ "name": "Mouse", "price": 1, "status": "draft" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    let url = format!("{PRODUCTS}/{}", row["id"]);
    let seen = app.get(&url).await.1["_version"].clone();
    assert!(seen.is_string(), "{seen}");

    let (status, saved) = app
        .patch(&url, json!({ "name": "First", "_version": seen }))
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_ne!(saved["_version"], seen);
    let (status, _) = app
        .patch(&url, json!({ "name": "Second", "_version": seen }))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    // What a save returns is what the next one is checked against.
    let (status, body) = app
        .patch(
            &url,
            json!({ "name": "Third", "_version": saved["_version"] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

fn counted_by_time() -> Resource {
    Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
        .field(Field::text("name"))
        .field(Field::number("price"))
        .field(Field::select("status", &[("draft", "Draft")]))
        .field(Field::datetime("created_at"))
        .lock_version("created_at")
}

#[tokio::test]
async fn refuses_a_version_column_that_cant_work() {
    let ctx = context().await;
    for resource in [
        categories_resource().lock_version("revision"),
        categories_resource().lock_version("name"),
        // The form would write over it.
        counted().field(Field::number("price")),
    ] {
        let station = Station::new("Test").resource(resource);
        assert!(station.mount(Router::new(), &ctx).is_err());
    }
}
