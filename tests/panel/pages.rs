//! Pages of the app's own.

use axum::{http::StatusCode, Router};
use serde_json::json;
use stationmaster::{Page, Station};

use crate::support::{categories_resource, context, page, App};

fn reports() -> Page {
    Page::new("reports", "Reports")
        .icon("📈")
        .group("Shop")
        .load(|request| async move {
            Ok(json!({
                "user": request.user_pid,
                "locale": request.locale,
                "year": request.params.get("year"),
            }))
        })
}

async fn app_with_pages(pages: Vec<Page>) -> App {
    let ctx = context().await;
    let station = pages.into_iter().fold(
        Station::new("Test")
            .locales(&["en", "vi"])
            .resource(categories_resource())
            .script("stationmaster.page('reports', { render() {} });")
            .authorize(|_, _| async { true }),
        Station::page,
    );
    App {
        router: station.mount(Router::new(), &ctx).unwrap(),
    }
}

#[tokio::test]
async fn a_page_is_in_the_menu_and_gets_its_data() {
    let app = app_with_pages(vec![reports(), Page::new("help", "Help")]).await;

    let meta = app.get("/admin/api/meta").await.1;
    assert_eq!(
        meta["pages"],
        json!([
            { "key": "reports", "label": "Reports", "group": "Shop", "icon": "📈" },
            { "key": "help", "label": "Help", "group": null, "icon": null },
        ])
    );

    let (status, body) = app.get("/admin/api/pages/reports").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["data"],
        json!({ "user": "admin", "locale": "en", "year": null })
    );
    let (_, body) = app
        .send(
            "GET",
            "/admin/api/pages/reports?year=2026",
            Some("ann"),
            None,
            Some("vi"),
        )
        .await;
    assert_eq!(
        body["data"],
        json!({ "user": "ann", "locale": "vi", "year": "2026" })
    );
    // A page needn't have data.
    assert_eq!(
        app.get("/admin/api/pages/help").await.1,
        json!({ "data": null })
    );
    assert_eq!(
        app.get("/admin/api/pages/nothing").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_page_can_be_for_some_users_only() {
    let secret = reports().authorize(|_, pid| async move { pid == "admin" });
    let app = app_with_pages(vec![secret]).await;
    let url = "/admin/api/pages/reports";

    assert_eq!(app.staff("GET", url, None).await.0, StatusCode::FORBIDDEN);
    let meta = app.staff("GET", "/admin/api/meta", None).await.1;
    assert_eq!(meta["pages"], json!([]));
    assert_eq!(app.get(url).await.0, StatusCode::OK);
    assert_eq!(
        app.send("GET", url, None, None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_failing_page_keeps_the_reason_to_itself() {
    let broken =
        Page::new("reports", "Reports").load(|_| async { Err("no table `secrets`".to_string()) });
    let app = app_with_pages(vec![broken]).await;

    let (status, body) = app.get("/admin/api/pages/reports").await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(body, json!({ "message": "Couldn't load this page" }));
}

#[tokio::test]
async fn the_script_can_register_pages() {
    let app = app_with_pages(vec![reports()]).await;

    let (status, script) = page(&app, "/admin/custom.js").await;
    assert_eq!(status, StatusCode::OK);
    assert!(script.contains("page(key, page)"), "{script}");
}

#[tokio::test]
async fn refuses_pages_that_cant_work() {
    let ctx = context().await;
    let scripted = || Station::new("Test").script("");
    for station in [
        scripted().page(reports()).page(reports()),
        scripted().page(Page::new("", "Empty")),
        scripted().page(Page::new("a/b", "Slash")),
        // Nothing would draw it.
        Station::new("Test").page(reports()),
    ] {
        assert!(station.mount(Router::new(), &ctx).is_err());
    }
}
