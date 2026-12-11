//! Rules that look at the record: published products are left alone.

use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use serde_json::{json, Value};
use stationmaster::{Action, CustomAction, Id, Resource};

use crate::support::{app_with, item, products_resource, App, PRODUCTS};

/// Published products can't be changed or deleted; `ran` gets the ids the
/// custom action was given.
fn guarded(ran: Arc<Mutex<Vec<Id>>>) -> Resource {
    let touch = CustomAction::new("touch", "Touch", move |_, ids| {
        let ran = ran.clone();
        async move {
            ran.lock().unwrap().extend(ids);
            Ok("Touched.".to_string())
        }
    });
    products_resource()
        .action(touch)
        .authorize_record(|_, _, _, product| async move { product["status"] != "published" })
}

/// One draft and one published product, and their addresses.
async fn two_products(app: &App) -> (Value, Value, String, String) {
    let mut made = Vec::new();
    for (name, status) in [("Draft", "draft"), ("Published", "published")] {
        let (code, row) = app.post(PRODUCTS, item(name, status)).await;
        assert_eq!(code, StatusCode::CREATED, "{row}");
        made.push(row["id"].clone());
    }
    let url = |id: &Value| format!("{PRODUCTS}/{id}");
    let (draft, published) = (url(&made[0]), url(&made[1]));
    (made[0].clone(), made[1].clone(), draft, published)
}

#[tokio::test]
async fn a_record_can_be_seen_but_not_touched() {
    let app = app_with(guarded(Arc::default())).await;
    let (_, _, draft, published) = two_products(&app).await;
    let refused = "You can't do that to this record";

    let (status, row) = app.get(&published).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        row["_can"],
        json!({ "update": false, "delete": false, "actions": [] })
    );
    assert_eq!(
        app.get(&draft).await.1["_can"],
        json!({ "update": true, "delete": true, "actions": ["touch"] })
    );
    // Lists say it row by row. Newest first.
    let list = app.get(PRODUCTS).await.1;
    assert_eq!(list["rows"][0]["_can"]["delete"], false);
    assert_eq!(list["rows"][1]["_can"]["delete"], true);

    let (status, body) = app.patch(&published, json!({ "name": "New" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], refused);
    let (status, body) = app.delete(&published).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["message"], refused);
    assert_eq!(app.get(&published).await.1["name"], "Published");

    let (status, body) = app.patch(&draft, json!({ "name": "New" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(app.delete(&draft).await.0, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn an_action_skips_the_records_it_may_not_run_on() {
    let ran = Arc::new(Mutex::new(Vec::new()));
    let app = app_with(guarded(ran.clone())).await;
    let (draft, published, _, _) = two_products(&app).await;
    let url = format!("{PRODUCTS}/actions/touch");

    let (status, body) = app.post(&url, json!({ "ids": [draft, published] })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["message"],
        "Touched. (Skipped 1 you can't do this to.)"
    );
    assert_eq!(body["skipped"], json!([published]));
    assert_eq!(*ran.lock().unwrap(), vec![Id::Int(draft.as_i64().unwrap())]);

    // Nothing left to run on.
    let (status, _) = app.post(&url, json!({ "ids": [published] })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(ran.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn the_resources_own_rule_still_holds() {
    let resource =
        guarded(Arc::default()).authorize(|_, _, action| async move { action != Action::Delete });
    let app = app_with(resource).await;
    let (_, _, draft, _) = two_products(&app).await;

    assert_eq!(
        app.get(&draft).await.1["_can"],
        json!({ "update": true, "delete": false, "actions": ["touch"] })
    );
    assert_eq!(app.delete(&draft).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn without_such_a_rule_records_say_nothing() {
    let app = app_with(products_resource()).await;
    let id = app.product("Mouse", 1).await;

    let row = app.get(&format!("{PRODUCTS}/{id}")).await.1;
    assert!(row.get("_can").is_none(), "{row}");
}
