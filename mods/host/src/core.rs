use crate::api::{
    App, Asks, Event, Fields, Json, Kind, Listed, Offer, Offered, Request, State, json,
};
use crate::folder::Hashed;
use crate::limits::{Limits, time};
use crate::manifest::{Manifest, covers, family};
use crate::one::{After, At, COMMON, One, PERSONAL, Run, offered};
use crate::program::{Tell, What};
use crate::queue::{Inbox, Outbox};
use crate::sent::Sent;
use crate::shelf::{Entry, Getting, Shelf};
use crate::store::Store;
use crate::talk::{Asked, Pending, Shows};
use crate::watch::Watch;
use crate::web::{Silent, Web};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Instant;

pub enum Message {
    App(Option<Value>, Result<Request, String>),
    Close,
    Program(Arc<str>, u64, What),
    Secrets(
        String,
        u64,
        Fields,
        Result<BTreeMap<String, String>, String>,
    ),
    Folder,
    Hashed(Box<Hashed>),
    Pressed(u64, Result<Value, Silent>),
    Told(Option<Value>, Result<Value, String>),
    State(String, Option<Option<Value>>, Result<Value, Silent>),
    Shelf(String, Result<Vec<Entry>, String>),
    Found(Option<Value>, Result<(String, Entry), String>),
    Getting(String, u64),
    Got(String, Result<(), String>),
    Removed(String, Option<Value>, Result<Value, String>),
    Problem(String),
}

#[derive(Clone, Debug)]
pub enum Timer {
    Asked(u64),
    Kill(String, u64),
    Again(String),
    Linger(String),
    Drawn(String),
    Folder,
    Hash(String),
    State(String),
    Shelves,
    Had,
    Over,
}

#[derive(Clone, PartialEq)]
struct Told {
    mods: Vec<Listed>,
    offers: Vec<Offer>,
    taken: Vec<String>,
}

pub struct Core {
    pub app: App,
    pub limits: Arc<Limits>,
    pub store: Store,
    pub is_moved: bool,
    pub inbox: Arc<Inbox<Message>>,
    pub outbox: Arc<Outbox>,
    pub web: Arc<Web>,
    pub watch: Option<Watch>,
    pub mods: BTreeMap<String, One>,
    pub timers: BTreeMap<At, Timer>,
    pub count: u64,
    pub asked: BTreeMap<u64, Asked>,
    pub pending: BTreeMap<u64, Pending>,
    pub topics: BTreeMap<String, Json>,
    pub wants: BTreeMap<String, u64>,
    pub shows: Shows,
    pub sent: Option<Sent>,
    pub under_way: HashMap<String, Vec<Option<Value>>>,
    pub shelves: BTreeMap<String, Shelf>,
    pub shelves_due: Option<At>,
    pub tickets: HashMap<String, (String, Entry)>,
    pub getting: BTreeMap<String, Getting>,
    pub had: Fields,
    pub had_pause: u64,
    pub had_due: Option<At>,
    pub folder_due: Option<At>,
    pub leaving: Option<Option<Value>>,
    pub is_dirty: bool,
    pub is_closing: bool,
    pub is_over: bool,
    told: Option<Told>,
    told_at: Instant,
}

impl Core {
    pub fn new(
        app: App,
        store: Store,
        is_moved: bool,
        inbox: Arc<Inbox<Message>>,
        outbox: Arc<Outbox>,
    ) -> Self {
        let limits = Arc::new(app.limits.clone());
        Self {
            had_pause: limits.pause_first,
            web: Arc::new(Web::new(limits.clone())),
            app,
            limits,
            store,
            is_moved,
            inbox,
            outbox,
            watch: None,
            mods: BTreeMap::new(),
            timers: BTreeMap::new(),
            count: 0,
            asked: BTreeMap::new(),
            pending: BTreeMap::new(),
            topics: BTreeMap::new(),
            wants: BTreeMap::new(),
            shows: Shows::default(),
            sent: None,
            under_way: HashMap::new(),
            shelves: BTreeMap::new(),
            shelves_due: None,
            tickets: HashMap::new(),
            getting: BTreeMap::new(),
            had: Fields::new(),
            had_due: None,
            folder_due: None,
            leaving: None,
            is_dirty: false,
            is_closing: false,
            is_over: false,
            told: None,
            told_at: Instant::now(),
        }
    }

