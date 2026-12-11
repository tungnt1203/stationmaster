//! The test app: its tables, its resources and how to call it.

use axum::{body::to_bytes, body::Body, http::Request, http::StatusCode, Router};
use loco_rs::{app::AppContext, auth::jwt::JWT, tests_cfg::app::get_app_context};
use sea_orm::{ConnectOptions, ConnectionTrait, Database, DbBackend, Schema};
use serde_json::{json, Value};
use stationmaster::{CustomAction, Field, Resource, Station};
use tower::ServiceExt;

pub mod categories {
    use sea_orm::entity::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "categories")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub name: String,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

pub mod products {
    use sea_orm::entity::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "products")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub name: String,
        pub price: i64,
        pub status: String,
        pub description: Option<String>,
        pub category_id: Option<i64>,
        // Filled in by the database, like Loco's timestamps.
        #[sea_orm(default_expr = "Expr::current_timestamp()")]
        pub created_at: DateTimeWithTimeZone,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

pub mod flags {
    use sea_orm::entity::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "flags")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub name: String,
        pub active: bool,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

pub mod accounts {
    use sea_orm::entity::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "accounts")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub email: String,
        pub password: String,
        pub role: String,
        pub born_on: Option<Date>,
        pub settings: Option<Json>,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// A join table without an id, as Loco's `CreateJoinTable` migration makes.
pub mod product_tags {
    use sea_orm::entity::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "product_tags")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub product_id: i64,
        #[sea_orm(primary_key, auto_increment = false)]
        pub category_id: i64,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

pub mod documents {
    use sea_orm::entity::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "documents")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub name: String,
        pub attachment: Option<String>,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

pub mod admin_changes {
    use sea_orm::entity::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "admin_changes")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub subject_table: String,
        pub subject_id: i64,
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

// Loco expects the secret to be base64.
pub const SECRET: &str = "dGVzdHNlY3JldHRlc3RzZWNyZXQ=";

pub const PRODUCTS: &str = "/admin/api/resources/products";

pub const CATEGORIES: &str = "/admin/api/resources/categories";

pub fn products_resource() -> Resource {
    Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
        .field(Field::text("name").searchable().sortable())
        .field(Field::number("price").sortable())
        .field(
            Field::select("status", &[("draft", "Draft"), ("published", "Published")]).filterable(),
        )
        .field(Field::textarea("description"))
        .field(Field::belongs_to("category_id", "categories", "name").filterable())
        .field(Field::datetime("created_at").label("Created"))
}

pub fn categories_resource() -> Resource {
    Resource::new::<categories::Entity, categories::ActiveModel>("categories", "Categories")
        .field(Field::text("name"))
}

pub fn categories_with_products() -> Resource {
    categories_resource().has_many("products", "category_id")
}

pub fn station() -> Station {
    Station::new("Test")
        .locales(&["en", "vi"])
        .resource(products_resource())
        .resource(categories_resource())
        .authorize(|_, pid| async move { pid == "admin" })
}

pub async fn context() -> AppContext {
    let mut options = ConnectOptions::new("sqlite::memory:");
    // Every connection to `:memory:` is a separate database.
    options.max_connections(1);
    let db = Database::connect(options).await.unwrap();
    let schema = Schema::new(DbBackend::Sqlite);
    db.execute(&schema.create_table_from_entity(categories::Entity))
        .await
        .unwrap();
    db.execute(&schema.create_table_from_entity(products::Entity))
        .await
        .unwrap();

    let mut ctx = get_app_context().await;
    ctx.db = db;
    ctx.config.auth = Some(
        serde_json::from_value(json!({ "jwt": { "secret": SECRET, "expiration": 3600 } })).unwrap(),
    );
    ctx
}

pub struct App {
    pub router: Router,
}

impl App {
    pub async fn new() -> Self {
        let ctx = context().await;
        Self {
            router: station().mount(Router::new(), &ctx).unwrap(),
        }
    }

