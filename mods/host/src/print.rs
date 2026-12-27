use crate::manifest::Manifest;
use ring::digest::{Context, SHA256};
use serde_json::json;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub struct Sum(Context);

impl Default for Sum {
    fn default() -> Self {
        Self(Context::new(&SHA256))
    }
}

impl Write for Sum {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Sum {
    pub fn done(self) -> String {
        self.0
            .finish()
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    pub fn of(mut from: impl Read) -> io::Result<String> {
        let mut sum = Self::default();
        io::copy(&mut from, &mut sum)?;
        Ok(sum.done())
    }
}

pub type Seen = HashMap<PathBuf, (u64, SystemTime, String)>;

fn gather(folder: &Path, seen: &Seen, now: &mut Seen) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let (kind, path) = (entry.file_type()?, entry.path());
        if kind.is_dir() && entry.file_name() == ".git" {
            continue;
        }
        if kind.is_dir() {
            gather(&path, seen, now)?;
            continue;
        }
        let about = match fs::metadata(&path) {
            Ok(about) if about.is_file() => about,
            _ => entry.metadata()?,
        };
        let (size, changed) = (about.len(), about.modified()?);
        let sum = match seen.get(&path) {
            Some((was, at, sum)) if (*was, *at) == (size, changed) => sum.clone(),
            _ if about.is_file() => Sum::of(File::open(&path)?)?,
            _ => Sum::of(fs::read_link(&path)?.to_string_lossy().as_bytes())?,
        };
        now.insert(path, (size, changed, sum));
    }
    Ok(())
}

pub fn of_folder(folder: &Path, seen: &mut Seen) -> io::Result<String> {
    let mut now = Seen::new();
    gather(folder, seen, &mut now)?;
    let mut files = now
        .iter()
        .map(|(path, (_, _, sum))| {
            let name = path.strip_prefix(folder).unwrap_or(path).to_string_lossy();
            (name.replace('\\', "/"), sum.as_str())
        })
        .collect::<Vec<_>>();
    files.sort_unstable();
    let print = Sum::of(json!(files).to_string().as_bytes())?;
    *seen = now;
    Ok(print)
}

pub fn of_got(source: &str, one: &Manifest, app: &str) -> io::Result<String> {
    Sum::of(
        json!([
            source,
            one.run,
            one.arguments,
            one.with,
            one.address,
            one.reads,
            one.does,
            one.secrets().collect::<Vec<_>>(),
            one.more,
            one.extras.get(app),
        ])
        .to_string()
        .as_bytes(),
    )
}
