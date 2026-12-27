use crate::api::{App, Fields, Kind, json};
use crate::core::{Core, Message, Timer};
use crate::limits::Limits;
use crate::manifest::{Ask, FILE, Manifest, plain};
use crate::one::{After, One, PERSONAL, Run, Where};
use crate::print::{Seen, of_folder, of_got};
use crate::program;
use crate::secrets::{self, Secret};
use crate::sent::now;
use crate::store::{self, GOT, Store, folders, text};
use crate::talk::To;
use crate::watch::{Changes, Watch};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::thread;

pub struct Hashed {
    id: String,
    folder: PathBuf,
    manifest: Result<Manifest, String>,
    seen: Seen,
    print: Result<String, String>,
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn personal(folder: PathBuf, is_older: bool) -> Where {
    Where {
        folder,
        source: PERSONAL.to_owned(),
        kind: Kind::Personal,
        sha256: String::new(),
        is_older,
    }
}

fn places(store: &Store, app: &App, mut problem: impl FnMut(String)) -> BTreeMap<String, Where> {
    let mut places = BTreeMap::new();
    for (id, folder) in folders(&store.root.join(GOT)) {
        match store::read(&store.pointer(&id)) {
            Err(error) => problem(error.to_string()),
            Ok(pointer) if !text(&pointer, "folder").is_empty() && plain(&id) => {
                places.insert(
                    id,
                    Where {
                        folder: folder.join(text(&pointer, "folder")),
                        source: text(&pointer, "source").to_owned(),
                        kind: Kind::Got,
                        sha256: text(&pointer, "sha256").to_owned(),
                        is_older: false,
                    },
                );
            }
            Ok(_) => {}
        }
    }
    let older = app.older_folder.iter().flat_map(|older| folders(older));
    let own = folders(&store.root).into_iter();
    let all = older
        .map(|one| (one, true))
        .chain(own.map(|one| (one, false)));
    for ((id, folder), is_older) in all.filter(|((_, folder), _)| folder.join(FILE).is_file()) {
        if plain(&id) {
            places.insert(id, personal(folder, is_older));
        } else {
            problem(format!(
                "Skipped {id}. Use only lowercase letters, digits and hyphens for the folder name"
            ));
        }
    }
    if let Some(trial) = &app.trial {
        places.insert(name_of(trial), personal(trial.clone(), false));
    }
    places
}

impl Core {
    pub fn begin(&mut self) {
        let hearing = self.inbox.clone();
        match Watch::new(move || hearing.put(Message::Folder)) {
            Ok(watch) => self.watch = Some(watch),
            Err(error) => self.log(format!("Could not watch the mods folder: {error}")),
        }
        self.load_shelves();
        self.note_had();
        self.refresh(&Changes::default());
        self.is_dirty = true;
        let (store, telling) = (self.store.clone(), self.inbox.clone());
        thread::spawn(move || {
            if let Err(error) = store.tidy() {
                telling.put(Message::Problem(format!(
                    "Could not clean up old files: {error}"
                )));
            }
        });
    }

    fn follow(&mut self, places: &BTreeMap<String, Where>, changes: &Changes) {
        let mut wanted = self.store.watched().into_iter().collect::<BTreeSet<_>>();
        wanted.extend(self.app.older_folder.clone().map(|older| (older, false)));
        wanted.extend(
            places
                .values()
                .filter(|place| place.kind == Kind::Personal)
                .map(|place| (place.folder.clone(), true)),
        );
        let problems = self
            .watch
            .as_mut()
            .map(|watch| watch.follow(wanted, changes))
            .unwrap_or_default();
        for problem in problems {
            self.log(problem);
        }
    }

