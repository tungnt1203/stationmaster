//! Creating, reading, changing and deleting records.

use axum::{http::StatusCode, Router};
use serde_json::{json, Value};
use stationmaster::{Field, Resource, Station};

use crate::support::{categories, context, App, CATEGORIES, PRODUCTS};

#[tokio::test]
async fn creates_reads_updates_and_deletes() {
    let app = App::new().await;

    let (status, created) = app
        .post(
            PRODUCTS,
            // The form sends numbers as strings.
            json!({ "name": "Mouse", "price": "250", "status": "draft", "description": "" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["price"], 250);
    assert_eq!(created["description"], Value::Null);
    assert!(created["created_at"].is_string());
    let url = format!("{PRODUCTS}/{}", created["id"]);

    let (status, row) = app.get(&url).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(row["name"], "Mouse");

    let (status, updated) = app
        .put(
            &url,
            json!({ "name": "Trackball", "price": 300, "status": "published" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["name"], "Trackball");
    assert_eq!(updated["status"], "published");
    assert_eq!(updated["created_at"], row["created_at"]);

    assert_eq!(app.delete(&url).await.0, StatusCode::NO_CONTENT);
    assert_eq!(app.get(&url).await.0, StatusCode::NOT_FOUND);
    assert_eq!(app.delete(&url).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn ignores_fields_the_client_may_not_set() {
    let app = App::new().await;
    let (status, row) = app
        .post(
            PRODUCTS,
            json!({
                "id": 999,
                "name": "Mouse",
                "price": 1,
                "status": "draft",
                "created_at": "2000-01-01T00:00:00Z",
                "nonsense": true,
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    assert_ne!(row["id"], 999);
    assert!(!row["created_at"].as_str().unwrap().starts_with("2000"));
}

#[tokio::test]
async fn reports_every_invalid_field_and_saves_nothing() {
    let app = App::new().await;
    let (status, body) = app
        .post(
            PRODUCTS,
            json!({ "name": "  ", "price": "abc", "status": "gone" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["errors"]["name"], "Name can't be blank");
    assert_eq!(body["errors"]["price"], "Price is invalid");
    assert_eq!(body["errors"]["status"], "Status is invalid");
    assert_eq!(app.get(PRODUCTS).await.1["total"], 0);
}

#[tokio::test]
async fn a_rejected_update_changes_nothing() {
    let app = App::new().await;
    let url = format!("{PRODUCTS}/{}", app.product("Mouse", 1).await);
    let (status, _) = app
        .put(&url, json!({ "name": "", "price": 2, "status": "draft" }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let row = app.get(&url).await.1;
    assert_eq!((&row["name"], &row["price"]), (&json!("Mouse"), &json!(1)));
}

#[tokio::test]
async fn patch_changes_only_what_it_sends() {
    let app = App::new().await;
    let url = format!("{PRODUCTS}/{}", app.product("Mouse", 1).await);

    let (status, row) = app.patch(&url, json!({ "status": "published" })).await;
    assert_eq!(status, StatusCode::OK, "{row}");
    assert_eq!(row["status"], "published");
    assert_eq!((&row["name"], &row["price"]), (&json!("Mouse"), &json!(1)));

    // What is sent is still validated.
    let (status, body) = app.patch(&url, json!({ "name": "" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["errors"], json!({ "name": "Name can't be blank" }));
    let (status, _) = app.patch(&url, json!({ "category_id": 999 })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Nothing editable: the record comes back unchanged.
    let (status, same) = app.patch(&url, json!({ "id": 999 })).await;
    assert_eq!(status, StatusCode::OK, "{same}");
    assert_eq!(same["name"], "Mouse");

    let missing = format!("{PRODUCTS}/999");
    for body in [json!({ "price": 2 }), json!({})] {
        assert_eq!(app.patch(&missing, body).await.0, StatusCode::NOT_FOUND);
    }
}

#[tokio::test]
async fn integer_columns_reject_fractions_and_overflows() {
    let app = App::new().await;
    for price in [json!("1.5"), json!(1.5), json!("99999999999999999999")] {
        let (status, body) = app
            .post(
                PRODUCTS,
                json!({ "name": "Mouse", "price": price, "status": "draft" }),
            )
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{price}: {body}");
        assert_eq!(body["errors"]["price"], "Price is invalid");
    }
}

#[tokio::test]
async fn not_null_columns_are_required_unless_optional() {
    let app = App::new().await;
    let (_, body) = app.post(PRODUCTS, json!({})).await;
    let mut missing: Vec<_> = body["errors"].as_object().unwrap().keys().collect();
    missing.sort();
    assert_eq!(missing, ["name", "price", "status"]);

    let ctx = context().await;
    let relaxed = Resource::new::<categories::Entity, categories::ActiveModel>("categories", "C")
        .field(Field::text("name").optional());
    let app = App {
        router: Station::new("Test")
            .resource(relaxed)
            .authorize(|_, _| async { true })
            .mount(Router::new(), &ctx)
            .unwrap(),
    };
    let (status, row) = app.post(CATEGORIES, json!({})).await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    assert_eq!(row["name"], "");
}
