//! Changing the same fields of many records at once.

use axum::{http::StatusCode, Router};
use sea_orm::{ColumnTrait, Condition};
use serde_json::{json, Value};
use stationmaster::{Action, Field, Resource, Rows, Station};

use crate::support::{app_with, context, item, products, products_resource, App, PRODUCTS};

const BULK: &str = "/admin/api/resources/products/bulk";

fn editable() -> Resource {
    products_resource().bulk_editable(&["status", "price"])
}

/// Create drafts with these names and return their ids.
async fn drafts(app: &App, names: &[&str]) -> Vec<Value> {
    let mut ids = Vec::new();
    for name in names {
        let (status, row) = app.post(PRODUCTS, item(name, "draft")).await;
        assert_eq!(status, StatusCode::CREATED, "{row}");
        ids.push(row["id"].clone());
    }
    ids
}

async fn read(app: &App, id: &Value) -> Value {
    app.get(&format!("{PRODUCTS}/{id}")).await.1
}

#[tokio::test]
async fn changes_only_what_is_asked_on_every_record() {
    let app = app_with(editable()).await;
    let ids = drafts(&app, &["Mouse", "Keyboard", "Cable"]).await;

    let (status, body) = app
        .post(
            BULK,
            json!({ "ids": [ids[0], ids[1]], "changes": { "price": 42 } }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({ "saved": 2, "failed": [] }));
    for (id, price) in [(&ids[0], 42), (&ids[1], 42), (&ids[2], 1)] {
        let row = read(&app, id).await;
        assert_eq!(row["price"], price, "{row}");
        assert_eq!(row["status"], "draft");
    }
    assert_eq!(read(&app, &ids[0]).await["name"], "Mouse");

    let meta = app.get("/admin/api/meta").await.1;
    assert_eq!(meta["resources"][0]["bulk"], json!(["status", "price"]));
}

#[tokio::test]
async fn saves_what_it_can_and_says_why_not_the_rest() {
    // Published products are locked, and `Hidden` is out of reach.
    let resource = editable()
        .authorize_record(|_, _, _, p| async move { p["status"] != "published" })
        .rows(|_, pid| async move {
            if pid == "admin" {
                Rows::All
            } else {
                Condition::all()
                    .add(products::Column::Name.ne("Hidden"))
                    .into()
            }
        });
    let app = app_with(resource).await;
    let ids = drafts(&app, &["Mouse", "Hidden"]).await;
    let (_, published) = app.post(PRODUCTS, item("Out", "published")).await;

    let (status, body) = app
        .staff(
            "POST",
            BULK,
            Some(json!({ "ids": [ids[0], ids[1], published["id"]], "changes": { "price": 9 } })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["saved"], 1);
    assert_eq!(
        body["failed"],
        json!([
            { "id": ids[1], "message": "Not found" },
            { "id": published["id"], "message": "You can't do that to this record" },
        ])
    );
    assert_eq!(read(&app, &ids[1]).await["price"], 1);
}

#[tokio::test]
async fn hooks_run_for_each_record() {
    let resource = editable().before_save(|product| async move {
        match &product.before {
            Some(before) if before["name"] == "Frozen" => Err("Frozen".to_string()),
            _ => Ok(product),
        }
    });
    let app = app_with(resource).await;
    let ids = drafts(&app, &["Mouse", "Frozen"]).await;

    let (_, body) = app
        .post(BULK, json!({ "ids": ids, "changes": { "price": 3 } }))
        .await;
    assert_eq!(body["saved"], 1);
    assert_eq!(
        body["failed"],
        json!([{ "id": ids[1], "message": "Frozen" }])
    );
}

#[tokio::test]
async fn refuses_a_bad_request_without_changing_anything() {
    let app = app_with(editable()).await;
    let ids = drafts(&app, &["Mouse"]).await;

    for (changes, field) in [
        // Not offered for bulk editing.
        (json!({ "name": "Same", "price": 5 }), "name"),
        (json!({ "price": "lots" }), "price"),
        (json!({ "status": "" }), "status"),
    ] {
        let (status, body) = app
            .post(BULK, json!({ "ids": ids, "changes": changes }))
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{changes}");
        assert!(body["errors"][field].is_string(), "{body}");
    }
    for request in [
        json!({ "ids": [], "changes": { "price": 5 } }),
        json!({ "ids": ids, "changes": {} }),
    ] {
        let (status, _) = app.post(BULK, request).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(read(&app, &ids[0]).await["price"], 1);

    // Nor is there anything to call without `bulk_editable`.
    let plain = app_with(products_resource()).await;
    let (status, _) = plain
        .post(BULK, json!({ "ids": [1], "changes": { "price": 5 } }))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn needs_permission_to_update_and_to_change_the_field() {
    let resource = editable()
        .authorize(|_, pid, action| async move { pid == "admin" || action == Action::Read });
    let app = app_with(resource).await;
    let ids = drafts(&app, &["Mouse"]).await;
    let request = json!({ "ids": ids, "changes": { "price": 5 } });

    let (status, _) = app.staff("POST", BULK, Some(request.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let meta = app.staff("GET", "/admin/api/meta", None).await.1;
    assert_eq!(meta["resources"][0]["bulk"], json!([]));

    // Only the admin may set prices.
    let resource = Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
        .field(Field::text("name"))
        .field(Field::number("price").editable_if(|_, pid| async move { pid == "admin" }))
        .field(Field::select("status", &[("draft", "Draft")]))
        .bulk_editable(&["price", "status"]);
    let app = app_with(resource).await;
    let ids = drafts(&app, &["Mouse"]).await;
    let request = json!({ "ids": ids, "changes": { "price": 5 } });
    let (status, _) = app.staff("POST", BULK, Some(request)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read(&app, &ids[0]).await["price"], 1);
}

#[tokio::test]
async fn refuses_fields_that_cant_be_edited_in_bulk() {
    let ctx = context().await;
    let with = |field: Field| {
        Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
            .field(field)
            .bulk_editable(&["name"])
    };
    let station = Station::new("Test").resource(with(Field::text("name")));
    assert!(station.mount(Router::new(), &ctx).is_ok());
    for resource in [
        // Not a field.
        with(Field::number("price")),
        with(Field::text("name").readonly()),
        with(Field::text("name").unique()),
        with(Field::password("name", |p| Ok(p.to_string()))),
    ] {
        let station = Station::new("Test").resource(resource);
        assert!(station.mount(Router::new(), &ctx).is_err());
    }
}
