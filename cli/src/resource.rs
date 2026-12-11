use crate::{
    entity::{self, Column},
    project::Project,
};

const ENTITIES: &str = "src/models/_entities";

/// Columns that shouldn't appear in an admin form unless asked for.
const SECRET: [&str; 4] = ["password", "token", "secret", "api_key"];

pub fn run(project: &Project, name: &str) -> Result<(), String> {
    if !project.has("src/admin/mod.rs") {
        return Err("Run `cargo stationmaster install` first.".to_string());
    }
    let table = find_table(project, name)?;
    let file = format!("src/admin/{table}.rs");
    if project.has(&file) {
        return Err(format!("{file} already exists."));
    }
    let columns = entity::columns(&project.read(&format!("{ENTITIES}/{table}.rs"))?)?;
    if !columns
        .iter()
        .any(|c| c.name == "id" && is_key(&c.ty) && !c.nullable)
    {
        return Err(format!("`{table}` needs an integer or UUID `id` column."));
    }

    let generated = generate(&table, &columns, |column| target_of(project, column));
    let registry = register(&project.read("src/admin/mod.rs")?, &table);

    project.create(&file, &generated.code)?;
    project.format(&file);
    match registry {
        Some(registry) => {
            project.update("src/admin/mod.rs", &registry)?;
            project.format("src/admin/mod.rs");
        }
        None => println!(
            "\nAdd these to src/admin/mod.rs yourself:\n  mod {table};\n  .resource({table}::resource())"
        ),
    }
    for note in generated.notes {
        println!("  note    {note}");
    }
    println!("\nDone. Restart the server and open /admin.");
    Ok(())
}

/// Accept `product` or `products`, `category` or `categories`.
fn find_table(project: &Project, name: &str) -> Result<String, String> {
    let name = name.to_lowercase();
    plurals(&name)
        .into_iter()
        .find(|t| project.has(&format!("{ENTITIES}/{t}.rs")))
        .ok_or_else(|| {
            format!(
                "No model for `{name}` in {ENTITIES}/.\n\
                 Create it first: cargo loco generate model {name} title:string!"
            )
        })
}

/// The name itself, then its likely plurals.
fn plurals(name: &str) -> Vec<String> {
    let mut all = vec![name.to_string()];
    if let Some(stem) = name.strip_suffix('y') {
        all.push(format!("{stem}ies"));
    }
    all.push(format!("{name}s"));
    all.push(format!("{name}es"));
    all
}

/// For `category_id`: the registered resource it points to, and the column to
/// show for it.
fn target_of(project: &Project, column: &str) -> Option<(String, String)> {
    let stem = column.strip_suffix("_id")?;
    let table = plurals(stem)
        .into_iter()
        .find(|t| project.has(&format!("src/admin/{t}.rs")))?;
    let source = project.read(&format!("{ENTITIES}/{table}.rs")).ok()?;
    let columns = entity::columns(&source).ok()?;
    let display = ["name", "title", "email"]
        .into_iter()
        .find(|d| columns.iter().any(|c| c.name == *d))?;
    Some((table, display.to_string()))
}

struct Generated {
    code: String,
    notes: Vec<String>,
}

