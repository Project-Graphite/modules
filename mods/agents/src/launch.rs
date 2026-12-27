use crate::words::{capitalised, list, wide};
use serde_json::Value;
use std::collections::BTreeMap;
use std::env::{home_dir, split_paths, var_os, vars_os};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::null;
use windows_sys::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_CONSOLE, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
    PROCESS_INFORMATION, STARTUPINFOW,
};

pub struct Programs {
    ways: Value,
    found: BTreeMap<String, PathBuf>,
}

impl Programs {
    pub fn look() -> Self {
        let ways = serde_json::from_str::<Value>(include_str!("agents.json")).unwrap();
        let home = home_dir().unwrap_or_default();
        let path = var_os("PATH").unwrap_or_default();
        let found = ways
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(key, way)| {
                let file = way["file"].as_str()?;
                let own = |places| {
                    list(way, places)
                        .filter_map(Value::as_str)
                        .flat_map(|place| matching(&home, place))
                };
                let place = own("first")
                    .chain(split_paths(&path))
                    .chain(own("last"))
                    .map(|place| place.join(file))
                    .find(|program| program.is_file())?;
                Some((key.clone(), place))
            })
            .collect();
        Self { ways, found }
    }

    pub fn found(&self) -> impl Iterator<Item = &str> {
        self.found.keys().map(String::as_str)
    }

    pub fn has(&self, key: &str) -> bool {
        self.found.contains_key(key)
    }

    pub fn name(&self, key: &str) -> String {
        self.ways[key]["name"]
            .as_str()
            .map_or_else(|| capitalised(key), str::to_owned)
    }

    pub fn are_reached(&self, key: &str) -> bool {
        self.ways[key]["reached_by_beacon"] == true
    }

    pub fn start(&self, key: &str, folder: &str, text: &str) -> io::Result<()> {
        self.run(key, folder, None, &self.arguments(key, "start", "", text))
    }

    pub fn resume(
        &self,
        key: &str,
        folder: &str,
        session: &str,
        record: Option<&str>,
        text: &str,
    ) -> io::Result<()> {
        let account = record.and_then(|record| self.account(key, Path::new(record)));
        self.run(
            key,
            folder,
            account,
            &self.arguments(key, "resume", session, text),
        )
    }

    fn arguments(&self, key: &str, way: &str, session: &str, text: &str) -> String {
        list(&self.ways[key], way)
            .filter_map(Value::as_str)
            .map(|part| match part {
                "{session}" => quoted(session),
                "{text}" => quoted(text),
                part => part.to_owned(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn account(&self, key: &str, record: &Path) -> Option<PathBuf> {
        let way = &self.ways[key];
        let own = home_dir()?.join(way["home"].as_str()?);
        let account = record
            .ancestors()
            .skip(1)
            .find(|folder| {
                folder.file_name().is_some_and(|name| {
                    name.eq_ignore_ascii_case(way["records"].as_str().unwrap_or_default())
                })
            })?
            .parent()?;
        (!account.as_os_str().eq_ignore_ascii_case(own.as_os_str())).then(|| account.to_owned())
    }

    fn run(
        &self,
        key: &str,
        folder: &str,
        account: Option<PathBuf>,
        arguments: &str,
    ) -> io::Result<()> {
        let program = self.found.get(key).ok_or(io::ErrorKind::NotFound)?;
        let mut variables = vars_os().collect::<BTreeMap<_, _>>();
        if let (Some(account), Some(name)) = (account, self.ways[key]["account"].as_str()) {
            variables.insert(name.into(), account.into());
        }
        open_window(program, arguments, folder, &variables)
    }
}

fn matching(home: &Path, place: &str) -> Vec<PathBuf> {
    let mut places = vec![home.to_owned()];
    for part in place.split('\\') {
        places = match part.split_once('*') {
            None => places.iter().map(|place| place.join(part)).collect(),
            Some((begin, end)) => {
                let mut inside = places
                    .iter()
                    .filter_map(|place| fs::read_dir(place).ok())
                    .flat_map(|inside| inside.flatten())
                    .filter(|entry| {
                        let name = entry.file_name();
                        let name = name.to_string_lossy();
                        name.starts_with(begin) && name.ends_with(end)
                    })
                    .collect::<Vec<_>>();
                inside.sort_by_key(|entry| {
                    std::cmp::Reverse(entry.metadata().and_then(|about| about.modified()).ok())
                });
                inside.iter().map(|entry| entry.path()).collect()
            }
        };
    }
    places
}

fn quoted(argument: &str) -> String {
    let mut quoted = String::from("\"");
    let mut slashes = 0;
    for letter in argument.chars() {
        if letter == '\\' {
            slashes += 1;
        } else {
            if letter == '"' {
                quoted.push_str(&"\\".repeat(slashes + 1));
            }
            slashes = 0;
        }
        quoted.push(letter);
    }
    quoted + &"\\".repeat(slashes) + "\""
}

fn open_window(
    program: &Path,
    arguments: &str,
    folder: &str,
    variables: &BTreeMap<OsString, OsString>,
) -> io::Result<()> {
    let ended = |text: &OsStr| text.encode_wide().chain([0]).collect::<Vec<_>>();
    let mut block = Vec::new();
    for (name, value) in variables {
        let mut variable = name.clone();
        variable.push("=");
        variable.push(value);
        block.extend(ended(&variable));
    }
    block.push(0);
    let mut line = wide(&format!("\"{}\" {arguments}", program.display()));
    let how = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut started = PROCESS_INFORMATION::default();
    let begun = unsafe {
        CreateProcessW(
            ended(program.as_os_str()).as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_NEW_CONSOLE | CREATE_UNICODE_ENVIRONMENT | CREATE_BREAKAWAY_FROM_JOB,
            block.as_ptr().cast(),
            wide(folder).as_ptr(),
            &how,
            &mut started,
        )
    };
    if begun == 0 {
        return Err(io::Error::last_os_error());
    }
    unsafe {
        drop(OwnedHandle::from_raw_handle(started.hThread));
        drop(OwnedHandle::from_raw_handle(started.hProcess));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_stays_one_argument() {
        assert_eq!(quoted("--say \"hi\" \\"), r#""--say \"hi\" \\""#);
        assert_eq!(quoted(r#"a\"b"#), r#""a\\\"b""#);
        assert_eq!(quoted("two words"), "\"two words\"");
    }

    #[test]
    fn agents_have_the_names_people_know() {
        let programs = Programs::look();
        let names =
            ["claude", "codex", "copilot", "antigravity", "new-one"].map(|key| programs.name(key));
        assert_eq!(
            names,
            [
                "Claude Code",
                "Codex",
                "GitHub Copilot",
                "Antigravity",
                "New one"
            ]
        );
    }

    #[test]
    fn every_agent_here_can_be_started_and_resumed() {
        let programs = Programs::look();
        let ways = programs.ways.as_object().unwrap().iter();
        for (key, _) in ways.filter(|(_, way)| way["file"].is_string()) {
            for way in ["start", "resume"] {
                let line = programs.arguments(key, way, "s1", "go on");
                assert!(line.ends_with("-- \"go on\""), "{key}: {line}");
            }
        }
        assert_eq!(
            programs.account("claude", Path::new(r"D:\work\projects\app\s1.jsonl")),
            Some(PathBuf::from(r"D:\work"))
        );
        let own = home_dir().unwrap().join(r".claude\projects\app\s1.jsonl");
        assert_eq!(programs.account("claude", &own), None);
    }
}
