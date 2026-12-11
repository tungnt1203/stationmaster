//! The panel through its HTTP API, against an in-memory SQLite database.

use std::sync::{Arc, Mutex};

use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Router,
};
use loco_rs::{app::AppContext, auth::jwt::JWT, tests_cfg::app::get_app_context};
use sea_orm::{
    ColumnTrait, Condition, ConnectOptions, ConnectionTrait, Database, DbBackend, Schema,
};
use serde_json::{json, Value};
use stationmaster::{Action, Card, CustomAction, CustomFilter, Field, Resource, Station};
use tower::ServiceExt;

mod categories {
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

mod products {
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

mod flags {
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

mod accounts {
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
mod product_tags {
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

mod documents {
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

mod admin_changes {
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
const SECRET: &str = "dGVzdHNlY3JldHRlc3RzZWNyZXQ=";
const PRODUCTS: &str = "/admin/api/resources/products";
const CATEGORIES: &str = "/admin/api/resources/categories";

fn products_resource() -> Resource {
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

fn categories_resource() -> Resource {
    Resource::new::<categories::Entity, categories::ActiveModel>("categories", "Categories")
        .field(Field::text("name"))
}

fn categories_with_products() -> Resource {
    categories_resource().has_many("products", "category_id")
}

fn station() -> Station {
    Station::new("Test")
        .locales(&["en", "vi"])
        .resource(products_resource())
        .resource(categories_resource())
        .authorize(|_, pid| async move { pid == "admin" })
}

async fn context() -> AppContext {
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

struct App {
    router: Router,
}

impl App {
    async fn new() -> Self {
        let ctx = context().await;
        Self {
            router: station().mount(Router::new(), &ctx).unwrap(),
        }
    }

    async fn send(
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

    async fn get(&self, url: &str) -> (StatusCode, Value) {
        self.send("GET", url, Some("admin"), None, None).await
    }

    async fn post(&self, url: &str, body: Value) -> (StatusCode, Value) {
        self.send("POST", url, Some("admin"), Some(body), None)
            .await
    }

    async fn put(&self, url: &str, body: Value) -> (StatusCode, Value) {
        self.send("PUT", url, Some("admin"), Some(body), None).await
    }

    async fn patch(&self, url: &str, body: Value) -> (StatusCode, Value) {
        self.send("PATCH", url, Some("admin"), Some(body), None)
            .await
    }

    async fn delete(&self, url: &str) -> (StatusCode, Value) {
        self.send("DELETE", url, Some("admin"), None, None).await
    }

    /// Create a product and return its id.
    async fn product(&self, name: &str, price: i64) -> i64 {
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

fn names(list: &Value) -> Vec<&str> {
    list["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn only_admins_get_in() {
    let app = App::new().await;
    for (method, url) in [
        ("GET", "/admin/api/meta"),
        ("GET", PRODUCTS),
        ("POST", PRODUCTS),
        ("GET", "/admin/api/resources/products/1"),
        ("PUT", "/admin/api/resources/products/1"),
        ("PATCH", "/admin/api/resources/products/1"),
        ("DELETE", "/admin/api/resources/products/1"),
        ("GET", "/admin/api/resources/products/options/category_id"),
    ] {
        let body = Some(json!({}));
        let (status, _) = app.send(method, url, None, body.clone(), None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {url}");
        let (status, _) = app.send(method, url, Some("guest"), body, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {url}");
    }
}

#[tokio::test]
async fn nobody_gets_in_without_an_authorize_rule() {
    let ctx = context().await;
    let router = Station::new("Test")
        .resource(categories_resource())
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    let (status, _) = app.get(CATEGORIES).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn creates_reads_updates_and_deletes() {
    let app = App::new().await;

    let (status, created) = app
        .post(
            PRODUCTS,
            // The form sends numbers as strings.
            json!({ "name": "Mouse", "price": "250", "status": "draft", "description": "" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["price"], 250);
    assert_eq!(created["description"], Value::Null);
    assert!(created["created_at"].is_string());
    let url = format!("{PRODUCTS}/{}", created["id"]);

    let (status, row) = app.get(&url).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(row["name"], "Mouse");

    let (status, updated) = app
        .put(
            &url,
            json!({ "name": "Trackball", "price": 300, "status": "published" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["name"], "Trackball");
    assert_eq!(updated["status"], "published");
    assert_eq!(updated["created_at"], row["created_at"]);

    assert_eq!(app.delete(&url).await.0, StatusCode::NO_CONTENT);
    assert_eq!(app.get(&url).await.0, StatusCode::NOT_FOUND);
    assert_eq!(app.delete(&url).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn ignores_fields_the_client_may_not_set() {
    let app = App::new().await;
    let (status, row) = app
        .post(
            PRODUCTS,
            json!({
                "id": 999,
                "name": "Mouse",
                "price": 1,
                "status": "draft",
                "created_at": "2000-01-01T00:00:00Z",
                "nonsense": true,
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    assert_ne!(row["id"], 999);
    assert!(!row["created_at"].as_str().unwrap().starts_with("2000"));
}

#[tokio::test]
async fn reports_every_invalid_field_and_saves_nothing() {
    let app = App::new().await;
    let (status, body) = app
        .post(
            PRODUCTS,
            json!({ "name": "  ", "price": "abc", "status": "gone" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["errors"]["name"], "Name can't be blank");
    assert_eq!(body["errors"]["price"], "Price is invalid");
    assert_eq!(body["errors"]["status"], "Status is invalid");
    assert_eq!(app.get(PRODUCTS).await.1["total"], 0);
}

#[tokio::test]
async fn a_rejected_update_changes_nothing() {
    let app = App::new().await;
    let url = format!("{PRODUCTS}/{}", app.product("Mouse", 1).await);
    let (status, _) = app
        .put(&url, json!({ "name": "", "price": 2, "status": "draft" }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let row = app.get(&url).await.1;
    assert_eq!((&row["name"], &row["price"]), (&json!("Mouse"), &json!(1)));
}

#[tokio::test]
async fn patch_changes_only_what_it_sends() {
    let app = App::new().await;
    let url = format!("{PRODUCTS}/{}", app.product("Mouse", 1).await);

    let (status, row) = app.patch(&url, json!({ "status": "published" })).await;
    assert_eq!(status, StatusCode::OK, "{row}");
    assert_eq!(row["status"], "published");
    assert_eq!((&row["name"], &row["price"]), (&json!("Mouse"), &json!(1)));

    // What is sent is still validated.
    let (status, body) = app.patch(&url, json!({ "name": "" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["errors"], json!({ "name": "Name can't be blank" }));
    let (status, _) = app.patch(&url, json!({ "category_id": 999 })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Nothing editable: the record comes back unchanged.
    let (status, same) = app.patch(&url, json!({ "id": 999 })).await;
    assert_eq!(status, StatusCode::OK, "{same}");
    assert_eq!(same["name"], "Mouse");

    let missing = format!("{PRODUCTS}/999");
    for body in [json!({ "price": 2 }), json!({})] {
        assert_eq!(app.patch(&missing, body).await.0, StatusCode::NOT_FOUND);
    }
}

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
async fn belongs_to_names_checks_and_protects_the_target() {
    let app = App::new().await;
    let (_, category) = app.post(CATEGORIES, json!({ "name": "Accessories" })).await;
    let category_url = format!("{CATEGORIES}/{}", category["id"]);

    let (_, choices) = app.get(&format!("{PRODUCTS}/options/category_id")).await;
    assert_eq!(
        choices,
        json!([{ "id": category["id"], "label": "Accessories" }])
    );

    let mut product = json!({ "name": "Mouse", "price": 1, "status": "draft", "category_id": 999 });
    let (status, body) = app.post(PRODUCTS, product.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["errors"]["category_id"], "Category doesn't exist");

    product["category_id"] = category["id"].clone();
    let (status, created) = app.post(PRODUCTS, product).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");

    let (_, list) = app.get(PRODUCTS).await;
    assert_eq!(list["rows"][0]["_labels"]["category_id"], "Accessories");

    let (status, body) = app.delete(&category_url).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body["message"],
        "Can't delete: used by 1 items in \"Products\""
    );

    app.delete(&format!("{PRODUCTS}/{}", created["id"])).await;
    assert_eq!(app.delete(&category_url).await.0, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn answers_in_the_requested_language() {
    let app = App::new().await;
    let blank = Some(json!({}));
    let (_, body) = app
        .send("POST", CATEGORIES, Some("admin"), blank, Some("vi"))
        .await;
    assert_eq!(body["errors"]["name"], "Name không được để trống");

    let (_, body) = app
        .send("GET", "/admin/api/locale", None, None, Some("fr"))
        .await;
    assert_eq!(body["locale"], "en", "unsupported falls back to default");
}

#[tokio::test]
async fn errors_are_worded_in_the_requested_language() {
    let app = App::new().await;
    let missing = format!("{PRODUCTS}/999");
    for (user, status) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some("guest"), StatusCode::FORBIDDEN),
        (Some("admin"), StatusCode::NOT_FOUND),
    ] {
        let (got, english) = app.send("GET", &missing, user, None, Some("en")).await;
        assert_eq!(got, status);
        let (_, vietnamese) = app.send("GET", &missing, user, None, Some("vi")).await;
        assert!(english["message"].is_string(), "{english}");
        assert!(vietnamese["message"].is_string(), "{vietnamese}");
        assert_ne!(english["message"], vietnamese["message"]);
    }
}

#[tokio::test]
async fn unknown_resources_are_not_found() {
    let app = App::new().await;
    assert_eq!(
        app.get("/admin/api/resources/users").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn serves_the_interface_without_a_token() {
    let app = App::new().await;
    let (status, _) = app.send("GET", "/admin", None, None, None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn refuses_to_mount_a_wrong_declaration() {
    let ctx = context().await;
    let bad_column =
        Station::new("Test").resource(categories_resource().field(Field::text("colour")));
    assert!(bad_column.mount(Router::new(), &ctx).is_err());

    // `products` points at `categories`, which isn't registered here.
    let missing_target = Station::new("Test").resource(products_resource());
    assert!(missing_target.mount(Router::new(), &ctx).is_err());
}

#[tokio::test]
async fn refuses_two_resources_with_one_name() {
    let ctx = context().await;
    let twice = Station::new("Test")
        .resource(categories_resource())
        .resource(categories_resource());
    assert!(twice.mount(Router::new(), &ctx).is_err());
}

#[tokio::test]
async fn deleting_through_another_resource_of_the_table_is_still_protected() {
    let ctx = context().await;
    let groups = Resource::new::<categories::Entity, categories::ActiveModel>("groups", "Groups")
        .field(Field::text("name"));
    let app = App {
        router: station()
            .resource(groups)
            .mount(Router::new(), &ctx)
            .unwrap(),
    };
    let (_, category) = app.post(CATEGORIES, json!({ "name": "Accessories" })).await;
    let (status, _) = app
        .post(
            PRODUCTS,
            json!({ "name": "Mouse", "price": 1, "status": "draft", "category_id": category["id"] }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    let url = format!("/admin/api/resources/groups/{}", category["id"]);
    assert_eq!(app.delete(&url).await.0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn integer_columns_reject_fractions_and_overflows() {
    let app = App::new().await;
    for price in [json!("1.5"), json!(1.5), json!("99999999999999999999")] {
        let (status, body) = app
            .post(
                PRODUCTS,
                json!({ "name": "Mouse", "price": price, "status": "draft" }),
            )
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{price}: {body}");
        assert_eq!(body["errors"]["price"], "Price is invalid");
    }
}

#[tokio::test]
async fn not_null_columns_are_required_unless_optional() {
    let app = App::new().await;
    let (_, body) = app.post(PRODUCTS, json!({})).await;
    let mut missing: Vec<_> = body["errors"].as_object().unwrap().keys().collect();
    missing.sort();
    assert_eq!(missing, ["name", "price", "status"]);

    let ctx = context().await;
    let relaxed = Resource::new::<categories::Entity, categories::ActiveModel>("categories", "C")
        .field(Field::text("name").optional());
    let app = App {
        router: Station::new("Test")
            .resource(relaxed)
            .authorize(|_, _| async { true })
            .mount(Router::new(), &ctx)
            .unwrap(),
    };
    let (status, row) = app.post(CATEGORIES, json!({})).await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    assert_eq!(row["name"], "");
}

#[tokio::test]
async fn has_many_lists_only_the_rows_pointing_at_the_record() {
    let ctx = context().await;
    let app = App {
        router: Station::new("Test")
            .resource(products_resource())
            .resource(categories_with_products())
            .authorize(|_, pid| async move { pid == "admin" })
            .mount(Router::new(), &ctx)
            .unwrap(),
    };
    let (_, mice) = app.post(CATEGORIES, json!({ "name": "Mice" })).await;
    let (_, keyboards) = app.post(CATEGORIES, json!({ "name": "Keyboards" })).await;
    for (name, category) in [("A", &mice), ("B", &keyboards), ("C", &mice)] {
        let (status, row) = app
            .post(
                PRODUCTS,
                json!({ "name": name, "price": 1, "status": "draft", "category_id": category["id"] }),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{row}");
    }

    let url = format!("{CATEGORIES}/{}/has_many/products/category_id", mice["id"]);
    let (status, list) = app.get(&url).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 2);
    assert_eq!(names(&list), ["C", "A"]);
    // Search and filters still apply, within those rows.
    assert_eq!(app.get(&format!("{url}?q=B")).await.1["total"], 0);
    let drafts = app.get(&format!("{url}?f.status=draft")).await.1;
    assert_eq!(names(&drafts), ["C", "A"]);
    let published = app.get(&format!("{url}?f.status=published")).await.1;
    assert_eq!(published["total"], 0);
    // A filter can't widen the list to another record's rows.
    let other = format!("{url}?f.category_id={}", keyboards["id"]);
    assert_eq!(app.get(&other).await.1["total"], 0);

    assert_eq!(
        app.send("GET", &url, Some("guest"), None, None).await.0,
        StatusCode::FORBIDDEN
    );
    for wrong in [
        format!("{CATEGORIES}/999/has_many/products/category_id"),
        format!("{CATEGORIES}/{}/has_many/products/price", mice["id"]),
    ] {
        assert_eq!(app.get(&wrong).await.0, StatusCode::NOT_FOUND, "{wrong}");
    }
}

#[tokio::test]
async fn refuses_a_has_many_without_a_matching_belongs_to() {
    let ctx = context().await;
    for (resource, key) in [("products", "price"), ("nothing", "category_id")] {
        let station = Station::new("Test")
            .resource(products_resource())
            .resource(categories_resource().has_many(resource, key));
        assert!(
            station.mount(Router::new(), &ctx).is_err(),
            "{resource}.{key}"
        );
    }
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
async fn filters_combine_with_each_other_and_with_search() {
    let app = App::new().await;
    let (_, mice) = app.post(CATEGORIES, json!({ "name": "Mice" })).await;
    for (name, status, category) in [
        ("A", "draft", mice["id"].clone()),
        ("B", "published", mice["id"].clone()),
        ("C", "published", Value::Null),
    ] {
        let (status, row) = app
            .post(
                PRODUCTS,
                json!({ "name": name, "price": 1, "status": status, "category_id": category }),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{row}");
    }
    let category = format!("f.category_id={}", mice["id"]);
    for (query, expected) in [
        ("f.status=published".to_string(), vec!["C", "B"]),
        (category.clone(), vec!["B", "A"]),
        (format!("f.status=published&{category}"), vec!["B"]),
        ("f.status=published&q=C".to_string(), vec!["C"]),
        // "All" in the dropdown sends nothing.
        ("f.status=".to_string(), vec!["C", "B", "A"]),
    ] {
        let (status, list) = app.get(&format!("{PRODUCTS}?{query}")).await;
        assert_eq!(status, StatusCode::OK, "{query}: {list}");
        assert_eq!(names(&list), expected, "{query}");
        assert_eq!(list["total"], expected.len(), "{query}");
    }
}

#[tokio::test]
async fn a_filter_that_cannot_apply_is_an_error() {
    let app = App::new().await;
    // A value that isn't a choice, a field not marked filterable, no such field.
    for (query, key) in [
        ("f.status=gone", "status"),
        ("f.category_id=abc", "category_id"),
        ("f.price=1", "price"),
        ("f.nope=1", "nope"),
    ] {
        let (status, body) = app.get(&format!("{PRODUCTS}?{query}")).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{query}");
        assert!(body["errors"][key].is_string(), "{query}: {body}");
    }
}

#[tokio::test]
async fn filters_a_boolean_column() {
    let ctx = context().await;
    ctx.db
        .execute(&Schema::new(DbBackend::Sqlite).create_table_from_entity(flags::Entity))
        .await
        .unwrap();
    let resource = Resource::new::<flags::Entity, flags::ActiveModel>("flags", "Flags")
        .field(Field::text("name"))
        .field(Field::boolean("active").filterable());
    let app = App {
        router: Station::new("Test")
            .resource(resource)
            .authorize(|_, _| async { true })
            .mount(Router::new(), &ctx)
            .unwrap(),
    };
    let url = "/admin/api/resources/flags";
    for (name, active) in [("on", true), ("off", false)] {
        app.post(url, json!({ "name": name, "active": active }))
            .await;
    }
    for (value, expected) in [("true", "on"), ("false", "off")] {
        let (_, list) = app.get(&format!("{url}?f.active={value}")).await;
        assert_eq!(names(&list), [expected]);
    }
}

#[tokio::test]
async fn refuses_to_filter_a_kind_that_cannot_be() {
    let ctx = context().await;
    let station = Station::new("Test").resource(
        Resource::new::<categories::Entity, categories::ActiveModel>("categories", "C")
            .field(Field::text("name").filterable()),
    );
    assert!(station.mount(Router::new(), &ctx).is_err());
}

/// An app where `admin` may do anything and `staff` only what `products` and
/// `categories` allow.
async fn app_with_rules(products: &'static [Action], categories: &'static [Action]) -> App {
    let rule = |allowed: &'static [Action]| {
        move |_: AppContext, pid: String, action: Action| async move {
            pid == "admin" || allowed.contains(&action)
        }
    };
    let ctx = context().await;
    let router = Station::new("Test")
        .resource(products_resource().authorize(rule(products)))
        .resource(categories_with_products().authorize(rule(categories)))
        .authorize(|_, pid| async move { pid == "admin" || pid == "staff" })
        .mount(Router::new(), &ctx)
        .unwrap();
    App { router }
}

impl App {
    async fn staff(&self, method: &str, url: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.send(method, url, Some("staff"), body, None).await
    }

    /// A category with one product in it, made by the admin.
    async fn category_with_product(&self) -> (String, String) {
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

#[tokio::test]
async fn each_action_is_allowed_separately() {
    let body = json!({ "name": "New", "price": 1, "status": "draft" });
    for (allowed, create, update, delete) in [
        (&[Action::Read][..], false, false, false),
        (&[Action::Read, Action::Create][..], true, false, false),
        (&[Action::Read, Action::Update][..], false, true, false),
        (&[Action::Read, Action::Delete][..], false, false, true),
    ] {
        let app = app_with_rules(allowed, &[]).await;
        let url = format!("{PRODUCTS}/{}", app.product("Mouse", 1).await);
        let expect = |ok: bool, status: StatusCode| {
            if ok {
                assert!(status.is_success(), "{allowed:?}: {status}");
            } else {
                assert_eq!(status, StatusCode::FORBIDDEN, "{allowed:?}");
            }
        };
        expect(true, app.staff("GET", PRODUCTS, None).await.0);
        expect(true, app.staff("GET", &url, None).await.0);
        expect(
            create,
            app.staff("POST", PRODUCTS, Some(body.clone())).await.0,
        );
        expect(update, app.staff("PUT", &url, Some(body.clone())).await.0);
        expect(update, app.staff("PATCH", &url, Some(json!({}))).await.0);
        expect(delete, app.staff("DELETE", &url, None).await.0);

        let (_, meta) = app.staff("GET", "/admin/api/meta", None).await;
        assert_eq!(
            meta["resources"][0]["can"],
            json!({ "create": create, "update": update, "delete": delete })
        );
    }
}

#[tokio::test]
async fn writing_needs_reading() {
    let app = app_with_rules(&[Action::Create, Action::Update, Action::Delete], &[]).await;
    let url = format!("{PRODUCTS}/{}", app.product("Mouse", 1).await);
    for (method, url) in [
        ("GET", PRODUCTS),
        ("GET", &url),
        ("POST", PRODUCTS),
        ("PATCH", &url),
        ("DELETE", &url),
        ("GET", "/admin/api/resources/products/options/category_id"),
    ] {
        let (status, body) = app.staff(method, url, Some(json!({}))).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {url}");
        assert_eq!(body["message"], "You don't have permission to do that");
    }
}

#[tokio::test]
async fn a_hidden_resource_does_not_leak_through_another() {
    // Staff see products but not categories.
    let app = app_with_rules(&[Action::Read, Action::Delete], &[]).await;
    let (category, product) = app.category_with_product().await;

    let (_, list) = app.staff("GET", PRODUCTS, None).await;
    assert_eq!(list["rows"][0].get("_labels"), None, "{list}");
    let (_, row) = app.staff("GET", &product, None).await;
    assert_eq!(row.get("_labels"), None, "{row}");

    let options = format!("{PRODUCTS}/options/category_id");
    assert_eq!(app.staff("GET", &options, None).await.1, json!([]));

    let related = format!("{category}/has_many/products/category_id");
    assert_eq!(
        app.staff("GET", &related, None).await.0,
        StatusCode::FORBIDDEN
    );

    let (_, meta) = app.staff("GET", "/admin/api/meta", None).await;
    assert_eq!(meta["resources"].as_array().unwrap().len(), 1);
    let field = meta["resources"][0]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["key"] == "category_id")
        .unwrap();
    assert_eq!(field["target"], Value::Null);
    assert_eq!(field["filterable"], false);

    // The admin still sees it all.
    assert_eq!(
        app.get(PRODUCTS).await.1["rows"][0]["_labels"]["category_id"],
        "Secret"
    );
}

#[tokio::test]
async fn has_many_leaves_out_hidden_children() {
    // Staff see categories but not products.
    let app = app_with_rules(&[], &[Action::Read, Action::Delete]).await;
    let (category, _) = app.category_with_product().await;

    let related = format!("{category}/has_many/products/category_id");
    assert_eq!(
        app.staff("GET", &related, None).await.0,
        StatusCode::FORBIDDEN
    );
    let (_, meta) = app.staff("GET", "/admin/api/meta", None).await;
    assert_eq!(meta["resources"][0]["has_many"], json!([]));

    // Deleting is still refused, without saying what uses it.
    let (status, body) = app.staff("DELETE", &category, None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["message"], "Can't delete: other records use it");
}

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

async fn app_with(resource: Resource) -> App {
    let ctx = context().await;
    let router = Station::new("Test")
        .resource(resource)
        .resource(categories_resource())
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    App { router }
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
async fn computed_fields_are_worked_out_and_never_written() {
    let resource = products_resource().field(Field::computed("double", |record| {
        (record["price"].as_i64().unwrap_or(0) * 2).into()
    }));
    let app = app_with(resource).await;
    let (status, created) = app
        .post(
            PRODUCTS,
            json!({ "name": "Mouse", "price": 21, "status": "draft", "double": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["double"], 42);
    let url = format!("{PRODUCTS}/{}", created["id"]);
    assert_eq!(app.get(&url).await.1["double"], 42);
    assert_eq!(app.get(PRODUCTS).await.1["rows"][0]["double"], 42);
    let (_, patched) = app.patch(&url, json!({ "price": 5 })).await;
    assert_eq!(patched["double"], 10);
}

#[tokio::test]
async fn undeclared_columns_never_leave_the_server() {
    // Only the name is declared; `price` and `status` stay private.
    let narrow = Resource::new::<products::Entity, products::ActiveModel>("narrow", "Narrow")
        .field(Field::text("name"));
    let ctx = context().await;
    let router = station()
        .resource(narrow)
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    let id = app.product("Mouse", 1).await;
    let url = "/admin/api/resources/narrow";
    let expected = json!({ "id": id, "name": "Mouse" });

    assert_eq!(app.get(url).await.1["rows"][0], expected);
    assert_eq!(app.get(&format!("{url}/{id}")).await.1, expected);
    let (_, patched) = app.patch(&format!("{url}/{id}"), json!({})).await;
    assert_eq!(patched, expected);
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

const ACCOUNTS: &str = "/admin/api/resources/accounts";

fn accounts_resource() -> Resource {
    Resource::new::<accounts::Entity, accounts::ActiveModel>("accounts", "Accounts")
        .field(Field::email("email").help("Used to sign in"))
        .field(Field::password("password", |plain| {
            Ok(format!("hashed:{plain}"))
        }))
        .field(Field::text("role").default("member").hide_on_form())
        .field(Field::date("born_on"))
        .field(Field::json("settings"))
}

/// The app, and its database to look at what was really saved.
async fn accounts_app() -> (App, AppContext) {
    let ctx = context().await;
    ctx.db
        .execute(&Schema::new(DbBackend::Sqlite).create_table_from_entity(accounts::Entity))
        .await
        .unwrap();
    let router = Station::new("Test")
        .resource(accounts_resource())
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    (App { router }, ctx)
}

async fn stored(ctx: &AppContext, id: &Value) -> accounts::Model {
    use sea_orm::EntityTrait;
    accounts::Entity::find_by_id(id.as_i64().unwrap())
        .one(&ctx.db)
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn passwords_are_hashed_and_never_sent_back() {
    let (app, ctx) = accounts_app().await;
    let (status, created) = app
        .post(ACCOUNTS, json!({ "email": "a@b.co", "password": "first" }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let url = format!("{ACCOUNTS}/{}", created["id"]);
    assert_eq!(stored(&ctx, &created["id"]).await.password, "hashed:first");
    for body in [
        created.clone(),
        app.get(&url).await.1,
        app.get(ACCOUNTS).await.1["rows"][0].clone(),
    ] {
        assert_eq!(body.get("password"), None, "{body}");
    }

    // Blank or absent keeps the old one.
    for body in [
        json!({ "email": "a@b.co", "password": "" }),
        json!({ "email": "a@b.co" }),
    ] {
        let (status, row) = app.put(&url, body).await;
        assert_eq!(status, StatusCode::OK, "{row}");
        assert_eq!(stored(&ctx, &created["id"]).await.password, "hashed:first");
    }
    app.patch(&url, json!({ "password": "second" })).await;
    assert_eq!(stored(&ctx, &created["id"]).await.password, "hashed:second");

    // A new record needs one.
    let (status, body) = app.post(ACCOUNTS, json!({ "email": "c@d.co" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["errors"]["password"], "Password can't be blank");
}

#[tokio::test]
async fn dates_emails_and_json_are_checked_and_saved() {
    let (app, _) = accounts_app().await;
    let (status, body) = app
        .post(
            ACCOUNTS,
            json!({ "email": "nobody", "password": "x", "born_on": "2026-02-30", "settings": "{oops" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let mut wrong: Vec<_> = body["errors"].as_object().unwrap().keys().collect();
    wrong.sort();
    assert_eq!(wrong, ["born_on", "email", "settings"]);

    let (status, row) = app
        .post(
            ACCOUNTS,
            json!({ "email": " a@b.co ", "password": "x", "born_on": "2000-02-29", "settings": "{\"dark\": true}" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    let saved = app.get(&format!("{ACCOUNTS}/{}", row["id"])).await.1;
    assert_eq!(saved["email"], "a@b.co");
    assert_eq!(saved["born_on"], "2000-02-29");
    assert_eq!(saved["settings"], json!({ "dark": true }));

    // A patch that leaves the date and JSON alone keeps them.
    let url = format!("{ACCOUNTS}/{}", row["id"]);
    let (status, patched) = app.patch(&url, json!({ "email": "e@f.co" })).await;
    assert_eq!(status, StatusCode::OK, "{patched}");
    assert_eq!(patched["born_on"], "2000-02-29");
    assert_eq!(patched["settings"], json!({ "dark": true }));
}

#[tokio::test]
async fn defaults_fill_new_records_and_hidden_inputs_cannot_be_written() {
    let (app, _) = accounts_app().await;
    let (status, row) = app
        .post(
            ACCOUNTS,
            json!({ "email": "a@b.co", "password": "x", "role": "owner" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    assert_eq!(row["role"], "member");
    let url = format!("{ACCOUNTS}/{}", row["id"]);
    let (_, patched) = app.patch(&url, json!({ "role": "owner" })).await;
    assert_eq!(patched["role"], "member");

    let (_, meta) = app.get("/admin/api/meta").await;
    assert_eq!(meta["resources"][0]["fields"][0]["help"], "Used to sign in");
}

#[tokio::test]
async fn refuses_to_search_or_sort_secrets() {
    let ctx = context().await;
    let password = || Field::password("name", |p| Ok(p.to_string()));
    for field in [
        password().searchable(),
        password().sortable(),
        password().filterable(),
        Field::json("name").searchable(),
    ] {
        let resource =
            Resource::new::<categories::Entity, categories::ActiveModel>("categories", "C")
                .field(field);
        let station = Station::new("Test").resource(resource);
        assert!(station.mount(Router::new(), &ctx).is_err());
    }
}

#[tokio::test]
async fn own_rules_refuse_values_with_their_message() {
    let resource = Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
        .field(Field::text("name").validate(|name| match name.as_str() {
            Some(n) if n.len() >= 3 => Ok(()),
            _ => Err("Name is too short".to_string()),
        }))
        .field(Field::number("price").validate(|price| {
            // A translation key works too.
            (price.as_i64() > Some(0))
                .then_some(())
                .ok_or_else(|| "errors.invalid".to_string())
        }))
        .field(Field::select("status", &[("draft", "Draft")]))
        .field(
            Field::textarea("description").validate(|_| Err("never for blank values".to_string())),
        );
    let app = app_with(resource).await;

    let (status, body) = app
        .post(
            PRODUCTS,
            json!({ "name": "ab", "price": "0", "status": "draft", "description": "" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["errors"],
        json!({ "name": "Name is too short", "price": "Price is invalid" })
    );

    let (status, row) = app
        .post(
            PRODUCTS,
            json!({ "name": "abc", "price": "5", "status": "draft" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    let url = format!("{PRODUCTS}/{}", row["id"]);
    let (status, _) = app.patch(&url, json!({ "price": -1 })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

fn scoped_products() -> Resource {
    products_resource()
        .scope("published", "Published", || {
            Condition::all().add(products::Column::Status.eq("published"))
        })
        .scope("cheap", "Cheap", || {
            Condition::any().add(products::Column::Price.lt(10))
        })
}

#[tokio::test]
async fn a_scope_narrows_the_list() {
    let app = app_with(scoped_products()).await;
    for (name, price, status) in [
        ("A", 1, "draft"),
        ("B", 50, "published"),
        ("C", 2, "published"),
    ] {
        app.post(
            PRODUCTS,
            json!({ "name": name, "price": price, "status": status }),
        )
        .await;
    }
    for (query, expected) in [
        ("", vec!["C", "B", "A"]),
        ("scope=", vec!["C", "B", "A"]),
        ("scope=published", vec!["C", "B"]),
        ("scope=cheap", vec!["C", "A"]),
        ("scope=cheap&f.status=draft", vec!["A"]),
        ("scope=published&q=B", vec!["B"]),
    ] {
        let (status, list) = app.get(&format!("{PRODUCTS}?{query}")).await;
        assert_eq!(status, StatusCode::OK, "{query}: {list}");
        assert_eq!(names(&list), expected, "{query}");
        assert_eq!(list["total"], expected.len(), "{query}");
    }
    let (status, _) = app.get(&format!("{PRODUCTS}?scope=nope")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (_, meta) = app.get("/admin/api/meta").await;
    assert_eq!(
        meta["resources"][0]["scopes"],
        json!([
            { "key": "published", "label": "Published" },
            { "key": "cheap", "label": "Cheap" },
        ])
    );
}

#[tokio::test]
async fn refuses_two_scopes_with_one_key() {
    let ctx = context().await;
    let resource =
        categories_resource()
            .scope("a", "A", Condition::all)
            .scope("a", "Again", Condition::all);
    let station = Station::new("Test").resource(resource);
    assert!(station.mount(Router::new(), &ctx).is_err());
}

/// Renames the chosen products to what the user typed.
fn renamable() -> Resource {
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
async fn records_carry_their_title() {
    let app = app_with(renamable()).await;
    let id = app.product("Mouse", 1).await;
    assert_eq!(
        app.get(&format!("{PRODUCTS}/{id}")).await.1["_title"],
        "Mouse"
    );
    assert_eq!(app.get(PRODUCTS).await.1["rows"][0]["_title"], "Mouse");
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
async fn the_dashboard_loads_the_cards_a_user_may_see() {
    let ctx = context().await;
    let router = Station::new("Test")
        .resource(categories_resource())
        .card(Card::value("count", "Categories", |ctx| async move {
            use sea_orm::{EntityTrait, PaginatorTrait};
            categories::Entity::find()
                .count(&ctx.db)
                .await
                .map_err(|e| e.to_string())
        }))
        .card(Card::bars("split", "Split", |_| async {
            Ok(vec![("A".to_string(), 2.0), ("B".to_string(), 0.5)])
        }))
        .card(Card::value("broken", "Broken", |_| async {
            Err::<i64, _>("connection to db.internal refused".to_string())
        }))
        .card(
            Card::value("money", "Money", |_| async { Ok("$1") })
                .authorize(|_, pid| async move { pid == "admin" }),
        )
        .authorize(|_, pid| async move { pid == "admin" || pid == "staff" })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    app.post(CATEGORIES, json!({ "name": "Mice" })).await;
    let url = "/admin/api/dashboard";

    let (status, body) = app.get(url).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["cards"],
        json!([
            { "key": "count", "label": "Categories", "data": { "value": 1 } },
            { "key": "split", "label": "Split", "data": { "bars": [
                { "label": "A", "value": 2.0 },
                { "label": "B", "value": 0.5 },
            ] } },
            // The reason stays in the log.
            { "key": "broken", "label": "Broken", "error": "Couldn't load this card" },
            { "key": "money", "label": "Money", "data": { "value": "$1" } },
        ])
    );

    let (_, staff) = app.staff("GET", url, None).await;
    assert_eq!(staff["cards"].as_array().unwrap().len(), 3);
    assert_eq!(
        app.send("GET", url, None, None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.send("GET", url, Some("guest"), None, None).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(app.get("/admin/api/meta").await.1["dashboard"], true);
}

#[tokio::test]
async fn the_menu_knows_groups_and_icons() {
    let app = app_with(products_resource().group("Shop").icon("📦")).await;
    let (_, meta) = app.get("/admin/api/meta").await;
    assert_eq!(meta["resources"][0]["group"], "Shop");
    assert_eq!(meta["resources"][0]["icon"], "📦");
    assert_eq!(meta["resources"][1]["group"], Value::Null);
    assert_eq!(meta["dashboard"], false);
}

#[tokio::test]
async fn refuses_two_cards_with_one_key() {
    let ctx = context().await;
    let card = || Card::value("a", "A", |_| async { Ok(1) });
    let station = Station::new("Test").card(card()).card(card());
    assert!(station.mount(Router::new(), &ctx).is_err());
}

fn tags_field(columns: (&str, &str)) -> Field {
    Field::many_to_many::<product_tags::Entity, product_tags::ActiveModel>(
        "tags",
        "categories",
        "name",
        columns,
    )
}

/// Products tagged with any number of categories.
async fn tagged_app() -> App {
    tagged_app_with_db().await.0
}

/// The same, handing out the context to reach its database.
async fn tagged_app_with_db() -> (App, AppContext) {
    let ctx = context().await;
    ctx.db
        .execute(&Schema::new(DbBackend::Sqlite).create_table_from_entity(product_tags::Entity))
        .await
        .unwrap();
    let router = Station::new("Test")
        .resource(products_resource().field(tags_field(("product_id", "category_id"))))
        .resource(categories_resource())
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    (App { router }, ctx)
}

async fn category(app: &App, name: &str) -> i64 {
    let (status, row) = app.post(CATEGORIES, json!({ "name": name })).await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    row["id"].as_i64().unwrap()
}

#[tokio::test]
async fn many_to_many_links_are_saved_named_and_replaced() {
    let app = tagged_app().await;
    let (red, new) = (category(&app, "Red").await, category(&app, "New").await);

    let (status, created) = app
        .post(
            PRODUCTS,
            json!({ "name": "Mouse", "price": 1, "status": "draft", "tags": [new, red.to_string(), red] }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["tags"], json!([red, new]));
    let url = format!("{PRODUCTS}/{}", created["id"]);
    let shown = app.get(&url).await.1;
    assert_eq!(shown["_labels"]["tags"], json!(["Red", "New"]));
    assert_eq!(
        app.get(PRODUCTS).await.1["rows"][0]["tags"],
        json!([red, new])
    );

    // A patch without `tags` leaves them; with it, replaces them.
    let (_, row) = app.patch(&url, json!({ "price": 2 })).await;
    assert_eq!(row["tags"], json!([red, new]));
    let (status, row) = app.patch(&url, json!({ "tags": [new] })).await;
    assert_eq!(status, StatusCode::OK, "{row}");
    assert_eq!(row["tags"], json!([new]));
    let (_, row) = app.patch(&url, json!({ "tags": [] })).await;
    assert_eq!(row["tags"], json!([]));
}

#[tokio::test]
async fn many_to_many_refuses_what_does_not_exist_and_protects_what_is_linked() {
    let app = tagged_app().await;
    let red = category(&app, "Red").await;
    let product =
        |tags: Value| json!({ "name": "Mouse", "price": 1, "status": "draft", "tags": tags });

    for tags in [json!([red, 999]), json!("red"), json!(["x"])] {
        let (status, body) = app.post(PRODUCTS, product(tags.clone())).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{tags}");
        assert!(body["errors"]["tags"].is_string(), "{body}");
    }
    assert_eq!(app.get(PRODUCTS).await.1["total"], 0);

    let (_, created) = app.post(PRODUCTS, product(json!([red]))).await;
    let category_url = format!("{CATEGORIES}/{red}");
    assert_eq!(app.delete(&category_url).await.0, StatusCode::CONFLICT);
    // Deleting the product takes its links with it.
    let url = format!("{PRODUCTS}/{}", created["id"]);
    assert_eq!(app.delete(&url).await.0, StatusCode::NO_CONTENT);
    assert_eq!(app.delete(&category_url).await.0, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn refuses_a_wrong_many_to_many() {
    let ctx = context().await;
    for field in [
        tags_field(("product_id", "nope")),
        tags_field(("product_id", "category_id")).sortable(),
        tags_field(("product_id", "category_id")).filterable(),
    ] {
        let station = Station::new("Test")
            .resource(products_resource().field(field))
            .resource(categories_resource());
        assert!(station.mount(Router::new(), &ctx).is_err());
    }
}

const DOCUMENTS: &str = "/admin/api/resources/documents";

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

impl App {
    /// Send raw bytes, and get raw bytes and headers back.
    async fn raw(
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

    async fn upload(&self, filename: &str, content: &[u8]) -> String {
        let url = format!("{DOCUMENTS}/uploads/attachment?filename={filename}");
        let (status, _, body) = self.raw("POST", &url, "admin", content.to_vec()).await;
        assert_eq!(status, StatusCode::CREATED);
        let body: Value = serde_json::from_slice(&body).unwrap();
        body["path"].as_str().unwrap().to_string()
    }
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

fn grouped_categories() -> Resource {
    Resource::new::<categories::Entity, categories::ActiveModel>("categories", "Categories")
        .panel("Basics", [Field::text("name")])
}

#[tokio::test]
async fn panels_and_tabs_group_fields() {
    let resource = Resource::new::<documents::Entity, documents::ActiveModel>("documents", "Docs")
        .panel("Basics", [Field::text("name")])
        .tab("Files", [Field::file("attachment")]);
    let ctx = context().await;
    ctx.db
        .execute(&Schema::new(DbBackend::Sqlite).create_table_from_entity(documents::Entity))
        .await
        .unwrap();
    let router = Station::new("Test")
        .resource(resource)
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };

    let meta = app.get("/admin/api/meta").await.1;
    let docs = &meta["resources"][0];
    assert_eq!(
        docs["sections"],
        json!([{ "label": "Basics", "tab": false }, { "label": "Files", "tab": true }])
    );
    assert_eq!(docs["fields"][0]["section"], 0);
    assert_eq!(docs["fields"][1]["section"], 1);
    // A grouped field behaves like any other: `name` is NOT NULL.
    assert_eq!(docs["fields"][0]["required"], true);
    let (status, body) = app.post(DOCUMENTS, json!({})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body["errors"]["name"].is_string(), "{body}");
}

#[tokio::test]
async fn refuses_two_sections_with_one_name() {
    let ctx = context().await;
    let station = Station::new("Test").resource(grouped_categories().tab("Basics", []));
    assert!(station.mount(Router::new(), &ctx).is_err());
}

async fn page(app: &App, url: &str) -> (StatusCode, String) {
    let (status, _, body) = app.raw("GET", url, "admin", Vec::new()).await;
    (status, String::from_utf8(body).unwrap())
}

#[tokio::test]
async fn a_field_can_be_drawn_by_the_apps_script() {
    let ctx = context().await;
    let router = Station::new("Test")
        .resource(
            Resource::new::<categories::Entity, categories::ActiveModel>("categories", "C")
                .field(Field::text("name").component("shout")),
        )
        .script("stationmaster.field('shout', {})")
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };

    let meta = app.get("/admin/api/meta").await.1;
    assert_eq!(meta["resources"][0]["fields"][0]["component"], "shout");
    let (status, script) = page(&app, "/admin/custom.js").await;
    assert_eq!(status, StatusCode::OK);
    assert!(script.starts_with("window.stationmaster"), "{script}");
    assert!(script.contains("stationmaster.field('shout', {})"));
    // Loaded ahead of the panel's own script.
    let html = page(&app, "/admin").await.1;
    let custom = html.find("/admin/custom.js").unwrap();
    assert!(custom < html.find("/admin/static/js/").unwrap(), "{html}");
}

#[tokio::test]
async fn without_a_script_the_page_loads_none_and_components_are_refused() {
    let app = app_with(products_resource()).await;
    assert!(!page(&app, "/admin").await.1.contains("custom.js"));

    let ctx = context().await;
    let station = Station::new("Test").resource(
        Resource::new::<categories::Entity, categories::ActiveModel>("categories", "C")
            .field(Field::text("name").component("shout")),
    );
    assert!(station.mount(Router::new(), &ctx).is_err());
}

async fn csv(app: &App, query: &str) -> (StatusCode, String) {
    page(app, &format!("{PRODUCTS}/export{query}")).await
}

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

fn ranged_products() -> Resource {
    Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
        .field(Field::text("name").sortable())
        .field(Field::number("price").filterable())
        .field(Field::select("status", &[("draft", "Draft")]))
        .field(Field::datetime("created_at").filterable())
}

/// The names a filtered list holds, in order.
async fn listed(app: &App, query: &str) -> Vec<String> {
    let (status, body) = app.get(&format!("{PRODUCTS}?sort=name&{query}")).await;
    assert_eq!(status, StatusCode::OK, "{query}: {body}");
    body["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn filters_numbers_by_range() {
    let app = app_with(ranged_products()).await;
    for (name, price) in [("a", 5), ("b", 10), ("c", 20)] {
        app.post(
            PRODUCTS,
            json!({ "name": name, "price": price, "status": "draft" }),
        )
        .await;
    }
    assert_eq!(listed(&app, "f.price.from=10").await, ["b", "c"]);
    assert_eq!(listed(&app, "f.price.to=10").await, ["a", "b"]);
    assert_eq!(listed(&app, "f.price.from=6&f.price.to=19").await, ["b"]);
    assert_eq!(listed(&app, "f.price.from=&f.price.to=").await.len(), 3);

    for bad in [
        "f.price=10",
        "f.price.from=cheap",
        "f.price.from=1.5",
        "f.price.near=10",
        "f.name.from=a",
    ] {
        let (status, body) = app.get(&format!("{PRODUCTS}?{bad}")).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}: {body}");
    }
}

#[tokio::test]
async fn filters_times_by_range_however_sqlite_wrote_them() {
    let ctx = context().await;
    let router = Station::new("Test")
        .resource(ranged_products())
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    // As the database's own default writes them, and as the app does.
    ctx.db
        .execute_unprepared(
            "INSERT INTO products (name, price, status, created_at) VALUES \
             ('before', 1, 'draft', '2026-01-30 23:59:59'), \
             ('database', 1, 'draft', '2026-01-31 08:00:00'), \
             ('app', 1, 'draft', '2026-01-31T20:00:00+00:00'), \
             ('after', 1, 'draft', '2026-02-01 00:00:00')",
        )
        .await
        .unwrap();

    let day = "f.created_at.from=2026-01-31&f.created_at.to=2026-01-31";
    assert_eq!(listed(&app, day).await, ["app", "database"]);
    // A day in UTC+7 starts and ends seven hours earlier.
    let local =
        "f.created_at.from=2026-01-30T17:00:00.000Z&f.created_at.to=2026-01-31T16:59:59.999Z";
    assert_eq!(listed(&app, local).await, ["before", "database"]);
    let (status, _) = app.get(&format!("{PRODUCTS}?f.created_at.from=soon")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

fn custom_filtered() -> Resource {
    use sea_orm::{ColumnTrait, Condition};
    ranged_products()
        .filter(CustomFilter::select(
            "cost",
            "Cost",
            &[("cheap", "Cheap"), ("dear", "Dear")],
            |value| {
                let price = products::Column::Price;
                Condition::all().add(if value == "cheap" {
                    price.lt(10)
                } else {
                    price.gte(10)
                })
            },
        ))
        .filter(CustomFilter::text("starts", "Starts with", |text| {
            Condition::all().add(products::Column::Name.starts_with(text))
        }))
        .exportable()
}

#[tokio::test]
async fn an_apps_own_filters_narrow_the_list() {
    let app = app_with(custom_filtered()).await;
    for (name, price) in [("apple", 5), ("apricot", 20), ("banana", 30)] {
        app.post(
            PRODUCTS,
            json!({ "name": name, "price": price, "status": "draft" }),
        )
        .await;
    }
    assert_eq!(listed(&app, "f.cost=cheap").await, ["apple"]);
    assert_eq!(listed(&app, "f.starts=ap").await, ["apple", "apricot"]);
    // Together, and with a column's filter.
    assert_eq!(listed(&app, "f.cost=dear&f.starts=ap").await, ["apricot"]);
    assert_eq!(listed(&app, "f.cost=dear&f.price.to=25").await, ["apricot"]);
    assert_eq!(listed(&app, "f.cost=&f.starts=").await.len(), 3);
    let (_, text) = page(&app, &format!("{PRODUCTS}/export?f.cost=cheap")).await;
    assert_eq!(text.lines().count(), 2, "{text}");

    // Never a value that wasn't offered.
    let (status, body) = app.get(&format!("{PRODUCTS}?f.cost=free")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body["errors"]["cost"].is_string(), "{body}");

    let meta = app.get("/admin/api/meta").await.1;
    let filters = &meta["resources"][0]["filters"];
    assert_eq!(filters[0]["choices"][1]["label"], "Dear");
    assert_eq!(filters[1]["choices"], Value::Null);
}

#[tokio::test]
async fn refuses_a_filter_without_a_key_of_its_own() {
    let ctx = context().await;
    let filter = |key: &str| CustomFilter::text(key, "F", |_| sea_orm::Condition::all());
    for resource in [
        categories_resource().filter(filter("name")),
        categories_resource().filter(filter("a.b")),
        categories_resource()
            .filter(filter("a"))
            .filter(filter("a")),
    ] {
        let station = Station::new("Test").resource(resource);
        assert!(station.mount(Router::new(), &ctx).is_err());
    }
}

/// Products with tags, a history, and users named after their `pid`.
async fn app_with_history(resource: Resource) -> App {
    let ctx = context().await;
    for table in [
        Schema::new(DbBackend::Sqlite).create_table_from_entity(product_tags::Entity),
        Schema::new(DbBackend::Sqlite).create_table_from_entity(admin_changes::Entity),
    ] {
        ctx.db.execute(&table).await.unwrap();
    }
    let router = Station::new("Test")
        .resource(resource)
        .resource(categories_resource())
        .history::<admin_changes::Entity, admin_changes::ActiveModel>()
        .user_name(|_, pid| async move { Some(format!("{pid}@example.test")) })
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    App { router }
}

#[tokio::test]
async fn remembers_who_changed_what() {
    let resource = products_resource()
        .field(tags_field(("product_id", "category_id")))
        .action(CustomAction::new("ping", "Ping", |_, _| async {
            Ok("pong".to_string())
        }));
    let app = app_with_history(resource).await;
    let tag = category(&app, "Red").await;
    let (status, created) = app
        .post(
            PRODUCTS,
            json!({ "name": "Mouse", "price": 1, "status": "draft" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let id = created["id"].as_i64().unwrap();
    let url = format!("{PRODUCTS}/{id}");
    let history = format!("{url}/history");

    app.patch(&url, json!({ "price": 2, "tags": [tag] })).await;
    // Saving what's already there is not a change.
    app.patch(&url, json!({ "price": 2 })).await;
    let (status, _) = app
        .post(&format!("{PRODUCTS}/actions/ping"), json!({ "ids": [id] }))
        .await;
    assert_eq!(status, StatusCode::OK);

    let (status, entries) = app.get(&history).await;
    assert_eq!(status, StatusCode::OK, "{entries}");
    let actions: Vec<_> = entries
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap())
        .collect();
    assert_eq!(actions, ["action", "update", "create"]);
    assert_eq!(entries[0]["label"], "Ping");
    assert_eq!(entries[1]["user"], "admin@example.test");
    assert_eq!(
        entries[1]["changes"],
        json!({ "price": [1, 2], "tags": [[], [tag]] })
    );
    assert!(entries[1]["at"].is_string(), "{entries}");

    // Another record's history is its own.
    let other = app.get(&format!("{CATEGORIES}/{tag}/history")).await.1;
    assert_eq!(other.as_array().unwrap().len(), 1, "{other}");
    app.delete(&url).await;
    assert_eq!(app.get(&history).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_history_never_quotes_a_password() {
    let ctx = context().await;
    ctx.db
        .execute(&Schema::new(DbBackend::Sqlite).create_table_from_entity(admin_changes::Entity))
        .await
        .unwrap();
    ctx.db
        .execute(&Schema::new(DbBackend::Sqlite).create_table_from_entity(documents::Entity))
        .await
        .unwrap();
    let resource = Resource::new::<documents::Entity, documents::ActiveModel>("documents", "Docs")
        .field(Field::text("name"))
        .field(Field::password("attachment", |plain| {
            Ok(format!("hashed {plain}"))
        }));
    let router = Station::new("Test")
        .resource(resource)
        .history::<admin_changes::Entity, admin_changes::ActiveModel>()
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    let (_, row) = app
        .post(DOCUMENTS, json!({ "name": "A", "attachment": "first" }))
        .await;
    let url = format!("{DOCUMENTS}/{}", row["id"]);
    app.patch(&url, json!({ "attachment": "second" })).await;

    let entries = app.get(&format!("{url}/history")).await.1;
    assert_eq!(entries[0]["changes"], json!({ "attachment": null }));
    // No name was given for users, so their pid stands in.
    assert_eq!(entries[0]["user"], "admin");
    assert!(!entries.to_string().contains("hashed"), "{entries}");
}

#[tokio::test]
async fn without_a_history_there_is_none_to_show() {
    let app = app_with(products_resource()).await;
    let (_, row) = app
        .post(
            PRODUCTS,
            json!({ "name": "Mouse", "price": 1, "status": "draft" }),
        )
        .await;
    let url = format!("{PRODUCTS}/{}/history", row["id"]);
    assert_eq!(app.get(&url).await.0, StatusCode::NOT_FOUND);
    let meta = app.get("/admin/api/meta").await.1;
    assert_eq!(meta["resources"][0]["history"], false);
}

#[tokio::test]
async fn refuses_a_history_table_without_its_columns() {
    let ctx = context().await;
    let station = Station::new("Test").history::<categories::Entity, categories::ActiveModel>();
    assert!(station.mount(Router::new(), &ctx).is_err());
}

/// Documents whose `attachment` column holds formatted text.
async fn rich_documents() -> (App, AppContext) {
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

async fn stored_body(ctx: &AppContext, id: i64) -> String {
    use sea_orm::EntityTrait;
    let row = documents::Entity::find_by_id(id)
        .one(&ctx.db)
        .await
        .unwrap();
    row.unwrap().attachment.unwrap()
}

#[tokio::test]
async fn formatted_text_is_cleaned_before_it_is_saved() {
    let (app, ctx) = rich_documents().await;
    let (status, row) = app
        .post(
            DOCUMENTS,
            json!({ "name": "A", "attachment": "<div onclick=\"x()\">Hi <strong>you</strong></div><script>x()</script>" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    let clean = "<div>Hi <strong>you</strong></div>";
    assert_eq!(row["attachment"], clean);
    assert_eq!(stored_body(&ctx, row["id"].as_i64().unwrap()).await, clean);

    // Markup around nothing is blank.
    for empty in ["", "<div><br></div>", "<script>x()</script>"] {
        let (status, body) = app
            .post(DOCUMENTS, json!({ "name": "A", "attachment": empty }))
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{empty}: {body}");
    }
}

#[tokio::test]
async fn formatted_text_written_elsewhere_is_cleaned_before_it_is_shown() {
    let (app, ctx) = rich_documents().await;
    ctx.db
        .execute_unprepared(
            "INSERT INTO documents (name, attachment) VALUES \
             ('A', '<p>ok</p><img src=x onerror=alert(1)>')",
        )
        .await
        .unwrap();
    assert_eq!(
        app.get(&format!("{DOCUMENTS}/1")).await.1["attachment"],
        "<p>ok</p>"
    );
    assert_eq!(
        app.get(DOCUMENTS).await.1["rows"][0]["attachment"],
        "<p>ok</p>"
    );
}

#[tokio::test]
async fn formatted_text_is_plain_in_the_export_and_the_history() {
    let (app, _) = rich_documents().await;
    let (_, row) = app
        .post(
            DOCUMENTS,
            json!({ "name": "A", "attachment": "<div>one</div>" }),
        )
        .await;
    let url = format!("{DOCUMENTS}/{}", row["id"]);
    app.patch(
        &url,
        json!({ "attachment": "<h1>Two</h1><div>a &amp; b</div>" }),
    )
    .await;

    let history = app.get(&format!("{url}/history")).await.1;
    assert_eq!(
        history[0]["changes"]["attachment"],
        json!(["one", "Two\na & b"])
    );
    let csv = page(&app, &format!("{DOCUMENTS}/export")).await.1;
    assert!(csv.contains("\"Two\na & b\""), "{csv}");
    assert!(!csv.contains('<'), "{csv}");

    // The same words, formatted differently: only that it changed.
    app.patch(
        &url,
        json!({ "attachment": "<h1>Two</h1><div><em>a &amp; b</em></div>" }),
    )
    .await;
    let history = app.get(&format!("{url}/history")).await.1;
    assert_eq!(history[0]["changes"], json!({ "attachment": null }));
}

/// Documents whose `attachment` column holds formatted text with pictures, on
/// storage that can list its files.
async fn illustrated_documents() -> (App, AppContext, Station) {
    let mut ctx = context().await;
    let dir = std::env::temp_dir().join(format!("stationmaster-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    ctx.storage = loco_rs::storage::Storage::single(
        loco_rs::storage::drivers::local::new_with_prefix(&dir).unwrap(),
    )
    .into();
    let table = Schema::new(DbBackend::Sqlite).create_table_from_entity(documents::Entity);
    ctx.db.execute(&table).await.unwrap();
    let station = || {
        let resource =
            Resource::new::<documents::Entity, documents::ActiveModel>("documents", "Docs")
                .field(Field::text("name"))
                .field(Field::rich_text("attachment").pictures().required());
        Station::new("Test")
            .resource(resource)
            .authorize(|_, pid| async move { pid == "admin" })
    };
    let router = station().mount(Router::new(), &ctx).unwrap();
    (App { router }, ctx, station())
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really, but it starts like one";

/// Ask for a picture as a visitor who isn't signed in.
async fn visit(app: &App, url: &str) -> (StatusCode, String, Vec<u8>) {
    let request = Request::get(url).body(Body::empty()).unwrap();
    let response = app.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let kind = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, kind, body.to_vec())
}

#[tokio::test]
async fn a_picture_can_be_uploaded_and_seen_by_anyone_with_its_address() {
    let (app, _, _) = illustrated_documents().await;
    // The file's name doesn't matter, only what's in it.
    let url = app.upload("holiday.exe", PNG).await;
    assert!(
        url.starts_with("/admin/pictures/documents/attachment/"),
        "{url}"
    );
    assert!(url.ends_with("/image.png"), "{url}");

    let (status, kind, body) = visit(&app, &url).await;
    assert_eq!((status, kind.as_str()), (StatusCode::OK, "image/png"));
    assert_eq!(body, PNG);

    // A picture alone is not blank.
    let html = format!("<div><img src=\"{url}\"></div>");
    let (status, row) = app
        .post(DOCUMENTS, json!({ "name": "A", "attachment": html }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    assert_eq!(row["attachment"], html);
    // One from elsewhere is dropped, which leaves nothing.
    let (status, _) = app
        .post(
            DOCUMENTS,
            json!({ "name": "A", "attachment": "<img src=\"https://evil.test/a.png\">" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn only_pictures_are_taken_and_only_pictures_are_served() {
    let (app, ctx, _) = illustrated_documents().await;
    let upload = format!("{DOCUMENTS}/uploads/attachment?filename=a.png");
    let (status, body) = app.post(&upload, json!("<svg onload=alert(1)>")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // A file that isn't one of the pictures can't be reached this way.
    ctx.storage
        .upload(
            std::path::Path::new("stationmaster/documents/attachment/ab/image.png"),
            &PNG.to_vec().into(),
        )
        .await
        .unwrap();
    for url in [
        "/admin/pictures/documents/attachment/ab/image.png",
        "/admin/pictures/documents/name/ab/image.png",
        "/admin/pictures/documents/attachment/%2E%2E/image.png",
        "/admin/pictures/documents/attachment/ab/secret.txt",
    ] {
        assert_eq!(visit(&app, url).await.0, StatusCode::NOT_FOUND, "{url}");
    }
}

#[tokio::test]
async fn pictures_no_text_shows_are_cleared_out() {
    let (app, ctx, station) = illustrated_documents().await;
    let shown = app.upload("a.png", PNG).await;
    let abandoned = app.upload("b.png", PNG).await;
    app.post(
        DOCUMENTS,
        json!({ "name": "A", "attachment": format!("<div>x<img src=\"{shown}\"></div>") }),
    )
    .await;

    // Too new to touch: it may be waiting in an open form.
    let hour = std::time::Duration::from_secs(3600);
    assert_eq!(station.delete_unused_uploads(&ctx, hour).await.unwrap(), 0);

    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    let now = std::time::Duration::ZERO;
    assert_eq!(station.delete_unused_uploads(&ctx, now).await.unwrap(), 1);
    assert_eq!(visit(&app, &shown).await.0, StatusCode::OK);
    assert_eq!(visit(&app, &abandoned).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn refuses_pictures_in_anything_but_rich_text() {
    let ctx = context().await;
    let resource = Resource::new::<documents::Entity, documents::ActiveModel>("documents", "Docs")
        .field(Field::text("name").pictures());
    let error = Station::new("Test")
        .resource(resource)
        .mount(Router::new(), &ctx)
        .unwrap_err();
    assert!(error.to_string().contains("can't take pictures"), "{error}");
}

/// The database may refuse a delete because of a table the panel knows nothing
/// about. The record must then be left as it was.
#[tokio::test]
async fn a_refused_delete_keeps_the_links() {
    let (app, ctx) = tagged_app_with_db().await;
    let red = category(&app, "Red").await;
    let (_, product) = app
        .post(
            PRODUCTS,
            json!({ "name": "Mouse", "price": 1, "status": "draft", "tags": [red] }),
        )
        .await;
    let id = product["id"].as_i64().unwrap();
    for sql in [
        "CREATE TABLE orders (product_id integer NOT NULL REFERENCES products(id))".to_string(),
        format!("INSERT INTO orders VALUES ({id})"),
    ] {
        ctx.db.execute_unprepared(&sql).await.unwrap();
    }

    let url = format!("{PRODUCTS}/{id}");
    let (status, _) = app.delete(&url).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(app.get(&url).await.1["tags"], json!([red]));
}

#[tokio::test]
async fn the_panel_cannot_be_framed() {
    let (app, _) = rich_documents().await;
    let request = Request::get("/admin").body(Body::empty()).unwrap();
    let response = app.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.headers()["x-frame-options"], "DENY");
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
}

/// `boss` reaches everything. `ann` reaches draft products and the categories
/// whose names start with "A". Anyone else reaches nothing.
async fn limited_app() -> (App, AppContext) {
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
    async fn as_user(
        &self,
        user: &str,
        method: &str,
        url: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        self.send(method, url, Some(user), body, None).await
    }

    /// Create something as `boss` and return its id.
    async fn boss_creates(&self, url: &str, body: Value) -> i64 {
        let (status, row) = self.as_user("boss", "POST", url, Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{row}");
        row["id"].as_i64().unwrap()
    }
}

fn item(name: &str, status: &str) -> Value {
    json!({ "name": name, "price": 1, "status": status })
}

#[tokio::test]
async fn lists_and_exports_hold_only_the_rows_a_user_reaches() {
    let (app, _) = limited_app().await;
    app.boss_creates(PRODUCTS, item("Mine", "draft")).await;
    app.boss_creates(PRODUCTS, item("Secret", "published"))
        .await;

    for (user, expected) in [("boss", vec!["Secret", "Mine"]), ("ann", vec!["Mine"])] {
        let (_, list) = app.as_user(user, "GET", PRODUCTS, None).await;
        assert_eq!(names(&list), expected, "{user}");
        assert_eq!(list["total"], expected.len(), "{user}");
    }
    assert_eq!(
        app.as_user("eve", "GET", PRODUCTS, None).await.1["total"],
        0
    );
    // Search and filters narrow what's reached, never widen it.
    for query in ["?q=Secret", "?f.status=published"] {
        let (_, list) = app
            .as_user("ann", "GET", &format!("{PRODUCTS}{query}"), None)
            .await;
        assert_eq!(list["total"], 0, "{query}");
    }

    let token = JWT::new(SECRET)
        .generate_token(3600, "ann".to_string(), serde_json::Map::new())
        .unwrap();
    let request = Request::get(format!("{PRODUCTS}/export"))
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let response = app.router.clone().oneshot(request).await.unwrap();
    let csv = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let csv = String::from_utf8_lossy(&csv);
    assert!(csv.contains("Mine") && !csv.contains("Secret"), "{csv}");
}

#[tokio::test]
async fn a_row_out_of_reach_does_not_exist() {
    let (app, _) = limited_app().await;
    let id = app
        .boss_creates(PRODUCTS, item("Secret", "published"))
        .await;
    let url = format!("{PRODUCTS}/{id}");

    for (method, url, body) in [
        ("GET", url.clone(), None),
        ("GET", format!("{url}/history"), None),
        ("PATCH", url.clone(), Some(json!({ "price": 9 }))),
        ("PATCH", url.clone(), Some(json!({}))),
        ("PATCH", url.clone(), Some(json!({ "status": "draft" }))),
        ("PUT", url.clone(), Some(item("Taken", "draft"))),
        ("DELETE", url.clone(), None),
        (
            "POST",
            format!("{PRODUCTS}/actions/touch"),
            Some(json!({ "ids": [id] })),
        ),
    ] {
        let (status, body) = app.as_user("ann", method, &url, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {url}: {body}");
    }
    let (_, row) = app.as_user("boss", "GET", &url, None).await;
    assert_eq!((&row["name"], &row["price"]), (&json!("Secret"), &json!(1)));
}

#[tokio::test]
async fn nothing_can_be_saved_out_of_reach() {
    let (app, _) = limited_app().await;
    let (status, body) = app
        .as_user("ann", "POST", PRODUCTS, Some(item("Sneaky", "published")))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert!(body["message"].as_str().unwrap().starts_with("Not saved"));
    assert_eq!(
        app.as_user("boss", "GET", PRODUCTS, None).await.1["total"],
        0
    );

    let (status, row) = app
        .as_user("ann", "POST", PRODUCTS, Some(item("Mine", "draft")))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    let url = format!("{PRODUCTS}/{}", row["id"]);
    let (status, _) = app
        .as_user("ann", "PATCH", &url, Some(json!({ "status": "published" })))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        app.as_user("ann", "GET", &url, None).await.1["status"],
        "draft"
    );
}

#[tokio::test]
async fn relations_only_offer_and_name_what_a_user_reaches() {
    let (app, _) = limited_app().await;
    let apples = app
        .boss_creates(CATEGORIES, json!({ "name": "Apples" }))
        .await;
    let bananas = app
        .boss_creates(CATEGORIES, json!({ "name": "Bananas" }))
        .await;

    let (_, choices) = app
        .as_user(
            "ann",
            "GET",
            &format!("{PRODUCTS}/options/category_id"),
            None,
        )
        .await;
    assert_eq!(choices, json!([{ "id": apples, "label": "Apples" }]));

    // Can't point a record at what's out of reach.
    for body in [
        json!({ "name": "X", "price": 1, "status": "draft", "category_id": bananas }),
        json!({ "name": "X", "price": 1, "status": "draft", "tags": [bananas] }),
    ] {
        let (status, body) = app.as_user("ann", "POST", PRODUCTS, Some(body)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }

    // One that already does can still be edited, and keeps pointing there,
    // but its name isn't given away.
    let id = app
        .boss_creates(
            PRODUCTS,
            json!({ "name": "Mine", "price": 1, "status": "draft", "category_id": bananas }),
        )
        .await;
    let url = format!("{PRODUCTS}/{id}");
    let (_, row) = app.as_user("ann", "GET", &url, None).await;
    assert_eq!(row["_labels"]["category_id"], Value::Null, "{row}");
    let (status, row) = app
        .as_user(
            "ann",
            "PUT",
            &url,
            Some(
                json!({ "name": "Renamed", "price": 1, "status": "draft", "category_id": bananas }),
            ),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{row}");

    // The other way round: the page of a category out of reach has no list.
    let related = |c| format!("{CATEGORIES}/{c}/has_many/products/category_id");
    let (status, _) = app.as_user("ann", "GET", &related(bananas), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // And a list under one in reach holds only products in reach.
    for status in ["draft", "published"] {
        let mut body = item(status, status);
        body["category_id"] = apples.into();
        app.boss_creates(PRODUCTS, body).await;
    }
    let (_, list) = app.as_user("ann", "GET", &related(apples), None).await;
    assert_eq!(names(&list), ["draft"]);
}

#[tokio::test]
async fn links_a_user_cannot_see_survive_their_edits() {
    let (app, _) = limited_app().await;
    let apples = app
        .boss_creates(CATEGORIES, json!({ "name": "Apples" }))
        .await;
    let bananas = app
        .boss_creates(CATEGORIES, json!({ "name": "Bananas" }))
        .await;
    let mut body = item("Mine", "draft");
    body["tags"] = json!([apples, bananas]);
    let url = format!("{PRODUCTS}/{}", app.boss_creates(PRODUCTS, body).await);

    let (_, row) = app.as_user("ann", "GET", &url, None).await;
    assert_eq!(row["tags"], json!([apples]));
    let (_, list) = app.as_user("ann", "GET", PRODUCTS, None).await;
    assert_eq!(list["rows"][0]["tags"], json!([apples]));

    // Unticking everything removes only what was on the form.
    let (status, row) = app
        .as_user("ann", "PATCH", &url, Some(json!({ "tags": [] })))
        .await;
    assert_eq!(status, StatusCode::OK, "{row}");
    assert_eq!(row["tags"], json!([]));
    assert_eq!(
        app.as_user("boss", "GET", &url, None).await.1["tags"],
        json!([bananas])
    );

    // Nor does the history mention it to them.
    let history = format!("{url}/history");
    let (_, seen) = app.as_user("ann", "GET", &history, None).await;
    assert_eq!(seen[0]["changes"]["tags"], json!([[apples], []]), "{seen}");
    let (_, all) = app.as_user("boss", "GET", &history, None).await;
    assert_eq!(
        all[0]["changes"]["tags"],
        json!([[apples, bananas], [bananas]])
    );
}

#[tokio::test]
async fn refusing_a_delete_does_not_count_rows_out_of_reach() {
    let (app, _) = limited_app().await;
    let apples = app
        .boss_creates(CATEGORIES, json!({ "name": "Apples" }))
        .await;
    let mut body = item("Secret", "published");
    body["category_id"] = apples.into();
    app.boss_creates(PRODUCTS, body).await;

    let url = format!("{CATEGORIES}/{apples}");
    let (status, body) = app.as_user("ann", "DELETE", &url, None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["message"], "Can't delete: other records use it");
    let (_, body) = app.as_user("boss", "DELETE", &url, None).await;
    assert!(body["message"].as_str().unwrap().contains('1'), "{body}");
}

#[tokio::test]
async fn a_file_on_a_row_out_of_reach_cannot_be_downloaded() {
    let mut ctx = context().await;
    ctx.storage = loco_rs::storage::Storage::single(loco_rs::storage::drivers::mem::new()).into();
    let table = Schema::new(DbBackend::Sqlite).create_table_from_entity(documents::Entity);
    ctx.db.execute(&table).await.unwrap();
    let resource = Resource::new::<documents::Entity, documents::ActiveModel>("documents", "Docs")
        .field(Field::text("name"))
        .field(Field::file("attachment"))
        .rows(|_, pid| async move {
            if pid == "admin" {
                stationmaster::Rows::All
            } else {
                stationmaster::Rows::None
            }
        });
    let router = Station::new("Test")
        .resource(resource)
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    let path = app.upload("a.txt", b"secret").await;
    let (status, row) = app
        .post(DOCUMENTS, json!({ "name": "A", "attachment": path }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{row}");

    let url = format!("{DOCUMENTS}/{}/files/attachment", row["id"]);
    let (status, _) = app.as_user("eve", "GET", &url, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// What the `category_id` dropdown offers for a query string, by name.
async fn offered(app: &App, user: &str, query: &str) -> Vec<String> {
    let url = format!("{PRODUCTS}/options/category_id{query}");
    let (status, choices) = app.as_user(user, "GET", &url, None).await;
    assert_eq!(status, StatusCode::OK, "{choices}");
    choices
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["label"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn a_dropdown_with_many_records_can_be_searched() {
    let app = App::new().await;
    let oldest = category(&app, "Antique 100%").await;
    for n in 1..=60 {
        category(&app, &format!("Item {n}")).await;
    }

    // The newest fifty, so the oldest is only reached by searching.
    let first = offered(&app, "admin", "").await;
    assert_eq!(first.len(), 50);
    assert_eq!(first[0], "Item 60");
    assert_eq!(offered(&app, "admin", "?q=antique").await, ["Antique 100%"]);
    // `%` means itself, not "anything".
    assert_eq!(offered(&app, "admin", "?q=100%25").await, ["Antique 100%"]);
    assert_eq!(offered(&app, "admin", "?q=Item%205%25").await.len(), 0);
    // By id, as `#1` or `1`.
    assert!(offered(&app, "admin", &format!("?q=%23{oldest}"))
        .await
        .contains(&"Antique 100%".to_string()));
    assert_eq!(offered(&app, "admin", "?q=nothing").await.len(), 0);

    // Naming what's already chosen.
    let named = offered(&app, "admin", &format!("?ids={oldest},3,junk,9999")).await;
    assert_eq!(named, ["Item 2", "Antique 100%"]);
}

#[tokio::test]
async fn searching_a_dropdown_stays_within_reach() {
    let (app, _) = limited_app().await;
    let apples = app
        .boss_creates(CATEGORIES, json!({ "name": "Apples" }))
        .await;
    let bananas = app
        .boss_creates(CATEGORIES, json!({ "name": "Bananas" }))
        .await;

    assert_eq!(offered(&app, "boss", "?q=an").await, ["Bananas"]);
    for query in [
        "?q=an".to_string(),
        format!("?q={bananas}"),
        format!("?ids={bananas}"),
    ] {
        assert_eq!(offered(&app, "ann", &query).await.len(), 0, "{query}");
    }
    assert_eq!(
        offered(&app, "ann", &format!("?ids={apples},{bananas}")).await,
        ["Apples"]
    );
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

/// Products whose `description` records who made and last changed them.
async fn hooked_app() -> (App, Arc<Mutex<Vec<String>>>) {
    let ctx = context().await;
    let after = Arc::new(Mutex::new(Vec::new()));
    let log = after.clone();
    let products = products_resource()
        .before_save(|mut product| async move {
            if product.values.get("name") == Some(&json!("Forbidden")) {
                return Err("That name is taken".into());
            }
            if product.values.get("name") == Some(&json!("Typo")) {
                product.set("descripton", "x");
            }
            let verb = if product.is_new() { "made" } else { "changed" };
            let note = format!("{verb} by {}", product.user_pid);
            product.set("description", note);
            Ok(product)
        })
        .after_save(move |product| {
            let log = log.clone();
            async move {
                let was = product.before.as_ref().map_or(&Value::Null, |b| &b["name"]);
                let now = &product.record["name"];
                log.lock().unwrap().push(format!("{was} -> {now}"));
                // Too late to stop anything.
                Err("the mail server is down".into())
            }
        });
    let router = Station::new("Test")
        .resource(products)
        .resource(categories_resource())
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    (App { router }, after)
}

#[tokio::test]
async fn hooks_run_around_saving() {
    let (app, after) = hooked_app().await;
    let (status, row) = app.post(PRODUCTS, item("Mouse", "draft")).await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    assert_eq!(row["description"], "made by admin");

    let url = format!("{PRODUCTS}/{}", row["id"]);
    let (status, row) = app.patch(&url, json!({ "name": "Rat" })).await;
    assert_eq!(status, StatusCode::OK, "{row}");
    assert_eq!(row["description"], "changed by admin");
    assert_eq!(
        *after.lock().unwrap(),
        ["null -> \"Mouse\"", "\"Mouse\" -> \"Rat\""]
    );
}

#[tokio::test]
async fn before_save_can_refuse() {
    let (app, after) = hooked_app().await;
    let (status, body) = app.post(PRODUCTS, item("Forbidden", "draft")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["message"], "That name is taken");
    // A column that doesn't exist is a bug, not something to ignore.
    let (status, _) = app.post(PRODUCTS, item("Typo", "draft")).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(app.get(PRODUCTS).await.1["total"], 0);
    assert!(after.lock().unwrap().is_empty());
}

/// A hook can fill in the very column that decides who sees the row.
#[tokio::test]
async fn before_save_can_put_a_new_record_within_reach() {
    use sea_orm::{ColumnTrait, Condition};
    let ctx = context().await;
    let resource = Resource::new::<products::Entity, products::ActiveModel>("products", "Products")
        .field(Field::text("name"))
        .field(Field::number("price"))
        .rows(|_, pid| async move { Condition::all().add(products::Column::Status.eq(pid)) })
        .before_save(|mut product| async move {
            if product.is_new() {
                let owner = product.user_pid.clone();
                product.set("status", owner);
            }
            Ok(product)
        });
    let router = Station::new("Test")
        .resource(resource)
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };
    let body = json!({ "name": "Mine", "price": 1 });
    let (status, row) = app.as_user("ann", "POST", PRODUCTS, Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{row}");
    assert_eq!(
        app.as_user("ann", "GET", PRODUCTS, None).await.1["total"],
        1
    );
    assert_eq!(
        app.as_user("bob", "GET", PRODUCTS, None).await.1["total"],
        0
    );
}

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
    use sea_orm::EntityTrait;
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

#[tokio::test]
async fn hooks_run_around_deleting() {
    let ctx = context().await;
    let gone = Arc::new(Mutex::new(Vec::new()));
    let log = gone.clone();
    let products = products_resource()
        .before_delete(|product| async move {
            if product.record["name"] == "Keep me" {
                return Err(format!("{} may not delete it", product.user_pid));
            }
            Ok(())
        })
        .after_delete(move |product| {
            let log = log.clone();
            async move {
                log.lock().unwrap().push(product.record["name"].clone());
                Err("the mail server is down".into())
            }
        });
    let router = Station::new("Test")
        .resource(products)
        .resource(categories_resource())
        .authorize(|_, _| async { true })
        .mount(Router::new(), &ctx)
        .unwrap();
    let app = App { router };

    let (_, kept) = app.post(PRODUCTS, item("Keep me", "draft")).await;
    let url = format!("{PRODUCTS}/{}", kept["id"]);
    let (status, body) = app.delete(&url).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["message"], "admin may not delete it");
    assert_eq!(app.get(&url).await.0, StatusCode::OK);
    assert!(gone.lock().unwrap().is_empty());

    let (_, other) = app.post(PRODUCTS, item("Mouse", "draft")).await;
    let (status, _) = app.delete(&format!("{PRODUCTS}/{}", other["id"])).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(*gone.lock().unwrap(), [json!("Mouse")]);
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
