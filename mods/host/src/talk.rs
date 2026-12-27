use crate::api::{API, Event, Fields, Json, OpenView, Place, What as Act, json};
use crate::core::{Core, Message, Timer};
use crate::folder::not_there;
use crate::limits::time;
use crate::manifest::{covers, is_here};
use crate::one::{At, Drawn, Live, One, Run, Shown, both, offered};
use crate::program::{self, Began, End, Said, Spec, What};
use crate::sent::{Sent, unsure};
use crate::terminal::{Job, RUN};
use crate::web::Silent;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub struct Asked {
    pub mod_id: String,
    pub to: To,
    timer: At,
    waiting: Option<Arc<str>>,
    views: Option<Views>,
}

#[derive(Clone)]
enum Views {
    Whole(Value),
    Within(Value),
}

pub enum To {
    App(Option<Value>),
    Kept(String),
    Mod {
        id: String,
        number: u64,
        asked: Value,
    },
    Check(Option<Value>),
    Off,
}

pub enum Outcome {
    Said(Result<Json, String>),
    Lost(String),
    Unreached(String),
}

pub struct Pending {
    mod_id: String,
    number: u64,
    asked: Value,
    known: Option<(Fields, Fields)>,
}

#[derive(Default, PartialEq)]
pub struct Shows {
    pub widgets: Vec<String>,
    pub keys: Vec<String>,
    pub notices: bool,
    pub open: Vec<OpenView>,
}

impl Shows {
    fn of(&self, id: &str) -> Shown {
        let own = |all: &[String]| {
            all.iter()
                .filter_map(|one| one.split_once('/'))
                .filter(|(other, _)| *other == id)
                .map(|(_, name)| name.to_owned())
                .collect()
        };
        Shown {
            widgets: own(&self.widgets),
            keys: own(&self.keys),
            banners: self.notices,
            open: self
                .open
                .iter()
                .filter(|view| view.mod_id == id)
                .map(|view| view.with.clone())
                .collect(),
        }
    }
}

#[derive(Serialize)]
struct Topic<'a> {
    t: &'a str,
    topic: &'a str,
    value: &'a Json,
}

fn topic_line(topic: &str, value: &Json) -> Arc<str> {
    let t = "topic";
    program::ascii(json(&Topic { t, topic, value }).get().to_owned())
}

fn answer_line(id: &Value, answer: &Result<Json, String>) -> Arc<str> {
    #[derive(Serialize)]
    struct Answer<'a> {
        t: &'a str,
        id: &'a Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        value: Option<&'a Json>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<&'a String>,
    }
    let (value, error) = (answer.as_ref().ok(), answer.as_ref().err());
    let t = "answer";
    program::ascii(
        json(&Answer {
            t,
            id,
            value,
            error,
        })
        .get()
        .to_owned(),
    )
}

fn is_later(answer: &Json) -> bool {
    serde_json::from_str::<Value>(answer.get()).is_ok_and(|answer| answer["later"].is_string())
}

fn words(answer: &Json) -> String {
    serde_json::from_str(answer.get()).unwrap_or_default()
}

impl Core {
    pub fn start(&mut self, id: &str) {
        let number = self.next();
        let tell = self.teller(id, number);
        let Some(one) = self.mods.get(id) else {
            return;
        };
        let (Ok(manifest), source) = (one.manifest.clone(), &one.place.source) else {
            return;
        };
        let spec = Spec {
            folder: one.place.folder.clone(),
            is_got: Self::is_got(one),
            run: manifest.run.clone(),
            arguments: manifest.arguments.clone(),
            with: manifest.with.clone(),
            once: manifest.once.then(|| self.store.once(source, id)),
            data: self.store.data(source, id),
            secrets: self.secrets_of(id, one),
        };
        program::start(spec, self.limits.clone(), tell);
        if let Some(one) = self.mods.get_mut(id) {
            (one.run, one.filled) = (Run::Starting(number), one.marks());
        }
    }

    pub fn heard(&mut self, id: &str, number: u64, what: What) {
        let Some(one) = self.mods.get(id) else {
            return;
        };
        let (is_live, is_own) = match &one.run {
            Run::Live(live) => (live.number == number, live.number == number),
            Run::Ending(own, _) => (
                matches!(what, What::Said(Said::Answer(..))) && *own == number,
                *own == number,
            ),
            Run::Starting(own) => (false, *own == number),
            _ => (false, false),
        };
        match what {
            What::Log(text) => self.log_of(id, &text),
            What::Began(began) if is_own => self.began(id, number, began),
            What::Ended(end) if is_own => self.ended(id, end),
            What::Said(said) if is_live => self.said_by(id, number, said),
            What::Showed(place) if is_live => self.showed(id, place),
            What::CaughtUp if is_live => {
                if let Some(one) = self.mods.get_mut(id) {
                    for line in std::mem::take(&mut one.held).into_values() {
                        one.say(line);
                    }
                }
            }
            _ => {}
        }
    }

