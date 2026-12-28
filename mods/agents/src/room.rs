use crate::asking;
use crate::board::{Board, Standing, own};
use crate::launch::Programs;
use crate::link::{BEACON, Heard, LATTICE, Link};
use crate::numbers::{KNOWING, LINGERING, REFRESHING, SENT_KEPT};
use crate::pages;
use crate::pipe::Signal;
use crate::projects::Projects;
use crate::reading::Kept;
use crate::talk::Sent;
use crate::told::Told;
use crate::words::now_ms;
use graphite_mod_kit::{App, Mod, NOTICES};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Instant;

pub const GONE: &str = "That request or session is gone.";

enum News {
    Heard(&'static Link, u64, Heard),
    Look,
}

pub struct State {
    beacon: Standing,
    lattice: Standing,
    pub programs: Programs,
    projects: Projects,
    pub board: Arc<Board>,
    pub answered: BTreeSet<u64>,
    pub sent: Vec<Sent>,
    told: Told,
    asks: usize,
    until: Instant,
}

impl State {
    fn is_settled(&self) -> bool {
        self.beacon.is_known() && self.lattice.is_known()
    }

    fn is_here(&self) -> bool {
        [&self.beacon, &self.lattice]
            .iter()
            .any(|standing| matches!(standing, Standing::Here(_)))
    }

    pub fn build(&mut self) {
        let mut board = Board::new(
            &self.beacon,
            &self.lattice,
            &self.programs,
            &mut self.projects,
        );
        self.answered
            .retain(|id| board.requests.iter().any(|request| request.id == *id));
        board
            .requests
            .retain(|request| !self.answered.contains(&request.id));
        self.sent.retain(|sent| {
            !board.session(&sent.session).is_some_and(|session| {
                session.record.is_none() && session.rests() && session.at > sent.at
            })
        });
        let over = self.sent.len().saturating_sub(SENT_KEPT);
        self.sent.drain(..over);
        self.board = Arc::new(board);
    }

    fn hear(&mut self, link: &Link, heard: Heard) {
        let standing = match link.name == BEACON.name {
            true => &mut self.beacon,
            false => &mut self.lattice,
        };
        let is_first = !matches!(standing, Standing::Here(_));
        *standing = match heard {
            Heard::Here(snapshot) => Standing::Here(snapshot),
            Heard::Away(away) => Standing::Away(away),
        };
        if is_first {
            self.programs = Programs::look();
            self.projects.forget_places();
        }
    }
}

pub struct Room {
    pub app: Arc<App>,
    news: Sender<News>,
    state: Mutex<State>,
    changed: Condvar,
    pub kept: Mutex<BTreeMap<String, Kept>>,
}

#[derive(Default)]
struct Said {
    notices: Option<Vec<Value>>,
    offered: Value,
}

pub fn tidy(value: Value) -> Value {
    match value {
        Value::Object(fields) => fields
            .into_iter()
            .map(|(key, value)| (key, tidy(value)))
            .filter(|(_, value)| {
                !value.is_null()
                    && value.as_str() != Some("")
                    && value.as_array().is_none_or(|list| !list.is_empty())
            })
            .collect(),
        Value::Array(list) => list.into_iter().map(tidy).collect(),
        value => value,
    }
}

pub fn start(app: Arc<App>) -> Arc<dyn Mod> {
    let (news, heard) = channel();
    let room = Arc::new(Room {
        news,
        state: Mutex::new(State {
            beacon: Standing::Unknown,
            lattice: Standing::Unknown,
            programs: Programs::look(),
            projects: Projects::open(&app.folder, &app.hello()["carried"]),
            board: Arc::default(),
            answered: BTreeSet::new(),
            sent: Vec::new(),
            told: Told::default(),
            asks: 0,
            until: Instant::now(),
        }),
        changed: Condvar::new(),
        kept: Mutex::default(),
        app,
    });
    let core = room.clone();
    thread::spawn(move || core.run(&heard));
    room
}

impl Room {
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    pub fn look(&self) {
        let _ = self.news.send(News::Look);
    }

