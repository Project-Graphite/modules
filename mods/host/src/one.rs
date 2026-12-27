use crate::api::{App, Asks, Fields, Json, Kind, Listed, Offered, Place, State};
use crate::limits::Limits;
use crate::manifest::{Ask, Manifest, covers};
use crate::print::Seen;
use crate::program::{Out, Views};
use crate::terminal::RUN;
use crate::tree::Tree;
use crate::web::{Local, Silent};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

pub const PERSONAL: &str = "personal";
pub const COMMON: [(&str, &str); 3] = [
    ("open", ""),
    ("notify", ""),
    (RUN, "run commands in a terminal"),
];

pub type At = (Instant, u64);

#[derive(Clone, Debug, PartialEq)]
pub struct Where {
    pub folder: PathBuf,
    pub source: String,
    pub kind: Kind,
    pub sha256: String,
    pub is_older: bool,
}

pub struct Live {
    pub number: u64,
    pub out: Out,
    pub tree: Arc<Tree>,
    pub views: Arc<Views>,
    pub since: Instant,
}

#[derive(Default)]
pub enum Run {
    #[default]
    Idle,
    Paused(At),
    Held(At),
    Missing,
    Starting(u64),
    Live(Live),
    Ending(u64, Option<Arc<Tree>>),
}

pub enum After {
    Nothing,
    Remove { reply: Option<Value>, data: bool },
    Leave,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub widgets: Vec<String>,
    pub keys: Vec<String>,
    pub banners: bool,
    pub open: Vec<Value>,
}

impl Shown {
    pub fn is_any(&self) -> bool {
        !(self.widgets.is_empty() && self.keys.is_empty() && self.open.is_empty())
    }
}

pub struct Drawn {
    pub place: Place,
    pub view: Option<Json>,
    pub at: Instant,
    pub is_waiting: bool,
}

pub struct One {
    pub place: Where,
    pub is_gone: bool,
    pub is_stale: bool,
    pub manifest: Result<Arc<Manifest>, String>,
    pub print: Option<String>,
    pub seen: Seen,
    pub is_hashing: bool,
    pub hash_again: bool,
    pub on: bool,
    pub agreed: String,
    pub values: Fields,
    pub secrets: BTreeMap<String, String>,
    pub filled: Fields,
    pub run: Run,
    pub pause: u64,
    pub trouble: Option<String>,
    pub checked: Option<Result<String, String>>,
    pub check_after_start: bool,
    pub leaving: Option<After>,
    pub then: Option<After>,
    pub is_warned: bool,
    pub linger: Option<At>,
    pub shown: Shown,
    pub asking: Vec<Value>,
    pub lights: Value,
    pub watching: BTreeMap<String, u64>,
    pub held: BTreeMap<String, Arc<str>>,
    pub topics: BTreeMap<String, Json>,
    pub watched: Vec<String>,
    pub drawn: Vec<Drawn>,
    pub web: Option<Arc<Local>>,
    pub answered: Option<Result<(), Silent>>,
    pub is_polled: bool,
}

impl One {
    pub fn new(place: Where, limits: &Limits) -> Self {
        Self {
            place,
            is_gone: false,
            is_stale: false,
            manifest: Err(String::new()),
            print: None,
            seen: Seen::new(),
            is_hashing: false,
            hash_again: false,
            on: false,
            agreed: String::new(),
            values: Fields::new(),
            secrets: BTreeMap::new(),
            filled: Fields::new(),
            run: Run::Idle,
            pause: limits.pause_first,
            trouble: None,
            checked: None,
            check_after_start: false,
            leaving: None,
            then: None,
            is_warned: false,
            linger: None,
            shown: Shown::default(),
            asking: Vec::new(),
            lights: Value::Null,
            watching: BTreeMap::new(),
            held: BTreeMap::new(),
            topics: BTreeMap::new(),
            watched: Vec::new(),
            drawn: Vec::new(),
            web: None,
            answered: None,
            is_polled: false,
        }
    }

    pub fn learn(&mut self, manifest: Result<Manifest, String>) {
        self.web = manifest
            .as_ref()
            .ok()
            .and_then(|manifest| Local::new(&manifest.address))
            .map(Arc::new);
        self.answered = None;
        self.manifest = manifest.map(Arc::new);
    }

    pub fn is_agreed(&self) -> bool {
        self.print.as_ref() == Some(&self.agreed)
    }

    pub fn is_on(&self) -> bool {
        self.on && self.is_agreed() && self.manifest.is_ok() && !self.is_gone
    }

    pub fn is_in_use(&self) -> bool {
        self.shown.is_any() || !self.watched.is_empty()
    }

    pub fn is_still(&self) -> bool {
        !matches!(self.run, Run::Starting(_) | Run::Live(_) | Run::Ending(..))
    }