    fn hello(&self, id: &str, one: &One) -> Option<Value> {
        let manifest = one.manifest.as_ref().ok()?;
        let mut hello = self.app.hello.clone();
        let mut acts = both(&self.app.acts, &manifest.does);
        acts.extend(both(&self.common(), &manifest.does));
        let own = json!({
            "t": "hello",
            "api": API,
            "app": {"id": self.app.id, "name": self.app.name, "version": self.app.version},
            "folder": self.store.data(&one.place.source, id),
            "settings": one.settings(),
            "topics": both(&self.app.topics, &manifest.reads),
            "acts": acts,
            "shows": self.app.shows,
            "language": self.app.language,
            "limits": {"view": self.limits.view},
        });
        if let Value::Object(own) = own {
            hello.extend(own);
        }
        if let Some(carried) = self.carried(id) {
            hello.insert("carried".to_owned(), carried);
        }
        Some(hello.into())
    }

    fn began(&mut self, id: &str, number: u64, began: Began) {
        let Some(one) = self.mods.get_mut(id) else {
            return;
        };
        one.secrets = began.secrets;
        one.secrets.retain(|key, _| one.values.contains_key(key));
        let is_filled = one.filled == one.marks();
        if matches!(one.run, Run::Ending(..)) {
            one.run = Run::Ending(number, Some(began.tree));
            if !self.is_closing {
                self.after(self.limits.off, Timer::Kill(id.to_owned(), number));
            }
            return;
        }
        one.run = Run::Live(Live {
            number,
            out: began.out,
            tree: began.tree,
            views: began.views,
            since: Instant::now(),
        });
        one.trouble = None;
        let is_checked = std::mem::take(&mut one.check_after_start);
        let Some(one) = self.mods.get(id) else {
            return;
        };
        if let Some(hello) = self.hello(id, one) {
            one.say(program::line(&hello));
        }
        if !is_filled {
            self.read_secrets(id);
        }
        self.say_shown(id);
        let waiting = self
            .asked
            .iter_mut()
            .filter(|(_, asked)| asked.mod_id == id)
            .filter_map(|(number, asked)| Some((*number, asked.waiting.take()?)))
            .collect::<Vec<_>>();
        for (number, line) in waiting {
            self.send_asked(id, number, line);
        }
        if is_checked {
            self.ask(id, "check", Fields::new(), To::Check(None));
        }
        self.is_dirty = true;
    }

    fn ended(&mut self, id: &str, end: End) {
        let Some(one) = self.mods.get_mut(id) else {
            return;
        };
        let name = one.name(id).to_owned();
        let (was_ending, since) = match std::mem::take(&mut one.run) {
            Run::Live(live) => (false, Some(live.since)),
            Run::Ending(..) => (true, None),
            _ => (false, None),
        };
        let lit = std::mem::take(&mut one.lights) != Value::Null;
        let asking = !std::mem::take(&mut one.asking).is_empty();
        one.watching.clear();
        one.held.clear();
        one.topics.clear();
        one.drawn.clear();
        one.secrets.clear();
        if since.is_some_and(|since| since.elapsed() >= time(self.limits.pause_reset)) {
            one.pause = self.limits.pause_first;
        }
        let is_done = was_ending || !(one.on || one.leaving.is_some());
        let mut why = format!("{name} stopped");
        if !is_done {
            let pause = one.pause;
            one.pause = (pause * 2).min(self.limits.pause_longest);
            let again = |core: &mut Self| core.after(pause, Timer::Again(id.to_owned()));
            let run = match end {
                End::Missing => Run::Missing,
                End::Held => {
                    let app = self.on_elsewhere(id);
                    let app = app.as_deref().unwrap_or("another app");
                    why = format!("On in {app}. Switch it off there first");
                    Run::Held(again(self))
                }
                End::NotStarted(reason) => {
                    why = format!("{name} could not be started: {reason}");
                    self.log_of(id, &why);
                    Run::Paused(again(self))
                }
                End::Stopped => {
                    self.log_of(id, &why);
                    Run::Paused(again(self))
                }
            };
            if let Some(one) = self.mods.get_mut(id) {
                one.trouble = Some(match run {
                    Run::Paused(_) => format!("{why}. It is started again by itself"),
                    _ => why.clone(),
                });
                one.run = run;
            }
        }
        if lit {
            self.tell_lights(id);
        }
        if asking {
            self.tell_notices();
        }
        self.tell_wants();
        self.pending.retain(|_, pending| pending.mod_id != id);
        let is_over = self.mods.get(id).is_none_or(|one| {
            one.is_gone
                || matches!(one.run, Run::Missing | Run::Held(_))
                || !(one.is_on() || one.leaving.is_some())
        });
        let lost = self
            .asked
            .iter()
            .filter(|(_, asked)| asked.mod_id == id && (asked.waiting.is_none() || is_over))
            .map(|(number, _)| *number)
            .collect::<Vec<_>>();
        for number in lost {
            let was_sent = self
                .asked
                .get(&number)
                .is_some_and(|asked| asked.waiting.is_none());
            self.finish(
                number,
                if was_sent {
                    Outcome::Lost(why.clone())
                } else {
                    Outcome::Unreached(why.clone())
                },
            );
        }
        self.tidy_when_still(id);
        self.after_the_end(id);
        self.settle(id);
        self.finish_leaving();
    }

    pub fn ask_for_app(&mut self, id: &str, what: &str, fields: Fields, reply: Option<Value>) {
        self.ask(id, what, fields, To::App(reply));
    }