    pub fn is_open(&self, session: &str) -> bool {
        self.open_sessions().contains(own(session))
    }

    pub fn open_sessions(&self) -> BTreeSet<String> {
        self.app
            .open()
            .iter()
            .filter(|with| with["request"].is_null())
            .filter_map(|with| with["session"].as_str())
            .map(|id| own(id).to_owned())
            .collect()
    }

    fn is_followed(&self) -> bool {
        ["sessions", "waiting", NOTICES]
            .iter()
            .any(|widget| self.app.shows(widget))
            || self.app.watched("sessions")
            || !self.app.open().is_empty()
    }

    fn run(self: &Arc<Self>, heard: &Receiver<News>) {
        let mut said = Said::default();
        let mut following = None::<Arc<Signal>>;
        let mut generation = 0;
        let mut pause = None;
        let mut again = None::<Instant>;
        loop {
            let first = match pause {
                None => heard.recv().ok(),
                Some(pause) => heard.recv_timeout(pause).ok(),
            };
            let mut state = self.state();
            let mut has_news = false;
            for news in first.into_iter().chain(heard.try_iter()) {
                if let News::Heard(link, of, heard) = news
                    && of == generation
                {
                    state.hear(link, heard);
                    has_news = true;
                }
            }
            let now = Instant::now();
            let is_wanted = self.is_followed() || state.asks > 0;
            if is_wanted || now < state.until {
                if following.is_none() {
                    generation += 1;
                    following = Some(self.follow(generation));
                }
            } else if let Some(stop) = following.take() {
                stop.set();
                generation += 1;
                (state.beacon, state.lattice) = Default::default();
                state.board = Arc::default();
            }
            if has_news {
                state.build();
                self.changed.notify_all();
            }
            if following.is_none() || !(state.is_settled() || state.is_here()) {
                pause = following.as_ref().map(|_| KNOWING);
                continue;
            }
            let tells = self.app.on("finished");
            if state.is_settled() && state.is_here() {
                let board = state.board.clone();
                state
                    .told
                    .hear(&board, &self.open_sessions(), tells, now_ms());
            }
            let told = if tells {
                state.told.notices.clone()
            } else {
                Vec::new()
            };
            let (board, sent, until) = (state.board.clone(), state.sent.clone(), state.until);
            drop(state);
            self.publish(&mut said, &board, &sent, told);
            let has_talk = !self.open_sessions().is_empty();
            if has_news && has_talk {
                again = Some(now + REFRESHING);
            } else if again.is_some_and(|again| now >= again) || !has_talk {
                again = None;
            }
            pause = [
                again.map(|again| again.saturating_duration_since(now)),
                (!is_wanted).then(|| until.saturating_duration_since(now)),
            ]
            .into_iter()
            .flatten()
            .min();
        }
    }

    fn follow(&self, generation: u64) -> Arc<Signal> {
        let stop = Arc::new(Signal::new().expect("Windows gives an event"));
        for link in [&BEACON, &LATTICE] {
            let (stop, news) = (stop.clone(), self.news.clone());
            thread::spawn(move || {
                link.follow(&stop, |heard| {
                    let _ = news.send(News::Heard(link, generation, heard));
                });
            });
        }
        stop
    }

