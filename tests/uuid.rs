//! Tables whose ids are UUIDs, against an in-memory SQLite database.

use std::sync::{Arc, Mutex};

use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Router,
};
use loco_rs::{app::AppContext, auth::jwt::JWT, tests_cfg::app::get_app_context};
use sea_orm::{
    ColumnTrait, Condition, ConnectOptions, ConnectionTrait, Database, DbBackend, EntityTrait,
    QueryFilter, Schema,
};
use serde_json::{json, Value};
use stationmaster::{CustomAction, Field, Id, Resource, Station};
use tower::ServiceExt;

mod authors {
    use sea_orm::{entity::prelude::*, ActiveValue::Set};
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "authors")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub name: String,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {
        fn new() -> Self {
            Self {
                id: Set(Uuid::new_v4()),
                ..ActiveModelTrait::default()
            }
        }
    }
}

mod posts {
    use sea_orm::{entity::prelude::*, ActiveValue::Set};
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "posts")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub title: String,
        pub author_id: Option<Uuid>,
        #[sea_orm(default_expr = "Expr::current_timestamp()")]
        pub created_at: DateTimeUtc,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {
        fn new() -> Self {
            Self {
                id: Set(Uuid::new_v4()),
                ..ActiveModelTrait::default()
            }
        }
    }
}

/// The people thanked in a post.
mod thanks {
    use sea_orm::entity::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "thanks")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub post_id: Uuid,
        #[sea_orm(primary_key, auto_increment = false)]
        pub author_id: Uuid,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// A history whose `subject_id` can hold a UUID.
mod changes {
    use sea_orm::entity::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "admin_changes")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub subject_table: String,
        pub subject_id: String,
        pub action: String,
        pub user_pid: String,
        pub changes: Option<Json>,
        #[sea_orm(default_expr = "Expr::current_timestamp()")]
        pub created_at: DateTimeUtc,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// A history made for integer ids only.
mod old_changes {
    use sea_orm::entity::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "old_changes")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub subject_table: String,
        pub subject_id: i64,
        pub action: String,
        pub user_pid: String,
        pub changes: Option<Json>,
        pub created_at: DateTimeUtc,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

const SECRET: &str = "c2VjcmV0c2VjcmV0c2VjcmV0c2VjcmV0c2VjcmV0c2VjcmV0";
const AUTHORS: &str = "/admin/api/resources/authors";
const POSTS: &str = "/admin/api/resources/posts";

async fn context() -> AppContext {
    let mut options = ConnectOptions::new("sqlite::memory:");
    options.max_connections(1);
    let db = Database::connect(options).await.unwrap();
    let schema = Schema::new(DbBackend::Sqlite);
    for table in [
        schema.create_table_from_entity(authors::Entity),
        schema.create_table_from_entity(posts::Entity),
        schema.create_table_from_entity(thanks::Entity),
        schema.create_table_from_entity(changes::Entity),
    ] {
        db.execute(&table).await.unwrap();
    }
    let mut ctx = get_app_context().await;
    ctx.db = db;
    ctx.config.auth = Some(
        serde_json::from_value(json!({ "jwt": { "secret": SECRET, "expiration": 3600 } })).unwrap(),
    );
    ctx
}

fn authors_resource() -> Resource {
    Resource::new::<authors::Entity, authors::ActiveModel>("authors", "Authors")
        .field(Field::text("name").searchable())
        .has_many("posts", "author_id")
}

fn posts_resource() -> Resource {
    Resource::new::<posts::Entity, posts::ActiveModel>("posts", "Posts")
        .field(Field::text("title").searchable())
        .field(Field::belongs_to("author_id", "authors", "name").filterable())
        .field(Field::many_to_many::<thanks::Entity, thanks::ActiveModel>(
            "thanks",
            "authors",
            "name",
            ("post_id", "author_id"),
        ))
}

struct App(Router);