    pub fn refresh(&mut self, changes: &Changes) {
        if self.is_closing {
            return;
        }
        let mut problems = Vec::new();
        let places = places(&self.store, &self.app, |problem| problems.push(problem));
        for problem in problems {
            self.log(problem);
        }
        self.follow(&places, changes);
        for id in self.mods.keys().cloned().collect::<Vec<_>>() {
            if !places.contains_key(&id) {
                self.end(&id);
                if let Some(one) = self.mods.get_mut(&id) {
                    one.is_gone = true;
                }
            }
        }
        for (id, place) in places {
            let known = self
                .mods
                .get(&id)
                .filter(|one| one.place == place && !one.is_gone);
            if known.is_some() {
                if place.kind == Kind::Personal && changes.touch(&place.folder) {
                    self.hash(&id);
                }
                continue;
            }
            self.end(&id);
            let manifest = Manifest::read(&place.folder);
            let print = match (&manifest, place.kind) {
                (Ok(manifest), Kind::Got) => of_got(&place.source, manifest, &self.app.id).ok(),
                _ => None,
            };
            let is_personal = place.kind == Kind::Personal;
            let one = self
                .mods
                .entry(id.clone())
                .and_modify(|one| one.is_stale = true)
                .or_insert_with(|| One::new(place.clone(), &self.limits));
            if one.place.source != place.source {
                one.values.clear();
            }
            (one.place, one.is_gone, one.print, one.checked) = (place, false, print, None);
            one.learn(manifest);
            if is_personal {
                self.hash(&id);
            } else {
                self.tidy_when_still(&id);
            }
        }
        self.read_app();
        for id in self.mods.keys().cloned().collect::<Vec<_>>() {
            self.read_settings(&id);
            self.watch_shown(&id);
        }
        self.settle_all();
        self.held_again();
        self.had_step();
        self.plan_shelves();
    }

    fn held_again(&mut self) {
        let held = self
            .mods
            .iter()
            .filter_map(|(id, one)| match one.run {
                Run::Held(at) => Some((id.clone(), at)),
                _ => None,
            })
            .collect::<Vec<_>>();
        for (id, at) in held {
            self.cancel(Some(at));
            if let Some(one) = self.mods.get_mut(&id) {
                one.run = Run::Idle;
            }
            self.settle(&id);
        }
    }

    pub fn hash(&mut self, id: &str) {
        let Some(one) = self.mods.get_mut(id) else {
            return;
        };
        if std::mem::replace(&mut one.is_hashing, true) {
            one.hash_again = true;
            return;
        }
        let (id, folder) = (id.to_owned(), one.place.folder.clone());
        let mut seen = std::mem::take(&mut one.seen);
        let inbox = self.inbox.clone();
        thread::spawn(move || {
            let manifest = Manifest::read(&folder);
            let print = of_folder(&folder, &mut seen).map_err(|error| error.to_string());
            inbox.put(Message::Hashed(Box::new(Hashed {
                id,
                folder,
                manifest,
                seen,
                print,
            })));
        });
    }

    pub fn hashed(&mut self, hashed: Hashed) {
        let Some(one) = self.mods.get_mut(&hashed.id) else {
            return;
        };
        one.is_hashing = false;
        if std::mem::take(&mut one.hash_again) || one.place.folder != hashed.folder {
            if one.place.kind == Kind::Personal {
                self.hash(&hashed.id);
            }
            return;
        }
        one.seen = hashed.seen;
        let is_same = match (&one.manifest, &hashed.manifest) {
            (Ok(old), Ok(new)) => **old == *new,
            (Err(old), Err(new)) => old == new,
            _ => false,
        };
        let is_first = one.print.is_none();
        match hashed.print {
            Err(why) => {
                one.trouble = Some(format!("Could not read the mod's files: {why}"));
                (one.print, self.is_dirty) = (None, true);
                self.after(self.limits.pause_first, Timer::Hash(hashed.id));
                return;
            }
            Ok(print) if is_same && one.print.as_ref() == Some(&print) => return,
            Ok(print) => (one.print, one.trouble) = (Some(print), None),
        }
        if !is_same {
            one.learn(hashed.manifest);
        }
        if !is_first {
            self.end(&hashed.id);
        }
        self.read_settings(&hashed.id);
        self.settle_all();
        self.look_at(&hashed.id);
        self.had_step();
        self.finish_leaving();
    }

    pub fn key_of(&self, id: &str) -> String {
        let source = self
            .mods
            .get(id)
            .map_or("", |one| one.place.source.as_str());
        format!("{source}/{id}")
    }

