use crate::views;
use graphite_mods::{App, Event, Host, Listed, Manifest, Offered, Request};
use serde_json::{Map, Value, json};
use std::collections::VecDeque;
use std::io::BufRead;
use std::path::Path;
use std::sync::mpsc::{Sender, channel};
use std::{env, fs, io, process, thread};

const HELP: &str = "\
What you can type:
  key <name>              press a key
  press <json>            press what a view names, such as press {\"throw\": true}
  open <json>             open what a view names
  set <setting> <value>   change a setting. true and false for a switch
  topic <name> <json>     say something new on a topic it reads
  check                   ask how it stands
  done <json>             answer the oldest thing it asked for
  fail <text>             refuse the oldest thing it asked for
  { ... }                 any request of the standard, as JSON
  quit                    switch it off and end";

enum Heard {
    Event(Box<Event>),
    Typed(String),
    Ended,
}

struct Trial {
    host: Host,
    id: String,
    switches: Vec<String>,
    questions: VecDeque<u64>,
    open: u64,
    is_turned: bool,
    is_ending: bool,
    words: String,
}

fn offered(names: &[String]) -> Vec<Offered> {
    names
        .iter()
        .filter(|name| !name.contains('/') && *name != "*")
        .map(|id| Offered {
            id: id.clone(),
            about: String::new(),
        })
        .collect()
}

fn json_or_text(text: &str) -> Value {
    if text.is_empty() {
        return Value::Null;
    }
    serde_json::from_str(text).unwrap_or_else(|_| text.into())
}

fn listen(into: Sender<Heard>) {
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if into.send(Heard::Typed(line)).is_err() {
                return;
            }
        }
        let _ = into.send(Heard::Ended);
    });
}

impl Trial {
    fn ask(&mut self, mut request: Value) {
        self.open += 1;
        request["id"] = request["do"].clone();
        if request.get("mod").is_none() {
            request["mod"] = self.id.clone().into();
        }
        if !self.host.send_json(&request.to_string()) {
            eprintln!("Invalid request");
            self.open -= 1;
        }
    }

    fn settled(&mut self, mods: &[Listed]) {
        let Some(one) = mods.iter().find(|one| one.id == self.id) else {
            return;
        };
        let state = json!(one.state);
        let words = format!("{} {}", state.as_str().unwrap_or_default(), one.words);
        if self.words != words {
            println!("state   {words}");
            self.words = words;
        }
        if !self.is_turned && !one.fingerprint.is_empty() {
            self.is_turned = true;
            println!("runs    {}", one.asks.runs);
            for (name, asks) in [("reads", &one.asks.reads), ("does", &one.asks.does)] {
                for ask in asks {
                    println!("{name:<7} {ask}");
                }
            }
            self.host.send(Request::Turn {
                mod_id: self.id.clone(),
                on: true,
                agreed: one.fingerprint.clone(),
            });
        }
    }

    fn heard(&mut self, event: Event) -> Result<bool, String> {
        match event {
            Event::Mods { mods, .. } => self.settled(&mods),
            Event::Answer { id, answer } => {
                self.open -= 1;
                let name = id.as_str().unwrap_or_default().to_owned();
                match answer {
                    Ok(value) => println!("{name:<7} {value}"),
                    Err(why) if name == "remove" && self.is_ending => {
                        println!("remove  {why}");
                        self.is_ending = false;
                        self.end();
                    }
                    Err(why) => println!("{name:<7} refused: {why}"),
                }
                return Ok(name == "remove");
            }
            Event::Do { id, .. } | Event::Read { id, .. } => {
                self.questions.push_back(id);
                println!("asks    {}", json!(event));
                println!("        Reply with 'done <json>' or 'fail <reason>'");
            }
            Event::View { place, view, .. } => {
                println!("shows   {} {view}", json!(place));
                let view = serde_json::from_str(view.get()).unwrap_or_default();
                for remark in views::view(&view) {
                    println!("        Check: {remark}");
                }
            }
            Event::Notices { notices } => {
                println!("notices {}", json!(notices));
                for remark in notices.iter().flat_map(views::notice) {
                    println!("        Check: {remark}");
                }
            }
            Event::Lights { keys, state, .. } => println!("lights  {} {state}", json!(keys)),
            Event::Wants { topics } => println!("watches {}", json!(topics)),
            Event::Said { text, .. } => println!("says    {text}"),
            Event::Log { text } => println!("log     {text}"),
            Event::Other { said, .. } => println!("unknown {}", json!(said)),
        }
        Ok(false)
    }

