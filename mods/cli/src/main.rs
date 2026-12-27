mod trial;
mod views;

use graphite_mods::{Manifest, leave, pack, plain};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{env, fs};

const HELP: &str = "\
Checks, packs and tries mods for the Project Graphite apps

  graphite-mods check <folder>                 says what is wrong with a mod
  graphite-mods run <folder>                   starts a mod with a made-up app
  graphite-mods pack <folder> --into <folder>  writes its zip and its entry for the catalogue
        --address <https://...>                where the zip will be, for the entry
  graphite-mods leave <app>                    takes an app out of the shared mods folder";

fn check(folder: &Path) -> Result<(), String> {
    let id = std::path::absolute(folder)
        .map_err(|error| format!("{} cannot be read: {error}", folder.display()))?
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    if !plain(&id) {
        return Err(format!(
            "The folder is called {id}. Name it with small letters, digits and hyphens"
        ));
    }
    let one = Manifest::read(folder)?;
    for remark in &one.remarks {
        println!("Check: {remark}");
    }
    println!("{} is valid", one.name);
    Ok(())
}

fn write(folder: &Path, into: &Path, address: &str) -> Result<(), String> {
    let entry = pack(folder, into, address)?;
    let id = entry["id"].as_str().unwrap_or_default();
    let file = into.join(format!("{id}.json"));
    let text = serde_json::to_string_pretty(&entry).map_err(|error| error.to_string())?;
    fs::write(&file, text + "\n")
        .map_err(|error| format!("{} was not written: {error}", file.display()))?;
    println!(
        "Wrote {} and {}",
        into.join(format!("{id}.zip")).display(),
        file.display()
    );
    if address.is_empty() {
        println!("Fill in address in the entry: where the zip can be downloaded");
    }
    Ok(())
}

fn run(arguments: &[String]) -> Result<(), String> {
    let words = arguments.iter().map(String::as_str).collect::<Vec<_>>();
    match words[..] {
        ["check", folder] => check(Path::new(folder)),
        ["run", folder] => trial::run(Path::new(folder)),
        ["pack", folder, "--into", into] => write(Path::new(folder), &PathBuf::from(into), ""),
        ["pack", folder, "--into", into, "--address", address] => {
            write(Path::new(folder), &PathBuf::from(into), address)
        }
        ["leave", app] => leave(None, app).map(|problems| {
            for problem in problems {
                println!("{problem}");
            }
        }),
        ["help" | "--help" | "-h"] => {
            println!("{HELP}");
            Ok(())
        }
        _ => Err(HELP.to_owned()),
    }
}

fn main() -> ExitCode {
    match run(&env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
