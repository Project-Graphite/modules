use crate::api::Fields;
use crate::limits::{Limits, time};
use crate::manifest::plain;
use serde_json::Value;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use std::{env, process, thread};

pub const GOT: &str = ".got";
const DATA: &str = ".data";
const SETTINGS: &str = ".settings";
const APPS: &str = ".apps";
const CATALOGUES: &str = ".catalogues";
const PARTS: &str = ".parts";
const LOCK: &str = "lock";

static NEXT: AtomicU64 = AtomicU64::new(0);

fn own() -> String {
    format!("{}-{}", process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

pub fn root() -> Result<PathBuf, String> {
    if let Some(moved) = env::var_os("GRAPHITE_MODS").filter(|place| !place.is_empty()) {
        return Ok(moved.into());
    }
    let (variable, folder) = if cfg!(windows) {
        (env::var_os("LOCALAPPDATA").map(PathBuf::from), "Graphite")
    } else {
        let home = || env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"));
        (
            env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .or_else(home),
            "graphite",
        )
    };
    variable
        .map(|place| place.join(folder).join("mods"))
        .ok_or_else(|| {
            "The folder for app data is not known. Set GRAPHITE_MODS to a folder".to_owned()
        })
}

pub fn insist<T>(limits: &Limits, does: impl Fn() -> io::Result<T>) -> io::Result<T> {
    let until = Instant::now() + time(limits.busy);
    loop {
        match does() {
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::PermissionDenied | io::ErrorKind::ResourceBusy
                ) && Instant::now() < until =>
            {
                thread::sleep(time(limits.settle));
            }
            done => return done,
        }
    }
}

pub fn read(file: &Path) -> io::Result<Fields> {
    match fs::read(file) {
        Ok(text) => serde_json::from_slice(&text)
            .map_err(|error| io::Error::other(format!("{} is damaged: {error}", file.display()))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Fields::new()),
        Err(error) => Err(error),
    }
}

pub fn write(file: &Path, text: &[u8]) -> io::Result<()> {
    let fresh = file.with_added_extension(format!("{}.new", own()));
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut written = File::create_new(&fresh)?;
    written.write_all(text)?;
    written.sync_all()?;
    drop(written);
    fs::rename(fresh, file)
}

pub fn beside(folder: &Path) -> PathBuf {
    folder.with_added_extension(LOCK)
}

pub fn holds(folder: &Path) -> io::Result<File> {
    let lock = open(&beside(folder))?;
    lock.lock_shared()?;
    if folder.is_dir() {
        Ok(lock)
    } else {
        Err(io::ErrorKind::NotFound.into())
    }
}

pub fn open(file: &Path) -> io::Result<File> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(file)
}

pub fn sweep(folder: &Path, stays: Option<&Path>) -> io::Result<bool> {
    let mut is_tidy = true;
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if !path.is_dir() || Some(&*path) == stays {
            continue;
        }
        let lock = open(&beside(&path))?;
        if lock.try_lock().is_ok() {
            fs::remove_dir_all(&path)?;
            fs::remove_file(beside(&path))?;
        } else {
            is_tidy = false;
        }
    }
    if stays.is_none() && fs::read_dir(folder)?.next().is_none() {
        fs::remove_dir(folder)?;
    }
    Ok(is_tidy)
}

pub struct Part {
    pub folder: PathBuf,
    _lock: File,
}

impl Drop for Part {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
        let _ = fs::remove_file(beside(&self.folder));
    }
}

#[derive(Clone)]
pub struct Store {
    pub root: PathBuf,
}

impl Store {
    pub fn new(root: PathBuf) -> io::Result<Self> {
        for folder in [GOT, SETTINGS, APPS] {
            fs::create_dir_all(root.join(folder))?;
        }
        Ok(Self {
            root: std::path::absolute(root)?,
        })
    }

    pub fn lock(&self) -> io::Result<File> {
        let lock = open(&self.root.join(format!(".{LOCK}")))?;
        lock.lock()?;
        Ok(lock)
    }

    pub fn change<T>(
        &self,
        file: &Path,
        change: impl FnOnce(&mut Fields) -> T,
    ) -> io::Result<(T, Fields)> {
        let _lock = self.lock()?;
        let before = read(file)?;
        let mut fields = before.clone();
        let done = change(&mut fields);
        if fields != before {
            write(file, &serde_json::to_vec_pretty(&fields)?)?;
        }
        Ok((done, fields))
    }

    pub fn settings(&self, source: &str, id: &str) -> PathBuf {
        self.root
            .join(SETTINGS)
            .join(source)
            .join(format!("{id}.json"))
    }

    pub fn data(&self, source: &str, id: &str) -> PathBuf {
        self.root.join(DATA).join(source).join(id)
    }

    pub fn once(&self, source: &str, id: &str) -> PathBuf {
        self.root.join(DATA).join(source).join(format!("{id}.once"))
    }

    pub fn app(&self, app: &str) -> PathBuf {
        self.root.join(APPS).join(format!("{app}.json"))
    }

    pub fn sent(&self, app: &str) -> PathBuf {
        self.root.join(APPS).join(format!("{app}.sent"))
    }

    pub fn apps(&self) -> io::Result<Vec<(String, Fields)>> {
        let mut apps = Vec::new();
        for entry in fs::read_dir(self.root.join(APPS))? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if let Some(app) = name.strip_suffix(".json") {
                apps.push((app.to_owned(), read(&self.app(app))?));
            }
        }
        Ok(apps)
    }

    pub fn catalogue(&self, id: &str) -> PathBuf {
        self.root.join(CATALOGUES).join(format!("{id}.json"))
    }

    pub fn got(&self, id: &str) -> PathBuf {
        self.root.join(GOT).join(id)
    }

    pub fn pointer(&self, id: &str) -> PathBuf {
        self.got(id).join("got.json")
    }

    pub fn watched(&self) -> Vec<(PathBuf, bool)> {
        let own = [
            (self.root.clone(), false),
            (self.root.join(GOT), false),
            (self.root.join(SETTINGS), true),
            (self.root.join(APPS), false),
        ];
        let got = folders(&self.root.join(GOT)).into_iter();
        own.into_iter()
            .chain(got.map(|(_, folder)| (folder, false)))
            .collect()
    }

    pub fn part(&self) -> io::Result<Part> {
        let folder = self.root.join(PARTS).join(own());
        let lock = open(&beside(&folder))?;
        lock.lock()?;
        fs::create_dir_all(&folder)?;
        Ok(Part {
            folder,
            _lock: lock,
        })
    }

    pub fn tidy(&self) -> io::Result<()> {
        let parts = self.root.join(PARTS);
        if parts.is_dir() {
            sweep(&parts, None)?;
        }
        for (id, folder) in folders(&self.root.join(GOT)) {
            if plain(&id) {
                self.tidy_got(&id, &folder)?;
            }
        }
        Ok(())
    }

    pub fn tidy_got(&self, id: &str, folder: &Path) -> io::Result<bool> {
        let _lock = self.lock()?;
        let stays = read(&self.pointer(id))?
            .get("folder")
            .and_then(Value::as_str)
            .map(|name| folder.join(name));
        sweep(folder, stays.as_deref())
    }
}

pub fn folders(place: &Path) -> Vec<(String, PathBuf)> {
    fs::read_dir(place)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().into_owned(),
                entry.path(),
            )
        })
        .filter(|(name, path)| !name.starts_with('.') && path.is_dir())
        .collect()
}

pub fn text<'a>(fields: &'a Fields, name: &str) -> &'a str {
    fields.get(name).and_then(Value::as_str).unwrap_or_default()
}