    pub fn ask(&mut self, id: &str, what: &str, mut fields: Fields, to: To) {
        let number = self.next();
        let why = match self.mods.get(id) {
            None => Some(not_there(id)),
            Some(one) if !one.is_on() && !matches!(to, To::Off) => {
                Some(format!("{} is switched off", one.name(id)))
            }
            Some(one) if one.web.is_some() => Some(format!("{} cannot do {what}", one.name(id))),
            Some(one) => match &one.run {
                Run::Missing | Run::Held(_) => one.trouble.clone(),
                _ => self.reason_against(one).map(|(_, why)| why),
            },
        };
        fields.insert("t".to_owned(), "ask".into());
        fields.insert("id".to_owned(), number.into());
        fields.insert("what".to_owned(), what.into());
        let with = || fields.get("with").cloned().unwrap_or_default();
        let views = match what {
            "open" => Some(Views::Whole(with())),
            "press" => Some(Views::Within(with())),
            _ => None,
        };
        let line = program::line(&fields.into());
        let why = why.or_else(|| {
            (line.len() as u64 > self.limits.line).then(|| "That is too long".to_owned())
        });
        if let Some(why) = why {
            return self.pass_on(id, to, Outcome::Unreached(why));
        }
        let is_last = matches!(to, To::Off);
        let timer = self.after(self.limits.start, Timer::Asked(number));
        self.asked.insert(
            number,
            Asked {
                mod_id: id.to_owned(),
                to,
                timer,
                waiting: None,
                views,
            },
        );
        let is_there = self
            .mods
            .get(id)
            .is_some_and(|one| one.live().is_some() && (is_last || one.leaving.is_none()));
        if is_there {
            self.send_asked(id, number, line);
        } else {
            if let Some(asked) = self.asked.get_mut(&number) {
                asked.waiting = Some(line);
            }
            self.settle(id);
        }
    }

    fn send_asked(&mut self, id: &str, number: u64, line: Arc<str>) {
        let Some(asked) = self.asked.get(&number) else {
            return;
        };
        let (old, patience) = match asked.to {
            To::Off => (asked.timer, self.limits.off),
            _ => (asked.timer, self.limits.answer),
        };
        self.cancel(Some(old));
        let timer = self.after(patience, Timer::Asked(number));
        if let Some(asked) = self.asked.get_mut(&number) {
            asked.timer = timer;
        }
        if let Some(one) = self.mods.get(id) {
            one.say(line);
        }
    }

    pub fn unanswered(&mut self, number: u64) {
        let Some(asked) = self.asked.get(&number) else {
            return;
        };
        let one = self.mods.get(&asked.mod_id);
        let name = one.map_or(&*asked.mod_id, |one| one.name(&asked.mod_id));
        let outcome = if asked.waiting.is_some() {
            let trouble = one.and_then(|one| one.trouble.clone());
            Outcome::Unreached(trouble.unwrap_or_else(|| format!("{name} did not start in time")))
        } else {
            Outcome::Lost(format!("{name} did not answer"))
        };
        self.finish(number, outcome);
    }

    fn finish(&mut self, number: u64, outcome: Outcome) {
        let Some(asked) = self.asked.remove(&number) else {
            return;
        };
        self.cancel(Some(asked.timer));
        self.pass_on(&asked.mod_id, asked.to, outcome);
        self.rest(&asked.mod_id);
    }

    fn pass_on(&mut self, id: &str, to: To, outcome: Outcome) {
        match to {
            To::App(reply) => self.answer(reply, plainly(outcome)),
            To::Kept(name) => self.kept(&name, outcome),
            To::Mod { id, number, asked } => {
                self.answer_mod(&id, number, &asked, &plainly(outcome));
            }
            To::Check(reply) => {
                let answer = match outcome {
                    Outcome::Said(answer) => {
                        let checked = answer.as_ref().map(words).map_err(Clone::clone);
                        if let Some(one) = self.mods.get_mut(id) {
                            one.checked = Some(checked);
                            self.is_dirty = true;
                        }
                        answer
                    }
                    other => plainly(other),
                };
                self.answer(reply, answer);
            }
            To::Off => {
                let trouble = match outcome {
                    Outcome::Said(answer) => answer.err(),
                    Outcome::Lost(why) => Some(format!(
                        "{why}, so what it changed on this PC may still be there"
                    )),
                    Outcome::Unreached(why) => Some(why),
                };
                self.parted(id, trouble);
            }
        }
    }

    fn answer_mod(&self, id: &str, number: u64, asked: &Value, answer: &Result<Json, String>) {
        if let Some(one) = self.mods.get(id)
            && let Some(live) = one.live().filter(|live| live.number == number)
        {
            let unread = live.out.say(answer_line(asked, answer));
            if unread >= self.limits.deaf {
                live.tree.end();
            }
            if unread == self.limits.deaf {
                self.log_of(id, "asked without reading the answers, so it was ended");
            }
        }
    }

    pub fn check(&mut self, id: &str, reply: Option<Value>) {
        let Some(one) = self.mods.get_mut(id) else {
            return self.answer(reply, Err(not_there(id)));
        };
        if one.web.is_some() && one.is_on() {
            return self.read_state(id, Some(reply));
        }
        self.at_once(id);
        self.ask(id, "check", Fields::new(), To::Check(reply));
    }

    pub fn at_once(&mut self, id: &str) {
        let Some(one) = self.mods.get_mut(id) else {
            return;
        };
        let again = match one.run {
            Run::Paused(at) | Run::Held(at) => Some(at),
            Run::Missing => None,
            _ => return,
        };
        one.run = Run::Idle;
        self.cancel(again);
    }

