#![allow(dead_code)]

use graphite_mods::{App, Host, pack};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const PATIENCE: Duration = Duration::from_secs(20);
static NEXT: AtomicU64 = AtomicU64::new(0);

pub struct Place(pub PathBuf);

impl Place {
    pub fn new(name: &str) -> Self {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let place = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("{name}-{}-{number}", std::process::id()));
        fs::create_dir_all(&place).unwrap();
        Self(place)
    }

    pub fn root(&self) -> PathBuf {
        self.0.join("mods")
    }

    pub fn read(&self, path: &str) -> Value {
        serde_json::from_slice(&fs::read(self.root().join(path)).unwrap()).unwrap()
    }

    pub fn has(&self, path: &str) -> bool {
        self.root().join(path).exists()
    }

    pub fn personal(&self, id: &str, manifest: Value) -> PathBuf {
        make(&self.root().join(id), manifest)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let until = Instant::now() + Duration::from_secs(5);
        while fs::remove_dir_all(&self.0).is_err() && Instant::now() < until {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

pub fn puppet() -> PathBuf {
    let name = format!("puppet{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .unwrap()
        .ancestors()
        .map(|folder| folder.join("examples").join(&name))
        .find(|file| file.is_file())
        .unwrap()
}

pub fn make(folder: &Path, mut manifest: Value) -> PathBuf {
    fs::create_dir_all(folder).unwrap();
    for (field, value) in [("name", "Dice"), ("about", "Throws dice")] {
        if manifest.get(field).is_none() {
            manifest[field] = value.into();
        }
    }
    if manifest.get("address").is_none() && manifest.get("run").is_none() {
        let name = format!("puppet{}", std::env::consts::EXE_SUFFIX);
        if !folder.join(&name).exists() {
            fs::copy(puppet(), folder.join(&name)).unwrap();
        }
        manifest["run"] = name.into();
    }
    manifest["platforms"] = json!(["windows", "linux"]);
    fs::write(folder.join("mod.json"), manifest.to_string()).unwrap();
    folder.to_owned()
}

pub fn dice() -> Value {
    json!({
        "keys": [{"id": "throw", "title": "Throw", "on": "Lit"}],
        "widgets": [{"id": "last", "name": "Last throw"}],
    })
}

pub fn app(id: &str) -> Value {
    let name = format!("{}{}", id[..1].to_uppercase(), &id[1..]);
    json!({"id": id, "name": name, "version": "1.0.0", "catalogues": []})
}

pub struct Desk {
    host: Option<Host>,
    events: Receiver<Value>,
    seen: Vec<Value>,
    pub mods: Value,
    next: u64,
}

impl Desk {
    pub fn open(place: &Place, app: Value) -> Self {
        let (telling, events) = channel();
        let app = serde_json::from_value::<App>(app).unwrap();
        let host = Host::open_in(place.root(), app, move |event| {
            let _ = telling.send(serde_json::to_value(event).unwrap());
        })
        .unwrap();
        let mut desk = Self {
            host: Some(host),
            events,
            seen: Vec::new(),
            mods: Value::Null,
            next: 0,
        };
        desk.ok(json!({"do": "start"}));
        desk
    }

    pub fn send(&self, request: Value) -> bool {
        self.host.as_ref().unwrap().send_json(&request.to_string())
    }

    fn hear(&mut self, until: Instant) -> Option<Value> {
        let left = until.saturating_duration_since(Instant::now());
        let event = self.events.recv_timeout(left).ok()?;
        if event["e"] == "mods" {
            self.mods = event.clone();
        }
        Some(event)
    }

    pub fn wait(&mut self, what: &str, is: impl Fn(&Value) -> bool) -> Value {
        if let Some(at) = self.seen.iter().position(&is) {
            return self.seen.remove(at);
        }
        let until = Instant::now() + PATIENCE;
        while let Some(event) = self.hear(until) {
            if is(&event) {
                return event;
            }
            self.seen.push(event);
        }
        panic!(
            "{what} did not come. Seen: {:#?}\nMods: {:#}",
            self.seen, self.mods["mods"]
        );
    }

    pub fn start(&mut self, mut request: Value) -> u64 {
        self.next += 1;
        request["id"] = self.next.into();
        assert!(self.send(request));
        self.next
    }

    pub fn answer(&mut self, id: u64) -> Result<Value, String> {
        let answer = self.wait("an answer", |event| {
            event["e"] == "answer" && event["id"] == id
        });
        match answer["error"].as_str() {
            Some(why) => Err(why.to_owned()),
            None => Ok(answer["value"].clone()),
        }
    }

    pub fn ask(&mut self, request: Value) -> Result<Value, String> {
        let id = self.start(request);
        self.answer(id)
    }

    pub fn ok(&mut self, request: Value) -> Value {
        self.ask(request.clone())
            .unwrap_or_else(|why| panic!("{request} was refused: {why}"))
    }

    pub fn why(&mut self, request: Value) -> String {
        self.ask(request.clone()).expect_err("it was not refused")
    }

    pub fn one(&self, id: &str) -> Value {
        self.mods["mods"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|one| one["id"] == id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn offer(&self, id: &str) -> Value {
        self.mods["offers"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|one| one["id"] == id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn until(&mut self, what: &str, is: impl Fn(&Self) -> bool) {
        let until = Instant::now() + PATIENCE;
        while !is(self) {
            match self.hear(until) {
                Some(event) => self.seen.push(event),
                None => panic!("{what} did not come. Mods: {:#}", self.mods),
            }
        }
    }

    pub fn state(&mut self, id: &str, state: &str) -> Value {
        self.until(&format!("{id} {state}"), |desk| {
            desk.one(id)["state"] == state
        });
        self.one(id)
    }

    pub fn turn_on(&mut self, id: &str) -> Value {
        self.until("a fingerprint", |desk| {
            desk.one(id)["fingerprint"]
                .as_str()
                .is_some_and(|print| !print.is_empty())
        });
        let agreed = self.one(id)["fingerprint"].clone();
        self.ok(json!({"do": "turn", "mod": id, "on": true, "agreed": agreed}))
    }

    pub fn ready(&mut self, id: &str) -> Value {
        self.turn_on(id);
        self.state(id, "ready")
    }

    pub fn heard(&mut self, id: &str, t: &str) -> Value {
        self.wait(&format!("{t} to {id}"), |event| {
            event["e"] == "other" && event["mod"] == id && event["line"]["t"] == t
        })["line"]
            .take()
    }

    pub fn press(&mut self, id: &str, with: Value) -> Result<Value, String> {
        self.ask(json!({"do": "press", "mod": id, "with": with}))
    }

    pub fn quiet(&mut self, time: u64, is: impl Fn(&Value) -> bool) {
        let until = Instant::now() + Duration::from_millis(time);
        while let Some(event) = self.hear(until) {
            self.seen.push(event);
        }
        let found = self.seen.iter().find(|event| is(event));
        assert!(found.is_none(), "it came: {found:?}");
    }

    pub fn drain(&mut self) -> Vec<Value> {
        while let Ok(event) = self.events.try_recv() {
            if event["e"] == "mods" {
                self.mods = event.clone();
            }
            self.seen.push(event);
        }
        std::mem::take(&mut self.seen)
    }

    pub fn close(mut self) {
        self.host.take().unwrap().close();
    }
}

type Page =
    Box<dyn Fn(&str, &Map<String, Value>, &str) -> (u16, Vec<(String, String)>, Vec<u8>) + Send>;

#[derive(Clone)]
pub struct Server {
    pub address: String,
    pages: Arc<Mutex<HashMap<String, Page>>>,
    pub asked: Arc<Mutex<Vec<String>>>,
}

impl Server {
    pub fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = Self {
            address: format!("http://{}", listener.local_addr().unwrap()),
            pages: Arc::default(),
            asked: Arc::default(),
        };
        let own = server.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let own = own.clone();
                thread::spawn(move || own.serve(stream));
            }
        });
        server
    }

    pub fn put(
        &self,
        path: &str,
        page: impl Fn(&str, &Map<String, Value>, &str) -> (u16, Vec<(String, String)>, Vec<u8>)
        + Send
        + 'static,
    ) {
        self.pages
            .lock()
            .unwrap()
            .insert(path.to_owned(), Box::new(page));
    }

    pub fn file(&self, path: &str, bytes: Vec<u8>) -> String {
        self.put(path, move |_, _, _| (200, Vec::new(), bytes.clone()));
        format!("{}{path}", self.address)
    }

    pub fn count(&self, path: &str) -> usize {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|one| *one == path)
            .count()
    }

    fn serve(&self, stream: TcpStream) {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut stream = stream;
        loop {
            let mut first = String::new();
            if reader.read_line(&mut first).unwrap_or(0) == 0 {
                return;
            }
            let mut parts = first.split_whitespace();
            let (method, path) = (parts.next().unwrap(), parts.next().unwrap().to_owned());
            let mut heads = Map::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                match line.trim().split_once(": ") {
                    Some((name, value)) => heads.insert(name.to_lowercase(), value.into()),
                    None => break,
                };
            }
            let length = heads
                .get("content-length")
                .and_then(|length| length.as_str()?.parse().ok())
                .unwrap_or(0);
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            self.asked.lock().unwrap().push(path.clone());
            let body = String::from_utf8(body).unwrap();
            let (code, more, bytes) = match self.pages.lock().unwrap().get(&path) {
                Some(page) => page(method, &heads, &body),
                None => (404, Vec::new(), Vec::new()),
            };
            let mut head = format!("HTTP/1.1 {code} X\r\n");
            if !more.iter().any(|(name, _)| name == "Content-Length") {
                head += &format!("Content-Length: {}\r\n", bytes.len());
            }
            for (name, value) in more {
                head += &format!("{name}: {value}\r\n");
            }
            if stream
                .write_all(format!("{head}\r\n").as_bytes())
                .and_then(|()| stream.write_all(&bytes))
                .is_err()
            {
                return;
            }
        }
    }
}

pub struct Shop {
    pub server: Server,
    pub entries: Arc<Mutex<Vec<Value>>>,
    pub place: Place,
}

impl Shop {
    pub fn new() -> Self {
        let shop = Self {
            server: Server::new(),
            entries: Arc::default(),
            place: Place::new("shop"),
        };
        let entries = shop.entries.clone();
        shop.server.put("/catalogue.json", move |_, _, _| {
            let mods = entries.lock().unwrap().clone();
            (
                200,
                Vec::new(),
                json!({"format": 1, "mods": mods}).to_string().into(),
            )
        });
        shop
    }

    pub fn catalogue(&self, id: &str) -> Value {
        json!([{"id": id, "name": id, "address": format!("{}/catalogue.json", self.server.address)}])
    }

    pub fn app(&self, id: &str) -> Value {
        let mut about = app(id);
        about["catalogues"] = self.catalogue("shop");
        about
    }

    pub fn pack(&self, id: &str, version: &str, mut manifest: Value) -> (Value, Vec<u8>) {
        manifest["version"] = version.into();
        let folder = make(&self.place.0.join(format!("{version}/{id}")), manifest);
        let into = self.place.0.join(format!("{version}/packed"));
        let address = format!("{}/{id}-{version}.zip", self.server.address);
        let entry = pack(&folder, &into, &address).unwrap();
        let zip = fs::read(into.join(format!("{id}.zip"))).unwrap();
        (entry.into(), zip)
    }

    pub fn put(&self, entry: Value, zip: Vec<u8>) {
        let path = entry["address"].as_str().unwrap()[self.server.address.len()..].to_owned();
        self.server.file(&path, zip);
        let mut entries = self.entries.lock().unwrap();
        entries.retain(|other| other["id"] != entry["id"]);
        entries.push(entry);
    }

    pub fn add(&self, id: &str, version: &str, manifest: Value) {
        let (entry, zip) = self.pack(id, version, manifest);
        self.put(entry, zip);
    }
}

pub fn versions(place: &Place, id: &str) -> Vec<String> {
    let mut names = fs::read_dir(place.root().join(".got").join(id))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    names.sort();
    names
}

pub fn eventually(what: &str, is: impl Fn() -> bool) {
    let until = Instant::now() + PATIENCE;
    while !is() {
        assert!(Instant::now() < until, "{what} did not happen");
        thread::sleep(Duration::from_millis(20));
    }
}
