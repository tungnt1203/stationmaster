//! Fields hidden or locked for some users.

use axum::{http::StatusCode, Router};
use sea_orm::{ConnectionTrait, DbBackend, EntityTrait, Schema};
use serde_json::json;
use stationmaster::{Field, Resource, Station};

use crate::support::{
    categories_resource, category, context, product_tags, products, products_resource, tags_field,
    App, PRODUCTS,
};

/// `boss` has every field. Others can't see a product's description, and can
/// see but not change its price.
async fn guarded_app() -> App {
    let ctx = context().await;
    let boss = |_, pid: String| async move { pid == "boss" };
    let products = Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
        .title("description")
        .field(Field::text("name").searchable())
        .field(Field::number("price").sortable().editable_if(boss))
        .field(
            Field::text("description")
                .searchable()
                .sortable()
                .visible_if(boss),
        )
        .field(Field::text("status").optional())
        .exportable()
        .before_save(|mut product| async move {
            if product.is_new() && !product.values.contains_key("price") {
                product.set("price", 0);
            }
            Ok(product)
        });
    let router = Station::new("Test")
        .resource(products)
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    App { router }
}

#[tokio::test]
async fn a_hidden_field_does_not_exist_for_that_user() {
    let app = guarded_app().await;
    let body = json!({ "name": "Mouse", "price": 7, "description": "secret margin" });
    let url = format!("{PRODUCTS}/{}", app.boss_creates(PRODUCTS, body).await);

    let (_, theirs) = app.as_user("ann", "GET", &url, None).await;
    assert_eq!(theirs["name"], "Mouse");
    assert!(!theirs.to_string().contains("secret"), "{theirs}");
    let (_, list) = app.as_user("ann", "GET", PRODUCTS, None).await;
    assert!(!list.to_string().contains("secret"), "{list}");
    // Searching it would tell what it says.
    let search = format!("{PRODUCTS}?q=secret");
    assert_eq!(app.as_user("ann", "GET", &search, None).await.1["total"], 0);
    assert_eq!(
        app.as_user("boss", "GET", &search, None).await.1["total"],
        1
    );
    let (_, meta) = app.as_user("ann", "GET", "/admin/api/meta", None).await;
    assert!(!meta.to_string().contains("description"), "{meta}");

    // Sent anyway, it isn't written.
    let sneaky = json!({ "name": "Rat", "description": "overwritten" });
    app.as_user("ann", "PATCH", &url, Some(sneaky)).await;
    let (_, full) = app.as_user("boss", "GET", &url, None).await;
    assert_eq!(full["name"], "Rat");
    assert_eq!(full["description"], "secret margin");
}

#[tokio::test]
async fn a_locked_field_can_be_read_but_not_changed() {
    let app = guarded_app().await;
    let body = json!({ "name": "Mouse", "price": 7 });
    let url = format!("{PRODUCTS}/{}", app.boss_creates(PRODUCTS, body).await);

    let put = json!({ "name": "Rat", "price": 1 });
    let (status, after) = app.as_user("ann", "PUT", &url, Some(put)).await;
    assert_eq!(status, StatusCode::OK, "{after}");
    assert_eq!(after["price"], 7);
    // A PUT from someone who can't see a field leaves it alone.
    let patch = json!({ "price": 9 });
    let (_, after) = app.as_user("boss", "PATCH", &url, Some(patch)).await;
    assert_eq!(after["price"], 9);

    // On a new record a hook fills in what the user may not.
    let body = json!({ "name": "Free", "price": 100 });
    let (status, made) = app.as_user("ann", "POST", PRODUCTS, Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert_eq!(made["price"], 0);
}

#[tokio::test]
async fn deleting_takes_along_links_the_user_cannot_see() {
    let ctx = context().await;
    ctx.db
        .execute(&Schema::new(DbBackend::Sqlite).create_table_from_entity(product_tags::Entity))
        .await
        .unwrap();
    let tags =
        tags_field(("product_id", "category_id")).visible_if(|_, pid| async move { pid == "boss" });
    let router = Station::new("Test")
        .resource(products_resource().field(tags))
        .resource(categories_resource())
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    let red = category(&app, "Red").await;
    let body = json!({ "name": "Mouse", "price": 1, "status": "draft", "tags": [red] });
    let url = format!("{PRODUCTS}/{}", app.boss_creates(PRODUCTS, body).await);

    let (status, _) = app.as_user("ann", "DELETE", &url, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let left = product_tags::Entity::find().all(&ctx.db).await.unwrap();
    assert!(left.is_empty(), "{left:?}");
}