    pub async fn send(
        &self,
        method: &str,
        url: &str,
        user: Option<&str>,
        body: Option<Value>,
        locale: Option<&str>,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder()
            .method(method)
            .uri(url)
            .header("content-type", "application/json");
        if let Some(user) = user {
            let token = JWT::new(SECRET)
                .generate_token(3600, user.to_string(), serde_json::Map::new())
                .unwrap();
            request = request.header("authorization", format!("Bearer {token}"));
        }
        if let Some(locale) = locale {
            request = request.header("x-locale", locale);
        }
        let body = body.map_or_else(Body::empty, |b| Body::from(b.to_string()));
        let response = self
            .router
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, json)
    }

    pub async fn get(&self, url: &str) -> (StatusCode, Value) {
        self.send("GET", url, Some("admin"), None, None).await
    }

    pub async fn post(&self, url: &str, body: Value) -> (StatusCode, Value) {
        self.send("POST", url, Some("admin"), Some(body), None)
            .await
    }

    pub async fn put(&self, url: &str, body: Value) -> (StatusCode, Value) {
        self.send("PUT", url, Some("admin"), Some(body), None).await
    }

    pub async fn patch(&self, url: &str, body: Value) -> (StatusCode, Value) {
        self.send("PATCH", url, Some("admin"), Some(body), None)
            .await
    }

    pub async fn delete(&self, url: &str) -> (StatusCode, Value) {
        self.send("DELETE", url, Some("admin"), None, None).await
    }

    /// Create a product and return its id.
    pub async fn product(&self, name: &str, price: i64) -> i64 {
        let (status, row) = self
            .post(
                PRODUCTS,
                json!({ "name": name, "price": price, "status": "draft" }),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{row}");
        row["id"].as_i64().unwrap()
    }
}

pub fn names(list: &Value) -> Vec<&str> {
    list["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect()
}

impl App {
    pub async fn staff(&self, method: &str, url: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.send(method, url, Some("staff"), body, None).await
    }

    /// A category with one product in it, made by the admin.
    pub async fn category_with_product(&self) -> (String, String) {
        let (_, category) = self.post(CATEGORIES, json!({ "name": "Secret" })).await;
        let (status, product) = self
            .post(
                PRODUCTS,
                json!({ "name": "Mouse", "price": 1, "status": "draft", "category_id": category["id"] }),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{product}");
        (
            format!("{CATEGORIES}/{}", category["id"]),
            format!("{PRODUCTS}/{}", product["id"]),
        )
    }
}

pub async fn app_with(resource: Resource) -> App {
    let ctx = context().await;
    let router = Station::new("Test")
        .resource(resource)
        .resource(categories_resource())
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    App { router }
}

/// Renames the chosen products to what the user typed.
pub fn renamable() -> Resource {
    let rename = CustomAction::with_input("rename", "Rename", |ctx, ids, input| async move {
        for id in ids {
            let sql = format!(
                "UPDATE products SET name = '{} {}', price = {} WHERE id = {id}",
                input["name"].as_str().unwrap(),
                input["loud"],
                input["price"],
            );
            ctx.db
                .execute_unprepared(&sql)
                .await
                .map_err(|e| e.to_string())?;
        }
        Ok("Renamed".to_string())
    })
    .field(Field::text("name").required().validate(|v| {
        (v != "admin")
            .then_some(())
            .ok_or_else(|| "That name is taken".to_string())
    }))
    .field(Field::boolean("loud"))
    .field(Field::number("price").default(7));
    products_resource().title("name").action(rename)
}

pub fn tags_field(columns: (&str, &str)) -> Field {
    Field::many_to_many::<product_tags::Entity, product_tags::ActiveModel>(
        "tags",
        "categories",
        "name",
        columns,
    )
}

pub async fn category(app: &App, name: &str) -> i64 {
    let (status, row) = app.post(CATEGORIES, json!({ "name": name })).await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    row["id"].as_i64().unwrap()
}

pub const DOCUMENTS: &str = "/admin/api/resources/documents";

impl App {
    /// Send raw bytes, and get raw bytes and headers back.
    pub async fn raw(
        &self,
        method: &str,
        url: &str,
        user: &str,
        body: Vec<u8>,
    ) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let token = JWT::new(SECRET)
            .generate_token(3600, user.to_string(), serde_json::Map::new())
            .unwrap();
        let request = Request::builder()
            .method(method)
            .uri(url)
            .header("authorization", format!("Bearer {token}"))
            .body(Body::from(body))
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, bytes.to_vec())
    }

    pub async fn upload(&self, filename: &str, content: &[u8]) -> String {
        let url = format!("{DOCUMENTS}/uploads/attachment?filename={filename}");
        let (status, _, body) = self.raw("POST", &url, "admin", content.to_vec()).await;
        assert_eq!(status, StatusCode::CREATED);
        let body: Value = serde_json::from_slice(&body).unwrap();
        body["path"].as_str().unwrap().to_string()
    }
}

