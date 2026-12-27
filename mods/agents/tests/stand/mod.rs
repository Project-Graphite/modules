use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PeekNamedPipe};

const PIPE_ACCESS_DUPLEX: u32 = 3;
const PATIENCE: Duration = Duration::from_secs(10);

static NEXT: AtomicU64 = AtomicU64::new(1);

fn fresh() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

pub fn until<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < end, "waited in vain for {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

#[derive(Default)]
struct Served {
    snapshot: Mutex<(u64, Option<Value>)>,
    requests: Mutex<Vec<Value>>,
    followers: AtomicUsize,
    is_closed: Mutex<bool>,
    fails: Mutex<Option<String>>,
}

pub struct Server {
    home: PathBuf,
    served: Arc<Served>,
}

impl Server {
    pub fn open(home: &Path, hello: &'static str, version: Option<u32>, snapshot: Value) -> Self {
        let name = format!(r"\\.\pipe\agents-test-{}", fresh());
        let token = "7a".repeat(32);
        let served = Arc::new(Served::default());
        *served.snapshot.lock().unwrap() = (1, Some(snapshot));
        let first = instance(&name);
        fs::create_dir_all(home).unwrap();
        let mut endpoint = format!("{name}\n{token}\n");
        if let Some(version) = version {
            endpoint += &format!("{version}\n");
        }
        fs::write(home.join("endpoint"), endpoint).unwrap();
        let of = served.clone();
        thread::spawn(move || {
            let mut next = Some(first);
            while let Some(pipe) = next.take() {
                let is_connected = unsafe { ConnectNamedPipe(pipe.as_raw_handle(), null_mut()) }
                    != 0
                    || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
                if *of.is_closed.lock().unwrap() {
                    return;
                }
                next = Some(instance(&name));
                if is_connected {
                    let (of, greeting) = (of.clone(), format!("{hello}{token}"));
                    thread::spawn(move || serve(pipe, &greeting, &of));
                }
            }
        });
        Self {
            home: home.to_owned(),
            served,
        }
    }

    pub fn publish(&self, snapshot: Value) {
        let mut current = self.served.snapshot.lock().unwrap();
        *current = (current.0 + 1, Some(snapshot));
    }

    pub fn fail(&self, why: Option<&str>) {
        *self.served.fails.lock().unwrap() = why.map(str::to_owned);
    }

    pub fn requests(&self) -> Vec<Value> {
        self.served.requests.lock().unwrap().clone()
    }

    pub fn asked(&self) -> Vec<Value> {
        let is_reading = |request: &Value| request["op"] == "detail";
        self.requests()
            .into_iter()
            .filter(|request| !is_reading(request))
            .collect()
    }

    pub fn followers(&self) -> usize {
        self.served.followers.load(Ordering::SeqCst)
    }

    pub fn close(&self, leaves_endpoint: bool) {
        *self.served.is_closed.lock().unwrap() = true;
        let endpoint = self.home.join("endpoint");
        let written = fs::read_to_string(&endpoint).unwrap_or_default();
        if !leaves_endpoint {
            fs::remove_file(&endpoint).unwrap();
        }
        if let Some(name) = written.lines().next() {
            drop(File::options().read(true).write(true).open(name));
        }
        until("everybody to leave", || {
            (self.followers() == 0).then_some(())
        });
    }
}

fn instance(name: &str) -> File {
    let name = name.encode_utf16().chain([0]).collect::<Vec<_>>();
    let pipe = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX,
            0,
            255,
            65_536,
            65_536,
            0,
            null(),
        )
    };
    assert_ne!(pipe, INVALID_HANDLE_VALUE);
    unsafe { File::from_raw_handle(pipe) }
}