    fn publish(&self, said: &mut Said, board: &Arc<Board>, sent: &[Sent], told: Vec<Value>) {
        if self.app.shows(NOTICES) {
            let notices = board
                .requests
                .iter()
                .map(|request| (request, board.session(&request.session)))
                .filter(|(_, session)| !session.is_some_and(|session| session.in_view))
                .map(|(request, session)| tidy(asking::notice(request, session)))
                .chain(
                    board
                        .sessions
                        .iter()
                        .filter(|session| !session.followed && session.state.starts_with("needs_"))
                        .map(|session| tidy(asking::needs_you(session))),
                )
                .chain(told.into_iter().map(tidy))
                .collect::<Vec<_>>();
            if said.notices.as_ref() != Some(&notices) {
                self.app.asking(&notices);
                said.notices = Some(notices);
            }
        } else {
            said.notices = None;
        }
        if self.app.watched("sessions") {
            let offered = board.offered();
            if said.offered != offered {
                self.app.offer("sessions", &offered);
                said.offered = offered;
            }
        } else {
            said.offered = Value::Null;
        }
        if self.app.shows("sessions") {
            self.app
                .show("sessions", tidy(pages::sessions(board, now_ms())));
        }
        if self.app.shows("waiting") {
            self.app.show("waiting", tidy(pages::waiting(board)));
        }
        let grows = |with: &Value| with["before"].is_null() && with["new"].is_null();
        for with in self.app.open().iter().filter(|with| grows(with)) {
            if let Ok(view) = self.view(board, sent, with) {
                self.app.show_open(with, &view);
            }
        }
        self.forget();
    }

    pub fn view(&self, board: &Arc<Board>, sent: &[Sent], with: &Value) -> Result<Value, String> {
        let now = now_ms();
        let view = if let Some(id) = with["request"].as_u64() {
            let request = board
                .requests
                .iter()
                .find(|request| request.id == id && with["session"] == request.session);
            match request {
                Some(request) if with["text"] == true => asking::text(request),
                Some(request) => asking::whole(board, request),
                None => json!({"title": "Agents", "empty": GONE}),
            }
        } else if let Some(id) = with["session"].as_str() {
            match (with["steps"].as_u64(), with["before"].as_u64()) {
                (Some(from), _) => self.steps(board, id, from)?,
                (None, Some(before)) => self.earlier(board, id, before, now)?,
                _ if with["hidden"] == true => self.hidden(board.session(id).ok_or(GONE)?),
                _ => self.conversation(board, sent, id, now),
            }
        } else if let Some(id) = with["about"].as_str() {
            match board.session(id) {
                Some(session) => pages::about(session, &self.detail(session)),
                None => {
                    json!({"title": "Session", "empty": board.closed.as_deref().unwrap_or(GONE)})
                }
            }
        } else if with["new"] == true {
            pages::new_agent(board)
        } else if with["list"] == "earlier" {
            pages::earlier(board)
        } else {
            pages::sessions(board, now)
        };
        Ok(tidy(view))
    }

    fn answer(&self, what: &str, message: &Value) -> Result<Value, String> {
        let (state, _) = self
            .changed
            .wait_timeout_while(self.state(), KNOWING, |state| !state.is_settled())
            .unwrap();
        let (board, sent) = (state.board.clone(), state.sent.clone());
        let is_here = |standing: &Standing| matches!(standing, Standing::Here(_));
        let names = [(&BEACON, &state.beacon), (&LATTICE, &state.lattice)]
            .into_iter()
            .filter(|(_, standing)| is_here(standing))
            .map(|(link, _)| link.name)
            .collect::<Vec<_>>();
        drop(state);
        match what {
            "check" => match &board.problem {
                Some(problem) => Err(problem.clone()),
                None => Ok(board
                    .note
                    .clone()
                    .unwrap_or_else(|| format!("Connected to {}", names.join(" and ")))
                    .into()),
            },
            "open" => self.view(&board, &sent, &message["with"]),
            "press" => self.press(&board, message),
            "do" if message["act"] == "message" => {
                let text = |key: &str| message[key].as_str().unwrap_or_default();
                self.say(&board, text("session"), text("text"))?;
                Ok(Value::Null)
            }
            _ => Err("Action not supported by Agents.".to_owned()),
        }
    }
}

impl Mod for Room {
    fn asked(&self, what: &str, message: &Value) -> Result<Value, String> {
        self.state().asks += 1;
        self.look();
        let answer = self.answer(what, message);
        let mut state = self.state();
        state.asks -= 1;
        state.until = Instant::now() + LINGERING;
        drop(state);
        self.look();
        answer
    }

    fn settings_changed(&self) {
        self.look();
    }

    fn shown_changed(&self) {
        self.look();
    }
}
