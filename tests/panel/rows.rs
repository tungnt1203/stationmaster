//! Row rules: each user reaches only some rows.

use axum::{body::to_bytes, body::Body, http::Request, http::StatusCode, Router};
use loco_rs::auth::jwt::JWT;
use sea_orm::{ConnectionTrait, DbBackend, Schema};
use serde_json::{json, Value};
use stationmaster::{Field, Resource, Station};
use tower::ServiceExt;

use crate::support::{
    context, documents, item, limited_app, names, App, CATEGORIES, DOCUMENTS, PRODUCTS, SECRET,
};

#[tokio::test]
async fn lists_and_exports_hold_only_the_rows_a_user_reaches() {
    let (app, _) = limited_app().await;
    app.boss_creates(PRODUCTS, item("Mine", "draft")).await;
    app.boss_creates(PRODUCTS, item("Secret", "published"))
        .await;

    for (user, expected) in [("boss", vec!["Secret", "Mine"]), ("ann", vec!["Mine"])] {
        let (_, list) = app.as_user(user, "GET", PRODUCTS, None).await;
        assert_eq!(names(&list), expected, "{user}");
        assert_eq!(list["total"], expected.len(), "{user}");
    }
    assert_eq!(
        app.as_user("eve", "GET", PRODUCTS, None).await.1["total"],
        0
    );
    // Search and filters narrow what's reached, never widen it.
    for query in ["?q=Secret", "?f.status=published"] {
        let (_, list) = app
            .as_user("ann", "GET", &format!("{PRODUCTS}{query}"), None)
            .await;
        assert_eq!(list["total"], 0, "{query}");
    }

    let token = JWT::new(SECRET)
        .generate_token(3600, "ann".to_string(), serde_json::Map::new())
        .unwrap();
    let request = Request::get(format!("{PRODUCTS}/export"))
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let response = app.router.clone().oneshot(request).await.unwrap();
    let csv = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let csv = String::from_utf8_lossy(&csv);
    assert!(csv.contains("Mine") && !csv.contains("Secret"), "{csv}");
}

#[tokio::test]
async fn a_row_out_of_reach_does_not_exist() {
    let (app, _) = limited_app().await;
    let id = app
        .boss_creates(PRODUCTS, item("Secret", "published"))
        .await;
    let url = format!("{PRODUCTS}/{id}");

    for (method, url, body) in [
        ("GET", url.clone(), None),
        ("GET", format!("{url}/history"), None),
        ("PATCH", url.clone(), Some(json!({ "price": 9 }))),
        ("PATCH", url.clone(), Some(json!({}))),
        ("PATCH", url.clone(), Some(json!({ "status": "draft" }))),
        ("PUT", url.clone(), Some(item("Taken", "draft"))),
        ("DELETE", url.clone(), None),
        (
            "POST",
            format!("{PRODUCTS}/actions/touch"),
            Some(json!({ "ids": [id] })),
        ),
    ] {
        let (status, body) = app.as_user("ann", method, &url, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {url}: {body}");
    }
    let (_, row) = app.as_user("boss", "GET", &url, None).await;
    assert_eq!((&row["name"], &row["price"]), (&json!("Secret"), &json!(1)));
}

#[tokio::test]
async fn nothing_can_be_saved_out_of_reach() {
    let (app, _) = limited_app().await;
    let (status, body) = app
        .as_user("ann", "POST", PRODUCTS, Some(item("Sneaky", "published")))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert!(body["message"].as_str().unwrap().starts_with("Not saved"));
    assert_eq!(
        app.as_user("boss", "GET", PRODUCTS, None).await.1["total"],
        0
    );

    let (status, row) = app
        .as_user("ann", "POST", PRODUCTS, Some(item("Mine", "draft")))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    let url = format!("{PRODUCTS}/{}", row["id"]);
    let (status, _) = app
        .as_user("ann", "PATCH", &url, Some(json!({ "status": "published" })))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        app.as_user("ann", "GET", &url, None).await.1["status"],
        "draft"
    );
}

