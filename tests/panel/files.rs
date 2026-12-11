//! Uploads, downloads, and clearing out what no record holds.

use axum::{http::StatusCode, Router};
use loco_rs::app::AppContext;
use sea_orm::{ConnectionTrait, DbBackend, Schema};
use serde_json::{json, Value};
use stationmaster::{Action, Field, Resource, Station};

use crate::support::{context, documents, App, DOCUMENTS};

/// Documents with a file, kept in memory. `staff` may only read.
async fn documents_app() -> App {
    documents_with_storage().await.0
}

/// The same, handing out the context to look into its storage.
async fn documents_with_storage() -> (App, AppContext) {
    let mut ctx = context().await;
    ctx.storage = loco_rs::storage::Storage::single(loco_rs::storage::drivers::mem::new()).into();
    ctx.db
        .execute(&Schema::new(DbBackend::Sqlite).create_table_from_entity(documents::Entity))
        .await
        .unwrap();
    let resource = Resource::new::<documents::Entity, documents::ActiveModel>("documents", "Docs")
        .field(Field::text("name"))
        .field(Field::file("attachment"))
        .authorize(|_, pid, action| async move { pid == "admin" || action == Action::Read });
    let router = Station::new("Test")
        .resource(resource)
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    (App { router }, ctx)
}

