use crate::api::Fields;
use crate::limits::Limits;
use crate::manifest::{Manifest, numbers, plain};
use crate::print::Sum;
use crate::zip;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::path::{Path, absolute};

pub fn pack(folder: &Path, into: &Path, address: &str) -> Result<Fields, String> {
    let limits = Limits::default();
    let folder =
        absolute(folder).map_err(|error| format!("Couldn't read {}: {error}", folder.display()))?;
    let id = folder
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    if !plain(&id) {
        return Err(format!(
            "Rename {id} using only lowercase letters, digits and hyphens"
        ));
    }
    let one = Manifest::read(&folder)?;
    if numbers(&one.version).is_none() {
        return Err(
            "mod.json: version: must be a version number like 1.2.3 for a catalogue".to_owned(),
        );
    }
    fs::create_dir_all(into)
        .map_err(|error| format!("{} cannot be used: {error}", into.display()))?;
    let into =
        absolute(into).map_err(|error| format!("{} cannot be used: {error}", into.display()))?;
    if into.starts_with(&folder) {
        return Err("Choose a folder outside the mod for --into".to_owned());
    }
    let place = into.join(format!("{id}.zip"));
    zip::pack(&folder, &one.run, &place, limits.files, limits.bytes)?;
    let unread = |error: std::io::Error| format!("The zip cannot be read again: {error}");
    let file = File::open(&place).map_err(unread)?;
    let size = file.metadata().map_err(unread)?.len();
    let has_page = |widget: &Value| widget["page"] == Value::Bool(true);
    let shows = [
        ("keys", !one.keys.is_empty()),
        ("widgets", !one.widgets.is_empty()),
        (
            "pages",
            one.raw_widgets
                .as_array()
                .is_some_and(|all| all.iter().any(has_page)),
        ),
    ];
    let entry = json!({
        "id": id,
        "name": one.name,
        "about": one.about,
        "icon": one.icon,
        "version": one.version,
        "author": one.author,
        "homepage": one.homepage,
        "platforms": one.platforms,
        "address": address,
        "sha256": Sum::of(file).map_err(unread)?,
        "size": size,
        "asks": {
            "runs": one.is_program(),
            "reads": one.reads,
            "does": one.does,
            "secrets": one.secrets().collect::<Vec<_>>(),
        },
        "needs": one.needs,
        "shows": shows.iter().filter(|(_, is)| *is).map(|(name, _)| name).collect::<Vec<_>>(),
    });
    match entry {
        Value::Object(entry) => Ok(entry),
        _ => unreachable!("it is written as an object right above"),
    }
}