    pub fn run(mut self) {
        let mut early = Vec::new();
        loop {
            match self.inbox.take(None) {
                Some(Message::App(id, Ok(Request::Start))) => {
                    self.begin();
                    self.answer(id, Ok(json(&())));
                    break;
                }
                Some(Message::Close) | None => return,
                Some(other) => early.push(other),
            }
        }
        for message in early {
            self.hear(message);
        }
        while !(self.is_over || (self.is_closing && self.mods.values().all(One::is_still))) {
            while let Some(first) = self
                .timers
                .first_entry()
                .filter(|first| first.key().0 <= Instant::now())
            {
                let timer = first.remove();
                self.rang(timer);
            }
            if self.is_dirty
                && (self.inbox.is_empty() || self.told_at.elapsed() >= time(self.limits.settle))
            {
                self.tell_mods();
            }
            if self.is_over {
                break;
            }
            let until = self.timers.keys().next().map(|(at, _)| *at);
            if let Some(message) = self.inbox.take(until) {
                self.hear(message);
            }
        }
    }

    pub fn next(&mut self) -> u64 {
        self.count += 1;
        self.count
    }

    pub fn after(&mut self, milliseconds: u64, timer: Timer) -> At {
        let at = (Instant::now() + time(milliseconds), self.next());
        self.timers.insert(at, timer);
        at
    }

    pub fn cancel(&mut self, at: Option<At>) {
        if let Some(at) = at {
            self.timers.remove(&at);
        }
    }

    pub fn answer(&mut self, id: Option<Value>, answer: Result<Json, String>) {
        if let Some(id) = id {
            if self.is_dirty {
                self.tell_mods();
            }
            self.outbox.tell(Event::Answer { id, answer });
        }
    }

    pub fn log(&self, text: impl Into<String>) {
        self.outbox.tell(Event::Log { text: text.into() });
    }

    pub fn log_of(&self, id: &str, text: &str) {
        self.log(format!("{id}: {text}"));
    }

    pub fn teller(&self, id: &str, number: u64) -> Tell {
        let (inbox, id) = (self.inbox.clone(), Arc::<str>::from(id));
        Arc::new(move |what| {
            inbox.put_when_there_is_room(Message::Program(id.clone(), number, what))
        })
    }

    fn hear(&mut self, message: Message) {
        match message {
            Message::App(id, Ok(request)) => self.requested(id, request),
            Message::App(id, Err(why)) => self.answer(id, Err(why)),
            Message::Close => self.close(),
            Message::Program(id, number, what) => self.heard(&id, number, what),
            Message::Secrets(id, number, marks, secrets) => {
                self.secrets_read(&id, number, &marks, secrets);
            }
            Message::Folder => {
                if self.folder_due.is_none() {
                    self.folder_due = Some(self.after(self.limits.settle, Timer::Folder));
                }
            }
            Message::Hashed(hashed) => self.hashed(*hashed),
            Message::Pressed(number, answer) => self.pressed(number, answer),
            Message::Told(id, answer) => self.answer(id, answer.map(|value| json(&value))),
            Message::State(id, reply, state) => self.state_read(&id, reply, state),
            Message::Shelf(source, entries) => self.shelf_read(&source, entries),
            Message::Found(id, found) => self.found(id, found),
            Message::Getting(id, done) => {
                if let Some(getting) = self.getting.get_mut(&id) {
                    getting.done = done;
                    self.is_dirty = true;
                }
            }
            Message::Got(id, done) => self.got(&id, done),
            Message::Removed(id, reply, done) => self.removed(&id, reply, done),
            Message::Problem(text) => self.log(text),
        }
    }

    fn rang(&mut self, timer: Timer) {
        match timer {
            Timer::Asked(number) => self.unanswered(number),
            Timer::Kill(id, number) => {
                if let Some(One {
                    run: Run::Ending(other, Some(tree)),
                    ..
                }) = self.mods.get(&id)
                    && *other == number
                {
                    tree.end();
                }
            }
            Timer::Again(id) => {
                if let Some(one) = self.mods.get_mut(&id) {
                    one.run = Run::Idle;
                }
                self.settle(&id);
            }
            Timer::Linger(id) => {
                if let Some(one) = self.mods.get_mut(&id) {
                    one.linger = None;
                }
                self.settle(&id);
            }
            Timer::Drawn(id) => self.draw_waiting(&id),
            Timer::Folder => {
                self.folder_due = None;
                let changes = self.watch.as_ref().map(Watch::changes).unwrap_or_default();
                self.refresh(&changes);
            }
            Timer::Hash(id) => self.hash(&id),
            Timer::State(id) => {
                if let Some(one) = self.mods.get_mut(&id) {
                    one.is_polled = false;
                    if !one.shown.keys.is_empty() {
                        self.look_at(&id);
                    }
                }
            }
            Timer::Shelves => {
                self.shelves_due = None;
                self.read_due_shelves();
            }
            Timer::Had => {
                self.had_due = None;
                self.had_again();
            }
            Timer::Over => {
                for one in self.mods.values() {
                    if let Run::Ending(_, Some(tree)) = &one.run {
                        tree.end();
                    }
                }
                self.is_over = true;
            }
        }
    }

