use crate::api::{Fields, Kind, Listed, Offer, State, json};
use crate::core::{Core, Message, Timer};
use crate::folder::{not_there, within};
use crate::got;
use crate::manifest::{numbers, plain};
use crate::one::{At, One, PERSONAL};
use crate::sent::now;
use crate::store::{self, Store, text};
use crate::watch::Changes;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const GITHUB: &str = "github.";

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub address: String,
    pub sha256: String,
    pub size: u64,
    pub asks: Option<Fields>,
    pub raw: Fields,
}

impl Entry {
    pub fn read(value: Value) -> Result<Self, String> {
        let Value::Object(raw) = value else {
            return Err("An entry of the catalogue is not an object".to_owned());
        };
        let id = text(&raw, "id").to_owned();
        let sha256 = text(&raw, "sha256").to_owned();
        let size = raw.get("size").and_then(Value::as_u64);
        let wrong = |what: &str| {
            Err(format!(
                "The entry {id} of the catalogue has no right {what}"
            ))
        };
        if !plain(&id) {
            return wrong("id");
        }
        if sha256.len() != 64 || !sha256.bytes().all(|one| one.is_ascii_hexdigit()) {
            return wrong("sha256");
        }
        let Some(size) = size else {
            return wrong("size");
        };
        Ok(Self {
            name: match text(&raw, "name") {
                "" => id.clone(),
                name => name.to_owned(),
            },
            id,
            version: text(&raw, "version").to_owned(),
            address: text(&raw, "address").to_owned(),
            sha256,
            size,
            asks: raw.get("asks").and_then(Value::as_object).cloned(),
            raw,
        })
    }

    fn texts(&self, field: &str) -> Vec<String> {
        self.raw
            .get(field)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|one| one.as_str().map(str::to_owned))
            .collect()
    }
}

#[derive(Default)]
pub struct Shelf {
    address: String,
    entries: Vec<Entry>,
    read_at: u64,
    tried_at: u64,
    is_read: bool,
    is_reading: bool,
    waiting: Vec<Option<Value>>,
}

impl Shelf {
    fn find(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }
}

pub struct Getting {
    source: String,
    size: u64,
    pub done: u64,
    stop: Arc<AtomicBool>,
    replies: Vec<Option<Value>>,
}

impl Getting {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    fn part(&self) -> f64 {
        self.done as f64 / self.size.max(1) as f64
    }
}

fn entries_of(value: Value) -> Result<(Vec<Entry>, Vec<String>), String> {
    let unread = || "The catalogue cannot be read".to_owned();
    match value["format"].as_u64() {
        Some(1) => {}
        Some(_) => return Err("The catalogue is for newer apps. Update this app".to_owned()),
        None => return Err(unread()),
    }
    let Some(Value::Array(all)) = value.get("mods").cloned() else {
        return Err(unread());
    };
    let (mut entries, mut problems) = (Vec::<Entry>::new(), Vec::new());
    for one in all {
        match Entry::read(one) {
            Ok(entry) if entries.iter().any(|other| other.id == entry.id) => {
                problems.push(format!("The catalogue has {} twice", entry.id));
            }
            Ok(entry) => entries.push(entry),
            Err(why) => problems.push(why),
        }
    }
    Ok((entries, problems))
}

fn keep(store: &Store, source: &str, address: &str, entries: &[Entry]) -> std::io::Result<()> {
    let mods = entries.iter().map(|entry| &entry.raw).collect::<Vec<_>>();
    let kept = json!({"format": 1, "address": address, "at": now(), "mods": mods});
    store::write(&store.catalogue(source), kept.to_string().as_bytes())
}

fn is_newer(entry: &Entry, version: &str, sha256: &str) -> bool {
    match (numbers(&entry.version), numbers(version)) {
        (Some(new), Some(old)) if new != old => new > old,
        _ => !entry.sha256.eq_ignore_ascii_case(sha256),
    }
}

impl Core {
    fn first(&self) -> &str {
        self.app
            .catalogues
            .first()
            .map_or("", |one| one.id.as_str())
    }

    pub fn load_shelves(&mut self) {
        for one in self.app.catalogues.clone() {
            self.load_shelf(&one.id, &one.address);
        }
    }

