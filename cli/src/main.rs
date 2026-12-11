mod entity;
mod history;
mod install;
mod project;
mod resource;

use std::process::ExitCode;

const USAGE: &str = "\
Generators for the stationmaster admin panel.

Run inside a Loco app:

  cargo stationmaster install           add the panel to the app
  cargo stationmaster resource <name>   manage a table, e.g. `resource product`
  cargo stationmaster history           keep track of who changed what
";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Cargo runs `cargo-stationmaster stationmaster ...`.
    if args.first().is_some_and(|a| a == "stationmaster") {
        args.remove(0);
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    let result = project::Project::find().and_then(|project| match args[..] {
        ["install"] => install::run(&project),
        ["resource", name] => resource::run(&project, name),
        ["history"] => history::run(&project),
        _ => Err(USAGE.to_string()),
    });

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