    pub fn press(&mut self, id: &str, rest: Fields, reply: Option<Value>) {
        let Some(name) = rest.get("once").and_then(Value::as_str).map(str::to_owned) else {
            return self.ask(id, "press", rest, To::App(reply));
        };
        if let Some(waiting) = self.under_way.get_mut(&name) {
            waiting.push(reply);
            return;
        }
        let limits = self.limits.clone();
        let sent = match self.sent.take() {
            Some(sent) => Ok(sent),
            None => Sent::open(self.store.sent(&self.app.id)),
        };
        let written = sent.and_then(|sent| {
            let sent = self.sent.insert(sent);
            match sent.look(&name, &limits) {
                Some(answer) => Ok(Some(answer)),
                None => sent.ask(&name).map(|()| None),
            }
        });
        match written {
            Ok(Some(answer)) => self.answer(reply, answer),
            Ok(None) => {
                self.under_way.insert(name.clone(), vec![reply]);
                self.ask(id, "press", rest, To::Kept(name));
            }
            Err(error) => self.answer(
                reply,
                Err(format!(
                    "Nothing was sent, because it could not be written down: {error}"
                )),
            ),
        }
    }

    fn kept(&mut self, name: &str, outcome: Outcome) {
        let limits = self.limits.clone();
        let Some(sent) = &mut self.sent else {
            return;
        };
        let (written, answer) = match outcome {
            Outcome::Said(Ok(answer)) if is_later(&answer) => (sent.forget(name), Ok(answer)),
            Outcome::Said(answer) => (sent.answer(name, &answer, &limits), answer),
            Outcome::Lost(_) => (Ok(()), Ok(unsure())),
            Outcome::Unreached(why) => (sent.forget(name), Err(why)),
        };
        if let Err(error) = written {
            self.log(format!(
                "The answer to a kept text was not written down: {error}"
            ));
        }
        for reply in self.under_way.remove(name).unwrap_or_default() {
            self.answer(reply, answer.clone());
        }
    }

    pub fn key(&mut self, id: &str, rest: Fields, reply: Option<Value>) {
        let Some(one) = self.mods.get(id) else {
            return self.answer(reply, Err(not_there(id)));
        };
        let key = rest
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let (Ok(manifest), name) = (one.manifest.clone(), one.name(id).to_owned()) else {
            return self.answer(reply, Err(not_there(id)));
        };
        if !manifest.keys.iter().any(|one| one.id == key) {
            return self.answer(reply, Err(format!("{name} has no key {key}")));
        }
        match one.web.clone() {
            Some(web) if one.is_on() => {
                let (limits, inbox, number) =
                    (self.limits.clone(), self.inbox.clone(), self.next());
                self.asked.insert(
                    number,
                    Asked {
                        mod_id: id.to_owned(),
                        to: To::App(reply),
                        timer: (Instant::now(), number),
                        waiting: None,
                        views: None,
                    },
                );
                thread::spawn(move || {
                    let answer = web.ask(&limits, &manifest.press, Some(&key), limits.answer);
                    inbox.put(Message::Pressed(number, answer));
                });
            }
            _ => self.ask(id, "key", rest, To::App(reply)),
        }
    }

    pub fn pressed(&mut self, number: u64, answer: Result<Value, Silent>) {
        let Some(id) = self.asked.get(&number).map(|asked| asked.mod_id.clone()) else {
            return;
        };
        let name = self
            .mods
            .get(&id)
            .map_or(&*id, |one| one.name(&id))
            .to_owned();
        let outcome = match answer {
            Ok(value) => Outcome::Said(match (value["Error"].as_str(), value.get("Say")) {
                (Some(why), _) => Err(why.to_owned()),
                (None, Some(say)) => Ok(json(say)),
                (None, None) => Ok(json(&value)),
            }),
            Err(silent) => Outcome::Lost(silent.words(&name)),
        };
        self.finish(number, outcome);
        self.look_at(&id);
    }

    pub fn tell(&mut self, id: &str, path: &str, text: Option<String>, reply: Option<Value>) {
        let Some(one) = self.mods.get(id) else {
            return self.answer(reply, Err(not_there(id)));
        };
        let name = one.name(id).to_owned();
        let (Some(web), true, Ok(manifest)) = (one.web.clone(), one.is_on(), &one.manifest) else {
            return self.answer(
                reply,
                Err(format!(
                    "{name} is no app that answers here, or it is switched off"
                )),
            );
        };
        let is_named = !path.is_empty()
            && ([&manifest.state, &manifest.press]
                .iter()
                .any(|one| *one == path)
                || manifest.more.values().any(|value| names(value, path))
                || manifest
                    .extras
                    .get(&self.app.id)
                    .is_some_and(|value| names(value, path)));
        if !is_named {
            return self.answer(
                reply,
                Err(format!(
                    "{name} does not name the path {path} in its mod.json"
                )),
            );
        }
        let (limits, inbox, path) = (self.limits.clone(), self.inbox.clone(), path.to_owned());
        thread::spawn(move || {
            let answer = web
                .ask(&limits, &path, text.as_deref(), limits.answer)
                .map_err(|silent| silent.words(&name));
            inbox.put(Message::Told(reply, answer));
        });
    }

    pub fn look_at(&mut self, id: &str) {
        let is_asked = self.mods.get(id).is_some_and(|one| {
            one.web.is_some()
                && one.is_on()
                && self.reason_against(one).is_none()
                && one.manifest.as_ref().is_ok_and(|one| !one.state.is_empty())
        });
        if is_asked {
            self.read_state(id, None);
        }
    }

