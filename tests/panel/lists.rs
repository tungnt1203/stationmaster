//! Search, sorting and pages.

use axum::{http::StatusCode, Router};
use serde_json::json;
use stationmaster::{Field, Resource, Station};

use crate::support::{
    categories_resource, context, names, products, products_resource, App, PRODUCTS,
};

#[tokio::test]
async fn searches_sorts_and_paginates() {
    let app = App::new().await;
    for i in 1..=25 {
        app.product(&format!("Item {i:02}"), 100 - i).await;
    }

    // Newest first, 20 to a page.
    let (_, first) = app.get(PRODUCTS).await;
    assert_eq!(first["total"], 25);
    assert_eq!(first["total_pages"], 2);
    assert_eq!(names(&first).len(), 20);
    assert_eq!(names(&first)[0], "Item 25");
    let (_, second) = app.get(&format!("{PRODUCTS}?page=2")).await;
    assert_eq!(names(&second).len(), 5);

    let (_, cheapest) = app.get(&format!("{PRODUCTS}?sort=price&dir=asc")).await;
    assert_eq!(names(&cheapest)[0], "Item 25");
    let (_, dearest) = app.get(&format!("{PRODUCTS}?sort=price&dir=desc")).await;
    assert_eq!(names(&dearest)[0], "Item 01");

    let (_, found) = app.get(&format!("{PRODUCTS}?q=Item%200")).await;
    assert_eq!(found["total"], 9);

    // Columns not marked sortable, or not real, are ignored.
    for sort in ["status", "nope"] {
        let (status, list) = app.get(&format!("{PRODUCTS}?sort={sort}")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(names(&list)[0], "Item 25");
    }

    // A silly page number is an empty page, not a crash.
    let (status, far) = app
        .get(&format!("{PRODUCTS}?page=18446744073709551615"))
        .await;
    assert_eq!(status, StatusCode::OK, "{far}");
}

#[tokio::test]
async fn search_treats_wildcards_as_text() {
    let app = App::new().await;
    for name in ["Mouse", "100% cotton", "snake_case", "back\\slash"] {
        app.product(name, 1).await;
    }
    for (query, found) in [
        ("%25", "100% cotton"),
        ("_", "snake_case"),
        ("%5C", "back\\slash"),
    ] {
        let (_, list) = app.get(&format!("{PRODUCTS}?q={query}")).await;
        assert_eq!(names(&list), [found], "{query}");
    }
}

#[tokio::test]
async fn search_ignores_case_and_reads_numbers_as_text() {
    let ctx = context().await;
    let resource = Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
        .field(Field::text("name").searchable())
        .field(Field::number("price").searchable())
        .field(Field::select("status", &[("draft", "Draft")]));
    let router = Station::new("Test")
        .resource(resource)
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    app.product("Mouse", 4250).await;
    app.product("Desk", 10).await;
    for query in ["mouse", "MOUSE", "425"] {
        let (_, list) = app.get(&format!("{PRODUCTS}?q={query}")).await;
        assert_eq!(names(&list), ["Mouse"], "{query}");
    }
}

#[tokio::test]
async fn a_list_starts_in_its_own_order_and_page_size() {
    let ctx = context().await;
    let router = Station::new("Test")
        .resource(products_resource().default_sort("price").per_page(2))
        .resource(categories_resource())
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    for (name, price) in [("B", 2), ("C", 3), ("A", 1)] {
        let body = json!({ "name": name, "price": price, "status": "draft" });
        assert_eq!(app.post(PRODUCTS, body).await.0, StatusCode::CREATED);
    }
    let list = app.get(PRODUCTS).await.1;
    assert_eq!(names(&list), ["A", "B"]);
    assert_eq!(list["total_pages"], 2);
    // The user's own sorting wins.
    let list = app.get(&format!("{PRODUCTS}?sort=price&dir=desc")).await.1;
    assert_eq!(names(&list), ["C", "B"]);
    // So does a size on offer; any other is ignored.
    let list = app.get(&format!("{PRODUCTS}?per_page=50")).await.1;
    assert_eq!(names(&list), ["A", "B", "C"]);
    let list = app.get(&format!("{PRODUCTS}?per_page=100000")).await.1;
    assert_eq!(names(&list).len(), 2);

    let meta = app.get("/admin/api/meta").await.1;
    let products = &meta["resources"][0];
    assert_eq!(
        products["sort"],
        json!({ "key": "price", "descending": false })
    );
    assert_eq!(products["page_sizes"], json!([2, 20, 50, 100]));
}

#[tokio::test]
async fn a_list_cannot_be_declared_wrong() {
    let ctx = context().await;
    for (resource, complaint) in [
        (products_resource().default_sort("pirce"), "pirce"),
        (products_resource().per_page(0), "from 1 to 100"),
        (products_resource().per_page(101), "from 1 to 100"),
    ] {
        let error = Station::new("Test")
            .resource(resource)
            .resource(categories_resource())
            .authorize(|_, _| async { true })
            .mount(Router::new(), &ctx)
            .expect_err("mounted");
        assert!(error.to_string().contains(complaint), "{error}");
    }
}