    pub fn name<'a>(&'a self, id: &'a str) -> &'a str {
        self.manifest
            .as_ref()
            .map_or(id, |manifest| manifest.name.as_str())
    }

    pub fn live(&self) -> Option<&Live> {
        match &self.run {
            Run::Live(live) => Some(live),
            _ => None,
        }
    }

    pub fn say(&self, line: Arc<str>) {
        if let Some(live) = self.live() {
            live.out.say(line);
        }
    }

    pub fn marks(&self) -> Fields {
        let secrets = self.manifest.iter().flat_map(|one| one.secrets());
        secrets
            .filter_map(|key| Some((key.to_owned(), self.values.get(key)?.clone())))
            .collect()
    }

    pub fn missing_settings(&self) -> Vec<&str> {
        self.manifest.iter().fold(Vec::new(), |mut missing, one| {
            missing.extend(
                one.settings
                    .iter()
                    .filter(|setting| {
                        setting.needed
                            && setting.ask != Ask::Switch
                            && self.values.get(&setting.key).is_none_or(|value| {
                                value.as_str().is_some_and(|text| text.trim().is_empty())
                            })
                    })
                    .map(|setting| setting.title.as_str()),
            );
            missing
        })
    }

    pub fn settings(&self) -> Value {
        self.manifest
            .iter()
            .flat_map(|manifest| &manifest.settings)
            .map(|setting| {
                let value = self.values.get(&setting.key);
                let value = match setting.ask {
                    Ask::Secret => self
                        .secrets
                        .get(&setting.key)
                        .cloned()
                        .unwrap_or_default()
                        .into(),
                    Ask::Switch => (value == Some(&Value::Bool(true))).into(),
                    Ask::Text | Ask::Lines => {
                        value.and_then(Value::as_str).unwrap_or_default().into()
                    }
                };
                (setting.key.clone(), value)
            })
            .collect::<Fields>()
            .into()
    }

    pub fn offers<'a>(
        &'a self,
        list: fn(&Manifest) -> &[Offered],
        name: &str,
    ) -> Option<&'a Offered> {
        let manifest = self.manifest.as_ref().ok()?;
        list(manifest).iter().find(|one| one.id == name)
    }

    pub fn list(
        &self,
        id: &str,
        app: &App,
        (state, words): (State, String),
        asks: Asks,
        newer: Option<String>,
    ) -> Listed {
        let known = self.manifest.as_ref().ok();
        let text = |field: fn(&Manifest) -> &String| {
            known.map(|one| field(one).clone()).unwrap_or_default()
        };
        Listed {
            id: id.to_owned(),
            name: self.name(id).to_owned(),
            about: text(|one| &one.about),
            version: text(|one| &one.version),
            author: text(|one| &one.author),
            icon: text(|one| &one.icon),
            homepage: text(|one| &one.homepage),
            get: text(|one| &one.get),
            help: text(|one| &one.help),
            kind: self.place.kind,
            source: self.place.source.clone(),
            folder: self.place.folder.clone(),
            on: self.on && (self.print.is_none() || self.is_agreed()),
            state,
            words,
            keys: known.map_or(json!([]), |one| one.raw_keys.clone()),
            widgets: known.map_or(json!([]), |one| one.raw_widgets.clone()),
            settings: known.map_or(Vec::new(), |one| {
                one.settings
                    .iter()
                    .map(|setting| {
                        let mut raw = setting.raw.clone();
                        let value = self.values.get(&setting.key);
                        match setting.ask {
                            Ask::Secret => raw.insert("set".to_owned(), value.is_some().into()),
                            Ask::Switch => raw.insert(
                                "value".to_owned(),
                                (value == Some(&Value::Bool(true))).into(),
                            ),
                            Ask::Text | Ask::Lines => raw.insert(
                                "value".to_owned(),
                                value.and_then(Value::as_str).unwrap_or_default().into(),
                            ),
                        };
                        raw
                    })
                    .collect()
            }),
            asks,
            fingerprint: self.print.clone().unwrap_or_default(),
            agreed: self.is_agreed(),
            newer,
            extras: known
                .and_then(|one| one.extras.get(&app.id))
                .cloned()
                .unwrap_or_default(),
            more: known.map(|one| one.more.clone()).unwrap_or_default(),
        }
    }
}

pub fn offered(list: &[Offered], name: &str) -> bool {
    list.iter()
        .any(|one| one.id == name || one.id == crate::manifest::family(name))
}

pub fn both(list: &[Offered], rights: &[String]) -> Vec<String> {
    let mut names = list
        .iter()
        .map(|one| one.id.clone())
        .filter(|name| covers(rights, name))
        .collect::<Vec<_>>();
    for right in rights {
        if !names.contains(right) && offered(list, right) {
            names.push(right.clone());
        }
    }
    names
}