    pub fn read_state(&mut self, id: &str, reply: Option<Option<Value>>) {
        let Some(one) = self.mods.get(id).filter(|one| one.is_on()) else {
            return;
        };
        let (Some(web), Ok(manifest)) = (one.web.clone(), one.manifest.clone()) else {
            return;
        };
        if manifest.state.is_empty() {
            return self.answer(reply.flatten(), Ok(json("Ready")));
        }
        if !web.begin() && reply.is_none() {
            return;
        }
        let (limits, inbox, id) = (self.limits.clone(), self.inbox.clone(), id.to_owned());
        thread::spawn(move || {
            let state = web.ask(&limits, &manifest.state, None, limits.state);
            web.end();
            inbox.put(Message::State(id, reply, state));
        });
    }

    pub fn state_read(
        &mut self,
        id: &str,
        reply: Option<Option<Value>>,
        state: Result<Value, Silent>,
    ) {
        let Some(one) = self.mods.get_mut(id).filter(|one| one.is_on()) else {
            let name = self.mods.get(id).map_or(id, |one| one.name(id));
            let why = format!("{name} is switched off");
            return self.answer(reply.flatten(), Err(why));
        };
        let name = one.name(id).to_owned();
        let (lights, answered) = match state {
            Ok(state) => (state, Ok(())),
            Err(silent) => (Value::Null, Err(silent)),
        };
        let answer = match &answered {
            Ok(()) => Ok(json("Ready")),
            Err(silent) => Err(silent.words(&name)),
        };
        let is_new = std::mem::replace(&mut one.lights, lights) != one.lights;
        if one.answered.as_ref() != Some(&answered) {
            (one.answered, self.is_dirty) = (Some(answered), true);
        }
        if !one.shown.keys.is_empty() && !one.is_polled {
            one.is_polled = true;
            self.after(self.limits.state_every, Timer::State(id.to_owned()));
        }
        if is_new {
            self.tell_lights(id);
        }
        if let Some(reply) = reply {
            self.answer(reply, answer);
        }
    }

    pub fn show(&mut self, shows: Shows) {
        if self.shows != shows {
            self.shows = shows;
            for id in self.mods.keys().cloned().collect::<Vec<_>>() {
                self.watch_shown(&id);
            }
        }
    }

    pub fn watch_shown(&mut self, id: &str) {
        let shown = self.shows.of(id);
        let Some(one) = self.mods.get_mut(id).filter(|one| one.shown != shown) else {
            return;
        };
        let views = one.live().map(|live| live.views.clone());
        one.drawn.retain(|drawn| {
            let is_open = match &drawn.place {
                Place::Widget(_) => true,
                Place::With(with) => shown.open.contains(with),
            };
            if let Some(views) = views.as_ref().filter(|_| !is_open) {
                views.take(&drawn.place);
            }
            is_open
        });
        let had_keys = !std::mem::replace(&mut one.shown, shown).keys.is_empty();
        let has_keys = !one.shown.keys.is_empty();
        self.say_shown(id);
        if has_keys && !had_keys {
            self.look_at(id);
        }
        self.rest(id);
        self.settle(id);
    }

    fn say_shown(&self, id: &str) {
        if let Some(one) = self.mods.get(id) {
            let Shown {
                widgets,
                keys,
                banners,
                open,
            } = &one.shown;
            one.say(program::line(&json!({
                "t": "shown",
                "widgets": widgets,
                "banners": banners,
                "keys": keys,
                "open": open,
                "topics": one.watched,
            })));
        }
    }

    fn rest(&mut self, id: &str) {
        let is_busy = self.asked.values().any(|asked| asked.mod_id == id);
        let Some(one) = self.mods.get_mut(id) else {
            return;
        };
        let old = one.linger.take();
        if one.live().is_some()
            && one.manifest.as_ref().is_ok_and(|one| one.only_shown)
            && !is_busy
            && !one.is_in_use()
        {
            let at = self.after(self.limits.linger, Timer::Linger(id.to_owned()));
            if let Some(one) = self.mods.get_mut(id) {
                one.linger = Some(at);
            }
        }
        self.cancel(old);
    }

    fn said_by(&mut self, id: &str, number: u64, said: Said) {
        match said {
            Said::Answer(asked, answer) => {
                self.carried_over(id);
                let Some(views) = self
                    .asked
                    .get(&asked)
                    .filter(|asked| asked.mod_id == id)
                    .map(|asked| asked.views.clone())
                else {
                    return;
                };
                let answer = match views {
                    Some(views) => answer.map(|answer| self.viewed(id, views, answer)),
                    None => answer,
                };
                self.finish(asked, Outcome::Said(answer));
            }
            Said::Asking(mut asking) => {
                for notice in &mut asking {
                    notice["mod"] = id.into();
                }
                if let Some(one) = self.mods.get_mut(id).filter(|one| one.asking != asking) {
                    one.asking = asking;
                    self.tell_notices();
                }
            }
            Said::State(state) => {
                if let Some(one) = self.mods.get_mut(id).filter(|one| one.lights != state) {
                    one.lights = state;
                    self.tell_lights(id);
                }
            }
            Said::Watch(topics) => self.watched(id, topics),
            Said::Topic(topic, value) => self.mod_topic(id, &topic, value),
            Said::Read {
                id: asked,
                topics,
                fresh,
            } => self.read_for(id, number, asked, topics, fresh),
            Said::Do(asked, act) => self.act_for(id, number, asked, act),
            Said::Other(mut fields) => {
                let Some(asked) = fields.remove("id") else {
                    return self.outbox.tell(Event::Other {
                        mod_id: id.to_owned(),
                        said: fields,
                    });
                };
                let t = match fields.remove("t") {
                    Some(Value::String(t)) => t,
                    _ => String::new(),
                };
                if let Some(id_of_event) = self.pend(id, number, asked, None) {
                    self.outbox.tell(Event::Do {
                        id: id_of_event,
                        mod_id: id.to_owned(),
                        what: Act::T(t),
                        rest: fields,
                    });
                }
            }
        }
    }

