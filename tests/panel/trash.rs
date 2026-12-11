//! Deleting that can be undone.

use std::sync::{Arc, Mutex};

use axum::{http::StatusCode, Router};
use sea_orm::{ConnectionTrait, DbBackend, Schema};
use serde_json::{json, Value};
use stationmaster::{Action, CustomAction, Field, Resource, Station};

use crate::support::{admin_changes, categories_resource, context, App};

mod folders {
    use sea_orm::entity::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "folders")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub name: String,
        pub deleted_at: Option<DateTimeWithTimeZone>,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

mod notes {
    use sea_orm::entity::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "notes")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub title: String,
        pub folder_id: Option<i64>,
        pub deleted_at: Option<DateTimeWithTimeZone>,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

const FOLDERS: &str = "/admin/api/resources/folders";
const NOTES: &str = "/admin/api/resources/notes";

fn folders() -> Resource {
    Resource::new::<folders::Entity, folders::ActiveModel>("folders", "Folders")
        .field(Field::text("name").searchable())
        .has_many("notes", "folder_id")
        .soft_delete("deleted_at")
}

fn notes() -> Resource {
    Resource::new::<notes::Entity, notes::ActiveModel>("notes", "Notes")
        .field(Field::text("title"))
        .field(Field::belongs_to("folder_id", "folders", "name"))
        .soft_delete("deleted_at")
}

async fn app(folders: Resource, notes: Resource) -> App {
    let ctx = context().await;
    let schema = Schema::new(DbBackend::Sqlite);
    for table in [
        schema.create_table_from_entity(folders::Entity),
        schema.create_table_from_entity(notes::Entity),
        schema.create_table_from_entity(admin_changes::Entity),
    ] {
        ctx.db.execute(&table).await.unwrap();
    }
    let router = Station::new("Test")
        .resource(folders)
        .resource(notes)
        .history::<admin_changes::Entity, admin_changes::ActiveModel>()
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    App { router }
}

/// Create something and return its address and id.
async fn made(app: &App, url: &str, body: Value) -> (String, Value) {
    let (status, row) = app.post(url, body).await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    (format!("{url}/{}", row["id"]), row["id"].clone())
}

async fn total(app: &App, url: &str) -> u64 {
    let (status, list) = app.get(url).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    list["total"].as_u64().unwrap()
}