    fn load_shelf(&mut self, source: &str, address: &str) {
        let mut shelf = Shelf {
            address: address.to_owned(),
            ..Shelf::default()
        };
        match store::read(&self.store.catalogue(source)) {
            Ok(kept) if text(&kept, "address") == address => {
                shelf.read_at = kept.get("at").and_then(Value::as_u64).unwrap_or_default();
                shelf.entries = entries_of(kept.into()).unwrap_or_default().0;
            }
            Ok(_) => {}
            Err(error) => self.log(error.to_string()),
        }
        self.shelves.insert(source.to_owned(), shelf);
    }

    fn sources_on(&self) -> BTreeSet<String> {
        self.mods
            .values()
            .filter(|one| one.on && one.place.kind == Kind::Got)
            .map(|one| one.place.source.clone())
            .collect()
    }

    fn know_github(&mut self) {
        let sources = self
            .mods
            .values()
            .map(|one| one.place.source.clone())
            .filter(|source| source.starts_with(GITHUB) && !self.shelves.contains_key(source))
            .collect::<BTreeSet<_>>();
        for source in sources {
            self.load_shelf(&source, "");
        }
    }

    pub fn plan_shelves(&mut self) {
        self.know_github();
        let old = self.shelves_due.take();
        self.cancel(old);
        let due = self
            .sources_on()
            .iter()
            .filter_map(|source| self.shelves.get(source))
            .filter(|shelf| !shelf.is_reading)
            .map(|shelf| shelf.read_at.max(shelf.tried_at) + self.limits.catalogue_again)
            .min();
        if let Some(due) = due {
            let at: At = (
                Instant::now() + Duration::from_millis(due.saturating_sub(now())),
                self.next(),
            );
            self.timers.insert(at, Timer::Shelves);
            self.shelves_due = Some(at);
        }
    }

    pub fn read_due_shelves(&mut self) {
        for source in self.sources_on() {
            let is_due = self.shelves.get(&source).is_some_and(|shelf| {
                shelf.read_at.max(shelf.tried_at) + self.limits.catalogue_again <= now()
            });
            if is_due {
                self.read_shelf(&source);
            }
        }
        self.plan_shelves();
    }

    pub fn read_shelves(&mut self, reply: Option<Option<Value>>) {
        self.know_github();
        let sources = self.shelves.keys().cloned().collect::<Vec<_>>();
        for source in &sources {
            self.read_shelf(source);
        }
        let Some(reply) = reply else {
            return;
        };
        match sources.last().and_then(|last| self.shelves.get_mut(last)) {
            Some(shelf) => shelf.waiting.push(reply),
            None => self.answer(reply, Ok(json(&()))),
        }
    }

    fn read_shelf(&mut self, source: &str) {
        let Some(shelf) = self.shelves.get_mut(source) else {
            return;
        };
        if std::mem::replace(&mut shelf.is_reading, true) {
            return;
        }
        shelf.tried_at = now();
        let (web, store, inbox) = (self.web.clone(), self.store.clone(), self.inbox.clone());
        let (source, address) = (source.to_owned(), shelf.address.clone());
        let repository = source.strip_prefix(GITHUB).and_then(|rest| {
            let (owner, name) = rest.split_once('.')?;
            Some((owner.to_owned(), name.to_owned()))
        });
        let github = self.app.github.clone();
        thread::spawn(move || {
            let read = match &repository {
                Some(repository) => {
                    got::newest(&web, &github, repository).map(|entry| (vec![entry], Vec::new()))
                }
                None => web.page(&address).and_then(|page| {
                    entries_of(
                        serde_json::from_slice(&page)
                            .map_err(|_| "The catalogue cannot be read".to_owned())?,
                    )
                }),
            };
            let entries = read.map(|(entries, mut problems)| {
                if let Err(error) = keep(&store, &source, &address, &entries) {
                    problems.push(format!("The catalogue was not kept: {error}"));
                }
                for problem in problems {
                    inbox.put(Message::Problem(problem));
                }
                entries
            });
            inbox.put(Message::Shelf(source, entries));
        });
    }