    fn pend(
        &mut self,
        id: &str,
        number: u64,
        asked: Value,
        known: Option<(Fields, Fields)>,
    ) -> Option<u64> {
        let waiting = self.pending.values().filter(|one| one.mod_id == id).count();
        if waiting as u64 >= self.limits.unread {
            let why = format!(
                "{} has not answered the questions before this one",
                self.app.name
            );
            self.answer_mod(id, number, &asked, &Err(why));
            return None;
        }
        let event = self.next();
        self.pending.insert(
            event,
            Pending {
                mod_id: id.to_owned(),
                number,
                asked,
                known,
            },
        );
        Some(event)
    }

    pub fn done(&mut self, number: u64, answer: Result<Value, String>) {
        let Some(pending) = self.pending.remove(&number) else {
            return;
        };
        let answer = answer.and_then(|mut value| {
            if let Some((values, off)) = pending.known {
                if !value.is_object() {
                    return Err(format!("{} did not answer with values", self.app.name));
                }
                for (name, known) in [("values", values), ("off", off)] {
                    if !value[name].is_object() {
                        value[name] = json!({});
                    }
                    if let Value::Object(all) = &mut value[name] {
                        all.extend(known);
                    }
                }
            }
            Ok(json(&value))
        });
        self.answer_mod(&pending.mod_id, pending.number, &pending.asked, &answer);
    }

    fn read_for(&mut self, id: &str, number: u64, asked: Value, topics: Vec<String>, fresh: bool) {
        let reads = match self.mods.get(id).map(|one| &one.manifest) {
            Some(Ok(manifest)) => manifest.reads.clone(),
            _ => return,
        };
        let (mut values, mut off, mut open) = (Fields::new(), Fields::new(), Vec::new());
        for topic in topics {
            if !covers(&reads, &topic) {
                off.insert(topic, "mod.json does not ask to read this".into());
            } else if let Some((other_id, other, own)) = self.there(&topic) {
                match other.topics.get(own) {
                    Some(value) => {
                        let value = serde_json::from_str(value.get()).unwrap_or_default();
                        values.insert(topic, value);
                    }
                    None => {
                        let why = format!("{} says nothing about it now", other.name(other_id));
                        off.insert(topic, why.into());
                    }
                }
            } else if !topic.contains('/') && offered(&self.app.topics, &topic) {
                open.push(topic);
            } else {
                off.insert(
                    topic,
                    format!("{} does not have this", self.app.name).into(),
                );
            }
        }
        if open.is_empty() {
            let answer = Ok(json(&json!({"values": values, "off": off})));
            return self.answer_mod(id, number, &asked, &answer);
        }
        if let Some(event) = self.pend(id, number, asked, Some((values, off))) {
            self.outbox.tell(Event::Read {
                id: event,
                mod_id: id.to_owned(),
                topics: open,
                fresh,
            });
        }
    }

    fn act_for(&mut self, id: &str, number: u64, asked: Value, act: Fields) {
        if let Err(why) = self.act_or_not(id, number, &asked, act) {
            self.answer_mod(id, number, &asked, &Err(why));
        }
    }

    fn act_or_not(
        &mut self,
        id: &str,
        number: u64,
        asked: &Value,
        mut act: Fields,
    ) -> Result<(), String> {
        let does = match self.mods.get(id).map(|one| &one.manifest) {
            Some(Ok(manifest)) => &manifest.does,
            _ => return Ok(()),
        };
        let name = act
            .remove("act")
            .and_then(|name| name.as_str().map(str::to_owned))
            .ok_or("act is missing. It names what to do")?;
        if !covers(does, &name) {
            return Err(format!("mod.json does not ask to do {name}"));
        }
        if let Some((other_id, own)) = name.split_once('/') {
            if other_id == id {
                return Err("A mod cannot ask itself".to_owned());
            }
            let other = self.mods.get(other_id).ok_or_else(|| not_there(other_id))?;
            if other.offers(|one| &one.acts, own).is_none() {
                return Err(format!("{} cannot do {own}", other.name(other_id)));
            }
            if let Some(field) = ["id", "t", "what", "from"]
                .iter()
                .find(|field| act.contains_key(**field))
            {
                return Err(format!(
                    "{field} is a name the host uses itself. Call the field something else"
                ));
            }
            act.insert("act".to_owned(), own.into());
            act.insert("from".to_owned(), id.into());
            let to = To::Mod {
                id: id.to_owned(),
                number,
                asked: asked.clone(),
            };
            self.ask(other_id, "do", act, to);
            return Ok(());
        }
        if name == "open"
            && !act
                .get("link")
                .and_then(Value::as_str)
                .is_some_and(|link| link.starts_with("https://") || is_here(link))
        {
            return Err(
                "link has to start with https://, or with http://localhost: and a port".to_owned(),
            );
        }
        if !offered(&self.acts(), &name) {
            return Err(format!("{} cannot do {name}", self.app.name));
        }
        if name == RUN {
            let job = Job::read(&act)?;
            if !offered(&self.app.acts, RUN) {
                job.open()?;
                self.answer_mod(id, number, asked, &Ok(json(&())));
                return Ok(());
            }
        }
        if let Some(event) = self.pend(id, number, asked.clone(), None) {
            self.outbox.tell(Event::Do {
                id: event,
                mod_id: id.to_owned(),
                what: Act::Act(name),
                rest: act,
            });
        }
        Ok(())
    }

