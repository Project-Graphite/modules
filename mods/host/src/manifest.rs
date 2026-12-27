use crate::api::Offered;
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::HashSet;
use std::fmt::Display;
use std::fs;
use std::path::Path;

pub const FILE: &str = "mod.json";
const TOP: [&str; 24] = [
    "name",
    "about",
    "version",
    "author",
    "homepage",
    "get",
    "help",
    "icon",
    "platforms",
    "run",
    "arguments",
    "with",
    "starts",
    "once",
    "address",
    "state",
    "press",
    "keys",
    "widgets",
    "settings",
    "reads",
    "does",
    "needs",
    "offers",
];
const EXTRAS: &str = "for";
const PLAIN: &str = "has to be its own, in small letters, digits and hyphens";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Text,
    Secret,
    Switch,
    Lines,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub key: String,
    pub title: String,
    pub ask: Ask,
    pub needed: bool,
    pub raw: Map<String, Value>,
}

impl Setting {
    pub fn is_switch(&self) -> bool {
        self.ask == Ask::Switch
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub id: String,
    pub on: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Manifest {
    pub name: String,
    pub about: String,
    pub version: String,
    pub author: String,
    pub homepage: String,
    pub get: String,
    pub help: String,
    pub icon: String,
    pub platforms: Vec<String>,
    pub run: String,
    pub arguments: Vec<String>,
    pub with: String,
    pub only_shown: bool,
    pub once: bool,
    pub address: String,
    pub state: String,
    pub press: String,
    pub keys: Vec<Key>,
    pub raw_keys: Value,
    pub widgets: Vec<String>,
    pub raw_widgets: Value,
    pub settings: Vec<Setting>,
    pub reads: Vec<String>,
    pub does: Vec<String>,
    pub needs: Vec<String>,
    pub topics: Vec<Offered>,
    pub acts: Vec<Offered>,
    pub extras: Map<String, Value>,
    pub more: Map<String, Value>,
    pub remarks: Vec<String>,
}

pub fn plain(id: &str) -> bool {
    !id.is_empty()
        && !reserved(id)
        && id
            .chars()
            .all(|one| one.is_ascii_lowercase() || one.is_ascii_digit() || one == '-')
}

pub fn reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|port| {
        stem.strip_prefix(port).is_some_and(|number| {
            let mut letters = number.chars();
            letters
                .next()
                .is_some_and(|one| one.is_ascii_digit() || "¹²³".contains(one))
                && letters.next().is_none()
        })
    })
}

pub fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.').map(|part| {
        part.bytes()
            .all(|one| one.is_ascii_digit())
            .then(|| part.parse().ok())?
    });
    let read = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(read)
}

pub fn port(address: &str) -> Option<u16> {
    ["http://localhost:", "http://127.0.0.1:"]
        .iter()
        .find_map(|start| address.strip_prefix(start))
        .filter(|port| port.bytes().all(|one| one.is_ascii_digit()))?
        .parse()
        .ok()
}

pub fn is_here(link: &str) -> bool {
    let start = "http://".len();
    let end = link
        .get(start..)
        .and_then(|rest| rest.find(['/', '?', '#']))
        .map_or(link.len(), |at| start + at);
    port(&link[..end]).is_some()
}

pub fn family(name: &str) -> &str {
    let from = name.find('/').map_or(0, |at| at + 1);
    name[from..].find('.').map_or(name, |at| &name[..from + at])
}

pub fn covers(rights: &[String], name: &str) -> bool {
    rights.iter().any(|right| {
        right == name || right == family(name) || (right == "*" && !name.contains('/'))
    })
}

struct Reader<'a> {
    at: String,
    object: &'a Map<String, Value>,
    remarks: &'a RefCell<Vec<String>>,
}

impl<'a> Reader<'a> {
    fn new(
        value: &'a Value,
        at: String,
        known: &[&str],
        remarks: &'a RefCell<Vec<String>>,
    ) -> Result<Self, String> {
        let object = value.as_object().ok_or_else(|| match at.as_str() {
            "" => "has to be one object, in { }".to_owned(),
            at => format!("{at}: has to be an object, in {{ }}"),
        })?;
        let reader = Self {
            at,
            object,
            remarks,
        };
        for field in object
            .keys()
            .filter(|field| !known.contains(&field.as_str()))
        {
            let remark = reader.wrong(
                field,
                "is not a field of the standard. It is handed to the app as it is, so check how it is written",
            );
            remarks.borrow_mut().push(remark);
        }
        Ok(reader)
    }

