use crate::api::Fields;
use crate::limits::Limits;
use crate::manifest::{FILE, Manifest, covers, numbers, plain};
use crate::shelf::Entry;
use crate::store::{self, Store};
use crate::web::{Wanted, Web};
use crate::zip;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

fn list(asks: &Fields, name: &str) -> Vec<String> {
    asks.get(name)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|one| one.as_str().map(str::to_owned))
        .collect()
}

fn fits(manifest: &Manifest, entry: &Entry) -> Result<(), String> {
    let name = &entry.name;
    if numbers(&manifest.version).is_none() {
        return Err(format!(
            "{name} was not added: its version is not written like 1.2.3"
        ));
    }
    if numbers(&entry.version).is_some() && manifest.version != entry.version {
        return Err(format!(
            "{name} was not added: the file has version {} and not {}",
            manifest.version, entry.version
        ));
    }
    let Some(asks) = &entry.asks else {
        return Ok(());
    };
    let more = |rights: &[String], field: &str| {
        let allowed = list(asks, field);
        rights
            .iter()
            .find(|right| !covers(&allowed, right))
            .cloned()
    };
    let extra = if manifest.is_program() && asks.get("runs") != Some(&Value::Bool(true)) {
        Some("to run a program".to_owned())
    } else {
        let secrets = manifest.secrets().map(str::to_owned).collect::<Vec<_>>();
        more(&manifest.reads, "reads")
            .or_else(|| more(&manifest.does, "does"))
            .or_else(|| {
                let allowed = list(asks, "secrets");
                secrets.into_iter().find(|secret| !allowed.contains(secret))
            })
    };
    match extra {
        None => Ok(()),
        Some(extra) => Err(format!(
            "{name} was not added: it asks for more than the catalogue says ({extra})"
        )),
    }
}

fn put_in_place(
    store: &Store,
    limits: &Limits,
    entry: &Entry,
    source: &str,
    version: &str,
    fresh: &Path,
) -> Result<(), String> {
    let unsaved = |error: std::io::Error| format!("{} was not saved: {error}", entry.name);
    let folder = store.got(&entry.id);
    fs::create_dir_all(&folder).map_err(unsaved)?;
    let name = (1..)
        .map(|number| match number {
            1 => version.to_owned(),
            _ => format!("{version}-{number}"),
        })
        .find(|name| !folder.join(name).exists())
        .unwrap_or_default();
    let place = folder.join(&name);
    let version_lock = store::open(&store::beside(&place)).map_err(unsaved)?;
    version_lock.lock_shared().map_err(unsaved)?;
    store::insist(limits, || fs::rename(fresh, &place)).map_err(unsaved)?;
    let pointer = json!({
        "version": version,
        "folder": name,
        "source": source,
        "sha256": entry.sha256.to_ascii_lowercase(),
    });
    store::write(&store.pointer(&entry.id), pointer.to_string().as_bytes()).map_err(unsaved)
}

pub fn get(
    web: &Web,
    store: &Store,
    limits: &Limits,
    entry: &Entry,
    source: &str,
    replace: bool,
    told: impl Fn(u64) -> bool,
) -> Result<(), String> {
    let part = store
        .part()
        .map_err(|error| format!("{} was not saved: {error}", entry.name))?;
    let (zip, fresh) = (part.folder.join("zip"), part.folder.join("new"));
    let wanted = Wanted {
        name: entry.name.clone(),
        address: entry.address.clone(),
        sha256: entry.sha256.clone(),
        size: entry.size,
    };
    web.download(&wanted, &zip, &told)?;
    zip::unpack(&zip, &fresh, limits.files, limits.bytes)
        .map_err(|why| format!("{} was not added: {why}", entry.name))?;
    let manifest =
        Manifest::read(&fresh).map_err(|why| format!("{} was not added: {why}", entry.name))?;
    fits(&manifest, entry)?;
    let _lock = store
        .lock()
        .map_err(|error| format!("{} was not saved: {error}", entry.name))?;
    if store.root.join(&entry.id).join(FILE).is_file() {
        return Err(own(&entry.id));
    }
    let there = store::read(&store.pointer(&entry.id)).unwrap_or_default();
    let from = store::text(&there, "source");
    if !replace && !["", source].contains(&from) {
        return Err(taken(from));
    }
    if !told(entry.size) {
        return Err(format!("{} was cancelled", entry.name));
    }
    put_in_place(store, limits, entry, source, &manifest.version, &fresh)
}

pub fn own(id: &str) -> String {
    format!("Your own mod {id} has this name. Remove its folder first")
}

pub fn taken(from: &str) -> String {
    format!("Another mod with this name is here, from {from}. Say that this one takes its place")
}

pub fn repository(link: &str) -> Option<(String, String)> {
    let rest = ["https://", "http://"]
        .iter()
        .find_map(|start| link.trim().strip_prefix(start))
        .unwrap_or(link.trim());
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let mut parts = rest.strip_prefix("github.com/").unwrap_or(rest).split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    let name = name.strip_suffix(".git").unwrap_or(name);
    let is_name = |text: &str| {
        !text.is_empty()
            && !text.starts_with('.')
            && text
                .chars()
                .all(|one| one.is_ascii_alphanumeric() || "-_.".contains(one))
    };
    (is_name(owner) && is_name(name)).then(|| (owner.to_lowercase(), name.to_lowercase()))
}

pub fn newest(web: &Web, github: &str, (owner, name): &(String, String)) -> Result<Entry, String> {
    let page = web
        .page(&format!("{github}/repos/{owner}/{name}/releases/latest"))
        .map_err(|why| match why.as_str() {
            crate::web::NOTHING => format!("{owner}/{name} is not on GitHub, or has no release"),
            _ => why,
        })?;
    let release = serde_json::from_slice::<Value>(&page)
        .map_err(|_| "GitHub answered something that cannot be read".to_owned())?;
    let zips = release["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|asset| Some((asset["name"].as_str()?.strip_suffix(".zip")?, asset)))
        .filter(|(id, _)| plain(id))
        .collect::<Vec<_>>();
    let (id, asset) = match zips[..] {
        [] => {
            return Err(format!(
                "The newest release of {owner}/{name} has no zip of a mod"
            ));
        }
        [only] => only,
        _ => *zips
            .iter()
            .find(|(id, _)| id == name)
            .ok_or_else(|| format!("The newest release of {owner}/{name} has more than one mod"))?,
    };
    let sha256 = asset["digest"]
        .as_str()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .ok_or("GitHub does not say what the file has to be, so it is not used")?;
    let tag = release["tag_name"].as_str().unwrap_or_default();
    Entry::read(json!({
        "id": id,
        "name": id,
        "about": release["name"],
        "version": tag.trim_start_matches('v'),
        "author": owner,
        "homepage": format!("https://github.com/{owner}/{name}"),
        "address": asset["browser_download_url"],
        "sha256": sha256,
        "size": asset["size"],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_is_found_in_what_a_person_pastes() {
        let found = Some(("ann".to_owned(), "desk-lamp".to_owned()));
        for link in [
            "Ann/Desk-Lamp",
            " https://github.com/ann/desk-lamp ",
            "https://github.com/ann/desk-lamp.git",
            "github.com/ann/desk-lamp/releases/tag/v1",
            "http://www.github.com/ann/desk-lamp/",
        ] {
            assert_eq!(repository(link), found, "{link}");
        }
        for link in [
            "",
            "ann",
            "ann/",
            "https://github.com/ann",
            "ann/a b",
            "../..",
            "ann/%2e",
        ] {
            assert_eq!(repository(link), None, "{link}");
        }
    }
}