    fn watched(&mut self, id: &str, topics: BTreeMap<String, u64>) {
        let Some(one) = self.mods.get_mut(id) else {
            return;
        };
        let reads = match &one.manifest {
            Ok(manifest) => manifest.reads.clone(),
            Err(_) => return,
        };
        let (allowed, refused) = topics
            .into_iter()
            .partition::<BTreeMap<_, _>, _>(|(topic, _)| covers(&reads, topic));
        let old = std::mem::replace(&mut one.watching, allowed);
        let fresh = one
            .watching
            .keys()
            .filter(|topic| !old.contains_key(*topic))
            .cloned()
            .collect::<Vec<_>>();
        for topic in refused.into_keys() {
            self.log_of(id, &format!("mod.json does not ask to read {topic}"));
        }
        for topic in fresh {
            let value = match self.there(&topic) {
                Some((_, other, own)) => other.topics.get(own),
                None => self.topics.get(&topic),
            };
            if let Some(line) = value.map(|value| topic_line(&topic, value)) {
                self.pass_topic(id, &topic, &line);
            }
        }
        self.tell_wants();
    }

    fn pass_topic(&mut self, id: &str, topic: &str, line: &Arc<str>) {
        if let Some(one) = self.mods.get_mut(id) {
            if one
                .live()
                .is_some_and(|live| live.out.follows(self.limits.unread))
            {
                one.say(line.clone());
            } else {
                one.held.insert(topic.to_owned(), line.clone());
            }
        }
    }

    fn pass_to_all(&mut self, topic: &str, value: &Json) {
        let line = topic_line(topic, value);
        if line.len() as u64 > self.limits.line {
            return self.log(format!("{topic} is too long for a mod"));
        }
        let watching = self
            .mods
            .iter()
            .filter(|(_, one)| one.watching.contains_key(topic))
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for id in watching {
            self.pass_topic(&id, topic, &line);
        }
    }

    pub fn app_topic(&mut self, topic: String, value: &Value) {
        let value = json(value);
        if self.wants.contains_key(&topic)
            && self
                .topics
                .get(&topic)
                .is_none_or(|old| old.get() != value.get())
        {
            self.pass_to_all(&topic, &value);
            self.topics.insert(topic, value);
        }
    }

    fn mod_topic(&mut self, id: &str, topic: &str, value: Json) {
        let Some(one) = self.mods.get_mut(id) else {
            return;
        };
        if one.offers(|one| &one.topics, topic).is_none() {
            return self.log_of(id, &format!("mod.json does not offer the topic {topic}"));
        }
        if one
            .topics
            .get(topic)
            .is_none_or(|old| old.get() != value.get())
        {
            one.topics.insert(topic.to_owned(), value.clone());
            self.pass_to_all(&format!("{id}/{topic}"), &value);
        }
    }

    fn tell_watched(&mut self) {
        let mut watched = BTreeMap::<String, BTreeSet<String>>::new();
        for topic in self.mods.values().flat_map(|one| one.watching.keys()) {
            if let Some((id, own)) = topic.split_once('/') {
                watched
                    .entry(id.to_owned())
                    .or_default()
                    .insert(own.to_owned());
            }
        }
        let mut changed = Vec::new();
        for (id, one) in &mut self.mods {
            let mut watched = watched.remove(id).unwrap_or_default();
            watched.retain(|topic| one.offers(|one| &one.topics, topic).is_some());
            let watched = watched.into_iter().collect::<Vec<_>>();
            if one.watched != watched {
                one.watched = watched;
                changed.push(id.clone());
            }
        }
        for id in changed {
            self.say_shown(&id);
            self.rest(&id);
            self.settle(&id);
        }
    }

    fn tell_wants(&mut self) {
        self.tell_watched();
        let mut wants = BTreeMap::new();
        for (topic, every) in self.mods.values().flat_map(|one| &one.watching) {
            if !topic.contains('/') && offered(&self.app.topics, topic) {
                wants
                    .entry(topic.clone())
                    .and_modify(|least: &mut u64| *least = (*least).min(*every))
                    .or_insert(*every);
            }
        }
        if self.wants != wants {
            self.topics.retain(|topic, _| wants.contains_key(topic));
            self.wants.clone_from(&wants);
            self.outbox.tell(Event::Wants { topics: wants });
        }
    }

    fn tell_notices(&self) {
        let notices = self
            .mods
            .values()
            .flat_map(|one| one.asking.clone())
            .collect();
        self.outbox.tell(Event::Notices { notices });
    }

