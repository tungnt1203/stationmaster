//! Custom actions.

use axum::{http::StatusCode, Router};
use sea_orm::ConnectionTrait;
use serde_json::{json, Value};
use stationmaster::{Action, CustomAction, Field, Resource, Station};

use crate::support::{
    app_with, categories_resource, context, item, products_resource, renamable, App, PRODUCTS,
};

/// Products with an action that marks the chosen ones published, and one that
/// always fails.
fn publishable() -> Resource {
    let publish = CustomAction::new("publish", "Publish", |ctx, ids| async move {
        for id in &ids {
            let sql = format!("UPDATE products SET status = 'published' WHERE id = {id}");
            ctx.db
                .execute_unprepared(&sql)
                .await
                .map_err(|e| e.to_string())?;
        }
        Ok(format!("Published {}", ids.len()))
    });
    let refuse = CustomAction::new("refuse", "Refuse", |_, _| async {
        Err("Not today".to_string())
    })
    .requires(Action::Delete)
    .confirm();
    products_resource().action(publish).action(refuse)
}

#[tokio::test]
async fn an_action_runs_on_the_chosen_records_only() {
    let app = app_with(publishable()).await;
    let first = app.product("A", 1).await;
    let second = app.product("B", 1).await;
    let url = format!("{PRODUCTS}/actions/publish");

    let (status, body) = app.post(&url, json!({ "ids": [first, first] })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["message"], "Published 1");
    let status_of = |id| format!("{PRODUCTS}/{id}");
    assert_eq!(app.get(&status_of(first)).await.1["status"], "published");
    assert_eq!(app.get(&status_of(second)).await.1["status"], "draft");
}

#[tokio::test]
async fn an_action_checks_what_it_is_given() {
    let app = app_with(publishable()).await;
    let id = app.product("A", 1).await;
    let publish = format!("{PRODUCTS}/actions/publish");

    for ids in [json!([]), json!((1..=501).collect::<Vec<_>>())] {
        let (status, _) = app.post(&publish, json!({ "ids": ids })).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    // One missing record stops the whole run.
    let (status, _) = app.post(&publish, json!({ "ids": [id, 999] })).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let record = app.get(&format!("{PRODUCTS}/{id}")).await.1;
    assert_eq!(record["status"], "draft");

    let (status, _) = app
        .post(&format!("{PRODUCTS}/actions/nope"), json!({ "ids": [id] }))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, body) = app
        .post(
            &format!("{PRODUCTS}/actions/refuse"),
            json!({ "ids": [id] }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["message"], "Not today");
}

#[tokio::test]
async fn actions_follow_permissions() {
    // Staff may update but not delete, so only `publish` is theirs.
    let resource = publishable()
        .authorize(|_, pid, action| async move { pid == "admin" || action != Action::Delete });
    let app = app_with(resource).await;
    let id = app.product("A", 1).await;
    let body = Some(json!({ "ids": [id] }));

    let (_, meta) = app.staff("GET", "/admin/api/meta", None).await;
    assert_eq!(
        meta["resources"][0]["actions"],
        json!([{ "key": "publish", "label": "Publish", "confirm": false, "fields": [] }])
    );
    let refuse = format!("{PRODUCTS}/actions/refuse");
    assert_eq!(
        app.staff("POST", &refuse, body.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    let publish = format!("{PRODUCTS}/actions/publish");
    assert_eq!(
        app.staff("POST", &publish, body.clone()).await.0,
        StatusCode::OK
    );
    assert_eq!(
        app.send("POST", &publish, None, body, None).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn refuses_wrong_actions_and_computed_fields() {
    let ctx = context().await;
    let noop = || CustomAction::new("go", "Go", |_, _| async { Ok(String::new()) });
    for resource in [
        categories_resource().action(noop()).action(noop()),
        categories_resource().field(Field::computed("x", |_| Value::Null).sortable()),
        categories_resource().field(Field::computed("x", |_| Value::Null).searchable()),
        categories_resource().field(Field::computed("x", |_| Value::Null).filterable()),
    ] {
        let station = Station::new("Test").resource(resource);
        assert!(station.mount(Router::new(), &ctx).is_err());
    }
}

#[tokio::test]
async fn an_action_asks_for_input_and_checks_it() {
    let app = app_with(renamable()).await;
    let id = app.product("Mouse", 1).await;
    let url = format!("{PRODUCTS}/actions/rename");
    let record = format!("{PRODUCTS}/{id}");

    for (input, message) in [
        (json!({}), "Name can't be blank"),
        (json!({ "name": "admin" }), "That name is taken"),
    ] {
        let (status, body) = app.post(&url, json!({ "ids": [id], "input": input })).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["errors"], json!({ "name": message }));
    }
    assert_eq!(app.get(&record).await.1["name"], "Mouse");

    let (status, body) = app
        .post(
            &url,
            json!({ "ids": [id], "input": { "name": "Trackball" } }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let renamed = app.get(&record).await.1;
    // The checkbox came through as "no" and the number as its default.
    assert_eq!(renamed["name"], "Trackball false");
    assert_eq!(renamed["price"], 7);

    let (_, meta) = app.get("/admin/api/meta").await;
    let fields = &meta["resources"][0]["actions"][0]["fields"];
    assert_eq!(fields.as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn refuses_a_wrong_title_or_action_input() {
    let ctx = context().await;
    let ask = |field| {
        CustomAction::with_input("go", "Go", |_, _, _| async { Ok(String::new()) }).field(field)
    };
    for resource in [
        categories_resource().title("colour"),
        categories_resource()
            .field(Field::password("name", |p| Ok(p.to_string())))
            .title("name"),
        categories_resource().action(ask(Field::belongs_to("x", "categories", "name"))),
        categories_resource().action(ask(Field::computed("x", |_| Value::Null))),
    ] {
        let station = Station::new("Test").resource(resource);
        assert!(station.mount(Router::new(), &ctx).is_err());
    }
}

#[tokio::test]
async fn an_action_knows_who_runs_it() {
    let ctx = context().await;
    let approve = CustomAction::with_context("approve", "Approve", |action| async move {
        assert!(!action.headers.contains_key("authorization"));
        Ok(format!(
            "{} approved {} in {} ({})",
            action.user_pid,
            action.ids.len(),
            action.locale,
            action.headers["content-type"],
        ))
    });
    let router = Station::new("Test")
        .resource(products_resource().action(approve))
        .resource(categories_resource())
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    let (_, row) = app.post(PRODUCTS, item("Mouse", "draft")).await;
    let url = format!("{PRODUCTS}/actions/approve");
    let (status, body) = app.post(&url, json!({ "ids": [row["id"]] })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["message"], "admin approved 1 in en (application/json)");
}
