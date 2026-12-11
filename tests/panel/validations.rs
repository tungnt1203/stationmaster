//! The ready-made rules: lengths, ranges, patterns and uniqueness.

use axum::{http::StatusCode, Router};
use sea_orm::ConnectionTrait;
use serde_json::{json, Value};
use stationmaster::{CustomAction, Field, Resource, Station};

use crate::support::{
    app_with, categories_resource, context, products, products_resource, App, CATEGORIES, PRODUCTS,
};

fn products_with(name: Field) -> Resource {
    Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
        .field(name)
        .field(Field::number("price"))
        .field(Field::select("status", &[("draft", "Draft")]))
        .field(Field::textarea("description"))
        .field(Field::belongs_to("category_id", "categories", "name"))
}

fn product(name: &str) -> Value {
    json!({ "name": name, "price": 1, "status": "draft" })
}

#[tokio::test]
async fn refuses_values_outside_the_rules_and_says_why() {
    let resource = Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
        .field(
            Field::text("name")
                .min_len(3)
                .max_len(8)
                .pattern(r"^[A-Z0-9-]+$"),
        )
        .field(Field::number("price").min(1).max(999))
        .field(Field::select("status", &[("draft", "Draft")]))
        // Blank is left to `required`.
        .field(Field::textarea("description").min_len(10));
    let app = app_with(resource).await;

    for (name, price, errors) in [
        (
            "AB",
            0,
            json!({
                "name": "Name must be at least 3 characters",
                "price": "Price must be 1 or more",
            }),
        ),
        (
            "ABCDEFGHI",
            1000,
            json!({
                "name": "Name must be at most 8 characters",
                "price": "Price must be 999 or less",
            }),
        ),
        (
            "lower",
            5,
            json!({ "name": "Name isn't in the right format" }),
        ),
    ] {
        let input = json!({ "name": name, "price": price, "status": "draft" });
        let (status, body) = app.post(PRODUCTS, input).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{name}");
        assert_eq!(body["errors"], errors, "{name}");
    }

    let input = json!({ "name": "AB-12", "price": 999, "status": "draft", "description": "" });
    let (status, body) = app.post(PRODUCTS, input).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

#[tokio::test]
async fn a_unique_value_belongs_to_one_record() {
    let app = app_with(products_with(Field::text("name").unique())).await;
    let mouse = app.product("Mouse", 1).await;
    let keyboard = app.product("Keyboard", 1).await;
    let taken = json!({ "name": "Name is already taken" });

    let (status, body) = app.post(PRODUCTS, product("Mouse")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["errors"], taken);

    let url = format!("{PRODUCTS}/{keyboard}");
    let (status, body) = app.patch(&url, json!({ "name": "Mouse" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["errors"], taken);
    assert_eq!(app.get(&url).await.1["name"], "Keyboard");

    // A record doesn't clash with itself.
    let url = format!("{PRODUCTS}/{mouse}");
    let (status, body) = app.put(&url, product("Mouse")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn uniqueness_can_be_within_another_column() {
    let app = app_with(products_with(
        Field::text("name").unique_within("category_id"),
    ))
    .await;
    let mut categories = Vec::new();
    for name in ["Wired", "Wireless"] {
        let (_, row) = app.post(CATEGORIES, json!({ "name": name })).await;
        categories.push(row["id"].clone());
    }
    let within = |category: &Value| {
        let mut input = product("Mouse");
        input["category_id"] = category.clone();
        input
    };

    let (status, _) = app.post(PRODUCTS, within(&categories[0])).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, other) = app.post(PRODUCTS, within(&categories[1])).await;
    assert_eq!(status, StatusCode::CREATED, "{other}");
    let (status, _) = app.post(PRODUCTS, within(&categories[0])).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Moving a record is checked too, though its name doesn't change.
    let url = format!("{PRODUCTS}/{}", other["id"]);
    let (status, body) = app
        .patch(&url, json!({ "category_id": categories[0] }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["errors"], json!({ "name": "Name is already taken" }));

    // Records without a category share one namespace.
    let (status, _) = app.post(PRODUCTS, product("Mouse")).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = app.post(PRODUCTS, product("Mouse")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_value_made_by_a_hook_must_be_unique_too() {
    // Whatever is typed, the app saves its own name.
    let resource =
        products_with(Field::text("name").unique()).before_save(|mut product| async move {
            product.set("name", "same-slug");
            Ok(product)
        });
    let app = app_with(resource).await;
    app.product("Mouse", 1).await;

    let (status, body) = app.post(PRODUCTS, product("Keyboard")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["errors"], json!({ "name": "Name is already taken" }));
}

#[tokio::test]
async fn a_unique_index_refusal_shows_under_its_field() {
    let ctx = context().await;
    ctx.db
        .execute_unprepared("CREATE UNIQUE INDEX products_name_key ON products (name)")
        .await
        .unwrap();
    // The resource doesn't say `unique`: only the database knows.
    let router = Station::new("Test")
        .resource(products_resource())
        .resource(categories_resource())
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    app.product("Mouse", 1).await;
    let keyboard = app.product("Keyboard", 1).await;
    let taken = json!({ "name": "Name is already taken" });

    let (status, body) = app.post(PRODUCTS, product("Mouse")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["errors"], taken);
    let url = format!("{PRODUCTS}/{keyboard}");
    let (status, body) = app.patch(&url, json!({ "name": "Mouse" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["errors"], taken);
}

#[tokio::test]
async fn an_actions_form_follows_the_rules() {
    let tag = CustomAction::with_input("tag", "Tag", |_, _, _| async { Ok(String::new()) })
        .field(Field::text("code").max_len(3));
    let app = app_with(products_resource().action(tag)).await;
    let id = app.product("Mouse", 1).await;

    let (status, body) = app
        .post(
            &format!("{PRODUCTS}/actions/tag"),
            json!({ "ids": [id], "input": { "code": "toolong" } }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["errors"],
        json!({ "code": "Code must be at most 3 characters" })
    );
}

#[tokio::test]
async fn refuses_rules_that_make_no_sense() {
    let ctx = context().await;
    let name = || Field::text("name");
    let ask = |field| {
        CustomAction::with_input("go", "Go", |_, _, _| async { Ok(String::new()) }).field(field)
    };
    for resource in [
        categories_resource().field(name().min(1)),
        categories_resource().field(Field::number("id").max_len(1)),
        categories_resource().field(name().min_len(5).max_len(2)),
        categories_resource().field(name().pattern("(")),
        categories_resource().field(name().unique_within("shop_id")),
        categories_resource().field(Field::password("name", |p| Ok(p.to_string())).unique()),
        categories_resource().action(ask(name().unique())),
        categories_resource().action(ask(name().pattern("["))),
    ] {
        let station = Station::new("Test").resource(resource);
        assert!(station.mount(Router::new(), &ctx).is_err());
    }
}