    fn end(&mut self) {
        if !self.is_ending {
            self.is_ending = true;
            self.ask(json!({"do": "remove", "data": true}));
        }
    }

    fn typed(&mut self, line: &str) {
        let line = line.trim();
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        match word {
            "" => {}
            "quit" => self.end(),
            "check" => self.ask(json!({"do": "check"})),
            "key" => self.ask(json!({"do": "key", "key": rest, "on": "pc"})),
            "press" | "open" => {
                self.ask(json!({"do": word, "with": json_or_text(rest), "on": "pc"}));
            }
            "set" => {
                let (key, value) = rest.split_once(' ').unwrap_or((rest, ""));
                let value = if self.switches.iter().any(|one| one == key) {
                    json!(value == "true")
                } else {
                    value.into()
                };
                self.ask(json!({"do": "settings", "values": {key: value}}));
            }
            "topic" => {
                let (topic, value) = rest.split_once(' ').unwrap_or((rest, ""));
                self.host.send(Request::Topic {
                    topic: topic.to_owned(),
                    value: json_or_text(value),
                });
            }
            "done" | "fail" => match self.questions.pop_front() {
                Some(id) => {
                    self.host.send(Request::Done {
                        id,
                        value: if word == "done" {
                            json_or_text(rest)
                        } else {
                            Value::Null
                        },
                        error: (word == "fail").then(|| rest.to_owned()),
                    });
                }
                None => println!("No requests received"),
            },
            _ if line.starts_with('{') => match serde_json::from_str::<Map<String, Value>>(line) {
                Ok(request) => self.ask(request.into()),
                Err(why) => println!("Invalid JSON: {why}"),
            },
            _ => println!("{HELP}"),
        }
    }
}

pub fn run(folder: &Path) -> Result<(), String> {
    let folder = std::path::absolute(folder)
        .map_err(|error| format!("{} cannot be read: {error}", folder.display()))?;
    let one = Manifest::read(&folder)?;
    let id = folder
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let root = env::temp_dir().join(format!("graphite-mods-trial-{}", process::id()));
    let app = App {
        id: "trial".to_owned(),
        name: "Trial".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        shows: ["keys", "widgets", "pages", "notices"]
            .map(str::to_owned)
            .to_vec(),
        topics: offered(&one.reads),
        acts: offered(&one.does),
        catalogues: Vec::new(),
        trial: Some(folder),
        ..App::default()
    };
    let (telling, told) = channel();
    let hearing = telling.clone();
    let host = Host::open_in(root.clone(), app, move |event| {
        let _ = hearing.send(Heard::Event(Box::new(event)));
    })?;
    let own = |names: Vec<&String>| {
        names
            .into_iter()
            .map(|name| format!("{id}/{name}"))
            .collect()
    };
    host.send(Request::Start);
    host.send(Request::Shown {
        widgets: own(one.widgets.iter().collect()),
        keys: own(one.keys.iter().map(|key| &key.id).collect()),
        notices: true,
        open: Vec::new(),
    });
    println!("{HELP}\n");
    listen(telling);
    let mut trial = Trial {
        host,
        id,
        switches: one
            .settings
            .iter()
            .filter(|setting| setting.is_switch())
            .map(|setting| setting.key.clone())
            .collect(),
        questions: VecDeque::new(),
        open: 0,
        is_turned: false,
        is_ending: false,
        words: String::new(),
    };
    let (mut early, mut is_over) = (Vec::new(), false);
    for heard in told {
        match heard {
            Heard::Event(event) => {
                if trial.heard(*event)? {
                    break;
                }
            }
            Heard::Typed(line) if trial.is_ready() => trial.typed(&line),
            Heard::Typed(line) => early.push(line),
            Heard::Ended => is_over = true,
        }
        if trial.is_ready() {
            for line in early.drain(..) {
                trial.typed(&line);
            }
            if is_over && trial.open == 0 {
                trial.end();
            }
        }
    }
    trial.host.close();
    fs::remove_dir_all(&root)
        .map_err(|error| format!("{} was not removed: {error}", root.display()))
}

impl Trial {
    fn is_ready(&self) -> bool {
        self.is_turned && !self.words.starts_with("off") && !self.words.starts_with("starting")
    }
}