    fn read_app(&mut self) {
        let fields = match store::read(&self.store.app(&self.app.id)) {
            Ok(fields) => fields,
            Err(error) => return self.log(error.to_string()),
        };
        self.take_app(&fields);
    }

    pub fn take_app(&mut self, fields: &Fields) {
        self.had = part(fields, "had");
        let mods = part(fields, "mods");
        for (id, one) in &mut self.mods {
            let kept = part(&mods, &format!("{}/{id}", one.place.source));
            let (on, agreed) = (is_on(&kept), text(&kept, "agreed").to_owned());
            if (one.on, &one.agreed) != (on, &agreed) {
                (one.on, one.agreed, self.is_dirty) = (on, agreed, true);
            }
        }
    }

    pub fn write_app(&mut self, change: impl FnOnce(&mut Fields)) -> Result<(), String> {
        let name = self.app.name.clone();
        let (_, fields) = self
            .store
            .change(&self.store.app(&self.app.id), |fields| {
                fields.insert("name".to_owned(), name.into());
                change(fields);
            })
            .map_err(|error| format!("Could not save changes: {error}"))?;
        self.take_app(&fields);
        Ok(())
    }

    pub fn write_turn(&mut self, id: &str, on: bool, agreed: Option<String>) -> Result<(), String> {
        let key = self.key_of(id);
        self.write_app(|fields| {
            let one = within(within(fields, "mods"), &key);
            one.insert("on".to_owned(), on.into());
            if let Some(agreed) = agreed {
                one.insert("agreed".to_owned(), agreed.into());
            }
        })
    }

    pub fn turn(&mut self, id: &str, on: bool, agreed: &str) -> Result<(), String> {
        let one = self.mods.get(id).ok_or_else(|| not_there(id))?;
        if !on {
            if one.on {
                self.write_turn(id, false, None)?;
                self.part_with(id, After::Nothing);
            }
            return Ok(());
        }
        one.manifest.as_ref().map_err(Clone::clone)?;
        let print = one.print.as_ref().ok_or_else(|| {
            format!(
                "Still reading files for {}. Try again shortly",
                one.name(id)
            )
        })?;
        if print != agreed {
            return Err(format!(
                "{} changed in the meantime. Look at what it asks again",
                one.name(id)
            ));
        }
        self.switch_on(id, agreed.to_owned())
    }

    pub fn switch_on(&mut self, id: &str, agreed: String) -> Result<(), String> {
        self.write_turn(id, true, Some(agreed))?;
        if let Some(one) = self.mods.get_mut(id) {
            (one.is_warned, one.check_after_start) = (false, true);
            one.pause = self.limits.pause_first;
        }
        self.settle_all();
        self.watch_shown(id);
        self.look_at(id);
        self.plan_shelves();
        Ok(())
    }

    pub fn read_settings(&mut self, id: &str) {
        let Some(one) = self.mods.get(id) else {
            return;
        };
        match store::read(&self.store.settings(&one.place.source, id)) {
            Ok(fields) => self.take_settings(id, fields),
            Err(error) => self.log(error.to_string()),
        }
    }

    fn take_settings(&mut self, id: &str, fields: Fields) {
        let Some(one) = self.mods.get_mut(id).filter(|one| one.values != fields) else {
            return;
        };
        (one.values, one.checked) = (fields, None);
        self.at_once(id);
        self.settle(id);
        self.read_secrets(id);
    }

    pub fn read_secrets(&mut self, id: &str) {
        let Some(one) = self.mods.get(id) else {
            return;
        };
        let Some(number) = one.live().map(|live| live.number) else {
            return;
        };
        let (names, marks) = (self.secrets_of(id, one), one.marks());
        if names.is_empty() {
            return self.secrets_read(id, number, &marks, Ok(BTreeMap::new()));
        }
        let (inbox, limits, id) = (self.inbox.clone(), self.limits.clone(), id.to_owned());
        thread::spawn(move || {
            let secrets = secrets::all(&limits, &names);
            inbox.put(Message::Secrets(id, number, marks, secrets));
        });
    }