#[tokio::test]
async fn deleting_moves_a_record_to_the_trash_and_back() {
    let app = app(folders(), notes()).await;
    let (url, _) = made(&app, FOLDERS, json!({ "name": "Work" })).await;
    let trash = format!("{FOLDERS}?trashed=1");
    let restore = format!("{url}/restore");
    // Nothing to restore yet.
    assert_eq!(app.post(&restore, json!({})).await.0, StatusCode::NOT_FOUND);

    assert_eq!(app.delete(&url).await.0, StatusCode::NO_CONTENT);
    assert_eq!(total(&app, FOLDERS).await, 0);
    assert_eq!(total(&app, &format!("{FOLDERS}?q=Work")).await, 0);
    assert_eq!(total(&app, &trash).await, 1);
    // Searching everything leaves the trash out too, even by id.
    for typed in ["Work", "1"] {
        let found = app.get(&format!("/admin/api/search?q={typed}")).await.1;
        assert_eq!(found, json!([]), "{typed}");
    }
    let (status, row) = app.get(&url).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(row["_trashed"], true);
    // It's gone already, and it's restored before it's changed.
    assert_eq!(app.delete(&url).await.0, StatusCode::NOT_FOUND);
    let (status, _) = app.patch(&url, json!({ "name": "New" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, body) = app.post(&restore, json!({})).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert_eq!(total(&app, FOLDERS).await, 1);
    assert_eq!(total(&app, &trash).await, 0);
    assert!(app.get(&url).await.1.get("_trashed").is_none());

    app.delete(&url).await;
    let forever = format!("{url}?forever=1");
    assert_eq!(app.delete(&forever).await.0, StatusCode::NO_CONTENT);
    assert_eq!(app.get(&url).await.0, StatusCode::NOT_FOUND);
    assert_eq!(total(&app, &trash).await, 0);
}

#[tokio::test]
async fn history_tells_the_trash_from_gone_forever() {
    let app = app(folders(), notes()).await;
    let (url, _) = made(&app, FOLDERS, json!({ "name": "Work" })).await;
    app.delete(&url).await;
    app.post(&format!("{url}/restore"), json!({})).await;

    let entries = app.get(&format!("{url}/history")).await.1;
    let actions: Vec<_> = entries
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap())
        .collect();
    assert_eq!(actions, ["restore", "delete", "create"]);
}

#[tokio::test]
async fn what_is_in_the_trash_cant_be_chosen_but_stays_chosen() {
    let app = app(folders(), notes()).await;
    let (folder, folder_id) = made(&app, FOLDERS, json!({ "name": "Old" })).await;
    let (note, _) = made(
        &app,
        NOTES,
        json!({ "title": "Kept", "folder_id": folder_id }),
    )
    .await;
    // In use or not, it can go to the trash.
    assert_eq!(app.delete(&folder).await.0, StatusCode::NO_CONTENT);

    let options = format!("{NOTES}/options/folder_id");
    assert_eq!(app.get(&options).await.1, json!([]));
    let named = app.get(&format!("{options}?ids={folder_id}")).await.1;
    assert_eq!(named[0]["label"], "Old");
    let (status, body) = app
        .post(NOTES, json!({ "title": "New", "folder_id": folder_id }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // The note that already points there keeps its name, and can be saved.
    assert_eq!(app.get(&note).await.1["_labels"]["folder_id"], "Old");
    let (status, body) = app
        .put(&note, json!({ "title": "Edited", "folder_id": folder_id }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn only_deleting_forever_minds_what_uses_the_record() {
    let app = app(folders(), notes()).await;
    let (folder, folder_id) = made(&app, FOLDERS, json!({ "name": "Work" })).await;
    let (note, _) = made(&app, NOTES, json!({ "title": "A", "folder_id": folder_id })).await;
    let related = format!("{folder}/has_many/notes/folder_id");
    assert_eq!(total(&app, &related).await, 1);

    app.delete(&note).await;
    assert_eq!(total(&app, &related).await, 0);
    app.delete(&folder).await;
    // The note in the trash still points at it.
    let forever = format!("{folder}?forever=1");
    assert_eq!(app.delete(&forever).await.0, StatusCode::CONFLICT);
    app.delete(&format!("{note}?forever=1")).await;
    assert_eq!(app.delete(&forever).await.0, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn restoring_needs_update_and_deleting_forever_needs_delete() {
    // Stays put once it's in the trash, as far as its record rule goes.
    let resource = folders().authorize_record(|_, _, action, folder| async move {
        action != Action::Delete || folder["name"] != "Keep"
    });
    let first = app(resource, notes()).await;
    let (url, _) = made(&first, FOLDERS, json!({ "name": "Keep" })).await;
    assert_eq!(first.delete(&url).await.0, StatusCode::FORBIDDEN);

    let read_only = folders().authorize(|_, pid, action| async move {
        pid == "admin" || action == Action::Read || action == Action::Delete
    });
    let second = app(read_only, notes()).await;
    let (url, _) = made(&second, FOLDERS, json!({ "name": "Work" })).await;
    second.delete(&url).await;
    let restore = format!("{url}/restore");
    assert_eq!(
        second.staff("POST", &restore, None).await.0,
        StatusCode::FORBIDDEN
    );
    let forever = format!("{url}?forever=1");
    assert_eq!(
        second.staff("DELETE", &forever, None).await.0,
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn actions_leave_the_trash_alone() {
    let ran = Arc::new(Mutex::new(0));
    let count = ran.clone();
    let touch = CustomAction::new("touch", "Touch", move |_, ids| {
        let count = count.clone();
        async move {
            *count.lock().unwrap() += ids.len();
            Ok(String::new())
        }
    });
    let app = app(folders().action(touch), notes()).await;
    let (url, id) = made(&app, FOLDERS, json!({ "name": "Work" })).await;
    app.delete(&url).await;

    let (status, _) = app
        .post(&format!("{FOLDERS}/actions/touch"), json!({ "ids": [id] }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(*ran.lock().unwrap(), 0);
}

#[tokio::test]
async fn refuses_a_trash_column_that_cant_work() {
    let ctx = context().await;
    for resource in [
        categories_resource().soft_delete("deleted_at"),
        categories_resource().soft_delete("name"),
        folders().field(Field::date("deleted_at")),
        folders().lock_version("deleted_at"),
    ] {
        let station = Station::new("Test").resource(resource);
        assert!(station.mount(Router::new(), &ctx).is_err());
    }
    // And without a trash there's none to look into.
    let app = crate::support::app_with(crate::support::products_resource()).await;
    let (status, _) = app.get("/admin/api/resources/categories?trashed=1").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
