//! Downloading a list as CSV.

use axum::{http::StatusCode, Router};
use sea_orm::ConnectionTrait;
use serde_json::json;
use stationmaster::Station;

use crate::support::{
    app_with, categories_resource, category, context, csv, page, products_resource, App,
    CATEGORIES, PRODUCTS,
};

#[tokio::test]
async fn exports_what_the_list_shows_as_csv() {
    let app = app_with(products_resource().exportable()).await;
    let category = category(&app, "Mice, etc").await;
    for (name, status) in [("=HYPERLINK(1)", "draft"), ("Keyboard", "published")] {
        let (code, body) = app
            .post(
                PRODUCTS,
                json!({ "name": name, "price": -5, "status": status, "category_id": category }),
            )
            .await;
        assert_eq!(code, StatusCode::CREATED, "{body}");
    }

    let (status, headers, body) = app
        .raw(
            "GET",
            &format!("{PRODUCTS}/export?sort=name"),
            "admin",
            Vec::new(),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "text/csv; charset=utf-8");
    assert_eq!(
        headers["content-disposition"],
        "attachment; filename=\"products.csv\""
    );
    let text = String::from_utf8(body).unwrap();
    let lines: Vec<_> = text.trim_start_matches('\u{feff}').lines().collect();
    assert_eq!(lines.len(), 3, "{text}");
    assert!(lines[0].starts_with("ID,Name,Price"), "{text}");
    // A formula is defused, a negative number is not, a comma is quoted, and
    // keys are written as words.
    assert!(lines[1].contains("'=HYPERLINK(1),-5,"), "{text}");
    assert!(lines[1].contains("\"Mice, etc\""), "{text}");
    assert!(lines[2].contains("Published"), "{text}");

    // The list's search applies.
    let found = csv(&app, "?q=Keyboard").await.1;
    assert_eq!(found.lines().count(), 2, "{found}");
}

#[tokio::test]
async fn exporting_is_off_unless_asked_for_and_needs_read() {
    let app = app_with(products_resource()).await;
    assert_eq!(csv(&app, "").await.0, StatusCode::NOT_FOUND);

    let locked = products_resource()
        .exportable()
        .authorize(|_, _, _| async { false });
    let app = app_with(locked).await;
    assert_eq!(csv(&app, "").await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn refuses_to_export_only_part_of_a_list() {
    let ctx = context().await;
    let router = Station::new("Test")
        .resource(categories_resource().exportable())
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    ctx.db
        .execute_unprepared(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 10001) \
             INSERT INTO categories (name) SELECT 'c' || i FROM n",
        )
        .await
        .unwrap();
    let (status, body) = page(&app, &format!("{CATEGORIES}/export")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
}