    pub fn shelf_read(&mut self, source: &str, entries: Result<Vec<Entry>, String>) {
        let Some(shelf) = self.shelves.get_mut(source) else {
            return;
        };
        (shelf.is_reading, shelf.is_read) = (false, entries.is_ok());
        let waiting = std::mem::take(&mut shelf.waiting);
        let answer = match entries {
            Ok(entries) => {
                (shelf.entries, shelf.read_at) = (entries, now());
                Ok(json(&()))
            }
            Err(why) => {
                self.log(format!("{source}: {why}"));
                Err(why)
            }
        };
        self.is_dirty = true;
        let still = self
            .shelves
            .iter()
            .filter(|(_, shelf)| shelf.is_reading)
            .map(|(source, _)| source.clone())
            .next();
        match still.and_then(|source| self.shelves.get_mut(&source)) {
            Some(shelf) if answer.is_ok() => shelf.waiting.extend(waiting),
            _ => {
                for reply in waiting {
                    self.answer(reply, answer.clone());
                }
            }
        }
        self.had_step();
        self.plan_shelves();
    }

    pub fn newer(&self, id: &str, one: &One) -> Option<String> {
        let entry = self.shelves.get(&one.place.source)?.find(id)?;
        let version = one.manifest.as_ref().map_or("", |one| one.version.as_str());
        is_newer(entry, version, &one.place.sha256).then(|| entry.version.clone())
    }

    pub fn offers(&self) -> Vec<Offer> {
        self.app
            .catalogues
            .iter()
            .filter_map(|catalogue| Some((&catalogue.id, self.shelves.get(&catalogue.id)?)))
            .flat_map(|(source, shelf)| shelf.entries.iter().map(move |entry| (source, entry)))
            .map(|(source, entry)| {
                let one = self.mods.get(&entry.id).filter(|one| !one.is_gone);
                let own = one.filter(|one| one.place.source == *source);
                let platforms = match entry.texts("platforms") {
                    none if none.is_empty() => vec!["windows".to_owned()],
                    platforms => platforms,
                };
                let misfit = self.misfit(&platforms, &entry.texts("needs"));
                let taken = one.filter(|_| own.is_none()).map(|one| {
                    if Self::is_personal(one) {
                        format!(
                            "Your own mod {} has this name. Remove its folder first",
                            entry.id
                        )
                    } else {
                        format!(
                            "Another mod with this name is here, from {}. This one takes its place",
                            one.place.source
                        )
                    }
                });
                Offer {
                    entry: entry.raw.clone(),
                    source: source.clone(),
                    here: own
                        .and_then(|one| one.manifest.as_ref().ok().map(|one| one.version.clone())),
                    getting: self
                        .getting
                        .get(&entry.id)
                        .filter(|getting| getting.source == *source)
                        .map(Getting::part),
                    fits: misfit.is_none(),
                    why: misfit.or(taken).unwrap_or_default(),
                }
            })
            .collect()
    }

    pub fn find(&mut self, reply: Option<Value>, link: &str) {
        let Some(repository) = got::repository(link) else {
            let why = "Paste the address of a repository on GitHub, or owner/name";
            return self.answer(reply, Err(why.to_owned()));
        };
        let (web, inbox, github) = (
            self.web.clone(),
            self.inbox.clone(),
            self.app.github.clone(),
        );
        thread::spawn(move || {
            let source = format!("{GITHUB}{}.{}", repository.0, repository.1);
            let found = got::newest(&web, &github, &repository).map(|entry| (source, entry));
            inbox.put(Message::Found(reply, found));
        });
    }

    pub fn found(&mut self, reply: Option<Value>, found: Result<(String, Entry), String>) {
        let answer = found.map(|(source, entry)| {
            let ticket = format!("{source}/{}", entry.sha256);
            let mut about = entry.raw.clone();
            about.insert("ticket".to_owned(), ticket.clone().into());
            about.insert("source".to_owned(), source.clone().into());
            self.tickets.insert(ticket, (source, entry));
            json(&about)
        });
        self.answer(reply, answer);
    }

    pub fn get(
        &mut self,
        reply: Option<Value>,
        id: &str,
        source: &str,
        ticket: &str,
        replace: bool,
    ) {
        let found = if ticket.is_empty() {
            self.shelves
                .get(source)
                .and_then(|shelf| shelf.find(id))
                .map(|entry| (source.to_owned(), entry.clone()))
        } else {
            self.tickets.get(ticket).cloned()
        };
        match found {
            Some((source, entry)) => self.fetch(reply, &source, entry, replace),
            None if ticket.is_empty() => {
                self.answer(reply, Err(format!("{id} is not in the catalogue")));
            }
            None => self.answer(reply, Err("Look for the repository again first".to_owned())),
        }
    }

