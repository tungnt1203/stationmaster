use crate::project::Project;

const DEPENDENCY: &str =
    "stationmaster = { git = \"https://github.com/tungnt1203/stationmaster\" }\n";

const ADMIN: &str = r#"//! The admin at `/admin`. One file per resource.

use loco_rs::app::AppContext;
use stationmaster::Station;

use crate::models::users;

pub fn station() -> Station {
    Station::new("Admin")
        .authorize(is_admin)
}

/// Admins are the users whose email is listed in `ADMIN_EMAILS`
/// (comma-separated).
async fn is_admin(ctx: AppContext, pid: String) -> bool {
    let Ok(user) = users::Model::find_by_pid(&ctx.db, &pid).await else {
        return false;
    };
    std::env::var("ADMIN_EMAILS")
        .unwrap_or_default()
        .split(',')
        .any(|email| email.trim().eq_ignore_ascii_case(&user.email))
}
"#;

const HOOK: &str =
    "    async fn after_routes(router: axum::Router, ctx: &AppContext) -> Result<axum::Router> {
        crate::admin::station().mount(router, ctx)
    }

";

pub fn run(project: &Project) -> Result<(), String> {
    if !project.has("src/models/users.rs") {
        return Err(
            "This app has no users model, which the panel needs for sign-in.\n\
             Create the app with Loco's SaaS starter."
                .to_string(),
        );
    }
    let cargo = project.read("Cargo.toml")?;
    let lib = project.read("src/lib.rs")?;
    let app = project.read("src/app.rs")?;

    // Work out every edit before writing anything.
    let cargo = if cargo.lines().any(|l| l.starts_with("stationmaster")) {
        None
    } else {
        Some(add_dependency(&cargo)?)
    };
    let lib = (!lib.lines().any(|l| l.trim() == "pub mod admin;"))
        .then(|| format!("pub mod admin;\n{lib}"));
    let (app, manual) = if app.contains("crate::admin::station()") {
        (None, false)
    } else {
        match add_hook(&app) {
            Some(app) => (Some(app), false),
            None => (None, true),
        }
    };

    if let Some(cargo) = cargo {
        project.update("Cargo.toml", &cargo)?;
    }
    if !project.has("src/admin/mod.rs") {
        project.create("src/admin/mod.rs", ADMIN)?;
        project.format("src/admin/mod.rs");
    }
    if let Some(lib) = lib {
        project.update("src/lib.rs", &lib)?;
    }
    if let Some(app) = app {
        project.update("src/app.rs", &app)?;
    }

    if manual {
        println!(
            "\nsrc/app.rs already has `after_routes`. Add this to it yourself:\n\n    \
             crate::admin::station().mount(router, ctx)"
        );
    }
    println!(
        "\nInstalled. Next:\n  \
         cargo stationmaster resource <name>\n  \
         ADMIN_EMAILS=you@example.com cargo loco start   # then open /admin"
    );
    Ok(())
}

fn add_dependency(cargo: &str) -> Result<String, String> {
    let header = "\n[dependencies]\n";
    if !cargo.contains(header) {
        return Err("Cargo.toml has no [dependencies] section.".to_string());
    }
    Ok(cargo.replacen(header, &format!("{header}{DEPENDENCY}"), 1))
}

/// Put `after_routes` first in `impl Hooks`. `None` if the app has its own.
fn add_hook(app: &str) -> Option<String> {
    if app.contains("fn after_routes") {
        return None;
    }
    let start = app.find("impl Hooks for ")?;
    let body = start + app[start..].find("{\n")? + 2;
    Some(format!("{}{HOOK}{}", &app[..body], &app[body..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_the_hook_inside_impl_hooks() {
        let app = "pub struct App;\n#[async_trait]\nimpl Hooks for App {\n    fn x() {}\n}\n";
        let out = add_hook(app).unwrap();
        assert!(out.contains("impl Hooks for App {\n    async fn after_routes"));
        assert!(out.ends_with("    fn x() {}\n}\n"));
        syn::parse_file(&out).unwrap();
    }

    #[test]
    fn leaves_an_existing_after_routes_alone() {
        assert!(add_hook("impl Hooks for App {\n    async fn after_routes() {}\n}\n").is_none());
    }

    #[test]
    fn adds_the_dependency_once_under_dependencies() {
        let out = add_dependency("[package]\n\n[dependencies]\nserde = \"1\"\n").unwrap();
        assert!(out.contains("[dependencies]\nstationmaster = "));
    }
}
