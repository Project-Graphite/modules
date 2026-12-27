use crate::api::Fields;
use crate::program::on_path;
use serde::Deserialize;
use serde_json::Value;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

pub const RUN: &str = "terminal.run";

#[derive(Debug, Deserialize)]
pub struct Job {
    pub folder: PathBuf,
    pub run: Vec<String>,
}

impl Job {
    pub fn read(act: &Fields) -> Result<Self, String> {
        let job = serde_json::from_value::<Self>(Value::Object(act.clone()))
            .map_err(|error| format!("{RUN} is not right: {error}"))?;
        if job.run.first().is_none_or(String::is_empty) {
            return Err("run is empty. Specify the program and its arguments".to_owned());
        }
        if !(job.folder.is_absolute() && job.folder.is_dir()) {
            return Err(format!("There is no folder {}", job.folder.display()));
        }
        Ok(job)
    }

    fn program(&self) -> Result<PathBuf, String> {
        let name = &self.run[0];
        let is_found = |place: &PathBuf| place.is_file();
        if Path::new(name).components().count() > 1 {
            Some(self.folder.join(name)).filter(is_found)
        } else {
            on_path(name)
        }
        .ok_or_else(|| format!("There is no program {name}"))
    }

    pub fn open(&self) -> Result<(), String> {
        start(
            in_a_window(&self.program()?)?
                .args(&self.run[1..])
                .current_dir(&self.folder),
        )
        .map(drop)
        .map_err(|error| format!("{} did not start: {error}", self.run[0]))
    }
}

#[cfg(windows)]
fn in_a_window(program: &Path) -> Result<Command, String> {
    Ok(Command::new(program))
}

#[cfg(windows)]
fn start(command: &mut Command) -> io::Result<Child> {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::CREATE_NEW_CONSOLE;

    command.creation_flags(CREATE_NEW_CONSOLE).spawn()
}

#[cfg(target_os = "linux")]
fn in_a_window(program: &Path) -> Result<Command, String> {
    let (terminal, before) = [
        ("xdg-terminal-exec", None),
        ("x-terminal-emulator", Some("-e")),
    ]
    .into_iter()
    .find_map(|(name, before)| Some((on_path(name)?, before)))
    .ok_or("There is no terminal on this PC")?;
    let mut command = Command::new(terminal);
    command.args(before).arg(program);
    Ok(command)
}

#[cfg(target_os = "linux")]
fn start(command: &mut Command) -> io::Result<Child> {
    use std::os::unix::process::CommandExt;

    command.process_group(0).spawn()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::env;

    #[test]
    fn a_job_needs_a_folder_and_a_program_that_are_there() {
        let read = |act: Value| Job::read(act.as_object().unwrap());
        let here = env::current_dir().unwrap();
        let why = |act: Value| read(act).unwrap_err();
        assert!(why(json!({"run": ["cargo"]})).contains("missing field `folder`"));
        assert!(why(json!({"folder": here, "run": "cargo"})).contains("terminal.run is not right"));
        assert!(why(json!({"folder": here, "run": []})).contains("run is empty"));
        assert!(why(json!({"folder": "src", "run": ["cargo"]})).contains("no folder src"));
        assert!(why(json!({"folder": here.join("none"), "run": ["cargo"]})).contains("no folder"));

        let program = |name: &str| {
            read(json!({"folder": here, "run": [name]}))
                .unwrap()
                .program()
        };
        assert!(program("cargo").unwrap().is_absolute());
        assert_eq!(program("src/lib.rs"), Ok(here.join("src/lib.rs")));
        assert_eq!(
            program("src/none"),
            Err("There is no program src/none".to_owned())
        );
        assert!(program("no-such-program").is_err());
    }
}