    pub fn update(&mut self, id: &str, reply: Option<Value>) {
        let source = match self.mods.get(id) {
            None => return self.answer(reply, Err(not_there(id))),
            Some(one) if Self::is_personal(one) => {
                let why = "This mod is your own. Change it in its folder".to_owned();
                return self.answer(reply, Err(why));
            }
            Some(one) => one.place.source.clone(),
        };
        self.get(reply, id, &source, "", false);
    }

    pub fn cancel_getting(&mut self, id: &str, reply: Option<Value>) {
        let answer = match self.getting.get(id) {
            Some(getting) => {
                getting.stop();
                Ok(json(&()))
            }
            None => Err(format!("{id} is not on its way")),
        };
        self.answer(reply, answer);
    }

    fn fetch(&mut self, reply: Option<Value>, source: &str, entry: Entry, replace: bool) {
        let name = &entry.name;
        let there = self.mods.get(&entry.id).filter(|one| !one.is_gone);
        let why = if self.getting.contains_key(&entry.id) {
            Some(format!("{name} is on its way already"))
        } else {
            there.and_then(|one| {
                if one.place.source == PERSONAL {
                    Some(got::own(&entry.id))
                } else if one.place.source != source && !replace {
                    Some(got::taken(&one.place.source))
                } else {
                    None
                }
            })
        };
        if let Some(why) = why {
            return self.answer(reply, Err(why));
        }
        let stop = Arc::<AtomicBool>::default();
        self.getting.insert(
            entry.id.clone(),
            Getting {
                source: source.to_owned(),
                size: entry.size,
                done: 0,
                stop: stop.clone(),
                replies: vec![reply],
            },
        );
        self.is_dirty = true;
        let (web, store, limits, inbox) = (
            self.web.clone(),
            self.store.clone(),
            self.limits.clone(),
            self.inbox.clone(),
        );
        let source = source.to_owned();
        thread::spawn(move || {
            let told = std::cell::Cell::new(Instant::now());
            let done = got::get(&web, &store, &limits, &entry, &source, replace, |done| {
                if told.get().elapsed() >= Duration::from_millis(limits.progress) {
                    told.set(Instant::now());
                    inbox.put(Message::Getting(entry.id.clone(), done));
                }
                !stop.load(Ordering::Relaxed)
            });
            inbox.put(Message::Got(entry.id, done));
        });
    }

    pub fn got(&mut self, id: &str, done: Result<(), String>) {
        let Some(getting) = self.getting.remove(id) else {
            return;
        };
        self.is_dirty = true;
        match &done {
            Ok(()) => self.had_pause = self.limits.pause_first,
            Err(why) => self.log(why.clone()),
        }
        if done.is_ok() {
            self.refresh(&Changes::default());
        } else if self.is_awaited(id) {
            self.plan_had(self.had_pause);
        }
        for reply in getting.replies {
            self.answer(reply, done.clone().map(|()| json(&())));
        }
    }

    fn is_awaited(&self, id: &str) -> bool {
        self.had
            .get(id)
            .is_some_and(|had| had["wanted"] == Value::Bool(true))
    }

    pub fn note_had(&mut self) {
        let all = self.app.had.clone();
        if all.is_empty() {
            return;
        }
        let written = self.write_app(|fields| {
            let known = within(fields, "had");
            for one in all {
                known.entry(one.mod_id).or_insert_with(|| {
                    json!({
                        "wanted": true,
                        "name": one.name,
                        "carried": one.carried,
                        "settings": one.settings,
                        "personal": one.personal,
                    })
                });
            }
        });
        if let Err(why) = written {
            self.log(why);
        }
    }

