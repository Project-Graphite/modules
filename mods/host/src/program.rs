use crate::api::{Fields, Json, Place};
use crate::limits::{Limits, time};
use crate::queue::locked;
use crate::secrets::{self, Secret};
use crate::store;
use crate::tree::{self, Tree};
use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use std::{env, thread};

const NO_SUCH_PROGRAM: i32 = 9009;

pub struct Spec {
    pub folder: PathBuf,
    pub is_got: bool,
    pub run: String,
    pub arguments: Vec<String>,
    pub with: String,
    pub once: Option<PathBuf>,
    pub data: PathBuf,
    pub secrets: Vec<Secret>,
}

pub enum Said {
    Answer(u64, Result<Json, String>),
    Asking(Vec<Value>),
    State(Value),
    Watch(BTreeMap<String, u64>),
    Topic(String, Json),
    Read {
        id: Value,
        topics: Vec<String>,
        fresh: bool,
    },
    Do(Value, Fields),
    Other(Fields),
}

pub enum End {
    NotStarted(String),
    Held,
    Missing,
    Stopped,
}

pub enum What {
    Began(Began),
    Said(Said),
    Showed(Place),
    CaughtUp,
    Log(String),
    Ended(End),
}

pub struct Began {
    pub secrets: BTreeMap<String, String>,
    pub out: Out,
    pub tree: Arc<Tree>,
    pub views: Arc<Views>,
}

pub type Tell = Arc<dyn Fn(What) -> bool + Send + Sync>;

#[derive(Default)]
struct Count {
    unread: AtomicU64,
    held: AtomicBool,
}

pub struct Out {
    lines: Sender<Arc<str>>,
    count: Arc<Count>,
}

impl Out {
    pub fn say(&self, line: Arc<str>) -> u64 {
        let before = self.count.unread.fetch_add(1, Ordering::Relaxed);
        let _ = self.lines.send(line);
        before + 1
    }

    pub fn follows(&self, most: u64) -> bool {
        self.count.unread.load(Ordering::Relaxed) < most || {
            self.count.held.store(true, Ordering::Release);
            self.count.unread.load(Ordering::Acquire) == 0
        }
    }
}

#[derive(Default)]
pub struct Views(Mutex<Vec<(Place, Json)>>);

impl Views {
    fn put(&self, place: Place, view: Json) -> bool {
        let mut waiting = locked(&self.0);
        match waiting.iter_mut().find(|(other, _)| *other == place) {
            Some((_, older)) => {
                *older = view;
                false
            }
            None => {
                waiting.push((place, view));
                true
            }
        }
    }

    pub fn take(&self, place: &Place) -> Option<Json> {
        let mut waiting = locked(&self.0);
        let at = waiting.iter().position(|(other, _)| other == place)?;
        Some(waiting.swap_remove(at).1)
    }
}

pub fn line(message: &Value) -> Arc<str> {
    ascii(message.to_string())
}

pub fn ascii(text: String) -> Arc<str> {
    if text.is_ascii() {
        return text.into();
    }
    let mut escaped = String::with_capacity(text.len());
    for letter in text.chars() {
        if letter.is_ascii() {
            escaped.push(letter);
        } else {
            for unit in letter.encode_utf16(&mut [0; 2]) {
                let _ = write!(escaped, "\\u{unit:04x}");
            }
        }
    }
    escaped.into()
}

pub fn on_path(name: &str) -> Option<PathBuf> {
    let endings: &[&str] = if cfg!(windows) {
        &["exe", "cmd", "bat"]
    } else {
        &[""]
    };
    env::split_paths(&env::var_os("PATH")?)
        .flat_map(|folder| {
            endings.iter().map(move |ending| match *ending {
                "" => folder.join(name),
                ending if Path::new(name).extension().is_some_and(|own| own == ending) => {
                    folder.join(name)
                }
                ending => folder.join(name).with_added_extension(ending),
            })
        })
        .find(|place| fs::symlink_metadata(place).is_ok_and(|about| !about.is_dir()))
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Parts<'a> {
    #[serde(borrow)]
    t: Option<&'a RawValue>,
    #[serde(borrow)]
    id: Option<&'a RawValue>,
    #[serde(borrow)]
    widget: Option<&'a RawValue>,
    #[serde(borrow)]
    with: Option<&'a RawValue>,
    #[serde(borrow)]
    view: Option<&'a RawValue>,
    #[serde(borrow)]
    value: Option<&'a RawValue>,
    #[serde(borrow)]
    error: Option<&'a RawValue>,
    #[serde(borrow)]
    asking: Option<&'a RawValue>,
    #[serde(borrow)]
    state: Option<&'a RawValue>,
    #[serde(borrow)]
    topics: Option<&'a RawValue>,
    #[serde(borrow)]
    topic: Option<&'a RawValue>,
    #[serde(borrow)]
    fresh: Option<&'a RawValue>,
    #[serde(borrow, rename = "do")]
    act: Option<&'a RawValue>,
}