    fn requested(&mut self, id: Option<Value>, request: Request) {
        match request {
            Request::Start => self.answer(id, Err("The host was started already".to_owned())),
            Request::Turn { mod_id, on, agreed } => {
                let done = self.turn(&mod_id, on, &agreed);
                self.answer(id, done.map(|()| json(&())));
            }
            Request::Settings { mod_id, values } => {
                let done = self.change_settings(&mod_id, &values);
                self.answer(id, done.map(|()| json(&())));
            }
            Request::Check { mod_id } => self.check(&mod_id, id),
            Request::Remove { mod_id, data } => self.remove(&mod_id, id, data),
            Request::Update { mod_id } => self.update(&mod_id, id),
            Request::Cancel { mod_id } => self.cancel_getting(&mod_id, id),
            Request::Look { fresh } => {
                if fresh {
                    self.read_shelves(Some(id));
                } else {
                    self.read_shelves(None);
                    self.answer(id, Ok(json(&())));
                }
            }
            Request::Find { link } => self.find(id, &link),
            Request::Get {
                mod_id,
                source,
                ticket,
                replace,
            } => self.get(id, &mod_id, &source, &ticket, replace),
            Request::Shown {
                widgets,
                keys,
                notices,
                open,
            } => {
                self.show(Shows {
                    widgets,
                    keys,
                    notices,
                    open,
                });
                self.answer(id, Ok(json(&())));
            }
            Request::Key { mod_id, rest } => self.key(&mod_id, rest, id),
            Request::Open { mod_id, rest } => self.ask_for_app(&mod_id, "open", rest, id),
            Request::Press { mod_id, rest } => self.press(&mod_id, rest, id),
            Request::Ask { mod_id, what, rest } => match what.as_str() {
                "off" => self.answer(id, Err("A mod is switched off with turn".to_owned())),
                what => self.ask_for_app(&mod_id, what, rest, id),
            },
            Request::Tell { mod_id, path, text } => self.tell(&mod_id, &path, text, id),
            Request::Leave => self.leave(id),
            Request::Topic { topic, value } => {
                self.app_topic(topic, &value);
                self.answer(id, Ok(json(&())));
            }
            Request::Done {
                id: number,
                value,
                error,
            } => self.done(number, error.map_or(Ok(value), Err)),
            Request::Other(mut fields) => {
                let named = |fields: &mut Fields, name: &str| match fields.remove(name) {
                    Some(Value::String(text)) => Some(text),
                    _ => None,
                };
                let what = named(&mut fields, "do").unwrap_or_default();
                match named(&mut fields, "mod") {
                    Some(mod_id) => self.ask_for_app(&mod_id, &what, fields, id),
                    None => self.answer(id, Err(format!("The request {what} is not known here"))),
                }
            }
        }
    }

    fn close(&mut self) {
        self.is_closing = true;
        for getting in self.getting.values() {
            getting.stop();
        }
        for id in self.mods.keys().cloned().collect::<Vec<_>>() {
            self.end(&id);
        }
        self.after(self.limits.close, Timer::Over);
    }

    pub fn end(&mut self, id: &str) {
        let Some(one) = self.mods.get_mut(id) else {
            return;
        };
        self.is_dirty = true;
        match std::mem::take(&mut one.run) {
            Run::Starting(number) => one.run = Run::Ending(number, None),
            Run::Live(live) => {
                one.run = Run::Ending(live.number, Some(live.tree));
                if !self.is_closing {
                    self.after(self.limits.off, Timer::Kill(id.to_owned(), live.number));
                }
            }
            Run::Ending(number, tree) => one.run = Run::Ending(number, tree),
            Run::Paused(at) | Run::Held(at) => {
                one.trouble = None;
                self.cancel(Some(at));
            }
            Run::Idle | Run::Missing => one.trouble = None,
        }
    }