    fn settle_had(&mut self, id: &str, agreed: Option<String>) {
        let key = self.key_of(id);
        if let (Some(_), Some(Value::Object(settings)), Some(one)) =
            (&agreed, self.had[id].get("settings"), self.mods.get(id))
        {
            let mut settings = settings.clone();
            settings.retain(|key, _| !one.values.contains_key(key));
            if let Err(why) = self.change_settings(id, &settings) {
                self.log(why);
            }
        }
        let written = self.write_app(|fields| {
            if let Some(Value::Object(had)) = within(fields, "had").get_mut(id) {
                had.remove("wanted");
                had.remove("settings");
            }
            if let Some(agreed) = agreed {
                *within(within(fields, "mods"), &key) = [
                    ("on".to_owned(), true.into()),
                    ("agreed".to_owned(), agreed.into()),
                ]
                .into_iter()
                .collect();
            }
        });
        if let Err(why) = written {
            self.log(why);
        }
        self.settle_all();
        self.watch_shown(id);
        self.look_at(id);
    }

    fn plan_had(&mut self, pause: u64) {
        if self.had_due.is_none() {
            self.had_due = Some(self.after(pause, Timer::Had));
        }
        self.had_pause = (self.had_pause * 2).min(self.limits.pause_longest);
    }

    pub fn had_step(&mut self) {
        let awaited = self
            .had
            .iter()
            .filter(|(id, _)| self.is_awaited(id))
            .map(|(id, had)| (id.clone(), had["personal"] == Value::Bool(true)))
            .collect::<Vec<_>>();
        for (id, is_personal) in awaited {
            let first = self.first().to_owned();
            if let Some(one) = self.mods.get(&id).filter(|one| !one.is_gone) {
                let is_right = if is_personal {
                    one.place.is_older
                        && one
                            .manifest
                            .as_ref()
                            .is_ok_and(|one| one.is_web() && one.extras.is_empty())
                } else {
                    one.place.source == first
                };
                match one.print.clone() {
                    Some(print) if is_right => self.settle_had(&id, Some(print)),
                    None if is_right && one.manifest.is_ok() => {}
                    _ => self.settle_had(&id, None),
                }
                continue;
            }
            if is_personal {
                self.settle_had(&id, None);
                continue;
            }
            let Some(shelf) = self.shelves.get(&first) else {
                continue;
            };
            match shelf.find(&id).cloned() {
                _ if self.getting.contains_key(&id) || self.had_due.is_some() => {}
                Some(entry) => self.fetch(None, &first, entry, false),
                None if shelf.is_reading => {}
                None if shelf.is_read => self.plan_had(self.limits.catalogue_again),
                None if shelf.tried_at == 0 => self.read_shelf(&first),
                None => self.plan_had(self.had_pause),
            }
        }
    }

    pub fn had_again(&mut self) {
        let first = self.first().to_owned();
        if let Some(shelf) = self.shelves.get_mut(&first) {
            (shelf.is_read, shelf.tried_at) = (false, 0);
        }
        self.had_step();
    }

    pub fn coming(&self) -> Vec<Listed> {
        self.had
            .iter()
            .filter(|(id, _)| self.is_awaited(id) && !self.mods.contains_key(*id))
            .map(|(id, had)| {
                let entry = self
                    .shelves
                    .get(self.first())
                    .and_then(|shelf| shelf.find(id));
                let name = match had["name"].as_str() {
                    Some(name) if !name.is_empty() => name.to_owned(),
                    _ => entry.map_or(id.clone(), |entry| entry.name.clone()),
                };
                Listed {
                    id: id.clone(),
                    words: format!("{name} is now a mod. Getting it"),
                    name,
                    icon: entry
                        .map(|one| text(&one.raw, "icon").to_owned())
                        .unwrap_or_default(),
                    about: entry
                        .map(|one| text(&one.raw, "about").to_owned())
                        .unwrap_or_default(),
                    kind: Kind::Got,
                    source: self.first().to_owned(),
                    on: true,
                    state: State::Starting,
                    keys: json!([]),
                    widgets: json!([]),
                    ..Listed::default()
                }
            })
            .collect()
    }

    pub fn carried(&self, id: &str) -> Option<Value> {
        let one = self.mods.get(id)?;
        if one.place.source != self.first() && !Self::is_personal(one) {
            return None;
        }
        self.had
            .get(id)?
            .get("carried")
            .filter(|carried| !carried.is_null())
            .cloned()
    }

    pub fn carried_over(&mut self, id: &str) {
        if self.carried(id).is_none() {
            return;
        }
        let written = self.write_app(|fields| {
            if let Some(Value::Object(had)) = within(fields, "had").get_mut(id) {
                had.remove("carried");
            }
        });
        if let Err(why) = written {
            self.log(why);
        }
    }
}