#[tokio::test]
async fn a_file_is_uploaded_saved_and_downloaded_as_an_attachment() {
    let app = documents_app().await;
    // Bigger than axum's usual limit.
    let content = vec![7u8; 3 * 1024 * 1024];
    let path = app.upload("..%2F..%2Fmy%20page.html", &content).await;
    assert!(path.starts_with("stationmaster/documents/attachment/"));
    assert!(path.ends_with("/my_page.html"), "{path}");

    let (status, row) = app
        .post(DOCUMENTS, json!({ "name": "A", "attachment": path }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    let url = format!("{DOCUMENTS}/{}", row["id"]);
    let file = format!("{url}/files/attachment");

    // Readers may download it.
    let (status, headers, body) = app.raw("GET", &file, "staff", Vec::new()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, content);
    assert_eq!(headers["content-type"], "application/octet-stream");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(
        headers["content-disposition"],
        "attachment; filename*=UTF-8''my_page.html"
    );

    // A replace that doesn't mention the file keeps it; null removes it.
    let (_, kept) = app.put(&url, json!({ "name": "B" })).await;
    assert_eq!(kept["attachment"], path.as_str());
    let (_, cleared) = app
        .put(&url, json!({ "name": "B", "attachment": null }))
        .await;
    assert_eq!(cleared["attachment"], Value::Null);
    assert_eq!(app.get(&file).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_record_cannot_point_at_some_other_file() {
    let app = documents_app().await;
    for path in [
        "secrets.env",
        "/etc/passwd",
        "stationmaster/documents/attachment/../../../secrets.env",
        "stationmaster/documents/attachment/a/../secret",
        "stationmaster/documents/attachment/a/b/c",
        "stationmaster/other/attachment/abc/file",
    ] {
        let (status, body) = app
            .post(DOCUMENTS, json!({ "name": "A", "attachment": path }))
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{path}: {body}");
    }
}

#[tokio::test]
async fn uploading_needs_permission_to_write_and_a_file_field() {
    let app = documents_app().await;
    let url = format!("{DOCUMENTS}/uploads/attachment?filename=a");
    assert_eq!(
        app.raw("POST", &url, "staff", vec![1]).await.0,
        StatusCode::FORBIDDEN
    );
    let wrong = format!("{DOCUMENTS}/uploads/name?filename=a");
    assert_eq!(
        app.raw("POST", &wrong, "admin", vec![1]).await.0,
        StatusCode::NOT_FOUND
    );
    let too_big = vec![0u8; 10 * 1024 * 1024 + 1];
    assert_eq!(
        app.raw("POST", &url, "admin", too_big).await.0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

async fn in_storage(ctx: &AppContext, path: &str) -> bool {
    ctx.storage
        .download::<Vec<u8>>(std::path::Path::new(path))
        .await
        .is_ok()
}

#[tokio::test]
async fn a_file_is_deleted_once_no_record_holds_it() {
    let (app, ctx) = documents_with_storage().await;
    let (first, second) = (app.upload("a", b"a").await, app.upload("b", b"b").await);
    let document = |path: &str| json!({ "name": "A", "attachment": path });
    let (_, one) = app.post(DOCUMENTS, document(&first)).await;
    let (_, two) = app.post(DOCUMENTS, document(&first)).await;
    let one = format!("{DOCUMENTS}/{}", one["id"]);
    let two = format!("{DOCUMENTS}/{}", two["id"]);

    // Changing something else keeps the file.
    app.patch(&one, json!({ "name": "B" })).await;
    app.put(&one, json!({ "name": "C" })).await;
    assert!(in_storage(&ctx, &first).await);

    // Replaced on one record, but the other still holds it.
    app.patch(&one, document(&second)).await;
    assert!(in_storage(&ctx, &first).await);
    assert_eq!(app.delete(&two).await.0, StatusCode::NO_CONTENT);
    assert!(!in_storage(&ctx, &first).await);

    // Removing it from a record deletes it too.
    assert!(in_storage(&ctx, &second).await);
    app.patch(&one, json!({ "attachment": null })).await;
    assert!(!in_storage(&ctx, &second).await);
}

#[tokio::test]
async fn a_file_the_panel_did_not_upload_is_left_alone() {
    let (app, ctx) = documents_with_storage().await;
    let path = "imports/report.pdf";
    ctx.storage
        .upload(std::path::Path::new(path), &"kept".into())
        .await
        .unwrap();
    // As the app itself might have saved it.
    let row = documents::ActiveModel {
        name: sea_orm::Set("A".to_string()),
        attachment: sea_orm::Set(Some(path.to_string())),
        ..Default::default()
    };
    let row = sea_orm::ActiveModelTrait::insert(row, &ctx.db)
        .await
        .unwrap();

    let url = format!("{DOCUMENTS}/{}", row.id);
    assert_eq!(app.delete(&url).await.0, StatusCode::NO_CONTENT);
    assert!(in_storage(&ctx, path).await);
}

fn documents_station() -> Station {
    Station::new("Test").resource(
        Resource::new::<documents::Entity, documents::ActiveModel>("documents", "Docs")
            .field(Field::text("name"))
            .field(Field::file("attachment")),
    )
}

/// Upload two files, save one in a record, and sweep.
async fn sweeps_only_what_no_record_holds(app: App, ctx: AppContext) {
    let (saved, abandoned) = (app.upload("a", b"a").await, app.upload("b", b"b").await);
    app.post(DOCUMENTS, json!({ "name": "A", "attachment": saved }))
        .await;
    let other = "imports/report.pdf";
    ctx.storage
        .upload(std::path::Path::new(other), &"kept".into())
        .await
        .unwrap();
    let station = documents_station();

    // Too fresh: its form may still be open.
    let hour = std::time::Duration::from_secs(3600);
    assert_eq!(station.delete_unused_uploads(&ctx, hour).await.unwrap(), 0);
    assert!(in_storage(&ctx, &abandoned).await);

    let now = std::time::Duration::ZERO;
    assert_eq!(station.delete_unused_uploads(&ctx, now).await.unwrap(), 1);
    assert!(!in_storage(&ctx, &abandoned).await);
    assert!(in_storage(&ctx, &saved).await);
    assert!(in_storage(&ctx, other).await);
}

#[tokio::test]
async fn abandoned_uploads_can_be_swept() {
    let (app, ctx) = documents_with_storage().await;
    sweeps_only_what_no_record_holds(app, ctx).await;
}

#[tokio::test]
async fn abandoned_uploads_can_be_swept_from_disk() {
    let dir = std::env::temp_dir().join(format!("stationmaster-sweep-{}", std::process::id()));
    let mut ctx = context().await;
    ctx.storage = loco_rs::storage::Storage::single(
        loco_rs::storage::drivers::local::new_with_prefix(&dir).unwrap(),
    )
    .into();
    ctx.db
        .execute(&Schema::new(DbBackend::Sqlite).create_table_from_entity(documents::Entity))
        .await
        .unwrap();
    let router = documents_station()
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    sweeps_only_what_no_record_holds(App { router }, ctx).await;
    std::fs::remove_dir_all(dir).unwrap();
}
