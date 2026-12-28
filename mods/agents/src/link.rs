use crate::numbers::{ANSWERING, RECONNECTING, VERSION};
use crate::pipe::{Pipe, Signal, first};
use crate::words::wide;
use serde_json::{Value, json};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Away {
    Missing,
    Closed,
    Newer,
}

#[derive(Debug, PartialEq)]
pub enum Refusal {
    Later(String),
    No(String),
}

impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Self::No(why)
    }
}

impl From<&str> for Refusal {
    fn from(why: &str) -> Self {
        Self::No(why.to_owned())
    }
}

impl From<Refusal> for String {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Later(why) | Refusal::No(why) => why,
        }
    }
}

pub enum Heard {
    Here(Value),
    Away(Away),
}

pub struct Link {
    pub name: &'static str,
    home: &'static str,
    hello: &'static str,
    is_there: fn(&Path) -> bool,
}

pub static BEACON: Link = Link {
    name: "Beacon",
    home: "BEACON_HOME",
    hello: "BCC1",
    is_there: |home| {
        let bin = home.join("bin");
        fs::read_dir(&bin).is_ok_and(|inside| {
            inside
                .flatten()
                .map(|entry| entry.path())
                .chain([bin])
                .any(|folder| folder.join("beacon-hook.exe").is_file())
        })
    },
};

pub static LATTICE: Link = Link {
    name: "Lattice",
    home: "LATTICE_DATA",
    hello: "LAT1",
    is_there: |home| home.is_dir(),
};

impl Link {
    fn home(&self) -> PathBuf {
        std::env::var_os(self.home)
            .filter(|home| !home.is_empty())
            .map_or_else(
                || Path::new(&std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(self.name),
                PathBuf::from,
            )
    }

    fn endpoint(&self) -> Option<String> {
        fs::read_to_string(self.home().join("endpoint")).ok()
    }

    fn connect(&self, endpoint: &str, stop: Option<Arc<Signal>>) -> io::Result<Pipe> {
        let mut lines = endpoint.lines().map(str::trim);
        let (Some(name), Some(token)) = (lines.next(), lines.next()) else {
            return Err(io::ErrorKind::NotFound.into());
        };
        if !name.starts_with(r"\\.\pipe\") || token.len() != 64 {
            return Err(io::ErrorKind::NotFound.into());
        }
        let pipe = Pipe::open(name, stop)?;
        if lines
            .next()
            .and_then(|version| version.parse::<u32>().ok())
            .is_some_and(|version| version > VERSION)
        {
            return Err(io::ErrorKind::Unsupported.into());
        }
        pipe.write(
            format!("{}{token}", self.hello).as_bytes(),
            Some(Instant::now() + ANSWERING),
        )?;
        Ok(pipe)
    }

    fn why(&self, error: &io::Error) -> Away {
        if error.kind() == io::ErrorKind::Unsupported {
            Away::Newer
        } else if (self.is_there)(&self.home()) {
            Away::Closed
        } else {
            Away::Missing
        }
    }

    pub fn words(&self, away: Away) -> String {
        match away {
            Away::Missing => format!("{} isn't installed on your PC.", self.name),
            Away::Closed => format!("{} isn't running on your PC.", self.name),
            Away::Newer => format!(
                "Update Agents to support the newer {} on your PC.",
                self.name
            ),
        }
    }

    pub fn ask(&self, request: &Value, patience: Duration) -> Result<Value, Refusal> {
        let end = Some(Instant::now() + patience);
        let endpoint = self.endpoint().unwrap_or_default();
        let mut pipe = self
            .connect(&endpoint, None)
            .map_err(|error| match self.why(&error) {
                Away::Closed => Refusal::Later(self.words(Away::Closed)),
                away => Refusal::No(self.words(away)),
            })?;
        let reply = pipe
            .write(format!("{request}\n").as_bytes(), end)
            .and_then(|()| pipe.line(end))
            .and_then(|line| Ok(serde_json::from_slice::<Value>(&line)?))
            .map_err(|_| {
                format!(
                    "{} did not respond. Check the request status before retrying.",
                    self.name
                )
            })?;
        if reply["ok"] == true {
            Ok(reply)
        } else {
            Err(reply["error"]
                .as_str()
                .unwrap_or("The request failed.")
                .into())
        }
    }

    fn listen(&self, endpoint: &str, stop: &Arc<Signal>, heard: &impl Fn(Heard)) -> io::Result<()> {
        let mut pipe = self.connect(endpoint, Some(stop.clone()))?;
        let ended = pipe
            .write(
                format!("{}\n", json!({"op": "subscribe"})).as_bytes(),
                Some(Instant::now() + ANSWERING),
            )
            .and_then(|()| {
                let mut end = Some(Instant::now() + ANSWERING);
                loop {
                    let mut reply = serde_json::from_slice::<Value>(&pipe.line(end)?)?;
                    end = None;
                    if reply["ok"] != true {
                        return Err::<(), _>(io::ErrorKind::ConnectionRefused.into());
                    }
                    heard(Heard::Here(reply["snapshot"].take()));
                }
            });
        if let Err(error) = ended
            && !stop.is_set()
        {
            eprintln!("{} ended the connection: {error}", self.name);
        }
        Ok(())
    }

    pub fn follow(&self, stop: &Arc<Signal>, heard: impl Fn(Heard)) {
        while !stop.is_set() {
            let home = self.home();
            let watch = Watch::over(&home);
            let endpoint = self.endpoint();
            let listened = self.listen(endpoint.as_deref().unwrap_or_default(), stop, &heard);
            if stop.is_set() {
                return;
            }
            heard(Heard::Away(match &listened {
                Ok(()) => Away::Closed,
                Err(error) => self.why(error),
            }));
            while watch.changed(stop, listened.is_ok().then_some(RECONNECTING))
                && self.endpoint() == endpoint
                && nearest(&home) == watch.folder
            {}
        }
    }
}

fn nearest(folder: &Path) -> &Path {
    folder
        .ancestors()
        .find(|folder| folder.is_dir())
        .unwrap_or(folder)
}

struct Watch<'a> {
    folder: &'a Path,
    handle: HANDLE,
}

impl<'a> Watch<'a> {
    fn over(home: &'a Path) -> Self {
        let folder = nearest(home);
        let changes = if folder == home {
            FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE
        } else {
            FILE_NOTIFY_CHANGE_DIR_NAME
        };
        let handle = unsafe {
            FindFirstChangeNotificationW(wide(&folder.to_string_lossy()).as_ptr(), 0, changes)
        };
        Self { folder, handle }
    }

    fn changed(&self, stop: &Signal, pause: Option<Duration>) -> bool {
        if self.handle == INVALID_HANDLE_VALUE {
            let _ = first(&[stop.handle()], Some(RECONNECTING));
            return false;
        }
        let came = first(&[stop.handle(), self.handle], pause);
        unsafe { FindNextChangeNotification(self.handle) };
        matches!(came, Ok(Some(1)))
    }
}

impl Drop for Watch<'_> {
    fn drop(&mut self) {
        if self.handle != INVALID_HANDLE_VALUE {
            unsafe { FindCloseChangeNotification(self.handle) };
        }
    }
}
