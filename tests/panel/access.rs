//! Who gets into the panel, and what each resource lets them do.

use axum::{body::Body, http::Request, http::StatusCode, Router};
use loco_rs::app::AppContext;
use serde_json::{json, Value};
use stationmaster::{Action, Station};
use tower::ServiceExt;

use crate::support::{
    categories_resource, categories_with_products, context, products_resource, rich_documents, App,
    CATEGORIES, PRODUCTS,
};

#[tokio::test]
async fn only_admins_get_in() {
    let app = App::new().await;
    for (method, url) in [
        ("GET", "/admin/api/meta"),
        ("GET", PRODUCTS),
        ("POST", PRODUCTS),
        ("GET", "/admin/api/resources/products/1"),
        ("PUT", "/admin/api/resources/products/1"),
        ("PATCH", "/admin/api/resources/products/1"),
        ("DELETE", "/admin/api/resources/products/1"),
        ("GET", "/admin/api/resources/products/options/category_id"),
    ] {
        let body = Some(json!({}));
        let (status, _) = app.send(method, url, None, body.clone(), None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {url}");
        let (status, _) = app.send(method, url, Some("guest"), body, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {url}");
    }
}

#[tokio::test]
async fn nobody_gets_in_without_an_authorize_rule() {
    let ctx = context().await;
    let router = Station::new("Test")
        .resource(categories_resource())
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    let (status, _) = app.get(CATEGORIES).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

/// An app where `admin` may do anything and `staff` only what `products` and
/// `categories` allow.
async fn app_with_rules(products: &'static [Action], categories: &'static [Action]) -> App {
    let rule = |allowed: &'static [Action]| {
        move |_: AppContext, pid: String, action: Action| async move {
            pid == "admin" || allowed.contains(&action)
        }
    };
    let ctx = context().await;
    let router = Station::new("Test")
        .resource(products_resource().authorize(rule(products)))
        .resource(categories_with_products().authorize(rule(categories)))
        .authorize(|_, pid| async move { pid == "admin" || pid == "staff" })
        .mount(Router::new(), &ctx)
        .unwrap();
    App { router }
}

#[tokio::test]
async fn each_action_is_allowed_separately() {
    let body = json!({ "name": "New", "price": 1, "status": "draft" });
    for (allowed, create, update, delete) in [
        (&[Action::Read][..], false, false, false),
        (&[Action::Read, Action::Create][..], true, false, false),
        (&[Action::Read, Action::Update][..], false, true, false),
        (&[Action::Read, Action::Delete][..], false, false, true),
    ] {
        let app = app_with_rules(allowed, &[]).await;
        let url = format!("{PRODUCTS}/{}", app.product("Mouse", 1).await);
        let expect = |ok: bool, status: StatusCode| {
            if ok {
                assert!(status.is_success(), "{allowed:?}: {status}");
            } else {
                assert_eq!(status, StatusCode::FORBIDDEN, "{allowed:?}");
            }
        };
        expect(true, app.staff("GET", PRODUCTS, None).await.0);
        expect(true, app.staff("GET", &url, None).await.0);
        expect(
            create,
            app.staff("POST", PRODUCTS, Some(body.clone())).await.0,
        );
        expect(update, app.staff("PUT", &url, Some(body.clone())).await.0);
        expect(update, app.staff("PATCH", &url, Some(json!({}))).await.0);
        expect(delete, app.staff("DELETE", &url, None).await.0);

        let (_, meta) = app.staff("GET", "/admin/api/meta", None).await;
        assert_eq!(
            meta["resources"][0]["can"],
            json!({ "create": create, "update": update, "delete": delete })
        );
    }
}

#[tokio::test]
async fn writing_needs_reading() {
    let app = app_with_rules(&[Action::Create, Action::Update, Action::Delete], &[]).await;
    let url = format!("{PRODUCTS}/{}", app.product("Mouse", 1).await);
    for (method, url) in [
        ("GET", PRODUCTS),
        ("GET", &url),
        ("POST", PRODUCTS),
        ("PATCH", &url),
        ("DELETE", &url),
        ("GET", "/admin/api/resources/products/options/category_id"),
    ] {
        let (status, body) = app.staff(method, url, Some(json!({}))).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {url}");
        assert_eq!(body["message"], "You don't have permission to do that");
    }
}

#[tokio::test]
async fn a_hidden_resource_does_not_leak_through_another() {
    // Staff see products but not categories.
    let app = app_with_rules(&[Action::Read, Action::Delete], &[]).await;
    let (category, product) = app.category_with_product().await;

    let (_, list) = app.staff("GET", PRODUCTS, None).await;
    assert_eq!(list["rows"][0].get("_labels"), None, "{list}");
    let (_, row) = app.staff("GET", &product, None).await;
    assert_eq!(row.get("_labels"), None, "{row}");

    let options = format!("{PRODUCTS}/options/category_id");
    assert_eq!(app.staff("GET", &options, None).await.1, json!([]));

    let related = format!("{category}/has_many/products/category_id");
    assert_eq!(
        app.staff("GET", &related, None).await.0,
        StatusCode::FORBIDDEN
    );

    let (_, meta) = app.staff("GET", "/admin/api/meta", None).await;
    assert_eq!(meta["resources"].as_array().unwrap().len(), 1);
    let field = meta["resources"][0]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["key"] == "category_id")
        .unwrap();
    assert_eq!(field["target"], Value::Null);
    assert_eq!(field["filterable"], false);

    // The admin still sees it all.
    assert_eq!(
        app.get(PRODUCTS).await.1["rows"][0]["_labels"]["category_id"],
        "Secret"
    );
}

#[tokio::test]
async fn has_many_leaves_out_hidden_children() {
    // Staff see categories but not products.
    let app = app_with_rules(&[], &[Action::Read, Action::Delete]).await;
    let (category, _) = app.category_with_product().await;

    let related = format!("{category}/has_many/products/category_id");
    assert_eq!(
        app.staff("GET", &related, None).await.0,
        StatusCode::FORBIDDEN
    );
    let (_, meta) = app.staff("GET", "/admin/api/meta", None).await;
    assert_eq!(meta["resources"][0]["has_many"], json!([]));

    // Deleting is still refused, without saying what uses it.
    let (status, body) = app.staff("DELETE", &category, None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["message"], "Can't delete: other records use it");
}

#[tokio::test]
async fn the_panel_cannot_be_framed() {
    let (app, _) = rich_documents().await;
    let request = Request::get("/admin").body(Body::empty()).unwrap();
    let response = app.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.headers()["x-frame-options"], "DENY");
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
}