enum Heard {
    Said(Said),
    Show(Place, Json),
    Nothing,
}

fn of<T: serde::de::DeserializeOwned>(part: Option<&RawValue>) -> Option<T> {
    serde_json::from_str(part?.get()).ok()
}

fn hear(line: &[u8]) -> serde_json::Result<Heard> {
    let parts = serde_json::from_slice::<Parts>(line)?;
    let kind = of::<String>(parts.t).unwrap_or_default();
    let raw = |part: Option<&RawValue>| part.unwrap_or(RawValue::NULL).to_owned();
    let heard = match kind.as_str() {
        "show" => {
            let place = match parts.with {
                Some(_) => of(parts.with).map(Place::With),
                None => of(parts.widget).map(Place::Widget),
            };
            match (place, parts.view) {
                (Some(place), Some(view)) => Heard::Show(place, view.to_owned()),
                _ => Heard::Nothing,
            }
        }
        "answer" => match of(parts.id) {
            Some(id) => Heard::Said(Said::Answer(
                id,
                of::<String>(parts.error).map_or_else(|| Ok(raw(parts.value)), Err),
            )),
            None => Heard::Nothing,
        },
        "asking" => of(parts.asking).map_or(Heard::Nothing, |all: Vec<Value>| {
            Heard::Said(Said::Asking(
                all.into_iter().filter(Value::is_object).collect(),
            ))
        }),
        "state" => Heard::Said(Said::State(of(parts.state).unwrap_or_default())),
        "watch" => Heard::Said(Said::Watch(of(parts.topics).unwrap_or_default())),
        "topic" => of(parts.topic).map_or(Heard::Nothing, |topic| {
            Heard::Said(Said::Topic(topic, raw(parts.value)))
        }),
        "read" => Heard::Said(Said::Read {
            id: of(parts.id).unwrap_or_default(),
            topics: of(parts.topics).unwrap_or_default(),
            fresh: of(parts.fresh).unwrap_or_default(),
        }),
        "do" => Heard::Said(Said::Do(
            of(parts.id).unwrap_or_default(),
            of(parts.act).unwrap_or_default(),
        )),
        _ => Heard::Said(Said::Other(serde_json::from_slice(line)?)),
    };
    Ok(heard)
}

fn lines(from: impl Read, longest: u64, mut each: impl FnMut(Option<&[u8]>)) {
    let mut from = BufReader::new(from);
    loop {
        let mut line = Vec::new();
        match (&mut from).take(longest).read_until(b'\n', &mut line) {
            Ok(1..) => {}
            _ => return,
        }
        if line.len() as u64 == longest && !line.ends_with(b"\n") {
            each(None);
            if from.skip_until(b'\n').is_err() {
                return;
            }
        } else if !line.trim_ascii().is_empty() {
            each(Some(&line));
        }
    }
}

fn write_all(to: ChildStdin, lines: &Receiver<Arc<str>>, count: &Count, tell: &Tell) {
    let mut to = BufWriter::new(to);
    while let Ok(line) = lines.recv() {
        let mut next = Some(line);
        while let Some(line) = next {
            if to
                .write_all(line.as_bytes())
                .and_then(|()| to.write_all(b"\n"))
                .is_err()
            {
                return;
            }
            count.unread.fetch_sub(1, Ordering::Release);
            next = lines.try_recv().ok();
        }
        if to.flush().is_err() {
            return;
        }
        if count.held.swap(false, Ordering::AcqRel) {
            tell(What::CaughtUp);
        }
    }
}

pub fn start(spec: Spec, limits: Arc<Limits>, tell: Tell) {
    thread::spawn(move || {
        let end = live(&spec, &limits, &tell).unwrap_or_else(|end| end);
        tell(What::Ended(end));
    });
}

fn read_the_rest(read: &Receiver<()>, count: &AtomicU64, limits: &Limits) {
    let until = Instant::now() + time(limits.busy);
    let mut before = count.load(Ordering::Relaxed);
    while read.recv_timeout(time(limits.settle)) == Err(RecvTimeoutError::Timeout) {
        let now = count.load(Ordering::Relaxed);
        if now == before || Instant::now() > until {
            return;
        }
        before = now;
    }
}

fn not_started(error: &io::Error) -> End {
    End::NotStarted(error.to_string())
}