    fn path(&self, field: &str) -> String {
        if self.at.is_empty() {
            field.to_owned()
        } else {
            format!("{}.{field}", self.at)
        }
    }

    fn wrong(&self, field: &str, problem: impl Display) -> String {
        format!("{}: {problem}", self.path(field))
    }

    fn text(&self, field: &str) -> Result<String, String> {
        match self.object.get(field) {
            None => Ok(String::new()),
            Some(Value::String(text)) => Ok(text.clone()),
            Some(_) => Err(self.wrong(field, "has to be a text, in quotes")),
        }
    }

    fn needed(&self, field: &str) -> Result<String, String> {
        if !self.object.contains_key(field) {
            return Err(self.wrong(field, "is missing"));
        }
        let text = self.text(field)?;
        if text.trim().is_empty() {
            let remark = self.wrong(field, "is empty");
            self.remarks.borrow_mut().push(remark);
        }
        Ok(text)
    }

    fn given(&self, field: &str) -> bool {
        self.object.get(field).is_some_and(|value| match value {
            Value::Bool(flag) => *flag,
            Value::String(text) => !text.is_empty(),
            Value::Array(items) => !items.is_empty(),
            Value::Object(fields) => !fields.is_empty(),
            _ => true,
        })
    }

    fn web(&self, field: &str) -> Result<String, String> {
        self.text(field).and_then(|address| {
            if address.is_empty() || address.starts_with("https://") {
                Ok(address)
            } else {
                Err(self.wrong(field, "has to start with https://"))
            }
        })
    }

    fn flag(&self, field: &str) -> Result<bool, String> {
        match self.object.get(field) {
            None => Ok(false),
            Some(Value::Bool(flag)) => Ok(*flag),
            Some(_) => Err(self.wrong(field, "has to be true or false")),
        }
    }

    fn number(&self, field: &str) -> Result<(), String> {
        match self.object.get(field) {
            Some(value) if value.as_u64().is_none() => {
                Err(self.wrong(field, "has to be a whole number"))
            }
            _ => Ok(()),
        }
    }

    fn texts(&self, field: &str) -> Result<Vec<String>, String> {
        self.object.get(field).map_or(Ok(Vec::new()), |value| {
            value
                .as_array()
                .and_then(|items| {
                    items
                        .iter()
                        .map(|item| item.as_str().map(str::to_owned))
                        .collect()
                })
                .ok_or_else(|| self.wrong(field, "has to be a list of texts, in [ ]"))
        })
    }

    fn list<T>(
        &self,
        field: &str,
        known: &[&str],
        read: impl Fn(Reader) -> Result<T, String>,
    ) -> Result<Vec<T>, String> {
        match self.object.get(field) {
            None => Ok(Vec::new()),
            Some(Value::Array(items)) => items
                .iter()
                .enumerate()
                .map(|(at, item)| {
                    read(Reader::new(
                        item,
                        format!("{}[{at}]", self.path(field)),
                        known,
                        self.remarks,
                    )?)
                })
                .collect(),
            Some(_) => Err(self.wrong(field, "has to be a list, in [ ]")),
        }
    }

    fn own_id(&self, field: &str, taken: &RefCell<HashSet<String>>) -> Result<String, String> {
        let id = self.needed(field)?;
        if plain(&id) && taken.borrow_mut().insert(id.clone()) {
            Ok(id)
        } else {
            Err(self.wrong(field, format!("“{id}” {PLAIN}")))
        }
    }

    fn offered(&self, field: &str) -> Result<Vec<Offered>, String> {
        let taken = RefCell::default();
        self.list(field, &["id", "about"], |one| {
            let id = one.needed("id")?;
            let own = !id.is_empty()
                && id.split('.').all(plain)
                && RefCell::<HashSet<String>>::borrow_mut(&taken).insert(id.clone());
            if !own {
                return Err(one.wrong("id", format!("“{id}” {PLAIN}, with dots between its parts")));
            }
            Ok(Offered {
                id,
                about: one.needed("about")?,
            })
        })
    }
}