fn serve(mut pipe: File, greeting: &str, of: &Served) {
    let mut hello = vec![0; greeting.len()];
    if pipe.read_exact(&mut hello).is_err() || hello != greeting.as_bytes() {
        return;
    }
    let mut line = String::new();
    let mut reader = BufReader::new(pipe.try_clone().unwrap());
    if reader.read_line(&mut line).unwrap_or_default() == 0 {
        return;
    }
    let request = serde_json::from_str::<Value>(&line).unwrap();
    if request["op"] != "subscribe" {
        let reply = reply(&request, of);
        of.requests.lock().unwrap().push(request);
        let _ = writeln!(pipe, "{reply}");
        let _ = pipe.flush();
        let _ = reader.read_line(&mut line);
        return;
    }
    of.followers.fetch_add(1, Ordering::SeqCst);
    let mut sent = 0;
    while !*of.is_closed.lock().unwrap() {
        let is_there = unsafe {
            PeekNamedPipe(
                pipe.as_raw_handle(),
                null_mut(),
                0,
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if is_there == 0 {
            break;
        }
        let (version, snapshot) = of.snapshot.lock().unwrap().clone();
        if version != sent {
            sent = version;
            if writeln!(pipe, "{}", json!({"ok": true, "snapshot": snapshot})).is_err() {
                break;
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
    of.followers.fetch_sub(1, Ordering::SeqCst);
}

fn reply(request: &Value, of: &Served) -> Value {
    if let Some(why) = of.fails.lock().unwrap().as_ref() {
        return json!({"ok": false, "error": why});
    }
    if request["text"] == "refuse this" {
        return json!({"ok": false, "error": "That session is not open any more"});
    }
    match request["op"].as_str().unwrap() {
        "queue_prompt" => json!({"ok": true, "prompt_path": "at_turn_end"}),
        "say" => json!({"ok": true, "at_turn_end": true}),
        "detail" => json!({"ok": true, "detail": {
            "session_id": "s1",
            "timeline": [],
            "last_message": "Done",
            "steps": vec![
                json!({"id": "1", "t_ms": 1, "kind": "tool", "label": "Run tests", "status": "ok", "duration_ms": 1200});
                if request["session_id"] == "copilot:long" { 15 } else { 1 }
            ],
            "tasks": [
                {"id": "1", "subject": "Review the queue", "done": true},
                {"id": "2", "subject": "Check the build", "done": false},
                {"id": "3", "subject": "Write the summary", "done": false},
            ],
        }}),
        _ => json!({"ok": true}),
    }
}

pub struct Desk {
    pub root: PathBuf,
}

impl Desk {
    pub fn new() -> Self {
        let root = std::env::temp_dir().join(format!("agents-test-{}", fresh()));
        for folder in ["beacon", "lattice", "home", "data", "bin", "app/.git"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        Self { root }
    }

    pub fn path(&self, name: &str) -> String {
        self.root.join(name).to_str().unwrap().to_owned()
    }

    pub fn beacon(&self, snapshot: Value) -> Server {
        fs::create_dir_all(self.root.join("beacon/bin")).unwrap();
        fs::write(self.root.join("beacon/bin/beacon-hook.exe"), "").unwrap();
        Server::open(&self.root.join("beacon"), "BCC1", None, snapshot)
    }

    pub fn lattice(&self, snapshot: Value) -> Server {
        Server::open(&self.root.join("lattice"), "LAT1", Some(1), snapshot)
    }

    pub fn install(&self, agent: &str) {
        let program = env!("CARGO_BIN_EXE_graphite-agents");
        let stand_in = Path::new(program).with_file_name(r"examples\stand_in_agent.exe");
        fs::copy(stand_in, self.root.join("bin").join(agent)).unwrap();
    }

    pub fn started(&self) -> Value {
        let record = self.root.join("started.json");
        let started = until("the agent to start", || fs::read(&record).ok());
        fs::remove_file(&record).unwrap();
        serde_json::from_slice(&started).unwrap()
    }

    pub fn run(&self, hello: Value) -> Running {
        Running::start(self, hello)
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let root = self.root.clone();
        until("the test folder to go", || {
            (fs::remove_dir_all(&root).is_ok() || !root.exists()).then_some(())
        });
    }
}

#[derive(Default)]
struct Heard {
    messages: Mutex<Vec<Value>>,
    came: Condvar,
}

pub struct Running {
    child: Child,
    input: Option<ChildStdin>,
    heard: Arc<Heard>,
    _job: OwnedHandle,
}

fn job(child: &Child) -> OwnedHandle {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags =
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
    unsafe {
        let job = CreateJobObjectW(null(), null());
        assert_ne!(
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            ),
            0
        );
        assert_ne!(AssignProcessToJobObject(job, child.as_raw_handle()), 0);
        OwnedHandle::from_raw_handle(job)
    }
}

impl Running {
    fn start(desk: &Desk, more: Value) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_graphite-agents"))
            .env("BEACON_HOME", desk.root.join("beacon"))
            .env("LATTICE_DATA", desk.root.join("lattice"))
            .env("LOCALAPPDATA", desk.root.join("home"))
            .env("USERPROFILE", desk.root.join("home"))
            .env("PATH", desk.root.join("bin"))
            .env("STAND_IN_RECORD", desk.root.join("started.json"))
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let job = job(&child);
        let heard = Arc::new(Heard::default());
        let (lines, of) = (
            BufReader::new(child.stdout.take().unwrap()).lines(),
            heard.clone(),
        );
        thread::spawn(move || {
            for line in lines.map_while(Result::ok) {
                of.messages
                    .lock()
                    .unwrap()
                    .push(serde_json::from_str(&line).unwrap());
                of.came.notify_all();
            }
        });
        let input = child.stdin.take();
        let mut running = Self {
            child,
            input,
            heard,
            _job: job,
        };
        let mut hello = json!({
            "t": "hello",
            "api": 1,
            "app": {"id": "test", "name": "Test", "version": "1.0.0"},
            "folder": desk.path("data"),
            "settings": {},
            "limits": {"view": 1_000_000},
        });
        for (key, value) in more.as_object().into_iter().flatten() {
            hello[key] = value.clone();
        }
        running.say(&hello);
        running
    }

    pub fn say(&mut self, message: &Value) {
        writeln!(self.input.as_mut().unwrap(), "{message}").unwrap();
    }

    pub fn shown(&mut self, widgets: &[&str], notices: bool, open: &[Value]) {
        self.say(&json!({"t": "shown", "widgets": widgets, "banners": notices, "open": open}));
    }

    pub fn heard(&self) -> Vec<Value> {
        self.heard.messages.lock().unwrap().clone()
    }

    pub fn wait<T>(&self, what: &str, look: impl Fn(&[Value]) -> Option<T>) -> T {
        let end = Instant::now() + PATIENCE;
        let mut messages = self.heard.messages.lock().unwrap();
        loop {
            if let Some(found) = look(&messages) {
                return found;
            }
            let left = end.saturating_duration_since(Instant::now());
            assert!(
                !left.is_zero(),
                "waited in vain for {what}, last {:#?}",
                messages.last()
            );
            messages = self.heard.came.wait_timeout(messages, left).unwrap().0;
        }
    }

    pub fn last(&self, what: &str, key: &str, look: impl Fn(&Value) -> bool) -> Value {
        self.wait(what, |messages| {
            let last = messages.iter().rev().find_map(|message| match key {
                "asking" => message.get("asking"),
                "sessions" | "waiting" if message["widget"] == key => message.get("view"),
                "topic" if message["t"] == "topic" => message.get("value"),
                "open" if message["t"] == "show" => message.get("with").and(message.get("view")),
                _ => None,
            });
            last.filter(|last| look(last)).cloned()
        })
    }

    pub fn ask(&mut self, what: &str, more: Value) -> Result<Value, String> {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let mut message = more;
        message["t"] = "ask".into();
        message["id"] = id.into();
        message["what"] = what.into();
        self.say(&message);
        let answer = self.wait("an answer", |messages| {
            messages
                .iter()
                .find(|message| message["t"] == "answer" && message["id"] == id)
                .cloned()
        });
        match answer["error"].as_str() {
            Some(error) => Err(error.to_owned()),
            None => Ok(answer["value"].clone()),
        }
    }

    pub fn open(&mut self, with: Value) -> Value {
        self.ask("open", json!({"with": with})).unwrap()
    }

    pub fn press(&mut self, with: Value, more: Value) -> Result<Value, String> {
        let mut message = more;
        message["with"] = with;
        self.ask("press", message)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        drop(self.input.take());
        let _ = self.child.wait();
    }
}

pub fn rows(view: &Value) -> Vec<String> {
    view["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let text = ["head", "title", "text"]
                .iter()
                .find_map(|key| row[*key].as_str());
            text.map(|text| match row["from"].as_str() {
                Some("person") => format!("me: {text}"),
                Some(_) => format!("agent: {text}"),
                None => text.to_owned(),
            })
        })
        .collect()
}

pub fn button(view: &Value, title: &str) -> Value {
    fn look(value: &Value, title: &str) -> Option<Value> {
        match value {
            Value::Object(fields) => {
                let is_button = fields.get("title").is_some_and(|name| name == title);
                let act = fields.get("press").or_else(|| fields.get("open"));
                match act.filter(|_| is_button) {
                    Some(act) => Some(act.clone()),
                    None => fields.values().find_map(|value| look(value, title)),
                }
            }
            Value::Array(list) => list.iter().find_map(|value| look(value, title)),
            _ => None,
        }
    }
    look(view, title).unwrap_or_else(|| panic!("no {title} in {view:#}"))
}
