use crate::api::{App, Event, Offered, Request, Sent};
use crate::core::{Core, Message};
use crate::manifest::{Manifest, plain};
use crate::queue::{Inbox, Outbox};
use crate::store::{self, GOT, Store, folders};
use serde_json::Value;
use std::env;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::thread::{self, JoinHandle};

pub struct Host {
    inbox: Arc<Inbox<Message>>,
    outbox: Arc<Outbox>,
    threads: [Option<JoinHandle<()>>; 2],
}

struct Over(Arc<Inbox<Message>>);

impl Drop for Over {
    fn drop(&mut self) {
        self.0.end();
    }
}

impl Host {
    pub fn open(app: App, heard: impl Fn(Event) + Send + Sync + 'static) -> Result<Self, String> {
        let is_moved = env::var_os("GRAPHITE_MODS").is_some_and(|place| !place.is_empty());
        Self::start(store::root()?, is_moved, app, heard)
    }

    pub fn open_in(
        root: PathBuf,
        app: App,
        heard: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        Self::start(root, true, app, heard)
    }

    fn start(
        root: PathBuf,
        is_moved: bool,
        app: App,
        heard: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        if !plain(&app.id) {
            return Err(
                "The app id must contain only lowercase letters, digits and hyphens".to_owned(),
            );
        }
        let store =
            Store::new(root).map_err(|error| format!("The mods folder cannot be used: {error}"))?;
        let inbox = Arc::new(Inbox::new(app.limits.unread));
        let outbox = Arc::new(Outbox::new(app.limits.unread));
        let core = Core::new(app, store, is_moved, inbox.clone(), outbox.clone());
        let over = Over(inbox.clone());
        let telling = outbox.clone();
        Ok(Self {
            inbox,
            outbox,
            threads: [
                Some(thread::spawn(move || {
                    let _over = over;
                    core.run();
                })),
                Some(thread::spawn(move || telling.run(heard))),
            ],
        })
    }

    pub fn send(&self, request: Request) -> bool {
        self.put(None, Ok(request))
    }

    pub fn ask(&self, id: impl Into<Value>, request: Request) -> bool {
        self.put(Some(id.into()), Ok(request))
    }

    pub fn send_json(&self, request: &str) -> bool {
        Sent::read(request).is_some_and(|sent| self.put(sent.id, sent.request))
    }

    fn put(&self, id: Option<Value>, request: Result<Request, String>) -> bool {
        self.inbox.put_from_app(Message::App(id, request), false)
    }

    pub fn close(self) {
        drop(self);
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.inbox.put_from_app(Message::Close, true);
        let [core, events] = &mut self.threads;
        let _ = core.take().map(JoinHandle::join);
        self.outbox.end();
        let _ = events.take().map(JoinHandle::join);
    }
}

pub fn leave(root: Option<PathBuf>, app: &str) -> Result<Vec<String>, String> {
    let root = root.map_or_else(store::root, Ok)?;
    let versions = folders(&root.join(GOT))
        .into_iter()
        .flat_map(|(_, folder)| folders(&folder));
    let needs = folders(&root)
        .into_iter()
        .chain(versions)
        .filter_map(|(_, folder)| Manifest::read(&folder).ok())
        .flat_map(|manifest| manifest.needs)
        .map(|id| Offered {
            id,
            about: String::new(),
        })
        .collect();
    let app = App {
        id: app.to_owned(),
        name: app.to_owned(),
        topics: needs,
        catalogues: Vec::new(),
        ..App::default()
    };
    let (telling, told) = channel();
    let host = Host::open_in(root, app, move |event| {
        let _ = telling.send(event);
    })?;
    host.send(Request::Start);
    host.ask(1, Request::Leave);
    let mut problems = Vec::new();
    for event in told {
        match event {
            Event::Answer { answer, .. } => return answer.map(|_| problems),
            Event::Said {
                text, bad: true, ..
            } => problems.push(text),
            _ => {}
        }
    }
    Err("The mods host stopped before finishing".to_owned())
}