    pub fn tell_lights(&self, id: &str) {
        if let Some(one) = self.mods.get(id) {
            self.outbox.tell(Event::Lights {
                mod_id: id.to_owned(),
                keys: one
                    .manifest
                    .iter()
                    .flat_map(|manifest| &manifest.keys)
                    .filter(|key| !key.on.is_empty())
                    .map(|key| {
                        (
                            key.id.clone(),
                            one.lights.get(&key.on) == Some(&Value::Bool(true)),
                        )
                    })
                    .collect(),
                state: one.lights.clone(),
            });
        }
    }

    pub fn said(&self, id: &str, text: String, bad: bool) {
        self.outbox.tell(Event::Said {
            mod_id: id.to_owned(),
            text,
            bad,
        });
    }

    fn showed(&mut self, id: &str, place: Place) {
        self.carried_over(id);
        let Some(one) = self.mods.get_mut(id) else {
            return;
        };
        let is_known = match &place {
            Place::Widget(widget) => one.manifest.iter().any(|one| one.widgets.contains(widget)),
            Place::With(with) => one.shown.open.contains(with),
        };
        if !is_known {
            if let Some(live) = one.live() {
                live.views.take(&place);
            }
            if let Place::Widget(widget) = place {
                self.log_of(id, &format!("mod.json has no widget {widget}"));
            }
            return;
        }
        let pause = Duration::from_secs(1) / self.limits.views.max(1) as u32;
        let due = match one.drawn.iter_mut().find(|drawn| drawn.place == place) {
            None => None,
            Some(drawn) if drawn.is_waiting => return,
            Some(drawn) => {
                let left = pause.saturating_sub(drawn.at.elapsed());
                drawn.is_waiting = !left.is_zero();
                drawn.is_waiting.then_some(left)
            }
        };
        match due {
            Some(left) => {
                let at = (Instant::now() + left, self.next());
                self.timers.insert(at, Timer::Drawn(id.to_owned()));
            }
            None => self.draw(id, place),
        }
    }

    pub fn draw_waiting(&mut self, id: &str) {
        let pause = Duration::from_secs(1) / self.limits.views.max(1) as u32;
        let due = self
            .mods
            .get(id)
            .iter()
            .flat_map(|one| &one.drawn)
            .filter(|drawn| drawn.is_waiting && drawn.at.elapsed() >= pause)
            .map(|drawn| drawn.place.clone())
            .collect::<Vec<_>>();
        for place in due {
            self.draw(id, place);
        }
    }

    fn viewed(&mut self, id: &str, views: Views, answer: Json) -> Json {
        if let Some(one) = self.mods.get_mut(id) {
            for drawn in &mut one.drawn {
                if matches!(drawn.place, Place::With(_)) {
                    drawn.view = None;
                }
            }
        }
        match views {
            Views::Whole(with) => self.within_limit(id, &Place::With(with), answer),
            Views::Within(_) if answer.get().len() as u64 <= self.limits.view => answer,
            Views::Within(with) => {
                let Ok(mut parts) = serde_json::from_str::<BTreeMap<String, Json>>(answer.get())
                else {
                    return answer;
                };
                if let Some(view) = parts.remove("view") {
                    let view = self.within_limit(id, &Place::With(with), view);
                    parts.insert("view".to_owned(), view);
                }
                json(&parts)
            }
        }
    }

    fn within_limit(&self, id: &str, place: &Place, view: Json) -> Json {
        let limit = self.limits.view;
        if view.get().len() as u64 <= limit {
            return view;
        }
        let mut refused =
            json!({"t": "refused", "why": format!("A view can have {limit} bytes here")});
        if let (Value::Object(refused), Value::Object(place)) = (&mut refused, json!(place)) {
            refused.extend(place);
        }
        if let Some(one) = self.mods.get(id) {
            one.say(program::line(&refused));
        }
        json(&json!({"problem": "Too long to show here"}))
    }

    fn draw(&mut self, id: &str, place: Place) {
        let Some(one) = self.mods.get_mut(id) else {
            return;
        };
        let Some(view) = one.live().and_then(|live| live.views.take(&place)) else {
            return;
        };
        let view = self.within_limit(id, &place, view);
        let Some(one) = self.mods.get_mut(id) else {
            return;
        };
        let at = one.drawn.iter().position(|drawn| drawn.place == place);
        let at = at.unwrap_or_else(|| {
            one.drawn.push(Drawn {
                place: place.clone(),
                view: None,
                at: Instant::now(),
                is_waiting: false,
            });
            one.drawn.len() - 1
        });
        let drawn = &mut one.drawn[at];
        (drawn.at, drawn.is_waiting) = (Instant::now(), false);
        let is_new = drawn
            .view
            .as_ref()
            .is_none_or(|old| old.get() != view.get());
        drawn.view = Some(view.clone());
        if is_new {
            self.outbox.tell(Event::View {
                mod_id: id.to_owned(),
                place,
                view,
            });
        }
    }
}

fn plainly(outcome: Outcome) -> Result<Json, String> {
    match outcome {
        Outcome::Said(answer) => answer,
        Outcome::Lost(why) | Outcome::Unreached(why) => Err(why),
    }
}

fn names(value: &Value, path: &str) -> bool {
    match value {
        Value::String(text) => text == path,
        Value::Array(items) => items.iter().any(|item| names(item, path)),
        Value::Object(fields) => fields.values().any(|field| names(field, path)),
        _ => false,
    }
}