pub async fn page(app: &App, url: &str) -> (StatusCode, String) {
    let (status, _, body) = app.raw("GET", url, "admin", Vec::new()).await;
    (status, String::from_utf8(body).unwrap())
}

pub async fn csv(app: &App, query: &str) -> (StatusCode, String) {
    page(app, &format!("{PRODUCTS}/export{query}")).await
}

/// Documents whose `attachment` column holds formatted text.
pub async fn rich_documents() -> (App, AppContext) {
    let ctx = context().await;
    for table in [
        Schema::new(DbBackend::Sqlite).create_table_from_entity(documents::Entity),
        Schema::new(DbBackend::Sqlite).create_table_from_entity(admin_changes::Entity),
    ] {
        ctx.db.execute(&table).await.unwrap();
    }
    let resource = Resource::new::<documents::Entity, documents::ActiveModel>("documents", "Docs")
        .field(Field::text("name"))
        .field(Field::rich_text("attachment").label("Body").required())
        .exportable();
    let router = Station::new("Test")
        .resource(resource)
        .history::<admin_changes::Entity, admin_changes::ActiveModel>()
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    (App { router }, ctx)
}

/// `boss` reaches everything. `ann` reaches draft products and the categories
/// whose names start with "A". Anyone else reaches nothing.
pub async fn limited_app() -> (App, AppContext) {
    use sea_orm::{ColumnTrait, Condition};
    use stationmaster::Rows;

    let ctx = context().await;
    for table in [
        Schema::new(DbBackend::Sqlite).create_table_from_entity(product_tags::Entity),
        Schema::new(DbBackend::Sqlite).create_table_from_entity(admin_changes::Entity),
    ] {
        ctx.db.execute(&table).await.unwrap();
    }
    let reach = |pid: &str, condition: Condition| match pid {
        "boss" => Rows::All,
        "ann" => Rows::Where(condition),
        _ => Rows::None,
    };
    let products = products_resource()
        .field(tags_field(("product_id", "category_id")))
        .exportable()
        .action(CustomAction::new("touch", "Touch", |_, _| async {
            Ok("done".into())
        }))
        .rows(move |_, pid| async move {
            let drafts = Condition::all().add(products::Column::Status.eq("draft"));
            reach(&pid, drafts)
        });
    let categories = categories_with_products().rows(move |_, pid| async move {
        let a = Condition::all().add(categories::Column::Name.starts_with("A"));
        reach(&pid, a)
    });
    let router = Station::new("Test")
        .resource(products)
        .resource(categories)
        .history::<admin_changes::Entity, admin_changes::ActiveModel>()
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    (App { router }, ctx)
}

impl App {
    pub async fn as_user(
        &self,
        user: &str,
        method: &str,
        url: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        self.send(method, url, Some(user), body, None).await
    }

    /// Create something as `boss` and return its id.
    pub async fn boss_creates(&self, url: &str, body: Value) -> i64 {
        let (status, row) = self.as_user("boss", "POST", url, Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{row}");
        row["id"].as_i64().unwrap()
    }
}

pub fn item(name: &str, status: &str) -> Value {
    json!({ "name": name, "price": 1, "status": status })
}
