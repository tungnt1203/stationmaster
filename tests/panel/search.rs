//! Searching every resource at once.

use axum::{http::StatusCode, Router};
use sea_orm::{ColumnTrait, Condition};
use serde_json::{json, Value};
use stationmaster::{Action, Field, Resource, Rows, Station};

use crate::support::{
    categories, context, item, products, products_resource, App, CATEGORIES, PRODUCTS,
};

const SEARCH: &str = "/admin/api/search";

fn named_categories() -> Resource {
    Resource::new::<categories::Entity, categories::ActiveModel>("categories", "Categories")
        .field(Field::text("name").searchable())
}

async fn app_of(products: Resource, categories: Resource) -> App {
    let ctx = context().await;
    let router = Station::new("Test")
        .resource(products)
        .resource(categories)
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    App { router }
}

/// The titles found, by resource.
fn titles(found: &Value) -> Vec<(&str, Vec<&str>)> {
    found
        .as_array()
        .unwrap()
        .iter()
        .map(|group| {
            let results = group["results"].as_array().unwrap();
            let titles = results.iter().map(|r| r["title"].as_str().unwrap());
            (group["resource"].as_str().unwrap(), titles.collect())
        })
        .collect()
}

#[tokio::test]
async fn finds_records_across_resources() {
    let app = app_of(products_resource(), named_categories()).await;
    app.product("Red mouse", 1).await;
    app.product("Keyboard", 1).await;
    app.post(CATEGORIES, json!({ "name": "Red things" })).await;

    let (status, found) = app.get(&format!("{SEARCH}?q=red")).await;
    assert_eq!(status, StatusCode::OK, "{found}");
    assert_eq!(
        titles(&found),
        [
            ("products", vec!["Red mouse"]),
            ("categories", vec!["Red things"])
        ]
    );
    assert_eq!(found[0]["label"], "Products");
    assert_eq!(found[0]["more"], false);

    for nothing in ["", "%20", "zebra", "%25"] {
        let found = app.get(&format!("{SEARCH}?q={nothing}")).await.1;
        assert_eq!(found, json!([]), "{nothing}");
    }
}

#[tokio::test]
async fn shows_a_few_of_each_and_says_there_are_more() {
    let app = app_of(products_resource(), named_categories()).await;
    for n in 1..=7 {
        app.product(&format!("Mouse {n}"), 1).await;
    }

    let found = app.get(&format!("{SEARCH}?q=mouse")).await.1;
    assert_eq!(found[0]["results"].as_array().unwrap().len(), 5);
    assert_eq!(found[0]["more"], true);
}

#[tokio::test]
async fn a_number_finds_the_record_with_that_id() {
    let app = app_of(products_resource(), named_categories()).await;
    app.product("Mouse", 1).await;
    app.product("Version 1 keyboard", 1).await;

    for typed in ["1", "%231"] {
        let found = app.get(&format!("{SEARCH}?q={typed}")).await.1;
        assert_eq!(found[0]["results"][0]["title"], "Mouse", "{typed}");
    }
}

#[tokio::test]
async fn gives_away_nothing_a_list_wouldnt() {
    // Staff see drafts only, and may not read categories at all.
    let products = products_resource().rows(|_, pid| async move {
        if pid == "admin" {
            Rows::All
        } else {
            Condition::all()
                .add(products::Column::Status.eq("draft"))
                .into()
        }
    });
    let categories =
        named_categories().authorize(|_, pid, _: Action| async move { pid == "admin" });
    let app = app_of(products, categories).await;
    app.post(PRODUCTS, item("Secret draft", "draft")).await;
    app.post(PRODUCTS, item("Secret launch", "published")).await;
    app.post(CATEGORIES, json!({ "name": "Secret plans" }))
        .await;

    let url = format!("{SEARCH}?q=secret");
    let (_, found) = app.staff("GET", &url, None).await;
    assert_eq!(titles(&found), [("products", vec!["Secret draft"])]);
    // Nor by its id.
    let by_id = app.staff("GET", &format!("{SEARCH}?q=2"), None).await.1;
    assert_eq!(by_id, json!([]));
    assert_eq!(
        app.send("GET", &url, None, None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn doesnt_search_a_field_the_user_cant_see() {
    let resource = Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
        .field(Field::text("name").searchable())
        .field(Field::number("price"))
        .field(Field::select("status", &[("draft", "Draft")]))
        .field(
            Field::textarea("description")
                .searchable()
                .visible_if(|_, pid| async move { pid == "admin" }),
        );
    let app = app_of(resource, named_categories()).await;
    let mut input = item("Mouse", "draft");
    input["description"] = "confidential".into();
    app.post(PRODUCTS, input).await;

    let url = format!("{SEARCH}?q=confidential");
    assert_eq!(titles(&app.get(&url).await.1).len(), 1);
    assert_eq!(app.staff("GET", &url, None).await.1, json!([]));
}

#[tokio::test]
async fn a_resource_can_stay_out_of_it() {
    let app = app_of(
        products_resource().hide_from_global_search(),
        named_categories(),
    )
    .await;
    app.product("Red mouse", 1).await;

    let found = app.get(&format!("{SEARCH}?q=red")).await.1;
    assert_eq!(found, json!([]));
    // Its own list still searches.
    let list = app.get(&format!("{PRODUCTS}?q=red")).await.1;
    assert_eq!(list["total"], 1);
}

#[tokio::test]
async fn the_menu_offers_it_only_if_something_can_be_searched() {
    let app = app_of(products_resource(), named_categories()).await;
    assert_eq!(app.get("/admin/api/meta").await.1["search"], true);
    let app = app_of(
        products_resource().hide_from_global_search(),
        crate::support::categories_resource(),
    )
    .await;
    assert_eq!(app.get("/admin/api/meta").await.1["search"], false);
}