fn key(key: &Reader, taken: &RefCell<HashSet<String>>) -> Result<(Key, bool), String> {
    let read = Key {
        id: key.own_id("id", taken)?,
        on: key.text("on")?,
    };
    key.needed("title")?;
    key.text("icon")?;
    if read.on.is_empty() && !(key.text("title_on")? + &key.text("say")?).is_empty() {
        return Err(key.wrong(
            "on",
            "is missing. It is the name in the state that says whether the key is on",
        ));
    }
    Ok((read, key.flag("tile")?))
}

fn widget(widget: &Reader, taken: &RefCell<HashSet<String>>) -> Result<String, String> {
    widget.needed("name")?;
    widget.text("about")?;
    widget.text("icon")?;
    widget.number("width")?;
    widget.number("height")?;
    widget.flag("page")?;
    widget.list("filters", &["key", "title", "all", "choices"], |filter| {
        for field in ["key", "title", "all"] {
            filter.needed(field)?;
        }
        let pairs = filter.object.get("choices").and_then(Value::as_array);
        pairs
            .is_some_and(|pairs| {
                pairs.iter().all(|pair| {
                    pair.as_array()
                        .is_some_and(|pair| pair.len() == 2 && pair.iter().all(Value::is_string))
                })
            })
            .then_some(())
            .ok_or_else(|| {
                filter.wrong(
                    "choices",
                    "has to be a list of pairs, [\"value\", \"Name\"]",
                )
            })
    })?;
    widget.own_id("id", taken)
}