    pub fn secrets_read(
        &mut self,
        id: &str,
        number: u64,
        marks: &Fields,
        secrets: Result<BTreeMap<String, String>, String>,
    ) {
        let Some(one) = self.mods.get_mut(id).filter(|one| {
            one.live().is_some_and(|live| live.number == number) && one.marks() == *marks
        }) else {
            return;
        };
        match secrets {
            Ok(secrets) => {
                one.secrets = secrets;
                self.hand_settings(id);
            }
            Err(why) => self.log_of(id, &why),
        }
    }

    fn hand_settings(&mut self, id: &str) {
        if let Some(one) = self.mods.get(id) {
            one.say(program::line(
                &json!({"t": "settings", "settings": one.settings()}),
            ));
            self.ask(id, "check", Fields::new(), To::Check(None));
        }
    }

    pub fn secrets_of(&self, id: &str, one: &One) -> Vec<Secret> {
        one.marks()
            .into_iter()
            .map(|(key, mark)| Secret {
                name: self.secret(&one.place.source, id, &key),
                key,
                mark,
            })
            .collect()
    }

    fn secret(&self, source: &str, id: &str, key: &str) -> String {
        secrets::name(self.is_moved.then_some(&*self.store.root), source, id, key)
    }

    pub fn change_settings(&mut self, id: &str, values: &Fields) -> Result<(), String> {
        let one = self.mods.get(id).ok_or_else(|| not_there(id))?;
        let manifest = one.manifest.clone()?;
        let mut wanted = Vec::new();
        for (key, value) in values {
            let setting = manifest
                .settings
                .iter()
                .find(|setting| setting.key == *key)
                .ok_or_else(|| format!("{} has no setting {key}", one.name(id)))?;
            match (setting.ask, value) {
                (_, Value::Null)
                | (Ask::Switch, Value::Bool(_))
                | (Ask::Secret | Ask::Text | Ask::Lines, Value::String(_)) => {}
                _ => return Err(format!("What came for {} is not right", setting.title)),
            }
            wanted.push((setting, value));
        }
        let keep = |fields: &mut Fields| {
            for (setting, value) in wanted {
                let mut value = value.clone();
                if setting.ask == Ask::Secret {
                    let name = self.secret(&one.place.source, id, &setting.key);
                    let before = fields.get(&setting.key).and_then(Value::as_u64);
                    let mark = Value::from(now().max(before.map_or(0, |before| before + 1)));
                    let (done, kept) = match value.as_str().unwrap_or_default() {
                        "" => (secrets::delete(&self.limits, &name), Value::Null),
                        secret => (secrets::write(&self.limits, &name, &mark, secret), mark),
                    };
                    done.map_err(|error| format!("Could not save {}: {error}", setting.title))?;
                    value = kept;
                }
                if value.is_null() {
                    fields.remove(&setting.key);
                } else {
                    fields.insert(setting.key.clone(), value);
                }
            }
            Ok(())
        };
        let file = self.store.settings(&one.place.source, id);
        let (done, fields) = self
            .store
            .change(&file, keep)
            .map_err(|error| format!("Could not save settings: {error}"))?;
        if let Some(one) = self.mods.get_mut(id) {
            one.check_after_start = true;
        }
        self.take_settings(id, fields);
        done
    }

    fn part_with(&mut self, id: &str, after: After) {
        let Some(one) = self.mods.get_mut(id) else {
            return;
        };
        self.is_dirty = true;
        if one.leaving.is_some() {
            one.leaving = Some(after);
            return;
        }
        one.is_warned &= !matches!(after, After::Nothing);
        let can_run = one
            .manifest
            .as_ref()
            .is_ok_and(|manifest| manifest.is_program())
            && one.is_agreed()
            && !matches!(one.run, Run::Missing | Run::Held(_) | Run::Ending(..));
        let can_run = can_run
            && self
                .mods
                .get(id)
                .is_some_and(|one| self.reason_against(one).is_none());
        if !can_run {
            return self.let_go(id, after);
        }
        if let Some(one) = self.mods.get_mut(id) {
            one.leaving = Some(after);
        }
        self.at_once(id);
        self.settle(id);
        self.ask(id, "off", Fields::new(), To::Off);
    }

