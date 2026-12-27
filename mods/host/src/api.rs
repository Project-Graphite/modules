use crate::limits::Limits;
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::{RawValue, to_raw_value};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const API: u32 = 1;
pub const FIRST_CATALOGUE: &str =
    "https://raw.githubusercontent.com/Project-Graphite/modules/main/mods/catalogue.json";
pub const GITHUB: &str = "https://api.github.com";
const REQUESTS: [&str; 19] = [
    "start", "turn", "settings", "check", "remove", "update", "cancel", "look", "find", "get",
    "shown", "key", "open", "press", "ask", "tell", "leave", "topic", "done",
];

pub type Json = Box<RawValue>;
pub type Fields = Map<String, Value>;

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Offered {
    pub id: String,
    pub about: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Catalogue {
    pub id: String,
    pub name: String,
    pub address: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Had {
    #[serde(rename = "mod")]
    pub mod_id: String,
    pub name: String,
    pub carried: Value,
    pub settings: Fields,
    pub personal: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct App {
    pub id: String,
    pub name: String,
    pub version: String,
    pub shows: Vec<String>,
    pub topics: Vec<Offered>,
    pub acts: Vec<Offered>,
    pub older_folder: Option<PathBuf>,
    pub catalogues: Vec<Catalogue>,
    pub github: String,
    pub had: Vec<Had>,
    pub limits: Limits,
    pub hello: Fields,
    pub language: String,
    #[serde(skip)]
    pub trial: Option<PathBuf>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            version: String::new(),
            shows: Vec::new(),
            topics: Vec::new(),
            acts: Vec::new(),
            older_folder: None,
            catalogues: vec![Catalogue {
                id: "graphite".to_owned(),
                name: "Project Graphite".to_owned(),
                address: FIRST_CATALOGUE.to_owned(),
            }],
            github: GITHUB.to_owned(),
            had: Vec::new(),
            limits: Limits::default(),
            hello: Fields::new(),
            language: "en".to_owned(),
            trial: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct OpenView {
    #[serde(rename = "mod")]
    pub mod_id: String,
    pub with: Value,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(remote = "Self", tag = "do", rename_all = "lowercase")]
pub enum Request {
    Start,
    Turn {
        #[serde(rename = "mod")]
        mod_id: String,
        on: bool,
        #[serde(default)]
        agreed: String,
    },
    Settings {
        #[serde(rename = "mod")]
        mod_id: String,
        values: Fields,
    },
    Check {
        #[serde(rename = "mod")]
        mod_id: String,
    },
    Remove {
        #[serde(rename = "mod")]
        mod_id: String,
        #[serde(default)]
        data: bool,
    },
    Update {
        #[serde(rename = "mod")]
        mod_id: String,
    },
    Cancel {
        #[serde(rename = "mod")]
        mod_id: String,
    },
    Look {
        #[serde(default)]
        fresh: bool,
    },
    Find {
        link: String,
    },
    Get {
        #[serde(rename = "mod", default)]
        mod_id: String,
        #[serde(default)]
        source: String,
        #[serde(default)]
        ticket: String,
        #[serde(default)]
        replace: bool,
    },
    Shown {
        #[serde(default)]
        widgets: Vec<String>,
        #[serde(default)]
        keys: Vec<String>,
        #[serde(default)]
        notices: bool,
        #[serde(default)]
        open: Vec<OpenView>,
    },
    Key {
        #[serde(rename = "mod")]
        mod_id: String,
        #[serde(flatten)]
        rest: Fields,
    },
    Open {
        #[serde(rename = "mod")]
        mod_id: String,
        #[serde(flatten)]
        rest: Fields,
    },
    Press {
        #[serde(rename = "mod")]
        mod_id: String,
        #[serde(flatten)]
        rest: Fields,
    },
    Ask {
        #[serde(rename = "mod")]
        mod_id: String,
        what: String,
        #[serde(flatten)]
        rest: Fields,
    },
    Tell {
        #[serde(rename = "mod")]
        mod_id: String,
        path: String,
        #[serde(default)]
        text: Option<String>,
    },
    Leave,
    Topic {
        topic: String,
        value: Value,
    },
    Done {
        id: u64,
        #[serde(default)]
        value: Value,
        #[serde(default)]
        error: Option<String>,
    },
    #[serde(skip)]
    Other(Fields),
}

impl Serialize for Request {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Other(fields) => fields.serialize(to),
            known => Self::serialize(known, to),
        }
    }
}

impl<'de> Deserialize<'de> for Request {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        Self::deserialize(from)
    }
}

pub struct Sent {
    pub id: Option<Value>,
    pub request: Result<Request, String>,
}

impl Sent {
    pub fn read(text: &str) -> Option<Self> {
        let mut fields = serde_json::from_str::<Fields>(text).ok()?;
        let name = fields.get("do").and_then(Value::as_str)?.to_owned();
        let id = match name.as_str() {
            "done" => None,
            _ => fields.remove("id"),
        };
        let request = if REQUESTS.contains(&name.as_str()) {
            serde_json::from_value(Value::Object(fields))
                .map_err(|error| format!("The request {name} is not right: {error}"))
        } else {
            Ok(Request::Other(fields))
        };
        Some(Self { id, request })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Widget(String),
    With(Value),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Off,
    Starting,
    Ready,
    Setup,
    Absent,
    Trouble,
    Unfit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Personal,
    Got,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Asks {
    pub runs: String,
    pub reads: Vec<String>,
    pub does: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub about: String,
    pub version: String,
    pub author: String,
    pub icon: String,
    pub homepage: String,
    pub get: String,
    pub help: String,
    pub kind: Kind,
    pub source: String,
    pub folder: PathBuf,
    pub on: bool,
    pub state: State,
    pub words: String,
    pub keys: Value,
    pub widgets: Value,
    pub settings: Vec<Fields>,
    pub asks: Asks,
    pub fingerprint: String,
    pub agreed: bool,
    pub newer: Option<String>,
    #[serde(rename = "for")]
    pub extras: Value,
    pub more: Fields,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Offer {
    #[serde(flatten)]
    pub entry: Fields,
    pub source: String,
    pub here: Option<String>,
    pub getting: Option<f64>,
    pub fits: bool,
    pub why: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "e", rename_all = "lowercase")]
pub enum Event {
    Answer {
        id: Value,
        #[serde(flatten, serialize_with = "value_or_error")]
        answer: Result<Json, String>,
    },
    Mods {
        mods: Vec<Listed>,
        offers: Vec<Offer>,
        taken: Vec<String>,
    },
    View {
        #[serde(rename = "mod")]
        mod_id: String,
        #[serde(flatten)]
        place: Place,
        view: Json,
    },
    Notices {
        notices: Vec<Value>,
    },
    Lights {
        #[serde(rename = "mod")]
        mod_id: String,
        keys: BTreeMap<String, bool>,
        state: Value,
    },
    Wants {
        topics: BTreeMap<String, u64>,
    },
    Do {
        id: u64,
        #[serde(rename = "mod")]
        mod_id: String,
        #[serde(flatten)]
        what: What,
        #[serde(flatten, serialize_with = "but_the_names_of_the_host")]
        rest: Fields,
    },
    Read {
        id: u64,
        #[serde(rename = "mod")]
        mod_id: String,
        topics: Vec<String>,
        fresh: bool,
    },
    Said {
        #[serde(rename = "mod")]
        mod_id: String,
        text: String,
        bad: bool,
    },
    Log {
        text: String,
    },
    Other {
        #[serde(rename = "mod")]
        mod_id: String,
        #[serde(flatten, serialize_with = "but_the_names_of_the_host")]
        said: Fields,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    Act(String),
    T(String),
}

fn value_or_error<S: Serializer>(answer: &Result<Json, String>, to: S) -> Result<S::Ok, S::Error> {
    let mut map = to.serialize_map(Some(1))?;
    match answer {
        Ok(value) => map.serialize_entry("value", value)?,
        Err(why) => map.serialize_entry("error", why)?,
    }
    map.end()
}

fn but_the_names_of_the_host<S: Serializer>(fields: &Fields, to: S) -> Result<S::Ok, S::Error> {
    to.collect_map(
        fields
            .iter()
            .filter(|(name, _)| !["e", "id", "mod", "act"].contains(&name.as_str())),
    )
}

pub fn json(value: &(impl Serialize + ?Sized)) -> Json {
    to_raw_value(value).unwrap_or_else(|_| RawValue::NULL.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn written(event: &Event) -> Value {
        serde_json::to_value(event).unwrap()
    }

    #[test]
    fn a_request_is_read_with_its_id_and_an_unknown_one_is_kept_whole() {
        let sent =
            Sent::read(r#"{"do":"press","id":"a","mod":"dice","with":{"n":1},"once":"x","new":2}"#)
                .unwrap();
        assert_eq!(sent.id, Some(json!("a")));
        let Ok(Request::Press { mod_id, rest }) = sent.request else {
            panic!("not a press")
        };
        assert_eq!(mod_id, "dice");
        assert_eq!(
            Value::Object(rest),
            json!({"with": {"n": 1}, "once": "x", "new": 2})
        );
        let done = Sent::read(r#"{"do":"done","id":7,"error":"No"}"#).unwrap();
        assert_eq!(done.id, None);
        assert_eq!(
            done.request,
            Ok(Request::Done {
                id: 7,
                value: Value::Null,
                error: Some("No".to_owned())
            })
        );
        let other = Sent::read(r#"{"do":"dance","id":1,"mod":"dice","fast":true}"#).unwrap();
        assert_eq!(other.id, Some(json!(1)));
        assert_eq!(
            Value::Object(match other.request {
                Ok(Request::Other(fields)) => fields,
                other => panic!("{other:?}"),
            }),
            json!({"do": "dance", "mod": "dice", "fast": true})
        );
        let wrong = Sent::read(r#"{"do":"turn","id":1}"#).unwrap();
        assert!(wrong.request.unwrap_err().contains("missing field `mod`"));
        assert!(Sent::read("[]").is_none() && Sent::read(r#"{"id":1}"#).is_none());
    }

    #[test]
    fn every_request_is_known_and_reads_what_it_writes() {
        let all = [
            json!({"do": "start"}),
            json!({"do": "turn", "mod": "a", "on": true, "agreed": "f"}),
            json!({"do": "settings", "mod": "a", "values": {"b": 1}}),
            json!({"do": "check", "mod": "a"}),
            json!({"do": "remove", "mod": "a", "data": true}),
            json!({"do": "update", "mod": "a"}),
            json!({"do": "cancel", "mod": "a"}),
            json!({"do": "look", "fresh": true}),
            json!({"do": "find", "link": "a/b"}),
            json!({"do": "get", "mod": "a", "source": "b", "ticket": "", "replace": false}),
            json!({"do": "shown", "widgets": ["a/b"], "keys": ["a/c"], "notices": true, "open": [{"mod": "a", "with": 1}]}),
            json!({"do": "key", "mod": "a", "key": "b", "on": "pc"}),
            json!({"do": "open", "mod": "a", "with": 1}),
            json!({"do": "press", "mod": "a", "with": 1, "once": "x"}),
            json!({"do": "ask", "mod": "a", "what": "range", "from": 1}),
            json!({"do": "tell", "mod": "a", "path": "p", "text": "30"}),
            json!({"do": "leave"}),
            json!({"do": "topic", "topic": "a", "value": {"b": 1}}),
            json!({"do": "done", "id": 3, "value": 1, "error": null}),
        ];
        assert_eq!(all.len(), REQUESTS.len());
        for one in all {
            let sent = Sent::read(&one.to_string()).unwrap();
            assert_eq!(serde_json::to_value(sent.request.unwrap()).unwrap(), one);
        }
    }

    #[test]
    fn events_are_written_as_the_standard_says() {
        let view = Event::View {
            mod_id: "dice".to_owned(),
            place: Place::With(json!({"s": 1})),
            view: json(&json!({"rows": []})),
        };
        assert_eq!(
            serde_json::to_string(&view).unwrap(),
            r#"{"e":"view","mod":"dice","with":{"s":1},"view":{"rows":[]}}"#
        );
        let answer = |answer| {
            written(&Event::Answer {
                id: json!(4),
                answer,
            })
        };
        assert_eq!(
            answer(Ok(json(&json!(null)))),
            json!({"e": "answer", "id": 4, "value": null})
        );
        assert_eq!(
            answer(Err("No".to_owned())),
            json!({"e": "answer", "id": 4, "error": "No"})
        );
        let act = Event::Do {
            id: 9,
            mod_id: "dice".to_owned(),
            what: What::Act("session.say".to_owned()),
            rest: json!({"id": "4f", "text": "Hi"})
                .as_object()
                .unwrap()
                .clone(),
        };
        assert_eq!(
            written(&act),
            json!({"e": "do", "id": 9, "mod": "dice", "act": "session.say", "text": "Hi"})
        );
    }

    #[test]
    fn an_app_that_says_little_gets_the_first_catalogue_and_the_limits() {
        let app =
            serde_json::from_str::<App>(r#"{"id":"desk","limits":{"view":5},"later":1}"#).unwrap();
        assert_eq!(app.catalogues[0].address, FIRST_CATALOGUE);
        assert_eq!(
            (app.limits.view, app.limits.answer),
            (5, Limits::default().answer)
        );
    }
}