#[tokio::test]
async fn relations_only_offer_and_name_what_a_user_reaches() {
    let (app, _) = limited_app().await;
    let apples = app
        .boss_creates(CATEGORIES, json!({ "name": "Apples" }))
        .await;
    let bananas = app
        .boss_creates(CATEGORIES, json!({ "name": "Bananas" }))
        .await;

    let (_, choices) = app
        .as_user(
            "ann",
            "GET",
            &format!("{PRODUCTS}/options/category_id"),
            None,
        )
        .await;
    assert_eq!(choices, json!([{ "id": apples, "label": "Apples" }]));

    // Can't point a record at what's out of reach.
    for body in [
        json!({ "name": "X", "price": 1, "status": "draft", "category_id": bananas }),
        json!({ "name": "X", "price": 1, "status": "draft", "tags": [bananas] }),
    ] {
        let (status, body) = app.as_user("ann", "POST", PRODUCTS, Some(body)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }

    // One that already does can still be edited, and keeps pointing there,
    // but its name isn't given away.
    let id = app
        .boss_creates(
            PRODUCTS,
            json!({ "name": "Mine", "price": 1, "status": "draft", "category_id": bananas }),
        )
        .await;
    let url = format!("{PRODUCTS}/{id}");
    let (_, row) = app.as_user("ann", "GET", &url, None).await;
    assert_eq!(row["_labels"]["category_id"], Value::Null, "{row}");
    let (status, row) = app
        .as_user(
            "ann",
            "PUT",
            &url,
            Some(
                json!({ "name": "Renamed", "price": 1, "status": "draft", "category_id": bananas }),
            ),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{row}");

    // The other way round: the page of a category out of reach has no list.
    let related = |c| format!("{CATEGORIES}/{c}/has_many/products/category_id");
    let (status, _) = app.as_user("ann", "GET", &related(bananas), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // And a list under one in reach holds only products in reach.
    for status in ["draft", "published"] {
        let mut body = item(status, status);
        body["category_id"] = apples.into();
        app.boss_creates(PRODUCTS, body).await;
    }
    let (_, list) = app.as_user("ann", "GET", &related(apples), None).await;
    assert_eq!(names(&list), ["draft"]);
}

#[tokio::test]
async fn links_a_user_cannot_see_survive_their_edits() {
    let (app, _) = limited_app().await;
    let apples = app
        .boss_creates(CATEGORIES, json!({ "name": "Apples" }))
        .await;
    let bananas = app
        .boss_creates(CATEGORIES, json!({ "name": "Bananas" }))
        .await;
    let mut body = item("Mine", "draft");
    body["tags"] = json!([apples, bananas]);
    let url = format!("{PRODUCTS}/{}", app.boss_creates(PRODUCTS, body).await);

    let (_, row) = app.as_user("ann", "GET", &url, None).await;
    assert_eq!(row["tags"], json!([apples]));
    let (_, list) = app.as_user("ann", "GET", PRODUCTS, None).await;
    assert_eq!(list["rows"][0]["tags"], json!([apples]));

    // Unticking everything removes only what was on the form.
    let (status, row) = app
        .as_user("ann", "PATCH", &url, Some(json!({ "tags": [] })))
        .await;
    assert_eq!(status, StatusCode::OK, "{row}");
    assert_eq!(row["tags"], json!([]));
    assert_eq!(
        app.as_user("boss", "GET", &url, None).await.1["tags"],
        json!([bananas])
    );

    // Nor does the history mention it to them.
    let history = format!("{url}/history");
    let (_, seen) = app.as_user("ann", "GET", &history, None).await;
    assert_eq!(seen[0]["changes"]["tags"], json!([[apples], []]), "{seen}");
    let (_, all) = app.as_user("boss", "GET", &history, None).await;
    assert_eq!(
        all[0]["changes"]["tags"],
        json!([[apples, bananas], [bananas]])
    );
}

#[tokio::test]
async fn refusing_a_delete_does_not_count_rows_out_of_reach() {
    let (app, _) = limited_app().await;
    let apples = app
        .boss_creates(CATEGORIES, json!({ "name": "Apples" }))
        .await;
    let mut body = item("Secret", "published");
    body["category_id"] = apples.into();
    app.boss_creates(PRODUCTS, body).await;

    let url = format!("{CATEGORIES}/{apples}");
    let (status, body) = app.as_user("ann", "DELETE", &url, None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["message"], "Can't delete: other records use it");
    let (_, body) = app.as_user("boss", "DELETE", &url, None).await;
    assert!(body["message"].as_str().unwrap().contains('1'), "{body}");
}

#[tokio::test]
async fn a_file_on_a_row_out_of_reach_cannot_be_downloaded() {
    let mut ctx = context().await;
    ctx.storage = loco_rs::storage::Storage::single(loco_rs::storage::drivers::mem::new()).into();
    let table = Schema::new(DbBackend::Sqlite).create_table_from_entity(documents::Entity);
    ctx.db.execute(&table).await.unwrap();
    let resource = Resource::new::<documents::Entity, documents::ActiveModel>("documents", "Docs")
        .field(Field::text("name"))
        .field(Field::file("attachment"))
        .rows(|_, pid| async move {
            if pid == "admin" {
                stationmaster::Rows::All
            } else {
                stationmaster::Rows::None
            }
        });
    let router = Station::new("Test")
        .resource(resource)
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    let path = app.upload("a.txt", b"secret").await;
    let (status, row) = app
        .post(DOCUMENTS, json!({ "name": "A", "attachment": path }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");

    let url = format!("{DOCUMENTS}/{}/files/attachment", row["id"]);
    let (status, _) = app.as_user("eve", "GET", &url, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