    pub fn parted(&mut self, id: &str, trouble: Option<String>) {
        let Some(one) = self.mods.get_mut(id) else {
            return;
        };
        let Some(after) = one.leaving.take() else {
            return;
        };
        let Some(why) = trouble else {
            return self.let_go(id, after);
        };
        let is_first = !std::mem::replace(&mut one.is_warned, true);
        let after = match after {
            After::Remove { reply, .. } if is_first => {
                let why = format!("{why}. Remove it again to remove it anyway");
                self.answer(reply, Err(why));
                return self.settle(id);
            }
            after => after,
        };
        self.said(id, why, true);
        self.let_go(id, after);
    }

    fn let_go(&mut self, id: &str, after: After) {
        if !matches!(after, After::Nothing)
            && let Err(why) = self.write_turn(id, false, None)
        {
            if let After::Remove { reply, .. } = after {
                self.answer(reply, Err(why));
            }
            return self.settle(id);
        }
        if let Some(one) = self.mods.get_mut(id) {
            (one.then, one.trouble) = (Some(after), None);
        }
        self.end(id);
        if self.mods.get(id).is_some_and(One::is_still) {
            self.after_the_end(id);
        }
        self.settle_all();
        self.plan_shelves();
    }

    pub fn remove(&mut self, id: &str, reply: Option<Value>, data: bool) {
        match self.mods.get(id) {
            None => self.answer(reply, Err(not_there(id))),
            Some(one) if one.on => self.part_with(id, After::Remove { reply, data }),
            Some(_) => self.let_go(id, After::Remove { reply, data }),
        }
    }

    pub fn finish_removing(&mut self, id: &str, reply: Option<Value>, data: bool) {
        let Some(one) = self.mods.get(id) else {
            return;
        };
        let (source, place, is_got) = (
            one.place.source.clone(),
            one.place.folder.clone(),
            Self::is_got(one),
        );
        let names = one
            .manifest
            .iter()
            .flat_map(|manifest| manifest.secrets())
            .map(|key| self.secret(&source, id, key))
            .collect::<Vec<_>>();
        let (store, limits, inbox) = (self.store.clone(), self.limits.clone(), self.inbox.clone());
        let (id, app) = (id.to_owned(), self.app.id.clone());
        thread::spawn(move || {
            let done = away(&store, &limits, &app, (&source, &id), is_got, data, &names)
                .map(|on_in| match is_got {
                    false => json!({"gone": false, "folder": place}),
                    true => json!({"gone": on_in.is_empty(), "on_in": on_in}),
                })
                .map_err(|error| {
                    format!("The mod is off. Some files could not be removed: {error}")
                });
            inbox.put(Message::Removed(id, reply, done));
        });
    }

    pub fn removed(&mut self, id: &str, reply: Option<Value>, done: Result<Value, String>) {
        self.refresh(&Changes::default());
        self.read_settings(id);
        self.answer(reply, done.map(|value| json(&value)));
    }

    pub fn leave(&mut self, reply: Option<Value>) {
        self.leaving = Some(reply);
        self.finish_leaving();
    }

    pub fn finish_leaving(&mut self) {
        if self.leaving.is_none()
            || self
                .mods
                .values()
                .any(|one| one.on && one.manifest.is_ok() && one.print.is_none())
        {
            return;
        }
        let on = self
            .mods
            .iter()
            .filter(|(_, one)| one.on && one.leaving.is_none())
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for id in on {
            if self
                .mods
                .get(&id)
                .is_some_and(|one| one.on && one.leaving.is_none())
            {
                self.part_with(&id, After::Leave);
            }
        }
        let is_done = self
            .mods
            .values()
            .all(|one| one.leaving.is_none() && one.then.is_none() && one.is_still());
        if !is_done {
            return;
        }
        let Some(reply) = self.leaving.take() else {
            return;
        };
        let (store, limits, inbox, app) = (
            self.store.clone(),
            self.limits.clone(),
            self.inbox.clone(),
            self.app.id.clone(),
        );
        thread::spawn(move || {
            let done = forget(&store, &limits, &app)
                .map(|()| Value::Null)
                .map_err(|error| format!("Some app files could not be removed: {error}"));
            inbox.put(Message::Told(reply, done));
        });
    }