fn live(spec: &Spec, limits: &Arc<Limits>, tell: &Tell) -> Result<End, End> {
    let _version = spec
        .is_got
        .then(|| store::holds(&spec.folder))
        .transpose()
        .map_err(|error| not_started(&error))?;
    let _only = match &spec.once {
        None => None,
        Some(file) => {
            let lock = store::open(file).map_err(|error| not_started(&error))?;
            lock.try_lock().map_err(|_| End::Held)?;
            Some(lock)
        }
    };
    fs::create_dir_all(&spec.data).map_err(|error| not_started(&error))?;
    let secrets = secrets::all(limits, &spec.secrets).map_err(End::NotStarted)?;
    let file = spec.folder.join(&spec.run);
    let mut command = if spec.with.is_empty() {
        Command::new(file)
    } else {
        let mut command = Command::new(on_path(&spec.with).ok_or(End::Missing)?);
        command.arg(file);
        command
    };
    command
        .args(&spec.arguments)
        .current_dir(&spec.folder)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (mut child, tree) = tree::start(&mut command).map_err(|error| not_started(&error))?;
    drop(command);
    let (Some(input), Some(output), Some(errors)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        unreachable!("all three were asked for as pipes");
    };
    let tree = Arc::new(tree);
    let views = Arc::<Views>::default();
    let count = Arc::<Count>::default();
    let (line, written) = channel();
    let is_heard = tell(What::Began(Began {
        secrets,
        out: Out {
            lines: line,
            count: count.clone(),
        },
        tree: tree.clone(),
        views: views.clone(),
    }));
    if !is_heard {
        tree.end();
    }
    let writing = tell.clone();
    thread::spawn(move || write_all(input, &written, &count, &writing));
    let (reading, read) = channel::<()>();
    let count = Arc::<AtomicU64>::default();
    let (logging, longest) = (tell.clone(), limits.line);
    let (letters, logs, until_logged) = (limits.log as usize, count.clone(), reading.clone());
    thread::spawn(move || {
        let _until_logged = until_logged;
        lines(errors, longest, |line| {
            logs.fetch_add(1, Ordering::Relaxed);
            let text = line.map_or(Cow::Borrowed("a line that is too long"), |line| {
                String::from_utf8_lossy(line)
            });
            logging(What::Log(text.trim().chars().take(letters).collect()));
        });
    });
    let (hearing, words) = (tell.clone(), count.clone());
    thread::spawn(move || {
        let _until_heard = reading;
        lines(output, longest, |line| {
            words.fetch_add(1, Ordering::Relaxed);
            let heard = line.map(hear);
            match heard {
                Some(Ok(Heard::Said(said))) => {
                    hearing(What::Said(said));
                }
                Some(Ok(Heard::Show(place, view))) => {
                    if views.put(place.clone(), view) {
                        hearing(What::Showed(place));
                    }
                }
                Some(Ok(Heard::Nothing)) => {}
                Some(Err(why)) => {
                    hearing(What::Log(format!(
                        "said something that is not a message: {why}"
                    )));
                }
                None => {
                    hearing(What::Log("said a line that is too long".to_owned()));
                }
            }
        });
    });
    let status = child.wait();
    tree.end();
    read_the_rest(&read, &count, limits);
    match status {
        Ok(status) if !spec.with.is_empty() && status.code() == Some(NO_SUCH_PROGRAM) => {
            Err(End::Missing)
        }
        _ => Ok(End::Stopped),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_cut_at_the_limit_and_the_next_one_is_heard() {
        let mut heard = Vec::new();
        lines(&b"one\n\r\n0123456789\ntwo"[..], 8, |line| {
            heard.push(line.map(|line| String::from_utf8_lossy(line).into_owned()));
        });
        assert_eq!(
            heard,
            [Some("one\n".to_owned()), None, Some("two".to_owned())]
        );
    }

    #[test]
    fn a_line_for_a_mod_can_be_read_in_any_code_page() {
        let message = serde_json::json!({"t": "topic", "value": "Größe 🙂"});
        let written = line(&message);
        assert!(written.is_ascii());
        assert_eq!(serde_json::from_str::<Value>(&written).unwrap(), message);
    }

    #[test]
    fn a_view_waits_as_the_newest_one_and_what_is_unknown_is_kept_whole() {
        let views = Views::default();
        let place = || Place::Widget("last".to_owned());
        for (number, first) in [(1, true), (2, false), (3, false)] {
            let line = format!(r#"{{"t":"show","widget":"last","view":{{"n":{number}}}}}"#);
            let Ok(Heard::Show(shown, view)) = hear(line.as_bytes()) else {
                panic!("not a view")
            };
            assert_eq!(shown, place());
            assert_eq!(views.put(shown, view), first);
        }
        assert_eq!(views.take(&place()).unwrap().get(), r#"{"n":3}"#);
        assert!(views.take(&place()).is_none());
        let Ok(Heard::Said(Said::Other(fields))) = hear(br#"{"t":"glow","id":4,"far":true}"#)
        else {
            panic!("not unknown")
        };
        assert_eq!(
            Value::Object(fields),
            serde_json::json!({"t": "glow", "id": 4, "far": true})
        );
        let Ok(Heard::Said(Said::Answer(7, Err(why)))) =
            hear(br#"{"t":"answer","id":7,"error":"No"}"#)
        else {
            panic!("not an error")
        };
        assert_eq!(why, "No");
        assert!(hear(b"hello").is_err());
    }
}
