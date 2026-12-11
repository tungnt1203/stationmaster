//! The panel itself: mounting, languages, the interface, menu and dashboard.

use axum::{http::StatusCode, Router};
use serde_json::{json, Value};
use stationmaster::{Card, Field, Station};

use crate::support::{
    app_with, categories, categories_resource, context, products_resource, App, CATEGORIES,
    PRODUCTS,
};

#[tokio::test]
async fn answers_in_the_requested_language() {
    let app = App::new().await;
    let blank = Some(json!({}));
    let (_, body) = app
        .send("POST", CATEGORIES, Some("admin"), blank, Some("vi"))
        .await;
    assert_eq!(body["errors"]["name"], "Name không được để trống");

    let (_, body) = app
        .send("GET", "/admin/api/locale", None, None, Some("fr"))
        .await;
    assert_eq!(body["locale"], "en", "unsupported falls back to default");
}

#[tokio::test]
async fn errors_are_worded_in_the_requested_language() {
    let app = App::new().await;
    let missing = format!("{PRODUCTS}/999");
    for (user, status) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some("guest"), StatusCode::FORBIDDEN),
        (Some("admin"), StatusCode::NOT_FOUND),
    ] {
        let (got, english) = app.send("GET", &missing, user, None, Some("en")).await;
        assert_eq!(got, status);
        let (_, vietnamese) = app.send("GET", &missing, user, None, Some("vi")).await;
        assert!(english["message"].is_string(), "{english}");
        assert!(vietnamese["message"].is_string(), "{vietnamese}");
        assert_ne!(english["message"], vietnamese["message"]);
    }
}

#[tokio::test]
async fn unknown_resources_are_not_found() {
    let app = App::new().await;
    assert_eq!(
        app.get("/admin/api/resources/users").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn serves_the_interface_without_a_token() {
    let app = App::new().await;
    let (status, _) = app.send("GET", "/admin", None, None, None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn refuses_to_mount_a_wrong_declaration() {
    let ctx = context().await;
    let bad_column =
        Station::new("Test").resource(categories_resource().field(Field::text("colour")));
    assert!(bad_column.mount(Router::new(), &ctx).is_err());

    // `products` points at `categories`, which isn't registered here.
    let missing_target = Station::new("Test").resource(products_resource());
    assert!(missing_target.mount(Router::new(), &ctx).is_err());
}

#[tokio::test]
async fn refuses_two_resources_with_one_name() {
    let ctx = context().await;
    let twice = Station::new("Test")
        .resource(categories_resource())
        .resource(categories_resource());
    assert!(twice.mount(Router::new(), &ctx).is_err());
}

#[tokio::test]
async fn the_dashboard_loads_the_cards_a_user_may_see() {
    let ctx = context().await;
    let router = Station::new("Test")
        .resource(categories_resource())
        .card(Card::value("count", "Categories", |ctx| async move {
            use sea_orm::{EntityTrait, PaginatorTrait};
            categories::Entity::find()
                .count(&ctx.db)
                .await
                .map_err(|e| e.to_string())
        }))
        .card(Card::bars("split", "Split", |_| async {
            Ok(vec![("A".to_string(), 2.0), ("B".to_string(), 0.5)])
        }))
        .card(Card::value("broken", "Broken", |_| async {
            Err::<i64, _>("connection to db.internal refused".to_string())
        }))
        .card(
            Card::value("money", "Money", |_| async { Ok("$1") })
                .authorize(|_, pid| async move { pid == "admin" }),
        )
        .authorize(|_, pid| async move { pid == "admin" || pid == "staff" })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    app.post(CATEGORIES, json!({ "name": "Mice" })).await;
    let url = "/admin/api/dashboard";

    let (status, body) = app.get(url).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["cards"],
        json!([
            { "key": "count", "label": "Categories", "data": { "value": 1 } },
            { "key": "split", "label": "Split", "data": { "bars": [
                { "label": "A", "value": 2.0 },
                { "label": "B", "value": 0.5 },
            ] } },
            // The reason stays in the log.
            { "key": "broken", "label": "Broken", "error": "Couldn't load this card" },
            { "key": "money", "label": "Money", "data": { "value": "$1" } },
        ])
    );

    let (_, staff) = app.staff("GET", url, None).await;
    assert_eq!(staff["cards"].as_array().unwrap().len(), 3);
    assert_eq!(
        app.send("GET", url, None, None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.send("GET", url, Some("guest"), None, None).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(app.get("/admin/api/meta").await.1["dashboard"], true);
}

#[tokio::test]
async fn the_menu_knows_groups_and_icons() {
    let app = app_with(products_resource().group("Shop").icon("📦")).await;
    let (_, meta) = app.get("/admin/api/meta").await;
    assert_eq!(meta["resources"][0]["group"], "Shop");
    assert_eq!(meta["resources"][0]["icon"], "📦");
    assert_eq!(meta["resources"][1]["group"], Value::Null);
    assert_eq!(meta["dashboard"], false);
}

#[tokio::test]
async fn refuses_two_cards_with_one_key() {
    let ctx = context().await;
    let card = || Card::value("a", "A", |_| async { Ok(1) });
    let station = Station::new("Test").card(card()).card(card());
    assert!(station.mount(Router::new(), &ctx).is_err());
}