fn setting(setting: &Reader, taken: &RefCell<HashSet<String>>) -> Result<Setting, String> {
    let key = setting.needed("key")?;
    if !taken.borrow_mut().insert(key.clone()) {
        return Err(setting.wrong("key", format!("“{key}” is there twice")));
    }
    setting.text("hint")?;
    Ok(Setting {
        key,
        title: setting.needed("title")?,
        ask: match setting.text("ask")?.as_str() {
            "" | "text" => Ask::Text,
            "secret" => Ask::Secret,
            "switch" => Ask::Switch,
            "lines" => Ask::Lines,
            _ => return Err(setting.wrong("ask", "is text, secret, switch or lines")),
        },
        needed: setting.flag("needed")?,
        raw: setting.object.clone(),
    })
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, String> {
        let value = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}'))
            .map_err(|error| format!("is not valid JSON: {error}"))?;
        let remarks = RefCell::default();
        let known = TOP.iter().copied().chain([EXTRAS]).collect::<Vec<_>>();
        let top = Reader::new(&value, String::new(), &known, &remarks)?;
        let ids = RefCell::default();
        let keys = top.list(
            "keys",
            &["id", "title", "icon", "on", "title_on", "say", "tile"],
            |one| key(&one, &ids),
        )?;
        if keys.iter().filter(|(_, tile)| *tile).count() > 1 {
            remarks
                .borrow_mut()
                .push("keys: only one key can have tile. The first one counts".to_owned());
        }
        let ids = RefCell::default();
        let widgets = top.list(
            "widgets",
            &[
                "id", "name", "about", "icon", "width", "height", "filters", "page",
            ],
            |one| widget(&one, &ids),
        )?;
        let ids = RefCell::default();
        let settings = top.list(
            "settings",
            &["key", "title", "ask", "hint", "needed"],
            |one| setting(&one, &ids),
        )?;
        let none = Value::Object(Map::new());
        let offers = Reader::new(
            top.object.get("offers").unwrap_or(&none),
            "offers".to_owned(),
            &["topics", "acts"],
            &remarks,
        )?;
        let extras = match top.object.get(EXTRAS) {
            None => Map::new(),
            Some(Value::Object(extras)) => extras.clone(),
            Some(_) => return Err(top.wrong(EXTRAS, "has to be an object, in { }")),
        };
        let mut read = Self {
            name: top.needed("name")?,
            about: top.needed("about")?,
            version: top.text("version")?,
            author: top.text("author")?,
            homepage: top.web("homepage")?,
            get: top.web("get")?,
            help: top.text("help")?,
            icon: top.text("icon")?,
            platforms: top.texts("platforms")?,
            run: top.text("run")?,
            arguments: top.texts("arguments")?,
            with: top.text("with")?,
            only_shown: match top.text("starts")?.as_str() {
                "" | "on" => false,
                "shown" => true,
                _ => return Err(top.wrong("starts", "is on or shown")),
            },
            once: top.flag("once")?,
            address: top.text("address")?,
            state: top.text("state")?,
            press: top.text("press")?,
            keys: keys.into_iter().map(|(key, _)| key).collect(),
            raw_keys: raw(&top, "keys"),
            widgets,
            raw_widgets: raw(&top, "widgets"),
            settings,
            reads: top.texts("reads")?,
            does: top.texts("does")?,
            needs: top.texts("needs")?,
            topics: offers.offered("topics")?,
            acts: offers.offered("acts")?,
            extras,
            more: top
                .object
                .iter()
                .filter(|(field, _)| !known.contains(&field.as_str()))
                .map(|(field, value)| (field.clone(), value.clone()))
                .collect(),
            remarks: Vec::new(),
        };
        if read.platforms.is_empty() {
            read.platforms.push("windows".to_owned());
        }
        read.fits(&top)?;
        read.remarks = remarks.into_inner();
        Ok(read)
    }

    fn fits(&self, top: &Reader) -> Result<(), String> {
        if let Some(other) = self
            .platforms
            .iter()
            .find(|name| !["windows", "linux"].contains(&name.as_str()))
        {
            return Err(top.wrong(
                "platforms",
                format!("“{other}” is not one. Use windows or linux"),
            ));
        }
        if let Some(need) = self
            .needs
            .iter()
            .find(|need| !self.reads.contains(need) && !self.does.contains(need))
        {
            return Err(top.wrong("needs", format!("“{need}” has to be in reads or does too")));
        }
        if self.is_program() {
            if let Some(field) = ["address", "state", "press"]
                .iter()
                .find(|field| top.given(field))
            {
                return Err(top.wrong(
                    field,
                    "belongs to an app over HTTP. A mod has run or address, not both",
                ));
            }
            if self.run.contains(['/', '\\', ':']) || self.run == ".." || self.run == "." {
                return Err(top.wrong(
                    "run",
                    "is the name of a file in the mod's folder, without a path",
                ));
            }
            if self.with.contains(['/', '\\', ':']) {
                return Err(top.wrong("with", "is the name of a program, without a path"));
            }
            return Ok(());
        }
        if let Some(field) = [
            "with", "starts", "once", "widgets", "settings", "needs", "offers",
        ]
        .iter()
        .find(|field| top.given(field))
        {
            return Err(top.wrong(field, "needs run, a program"));
        }
        for field in ["arguments", "reads", "does"] {
            if top.given(field) {
                let remark = top.wrong(field, "does nothing without run, a program");
                top.remarks.borrow_mut().push(remark);
            }
        }
        if self.address.is_empty() {
            return match ["state", "press", "keys"]
                .iter()
                .find(|field| top.given(field))
            {
                Some(field) => Err(top.wrong(
                    field,
                    "needs run, a program, or address, an app that answers over HTTP",
                )),
                None if self.extras.is_empty() => {
                    Err("run, address or for is missing, so the mod does nothing".to_owned())
                }
                None => Ok(()),
            };
        }
        if port(&self.address).is_none() {
            return Err(top.wrong(
                "address",
                "has to be http://localhost: and a port. A mod only talks to this PC",
            ));
        }
        if !self.keys.is_empty() && self.press.is_empty() {
            return Err(top.wrong(
                "press",
                "is missing. It is the path a pressed key is sent to",
            ));
        }
        if self.state.is_empty() && self.keys.iter().any(|key| !key.on.is_empty()) {
            return Err(top.wrong("state", "is missing. It is the path that on is read from"));
        }
        Ok(())
    }

    pub fn read(folder: &Path) -> Result<Self, String> {
        let read = fs::read_to_string(folder.join(FILE))
            .map_err(|error| format!("{FILE} cannot be read: {error}"))
            .and_then(|text| Self::parse(&text).map_err(|why| format!("{FILE}: {why}")))?;
        if read.is_program() && !folder.join(&read.run).is_file() {
            return Err(format!(
                "{FILE}: run: {} is not in the folder of the mod",
                read.run
            ));
        }
        Ok(read)
    }

    pub fn is_program(&self) -> bool {
        !self.run.is_empty()
    }

    pub fn is_web(&self) -> bool {
        !self.address.is_empty()
    }

    pub fn secrets(&self) -> impl Iterator<Item = &str> {
        self.settings
            .iter()
            .filter(|setting| setting.ask == Ask::Secret)
            .map(|setting| setting.key.as_str())
    }
}