impl App {
    async fn send(&self, method: &str, url: &str, body: Option<Value>) -> (StatusCode, Value) {
        let token = JWT::new(SECRET)
            .generate_token(3600, "admin".to_string(), serde_json::Map::new())
            .unwrap();
        let request = Request::builder()
            .method(method)
            .uri(url)
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {token}"));
        let body = body.map_or_else(Body::empty, |b| Body::from(b.to_string()));
        let response = self
            .0
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn get(&self, url: &str) -> Value {
        let (status, body) = self.send("GET", url, None).await;
        assert_eq!(status, StatusCode::OK, "{url}: {body}");
        body
    }

    /// Create a record and return its id.
    async fn make(&self, url: &str, body: Value) -> String {
        let (status, row) = self.send("POST", url, Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{row}");
        row["id"].as_str().expect("a UUID").to_string()
    }
}

/// The app, the database, and the ids its action was given.
async fn app() -> (App, AppContext, Arc<Mutex<Vec<Id>>>) {
    let ctx = context().await;
    let given = Arc::new(Mutex::new(Vec::new()));
    let seen = given.clone();
    let publish = CustomAction::new("publish", "Publish", move |ctx, ids| {
        let seen = seen.clone();
        async move {
            // The ids go into a query as they are.
            let found = posts::Entity::find()
                .filter(posts::Column::Id.is_in(ids.clone()))
                .all(&ctx.db)
                .await
                .map_err(|e| e.to_string())?;
            seen.lock().unwrap().extend(ids);
            Ok(format!("Published {}", found.len()))
        }
    });
    let router = Station::new("Test")
        .resource(authors_resource())
        .resource(posts_resource().action(publish))
        .history::<changes::Entity, changes::ActiveModel>()
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    (App(router), ctx, given)
}

#[tokio::test]
async fn records_with_uuids_can_be_created_changed_and_deleted() {
    let (app, _, _) = app().await;
    let id = app.make(POSTS, json!({ "title": "Hello" })).await;
    let url = format!("{POSTS}/{id}");
    assert_eq!(app.get(&url).await["title"], "Hello");

    let (status, row) = app
        .send("PATCH", &url, Some(json!({ "title": "Hi" })))
        .await;
    assert_eq!(status, StatusCode::OK, "{row}");
    assert_eq!(row["title"], "Hi");

    let history = app.get(&format!("{url}/history")).await;
    assert_eq!(history[0]["changes"]["title"], json!(["Hello", "Hi"]));
    assert_eq!(history[1]["action"], "create");

    let (status, _) = app.send("DELETE", &url, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(app.get(POSTS).await["total"], 0);
}

#[tokio::test]
async fn relations_work_with_uuids() {
    let (app, _, _) = app().await;
    let ann = app.make(AUTHORS, json!({ "name": "Ann" })).await;
    let bob = app.make(AUTHORS, json!({ "name": "Bob" })).await;
    let id = app
        .make(
            POSTS,
            json!({ "title": "Hello", "author_id": ann, "thanks": [bob] }),
        )
        .await;
    let url = format!("{POSTS}/{id}");

    let post = app.get(&url).await;
    assert_eq!(post["_labels"]["author_id"], "Ann");
    assert_eq!(post["thanks"], json!([bob]));
    assert_eq!(post["_labels"]["thanks"], json!(["Bob"]));

    let related = app
        .get(&format!("{AUTHORS}/{ann}/has_many/posts/author_id"))
        .await;
    assert_eq!(related["total"], 1);
    assert_eq!(
        app.get(&format!("{POSTS}?f.author_id={ann}")).await["total"],
        1
    );
    assert_eq!(
        app.get(&format!("{POSTS}?f.author_id={bob}")).await["total"],
        0
    );

    let options = format!("{POSTS}/options/author_id");
    assert_eq!(app.get(&options).await.as_array().unwrap().len(), 2);
    let named = app.get(&format!("{options}?ids={bob}")).await;
    assert_eq!(named[0]["label"], "Bob");
    let typed = app.get(&format!("{options}?q={ann}")).await;
    assert_eq!(typed[0]["label"], "Ann");

    // Whoever is pointed at can't be deleted.
    for author in [&ann, &bob] {
        let (status, _) = app
            .send("DELETE", &format!("{AUTHORS}/{author}"), None)
            .await;
        assert_eq!(status, StatusCode::CONFLICT);
    }
    let (status, row) = app.send("PATCH", &url, Some(json!({ "thanks": [] }))).await;
    assert_eq!(status, StatusCode::OK, "{row}");
    assert_eq!(row["thanks"], json!([]));
}

#[tokio::test]
async fn actions_get_the_uuids() {
    let (app, _, given) = app().await;
    let id = app.make(POSTS, json!({ "title": "Hello" })).await;
    let url = format!("{POSTS}/actions/publish");
    let (status, body) = app.send("POST", &url, Some(json!({ "ids": [id] }))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["message"], "Published 1");
    assert_eq!(given.lock().unwrap()[0].to_string(), id);
}

/// An id of the wrong kind is refused before it reaches the database.
#[tokio::test]
async fn numbers_are_not_taken_for_uuids() {
    let (app, _, _) = app().await;
    for url in [format!("{POSTS}/1"), format!("{POSTS}/nonsense")] {
        let (status, _) = app.send("GET", &url, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{url}");
    }
    for body in [
        json!({ "title": "x", "author_id": 1 }),
        json!({ "title": "x", "thanks": [1] }),
    ] {
        let (status, errors) = app.send("POST", POSTS, Some(body)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{errors}");
    }
    let (status, _) = app
        .send("GET", &format!("{POSTS}?f.author_id=1"), None)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let url = format!("{POSTS}/actions/publish");
    let (status, _) = app.send("POST", &url, Some(json!({ "ids": [1] }))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn row_rules_hold_for_uuids() {
    let ctx = context().await;
    let posts = posts_resource()
        .rows(|_, _| async { Condition::all().add(posts::Column::Title.starts_with("Mine")) });
    let router = Station::new("Test")
        .resource(authors_resource())
        .resource(posts)
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App(router);
    let id = app.make(POSTS, json!({ "title": "Mine" })).await;
    assert_eq!(app.get(&format!("{POSTS}/{id}")).await["title"], "Mine");
    let (status, _) = app
        .send("POST", POSTS, Some(json!({ "title": "Theirs" })))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_history_made_for_numbers_is_refused_at_boot() {
    let ctx = context().await;
    let error = Station::new("Test")
        .resource(authors_resource())
        .resource(posts_resource())
        .history::<old_changes::Entity, old_changes::ActiveModel>()
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .expect_err("mounted");
    assert!(error.to_string().contains("subject_id"), "{error}");
}
