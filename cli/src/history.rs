//! `cargo stationmaster history`: keep track of who changed what.

use std::process::Command;

use crate::project::Project;

const ADMIN: &str = "src/admin/mod.rs";

/// The table, as `cargo loco generate model` takes it.
const MODEL: [&str; 6] = [
    "admin_change",
    "subject_table:string!",
    "subject_id:big_int!",
    "action:string!",
    "user_pid:string!",
    "changes:json",
];

const USER_NAME: &str = "
/// Who the history says did something.
async fn user_name(ctx: AppContext, pid: String) -> Option<String> {
    users::Model::find_by_pid(&ctx.db, &pid)
        .await
        .ok()
        .map(|user| user.email)
}
";

const BY_HAND: &str = "    .history::<admin_changes::Entity, admin_changes::ActiveModel>()";

pub fn run(project: &Project) -> Result<(), String> {
    if !project.has(ADMIN) {
        return Err("Run `cargo stationmaster install` first.".to_string());
    }
    let admin = project.read(ADMIN)?;

    if !project.has("src/models/admin_changes.rs") {
        // Loco writes the migration, runs it, and generates the entity.
        let status = Command::new("cargo")
            .args(["loco", "generate", "model"])
            .args(MODEL)
            .current_dir(&project.root)
            .status()
            .map_err(|e| format!("cargo loco: {e}"))?;
        if !status.success() {
            return Err("Couldn't create the table. Is the database running?".to_string());
        }
    }

    if admin.contains(".history::<") {
        println!("\nThe panel already keeps a history.");
        return Ok(());
    }
    if let Some(admin) = wire(&admin) {
        project.update(ADMIN, &admin)?;
        project.format(ADMIN);
        println!("\nDone. Restart the server: records now show their history.");
    } else {
        println!(
            "\nAdd this to your `Station` in {ADMIN}, with \
             `use crate::models::_entities::admin_changes;`:\n\n{BY_HAND}"
        );
    }
    Ok(())
}

/// Add the history to the file `install` wrote. `None` if it's been changed
/// too much to tell where.
fn wire(admin: &str) -> Option<String> {
    let gate = ".authorize(is_admin)";
    let import = "use crate::models::users;\n";
    if !admin.contains(gate) || !admin.contains(import) || admin.contains("fn user_name") {
        return None;
    }
    let admin = admin.replacen(
        gate,
        &format!(
            "{}\n        .user_name(user_name)\n        {gate}",
            BY_HAND.trim()
        ),
        1,
    );
    let admin = admin.replacen(
        import,
        &format!("use crate::models::_entities::admin_changes;\n{import}"),
        1,
    );
    Some(format!("{admin}{USER_NAME}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_the_history_to_the_installed_station() {
        let admin = "use loco_rs::app::AppContext;\n\nuse crate::models::users;\n\n\
                     pub fn station() -> Station {\n    Station::new(\"Admin\")\n        \
                     .authorize(is_admin)\n}\n";
        let out = wire(admin).unwrap();
        assert!(out.contains(".history::<admin_changes::Entity, admin_changes::ActiveModel>()"));
        assert!(out.contains("use crate::models::_entities::admin_changes;"));
        assert!(out.contains("async fn user_name"));
        syn::parse_file(&out).unwrap();
    }

    #[test]
    fn leaves_a_file_it_does_not_recognize() {
        assert!(wire("fn station() {}").is_none());
    }
}