fn generate(
    table: &str,
    columns: &[Column],
    target: impl Fn(&str) -> Option<(String, String)>,
) -> Generated {
    let mut fields = Vec::new();
    let mut notes = Vec::new();
    let mut searchable = false;
    // Timestamps go last.
    let mut timestamps = Vec::new();

    for column in columns {
        let name = column.name.as_str();
        if name == "id" || name == "updated_at" {
            continue;
        }
        if SECRET.iter().any(|s| name.contains(s)) {
            notes.push(format!("left out `{name}`: it looks secret"));
            continue;
        }
        let ty = column.ty.rsplit("::").next().unwrap_or_default();

        let field = if ty.starts_with("DateTime") {
            let field = format!("Field::datetime(\"{name}\").sortable()");
            timestamps.push(field);
            continue;
        } else if ty == "String" && column.long_text {
            format!("Field::textarea(\"{name}\")")
        } else if ty == "Date" || ty == "NaiveDate" {
            format!("Field::date(\"{name}\").sortable()")
        } else if ty == "Json" {
            format!("Field::json(\"{name}\")")
        } else if ty == "String" && name == "email" {
            searchable = true;
            format!("Field::email(\"{name}\").searchable().sortable()")
        } else if ty == "String" {
            let extra = if searchable {
                ""
            } else {
                ".searchable().sortable()"
            };
            searchable = true;
            format!("Field::text(\"{name}\"){extra}")
        } else if ty == "bool" {
            format!("Field::boolean(\"{name}\").filterable()")
        } else if let (true, Some((resource, display))) = (is_key(ty), target(name)) {
            format!("Field::belongs_to(\"{name}\", \"{resource}\", \"{display}\").filterable()")
        } else if is_integer(ty) || ty == "f32" || ty == "f64" {
            if name.ends_with("_id") {
                notes.push(format!(
                    "`{name}` is a plain number; for a dropdown, add its table as a resource \
                     and use Field::belongs_to"
                ));
            }
            format!("Field::number(\"{name}\").sortable()")
        } else {
            notes.push(format!(
                "left out `{name}`: {} isn't supported yet",
                column.ty
            ));
            continue;
        };
        fields.push(field);
    }
    fields.extend(timestamps);

    let fields: String = fields
        .iter()
        .map(|f| format!("        .field({f})\n"))
        .collect();
    let label = humanize(table);
    let code = format!(
        "use stationmaster::{{Field, Resource}};

use crate::models::_entities::{table}::{{ActiveModel, Entity}};

pub fn resource() -> Resource {{
    Resource::new::<Entity, ActiveModel>(\"{table}\", \"{label}\")
{fields}}}
"
    );
    Generated { code, notes }
}

/// Whether a column of this type can be an id, or point to one.
fn is_key(ty: &str) -> bool {
    is_integer(ty) || ty.rsplit("::").next() == Some("Uuid")
}

fn is_integer(ty: &str) -> bool {
    matches!(
        ty,
        "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64"
    )
}

/// `created_at` -> `Created at`
fn humanize(name: &str) -> String {
    let spaced = name.replace('_', " ");
    let mut chars = spaced.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Add `mod x;` and `.resource(x::resource())` to the admin module. `None` if
/// it no longer has the shape `install` gave it.
fn register(admin: &str, table: &str) -> Option<String> {
    // rustfmt may have put the whole chain on one line, so don't rely on
    // line breaks. It re-wraps the result afterwards.
    let at = admin.find(".authorize(")?;
    let with_resource = format!(
        "{}.resource({table}::resource())\n        {}",
        &admin[..at],
        &admin[at..]
    );
    // Join the other `mod` lines, or start the block before the first `use`.
    let (at, gap) = match with_resource.find("\nmod ") {
        Some(at) => (at + 1, "\n"),
        None => (with_resource.find("\nuse ")? + 1, "\n\n"),
    };
    Some(format!(
        "{}mod {table};{gap}{}",
        &with_resource[..at],
        &with_resource[at..]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTITY: &str = r#"
        pub struct Model {
            pub created_at: DateTimeWithTimeZone,
            pub updated_at: DateTimeWithTimeZone,
            #[sea_orm(primary_key)]
            pub id: i64,
            pub name: String,
            pub price: i64,
            #[sea_orm(column_type = "Text", nullable)]
            pub description: Option<String>,
            pub in_stock: bool,
            pub category_id: Option<i64>,
            pub reset_token: Option<String>,
            pub data: Option<Json>,
            pub born_on: Option<Date>,
            pub email: String,
            pub photo: Option<Vec<u8>>,
        }
    "#;

    #[test]
    fn guesses_fields_from_column_types() {
        let columns = entity::columns(ENTITY).unwrap();
        let out = generate("products", &columns, |c| {
            (c == "category_id").then(|| ("categories".into(), "name".into()))
        });
        for expected in [
            r#"Field::text("name").searchable().sortable()"#,
            r#"Field::number("price").sortable()"#,
            r#"Field::textarea("description"))"#,
            r#"Field::boolean("in_stock").filterable()"#,
            r#"Field::belongs_to("category_id", "categories", "name").filterable()"#,
            r#"Field::datetime("created_at").sortable()"#,
            r#"Field::json("data")"#,
            r#"Field::date("born_on").sortable()"#,
            r#"Field::email("email").searchable().sortable()"#,
        ] {
            assert!(out.code.contains(expected), "{expected}\n{}", out.code);
        }
        for absent in ["updated_at", "reset_token", "\"photo\"", "\"id\""] {
            assert!(!out.code.contains(absent), "{absent}");
        }
        assert_eq!(out.notes.len(), 2);
        syn::parse_file(&out.code).unwrap();
    }

    #[test]
    fn a_uuid_can_point_to_another_table() {
        let entity = r#"
            pub struct Model {
                pub id: Uuid,
                pub title: String,
                pub author_id: Option<Uuid>,
            }
        "#;
        let columns = entity::columns(entity).unwrap();
        let out = generate("posts", &columns, |c| {
            (c == "author_id").then(|| ("authors".into(), "name".into()))
        });
        let expected = r#"Field::belongs_to("author_id", "authors", "name").filterable()"#;
        assert!(out.code.contains(expected), "{}", out.code);
    }

    #[test]
    fn registers_resources_one_after_another() {
        // Both as `install` writes it, and as rustfmt leaves it.
        for chain in [
            "Station::new(\"A\")\n        .authorize(is_admin)",
            "Station::new(\"A\").authorize(is_admin)",
        ] {
            let admin =
                format!("//! Admin.\n\nuse x;\n\nfn station() -> Station {{\n    {chain}\n}}\n");
            let once = register(&admin, "products").unwrap();
            let twice = register(&once, "categories").unwrap();
            assert!(twice.contains("\nmod categories;\nmod products;\n\nuse x;"));
            let position = |needle| twice.find(needle).unwrap();
            assert!(
                position(".resource(products::resource())")
                    < position(".resource(categories::resource())")
            );
            assert!(position(".resource(categories::resource())") < position(".authorize"));
            syn::parse_file(&twice).unwrap();
        }
    }
}