    pub fn tidy_when_still(&mut self, id: &str) {
        let Some(one) = self.mods.get_mut(id) else {
            return;
        };
        if one.is_stale && one.is_still() && Self::is_got(one) {
            one.is_stale = false;
            let (store, inbox, id) = (self.store.clone(), self.inbox.clone(), id.to_owned());
            thread::spawn(move || {
                if let Err(error) = store.tidy_got(&id, &store.got(&id)) {
                    inbox.put(Message::Problem(format!(
                        "Could not remove the old version of {id}: {error}"
                    )));
                }
            });
        }
    }
}

pub fn not_there(id: &str) -> String {
    format!("The mod {id} is not there")
}

fn part(fields: &Fields, name: &str) -> Fields {
    match fields.get(name) {
        Some(Value::Object(part)) => part.clone(),
        _ => Fields::new(),
    }
}

pub fn within<'a>(fields: &'a mut Fields, name: &str) -> &'a mut Fields {
    let part = fields
        .entry(name)
        .and_modify(|part| {
            if !part.is_object() {
                *part = json!({});
            }
        })
        .or_insert_with(|| json!({}));
    match part {
        Value::Object(part) => part,
        _ => unreachable!("it was made an object right before"),
    }
}

fn is_on(kept: &Fields) -> bool {
    kept.get("on") == Some(&Value::Bool(true))
}

pub fn any_on(root: &Path, app: &str) -> bool {
    let store = Store {
        root: root.to_owned(),
    };
    store::read(&store.app(app)).is_ok_and(|fields| {
        let mods = part(&fields, "mods");
        mods.keys().any(|key| is_on(&part(&mods, key)))
    })
}

fn on_in(store: &Store, app: &str, key: &str) -> io::Result<Vec<String>> {
    Ok(store
        .apps()?
        .into_iter()
        .filter(|(other, fields)| other != app && is_on(&part(&part(fields, "mods"), key)))
        .map(|(other, fields)| match text(&fields, "name") {
            "" => other,
            name => name.to_owned(),
        })
        .collect())
}

impl Core {
    pub fn on_elsewhere(&self, id: &str) -> Option<String> {
        on_in(&self.store, &self.app.id, &self.key_of(id))
            .ok()?
            .into_iter()
            .next()
    }
}

fn gone(done: io::Result<()>) -> io::Result<()> {
    match done {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

fn drop_got(store: &Store, limits: &Limits, app: &str, id: &str) -> io::Result<Vec<String>> {
    {
        let _lock = store.lock()?;
        let pointer = store::read(&store.pointer(id))?;
        let on_in = on_in(store, app, &format!("{}/{id}", text(&pointer, "source")))?;
        if !on_in.is_empty() {
            return Ok(on_in);
        }
        gone(fs::remove_file(store.pointer(id)))?;
    }
    let folder = store.got(id);
    if folder.is_dir() {
        let done = store::insist(limits, || match store.tidy_got(id, &folder)? {
            true => Ok(()),
            false => Err(ErrorKind::ResourceBusy.into()),
        });
        if !matches!(&done, Err(error) if error.kind() == ErrorKind::ResourceBusy) {
            done?;
        }
    }
    Ok(Vec::new())
}

fn away(
    store: &Store,
    limits: &Limits,
    app: &str,
    (source, id): (&str, &str),
    is_got: bool,
    data: bool,
    secrets: &[String],
) -> io::Result<Vec<String>> {
    let on_in = if is_got {
        drop_got(store, limits, app, id)?
    } else {
        on_in(store, app, &format!("{source}/{id}"))?
    };
    if data && on_in.is_empty() {
        for name in secrets {
            secrets::delete(limits, name)?;
        }
        gone(fs::remove_file(store.settings(source, id)))?;
        store::insist(limits, || gone(fs::remove_dir_all(store.data(source, id))))?;
    }
    Ok(on_in)
}

fn forget(store: &Store, limits: &Limits, app: &str) -> io::Result<()> {
    gone(fs::remove_file(store.app(app)))?;
    gone(fs::remove_file(store.sent(app)))?;
    for (id, _) in folders(&store.root.join(GOT)) {
        drop_got(store, limits, app, &id)?;
    }
    Ok(())
}