    pub fn settle(&mut self, id: &str) {
        self.is_dirty = true;
        if self.is_closing {
            return;
        }
        let Some(one) = self.mods.get(id) else {
            return;
        };
        if one.is_gone && one.is_still() {
            self.mods.remove(id);
            return;
        }
        let is_wanted = one.leaving.is_some()
            || (one.then.is_none()
                && one.is_on()
                && self.reason_against(one).is_none()
                && one.manifest.as_ref().is_ok_and(|manifest| {
                    manifest.is_program()
                        && (!manifest.only_shown
                            || one.is_in_use()
                            || one.linger.is_some()
                            || self.asked.values().any(|asked| asked.mod_id == id))
                }));
        match (is_wanted, &one.run) {
            (true, Run::Idle) => self.start(id),
            (false, Run::Idle | Run::Ending(..)) | (true, _) => {}
            (false, _) => self.end(id),
        }
    }

    pub fn settle_all(&mut self) {
        for id in self.mods.keys().cloned().collect::<Vec<_>>() {
            self.settle(&id);
        }
    }

    pub fn there<'a>(&'a self, name: &'a str) -> Option<(&'a str, &'a One, &'a str)> {
        let (id, own) = name.split_once('/')?;
        let (id, one) = self.mods.get_key_value(id)?;
        Some((id, one, own))
    }

    pub fn common(&self) -> Vec<Offered> {
        COMMON
            .into_iter()
            .filter(|(id, _)| !offered(&self.app.acts, id))
            .map(|(id, about)| Offered {
                id: id.to_owned(),
                about: about.to_owned(),
            })
            .collect()
    }

    pub fn acts(&self) -> Vec<Offered> {
        [self.app.acts.clone(), self.common()].concat()
    }

    fn does_app_offer(&self, need: &str) -> bool {
        need == "*"
            || [&self.app.topics, &self.acts()]
                .into_iter()
                .any(|list| offered(list, need) || list.iter().any(|one| family(&one.id) == need))
    }

    pub fn misfit(&self, platforms: &[String], needs: &[String]) -> Option<String> {
        let here = if cfg!(windows) { "windows" } else { "linux" };
        if !platforms.iter().any(|name| name == here) {
            return Some(format!(
                "Works only on {}",
                if cfg!(windows) { "Linux" } else { "Windows" }
            ));
        }
        needs
            .iter()
            .any(|need| !need.contains('/') && !self.does_app_offer(need))
            .then(|| format!("Does not fit {}", self.app.name))
    }

    pub fn reason_against(&self, one: &One) -> Option<(State, String)> {
        let manifest = one.manifest.as_ref().ok()?;
        if let Some(why) = self.misfit(&manifest.platforms, &manifest.needs) {
            return Some((State::Unfit, why));
        }
        let missing = one.missing_settings();
        if !missing.is_empty() {
            return Some((State::Setup, format!("Fill in: {}", missing.join(", "))));
        }
        let away = manifest.needs.iter().find(|need| {
            need.contains('/')
                && self.there(need).is_none_or(|(_, other, own)| {
                    let has = |list: &[Offered]| offered(list, own);
                    !other.is_on()
                        || !other
                            .manifest
                            .as_ref()
                            .is_ok_and(|other| has(&other.topics) || has(&other.acts))
                })
        })?;
        let id = away.split('/').next().unwrap_or_default();
        let name = self.mods.get(id).map_or(id, |other| other.name(id));
        Some((
            State::Absent,
            format!("Needs the mod {name}. Switch it on first"),
        ))
    }

    fn stand(&self, id: &str, one: &One) -> (State, String) {
        let name = one.name(id);
        let manifest = match &one.manifest {
            Ok(manifest) => manifest,
            Err(why) => return (State::Trouble, why.clone()),
        };
        if let Some(why) = self.misfit(&manifest.platforms, &manifest.needs) {
            return (State::Unfit, why);
        }
        if !one.on {
            return (State::Off, one.trouble.clone().unwrap_or_default());
        }
        if one.print.is_none() {
            return match &one.trouble {
                Some(why) => (State::Trouble, why.clone()),
                None => (State::Starting, "Reading its files".to_owned()),
            };
        }
        if !one.is_agreed() {
            return (
                State::Off,
                format!("{name} changed. Look at what it asks and switch it on again"),
            );
        }
        if let Some(why) = self.reason_against(one) {
            return why;
        }
        if manifest.is_web() {
            return match &one.answered {
                None if manifest.state.is_empty() => (State::Ready, String::new()),
                None => (State::Starting, format!("Asking {name}")),
                Some(Ok(())) => (State::Ready, String::new()),
                Some(Err(Silent::Away)) => (State::Absent, format!("{name} is not running")),
                Some(Err(silent)) => (State::Trouble, silent.words(name)),
            };
        }
        let trouble = || one.trouble.clone().unwrap_or_default();
        match &one.run {
            Run::Missing => (State::Absent, format!("Needs {}", manifest.with)),
            Run::Held(_) | Run::Paused(_) => (State::Trouble, trouble()),
            Run::Idle | Run::Ending(..) if manifest.is_program() && !manifest.only_shown => {
                (State::Starting, "Starting".to_owned())
            }
            Run::Starting(_) => (State::Starting, "Starting".to_owned()),
            Run::Live(_) if matches!(one.leaving, Some(After::Nothing)) => {
                (State::Starting, "Starting".to_owned())
            }
            Run::Live(_) if one.leaving.is_some() => (State::Ready, "Switching off".to_owned()),
            Run::Idle | Run::Live(_) | Run::Ending(..) => match &one.checked {
                Some(Err(why)) => (State::Setup, why.clone()),
                Some(Ok(words)) => (State::Ready, words.clone()),
                None => (State::Ready, String::new()),
            },
        }
    }

    fn asks(&self, manifest: &Manifest) -> Asks {
        let phrases = |rights: &[String],
                       list: &[Offered],
                       theirs: fn(&Manifest) -> &[Offered],
                       between: [&str; 2]| {
            rights
                .iter()
                .flat_map(|right| {
                    if right == "*" {
                        return vec![format!("everything in {}", self.app.name)];
                    }
                    let (id, other, own, list) = match self.there(right) {
                        Some((id, other, own)) => {
                            let list = other.manifest.as_ref().map_or(&[][..], |one| theirs(one));
                            (id, Some(other), own, list)
                        }
                        None => ("", None, right.as_str(), list),
                    };
                    let own = [own.to_owned()];
                    let meant = list
                        .iter()
                        .filter(|one| covers(&own, &one.id))
                        .map(|one| {
                            if one.about.is_empty() {
                                &one.id
                            } else {
                                &one.about
                            }
                        })
                        .collect::<Vec<_>>();
                    let meant = if meant.is_empty() {
                        own.iter().collect()
                    } else {
                        meant
                    };
                    let [first, then] = between;
                    let said = |about: &String| match other {
                        Some(other) => format!("{first} {}{then} {about}", other.name(id)),
                        None => about.clone(),
                    };
                    meant.into_iter().map(said).collect()
                })
                .collect()
        };
        Asks {
            runs: if manifest.is_program() {
                let with = if manifest.with.is_empty() {
                    String::new()
                } else {
                    format!(" with {}", manifest.with)
                };
                format!(
                    "Runs {}{with}. A program has all the rights of your account",
                    manifest.run
                )
            } else if manifest.is_web() {
                format!(
                    "Runs nothing. Asks {} on this PC",
                    manifest.address.trim_start_matches("http://")
                )
            } else {
                "Runs nothing".to_owned()
            },
            reads: phrases(
                &manifest.reads,
                &self.app.topics,
                |other| &other.topics,
                ["Reads from", ":"],
            ),
            does: phrases(
                &manifest.does,
                &self.acts(),
                |other| &other.acts,
                ["Uses", " to"],
            ),
        }
    }

    fn tell_mods(&mut self) {
        self.is_dirty = false;
        self.told_at = Instant::now();
        let mut mods = self
            .mods
            .iter()
            .filter(|(_, one)| !one.is_gone)
            .map(|(id, one)| {
                let asks = one
                    .manifest
                    .as_ref()
                    .map(|one| self.asks(one))
                    .unwrap_or_default();
                one.list(
                    id,
                    &self.app,
                    self.stand(id, one),
                    asks,
                    self.newer(id, one),
                )
            })
            .collect::<Vec<_>>();
        mods.extend(self.coming());
        let told = Told {
            mods,
            offers: self.offers(),
            taken: self.had.keys().cloned().collect(),
        };
        if self.told.as_ref() != Some(&told) {
            self.told = Some(told.clone());
            self.outbox.tell(Event::Mods {
                mods: told.mods,
                offers: told.offers,
                taken: told.taken,
            });
        }
    }

    pub fn is_got(one: &One) -> bool {
        one.place.kind == Kind::Got
    }

    pub fn is_personal(one: &One) -> bool {
        one.place.source == PERSONAL
    }

    pub fn after_the_end(&mut self, id: &str) {
        let Some(one) = self.mods.get_mut(id) else {
            return;
        };
        match one.then.take() {
            Some(After::Remove { reply, data }) => self.finish_removing(id, reply, data),
            Some(After::Leave) => self.finish_leaving(),
            Some(After::Nothing) | None => {}
        }
    }
}