fn raw(top: &Reader, field: &str) -> Value {
    top.object
        .get(field)
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn with(field: &str, value: Value) -> Value {
        let mut written = json!({"name": "Dice", "about": "Throws dice", "run": "dice.py"});
        written[field] = value;
        written
    }

    fn web(field: &str, value: Value) -> Value {
        let mut written = json!({
            "name": "Lamp",
            "about": "A lamp",
            "address": "http://localhost:5000",
            "state": "state",
            "press": "press",
            "keys": [{"id": "lamp", "title": "Lamp", "on": "Lamp"}],
        });
        written[field] = value;
        written
    }

    #[test]
    fn a_page_of_this_pc_has_its_name_and_a_port() {
        for link in [
            "http://localhost:3099",
            "http://localhost:3099/#service/web",
            "http://127.0.0.1:80?a=b",
        ] {
            assert!(is_here(link), "{link}");
        }
        for link in [
            "http://localhost/",
            "http://localhost:80@example.com/",
            "http://localhost:80\\@example.com/",
            "http://localhost.example.com:80/",
            "http://192.168.1.1:80/",
            "https://localhost:80",
            "file",
        ] {
            assert!(!is_here(link), "{link}");
        }
    }

    #[test]
    fn a_problem_names_the_field() {
        let key = |key: Value| with("keys", json!([key]));
        for (written, told) in [
            (json!([]), "has to be one object"),
            (json!({"about": "B", "run": "a"}), "name: is missing"),
            (with("about", json!(3)), "about: has to be a text"),
            (
                with("get", json!("http://a.b")),
                "get: has to start with https://",
            ),
            (with("homepage", json!("a.b")), "homepage: has to start"),
            (
                with("platforms", json!(["mac"])),
                "platforms: “mac” is not one",
            ),
            (
                with("run", json!("../dice.py")),
                "run: is the name of a file",
            ),
            (
                with("run", json!("C:dice.py")),
                "run: is the name of a file",
            ),
            (
                with("with", json!("C:\\python.exe")),
                "with: is the name of a program",
            ),
            (
                with("arguments", json!([1])),
                "arguments: has to be a list of texts",
            ),
            (with("starts", json!("later")), "starts: is on or shown"),
            (with("once", json!("yes")), "once: has to be true or false"),
            (
                with("address", json!("http://localhost:1")),
                "address: belongs to an app over HTTP",
            ),
            (
                with("needs", json!(["phone"])),
                "needs: “phone” has to be in reads or does",
            ),
            (
                key(json!({"id": "A b", "title": "A"})),
                "keys[0].id: “A b” has to be its own",
            ),
            (key(json!({"id": "a"})), "keys[0].title: is missing"),
            (
                key(json!({"id": "a", "title": "A", "say": "lamp"})),
                "keys[0].on: is missing",
            ),
            (
                with(
                    "widgets",
                    json!([{"id": "a", "name": "A"}, {"id": "a", "name": "B"}]),
                ),
                "widgets[1].id: “a” has to be its own",
            ),
            (
                with("widgets", json!([{"id": "a", "name": "A", "width": "2"}])),
                "widgets[0].width: has to be a whole number",
            ),
            (
                with(
                    "widgets",
                    json!([{"id": "a", "name": "A", "filters": [{"key": "k", "title": "T", "all": "All", "choices": [["a"]]}]}]),
                ),
                "widgets[0].filters[0].choices: has to be a list of pairs",
            ),
            (
                with(
                    "settings",
                    json!([{"key": "a", "title": "A", "ask": "date"}]),
                ),
                "settings[0].ask: is text, secret, switch or lines",
            ),
            (
                with("offers", json!({"topics": [{"id": "sessions"}]})),
                "offers.topics[0].about: is missing",
            ),
            (
                with("offers", json!({"acts": [{"id": "a/b", "about": "x"}]})),
                "offers.acts[0].id: “a/b” has to be its own",
            ),
            (with("for", json!([])), "for: has to be an object"),
            (
                web("address", json!("https://example.com")),
                "address: has to be http://localhost:",
            ),
            (
                web("address", json!("http://localhost:80@example.com")),
                "address: has to be",
            ),
            (web("press", json!("")), "press: is missing"),
            (web("state", json!("")), "state: is missing"),
            (
                web("widgets", json!([{"id": "a", "name": "A"}])),
                "widgets: needs run",
            ),
            (web("starts", json!("shown")), "starts: needs run"),
            (
                json!({"name": "A", "about": "B"}),
                "run, address or for is missing",
            ),
            (
                json!({"name": "A", "about": "B", "press": "x", "for": {"x": {}}}),
                "press: needs run",
            ),
        ] {
            let problem = Manifest::parse(&written.to_string()).unwrap_err();
            assert!(problem.starts_with(told), "{problem} instead of {told}");
        }
        assert!(
            Manifest::parse("{")
                .unwrap_err()
                .starts_with("is not valid JSON")
        );
    }

    #[test]
    fn what_is_left_out_has_its_meaning_and_what_nobody_knows_is_handed_on() {
        let read = Manifest::parse(
            &json!({
                "name": "Dice",
                "about": "Throws dice",
                "run": "dice.py",
                "settings": [{"key": "sides", "title": "Sides"}],
                "keys": [{"id": "open", "title": "Open", "glow": 1}],
                "calendar": true,
                "for": {"desk": {"place": "left"}},
            })
            .to_string(),
        )
        .unwrap();
        assert_eq!(read.platforms, ["windows"]);
        assert!(!read.only_shown && !read.once);
        assert_eq!(read.settings[0].ask, Ask::Text);
        assert_eq!(read.more, *json!({"calendar": true}).as_object().unwrap());
        assert_eq!(read.extras["desk"]["place"], "left");
        assert_eq!(read.raw_keys[0]["glow"], 1);
        assert_eq!(read.remarks.len(), 2);
        assert!(
            read.remarks
                .iter()
                .any(|remark| remark.starts_with("keys[0].glow:"))
        );
        let only_for = json!({"name": "A", "about": "B", "for": {"desk": {"place": "left"}}});
        assert!(Manifest::parse(&only_for.to_string()).is_ok());
        assert!(Manifest::parse(&web("dark", json!("Away")).to_string()).is_ok());
        assert!(Manifest::parse(&format!("\u{feff}{}", web("get", json!("https://a.b")))).is_ok());
    }

    #[test]
    fn a_right_names_a_family_and_everything_leaves_out_other_mods() {
        let rights = |rights: &[&str]| rights.iter().map(|&one| one.to_owned()).collect::<Vec<_>>();
        assert!(covers(&rights(&["phone"]), "phone.ring"));
        assert!(covers(&rights(&["phone.ring"]), "phone.ring"));
        assert!(!covers(&rights(&["phone.ring"]), "phone.send"));
        assert!(covers(&rights(&["*"]), "phone.ring"));
        assert!(!covers(&rights(&["*"]), "agents/sessions"));
        assert!(covers(
            &rights(&["agents/sessions"]),
            "agents/sessions.open"
        ));
        assert!(!covers(&rights(&["agents"]), "agents/sessions"));
    }

    #[test]
    fn names_that_windows_keeps_and_versions_are_told_apart() {
        for name in ["con", "NUL.txt", "com1", "lpt¹.log", "aux .txt"] {
            assert!(reserved(name), "{name}");
        }
        for name in ["console", "com", "com10", "nulls.txt"] {
            assert!(!reserved(name), "{name}");
        }
        assert!(!plain("con") && plain("con-1") && !plain("Dice") && !plain(""));
        assert_eq!(numbers("1.20.3"), Some([1, 20, 3]));
        for wrong in ["1.2", "1.2.3.4", "v1.2.3", "1.2.", "1.+2.3"] {
            assert_eq!(numbers(wrong), None, "{wrong}");
        }
    }
}
