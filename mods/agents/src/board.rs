use crate::launch::Programs;
use crate::link::{Away, BEACON, LATTICE};
use crate::numbers::{
    FOLDERS_OFFERED, LONGEST_LINE, LONGEST_PLAN, LONGEST_PREVIEW, LONGEST_QUESTION, LONGEST_TITLE,
};
use crate::projects::Projects;
use crate::words::{field, folder_name, list};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub enum Standing {
    #[default]
    Unknown,
    Away(Away),
    Here(Value),
}

impl Standing {
    pub fn is_known(&self) -> bool {
        !matches!(self, Self::Unknown)
    }

    fn snapshot(&self) -> &Value {
        match self {
            Self::Here(snapshot) => snapshot,
            _ => &Value::Null,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Section {
    Attention,
    Working,
    Finished,
    Earlier,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Route {
    Say,
    Prompt,
    Resume,
    Reopen,
}

#[derive(Clone, Default, Debug)]
pub struct Session {
    pub id: String,
    pub key: String,
    pub agent: String,
    pub title: String,
    pub project: String,
    pub branch: String,
    pub model: String,
    pub folder: Option<String>,
    pub state: String,
    pub doing: String,
    pub last: String,
    pub error: String,
    pub at: u64,
    pub ended_at: Option<u64>,
    pub record: Option<String>,
    pub tasks: (u64, u64),
    pub in_view: bool,
    pub background: bool,
    pub hidden: bool,
    pub wakes: bool,
    pub followed: bool,
    pub in_lattice: bool,
    pub stops: bool,
    pub route: Option<Route>,
}

impl Session {
    pub fn own(&self) -> &str {
        own(&self.id)
    }

    pub fn name(&self) -> &str {
        [&self.title, &self.project]
            .into_iter()
            .find(|name| !name.is_empty())
            .map_or("Session", String::as_str)
    }

    pub fn section(&self) -> Section {
        match self.state.as_str() {
            "working" | "starting" => Section::Working,
            "done" => Section::Finished,
            "error" | "stalled" => Section::Attention,
            state if state.starts_with("needs_") => Section::Attention,
            _ => Section::Earlier,
        }
    }

    pub fn rests(&self) -> bool {
        matches!(self.state.as_str(), "idle" | "done" | "error" | "ended")
    }

    pub fn is_stopped(&self) -> bool {
        matches!(self.state.as_str(), "done" | "error" | "stalled")
    }
}

pub fn own(id: &str) -> &str {
    id.split_once(':').map_or(id, |(_, own)| own)
}

pub struct Question {
    pub text: String,
    pub asked: String,
    pub options: Vec<String>,
    pub many: bool,
}

pub struct Request {
    pub id: u64,
    pub session: String,
    pub kind: String,
    pub tool: String,
    pub preview: String,
    pub is_part: bool,
    pub plan: String,
    pub questions: Vec<Question>,
    pub at: Option<u64>,
    pub until: Option<u64>,
}

pub struct Window {
    pub name: String,
    pub used: f64,
    pub resets: Option<u64>,
}

pub struct Limit {
    pub name: String,
    pub windows: Vec<Window>,
}

#[derive(Default)]
pub struct Board {
    pub sessions: Vec<Session>,
    pub requests: Vec<Request>,
    pub agents: BTreeMap<String, String>,
    pub folders: Vec<String>,
    pub limits: Vec<Limit>,
    pub last_agent: Option<String>,
    pub last_folder: Option<String>,
    pub starts_in_lattice: BTreeSet<String>,
    pub closed: Option<String>,
    pub problem: Option<String>,
    pub note: Option<String>,
}

fn state(session: &Value) -> String {
    match session["state"].as_str() {
        None => "ended".to_owned(),
        Some("Needs you") => "needs_input".to_owned(),
        Some("Failed") => "error".to_owned(),
        Some("Finished") => "done".to_owned(),
        Some(state) => state.to_lowercase(),
    }
}

fn is_part(pending: &Value) -> bool {
    let is_cut = pending["preview"]
        .as_str()
        .is_some_and(|preview| preview.ends_with("..."));
    is_cut
        || pending["tool_input"].as_object().is_some_and(|fields| {
            !fields.contains_key("command")
                && fields
                    .keys()
                    .any(|name| name != "file_path" && name != "url")
        })
}

fn request(pending: &Value) -> Option<Request> {
    let kind = field(pending, "kind", LONGEST_TITLE);
    let questions = list(&pending["tool_input"], "questions")
        .filter(|_| kind == "question")
        .map(|question| Question {
            text: field(question, "question", LONGEST_QUESTION),
            asked: question["question"].as_str().unwrap_or_default().to_owned(),
            options: list(question, "options")
                .filter_map(|option| option["label"].as_str().map(str::to_owned))
                .collect(),
            many: question["multiSelect"] == true,
        })
        .collect();
    Some(Request {
        id: pending["id"].as_u64()?,
        session: pending["session_id"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        tool: field(pending, "tool_name", LONGEST_TITLE),
        preview: field(pending, "preview", LONGEST_PREVIEW),
        is_part: !matches!(kind.as_str(), "question" | "plan") && is_part(pending),
        plan: field(pending, "plan", LONGEST_PLAN),
        at: pending["created_ms"].as_u64(),
        until: pending["expires_ms"].as_u64(),
        questions,
        kind,
    })
}

impl Board {
    pub fn new(
        beacon: &Standing,
        lattice: &Standing,
        programs: &Programs,
        projects: &mut Projects,
    ) -> Self {
        let (tracked, lattice_state) = (beacon.snapshot(), lattice.snapshot());
        projects.remember(list(tracked, "sessions").filter_map(|session| session["cwd"].as_str()));
        let takes = |what: &str| list(lattice_state, "takes").any(|taken| taken == what);
        let inside = |own: &str| list(lattice_state, "sessions").find(|one| one["id"] == own);
        let mut sessions = list(tracked, "sessions")
            .filter_map(|session| {
                let id = session["session_id"].as_str()?.to_owned();
                let key = match id
                    .strip_prefix("agent:")
                    .and_then(|rest| rest.split_once(':'))
                {
                    Some((name, _)) => name.to_owned(),
                    None => field(session, "provider", LONGEST_TITLE),
                };
                let seen = inside(own(&id));
                Some(Session {
                    title: field(session, "display_title", LONGEST_TITLE),
                    project: field(session, "project", LONGEST_TITLE),
                    branch: field(session, "branch", LONGEST_TITLE),
                    model: field(session, "model", LONGEST_TITLE),
                    folder: session["cwd"].as_str().map(str::to_owned),
                    state: field(session, "state", LONGEST_TITLE),
                    doing: field(session, "activity", LONGEST_LINE),
                    last: field(session, "last_message_preview", LONGEST_PREVIEW),
                    error: field(session, "last_error", LONGEST_LINE),
                    at: session["last_event_ms"].as_u64().unwrap_or_default(),
                    ended_at: session["turn_ended_ms"].as_u64(),
                    record: session["transcript_path"]
                        .as_str()
                        .filter(|path| path.to_lowercase().ends_with(".jsonl"))
                        .map(str::to_owned),
                    tasks: (
                        session["tasks_completed"].as_u64().unwrap_or_default(),
                        session["tasks_created"].as_u64().unwrap_or_default(),
                    ),
                    in_view: session["in_view"] == true,
                    background: session["attended"] == false,
                    hidden: session["dismissed"] == true,
                    followed: true,
                    in_lattice: seen.is_some(),
                    wakes: session["can_wake"] == true,
                    id,
                    key,
                    ..Session::default()
                })
            })
            .collect::<Vec<_>>();
        let known = sessions
            .iter()
            .map(|session| session.own().to_owned())
            .collect::<BTreeSet<_>>();
        sessions.extend(list(lattice_state, "sessions").filter_map(|session| {
            let id = session["id"].as_str().filter(|id| !known.contains(*id))?;
            Some(Session {
                id: id.to_owned(),
                key: field(session, "agent", LONGEST_TITLE),
                title: field(session, "title", LONGEST_TITLE),
                project: session["folder"]
                    .as_str()
                    .map_or_else(String::new, |folder| folder_name(folder).to_owned()),
                branch: field(session, "branch", LONGEST_TITLE),
                model: field(session, "model", LONGEST_TITLE),
                folder: session["folder"].as_str().map(str::to_owned),
                state: state(session),
                doing: field(session, "doing", LONGEST_LINE),
                at: session["at"].as_u64().unwrap_or_default(),
                in_lattice: true,
                ..Session::default()
            })
        }));
        for session in &mut sessions {
            session.agent = if session.key.is_empty() || session.key == "external" {
                "External agent".to_owned()
            } else {
                programs.name(&session.key)
            };
            let seen = inside(session.own());
            let has = |what: &str| seen.is_some_and(|seen| seen[what] == true);
            let runs = session.state != "ended" && has("terminal");
            let is_there = session
                .folder
                .as_deref()
                .is_some_and(|folder| projects.root(folder).is_some());
            session.stops = runs
                && takes("interrupt")
                && matches!(session.state.as_str(), "working" | "stalled");
            session.route = if runs && takes("say") {
                Some(Route::Say)
            } else if session.followed
                && session.state != "ended"
                && (!session.rests() || session.wakes)
                && programs.are_reached(&session.key)
            {
                Some(Route::Prompt)
            } else if !session.rests() || !is_there {
                None
            } else if takes("text") && has("resumable") {
                Some(Route::Resume)
            } else {
                programs.has(&session.key).then_some(Route::Reopen)
            };
        }
        sessions.sort_by_key(|session| std::cmp::Reverse(session.at));
        let starts_in_lattice = list(lattice_state, "agents")
            .filter(|_| takes("text"))
            .filter_map(|agent| agent.as_str().map(str::to_owned))
            .collect::<BTreeSet<_>>();
        let agents = programs
            .found()
            .chain(starts_in_lattice.iter().map(String::as_str))
            .map(|key| (key.to_owned(), programs.name(key)))
            .collect::<BTreeMap<_, _>>();
        let folders = projects
            .known()
            .iter()
            .cloned()
            .chain(
                list(lattice_state, "folders")
                    .filter_map(|folder| folder.as_str().map(str::to_owned)),
            )
            .collect::<Vec<_>>();
        let mut folders = projects.roots(folders);
        folders.truncate(FOLDERS_OFFERED);
        Self {
            last_agent: sessions
                .iter()
                .map(|session| &session.key)
                .chain(agents.keys())
                .find(|key| agents.contains_key(*key))
                .cloned(),
            last_folder: sessions
                .iter()
                .filter_map(|session| projects.root(session.folder.as_deref()?))
                .find(|folder| folders.contains(folder))
                .or_else(|| folders.first().cloned()),
            sessions,
            requests: list(tracked, "pending").filter_map(request).collect(),
            agents,
            folders,
            limits: list(lattice_state, "limits")
                .map(limit)
                .filter(|limit| !limit.windows.is_empty())
                .collect(),
            starts_in_lattice,
            closed: match (beacon, lattice) {
                (Standing::Away(Away::Closed), _) => Some(BEACON.words(Away::Closed)),
                (Standing::Away(Away::Missing), Standing::Away(Away::Closed)) => {
                    Some(LATTICE.words(Away::Closed))
                }
                _ => None,
            },
            problem: problem(beacon, lattice),
            note: [(&BEACON, beacon), (&LATTICE, lattice)]
                .into_iter()
                .find(|(_, standing)| matches!(standing, Standing::Away(Away::Newer)))
                .map(|(link, _)| link.words(Away::Newer)),
        }
    }

    pub fn session(&self, id: &str) -> Option<&Session> {
        self.sessions
            .iter()
            .find(|session| session.own() == own(id))
    }

    pub fn asks(&self, session: &Session) -> bool {
        self.requests
            .iter()
            .any(|request| request.session == session.id)
    }

    pub fn listed(&self) -> impl Iterator<Item = &Session> {
        self.sessions
            .iter()
            .filter(|session| !session.hidden && !self.asks(session))
    }

    pub fn in_section(&self, section: Section) -> impl Iterator<Item = &Session> {
        self.listed()
            .filter(move |session| session.section() == section)
    }

    pub fn offered(&self) -> Value {
        self.sessions
            .iter()
            .filter(|session| !session.hidden || self.asks(session))
            .map(|session| {
                json!({
                    "id": session.id,
                    "title": session.name(),
                    "agent": session.key,
                    "folder": session.folder,
                    "state": session.state,
                    "waiting": self.asks(session) || session.state.starts_with("needs_"),
                })
            })
            .collect()
    }
}

fn problem(beacon: &Standing, lattice: &Standing) -> Option<String> {
    let (Standing::Away(beacon), Standing::Away(lattice)) = (beacon, lattice) else {
        return None;
    };
    Some(match (beacon, lattice) {
        (Away::Newer, _) => BEACON.words(Away::Newer),
        (_, Away::Newer) => LATTICE.words(Away::Newer),
        (Away::Missing, Away::Missing) => {
            "Beacon isn't installed on your PC. Install Beacon or Lattice to see your agents here."
                .to_owned()
        }
        (Away::Missing, _) => {
            "Lattice isn't running on your PC. Start it and your agents appear here.".to_owned()
        }
        _ => {
            "Beacon isn't running on your PC. Start Beacon or Lattice and your agents appear here."
                .to_owned()
        }
    })
}

fn limit(limit: &Value) -> Limit {
    Limit {
        name: field(limit, "name", LONGEST_TITLE),
        windows: list(limit, "windows")
            .filter_map(|window| {
                Some(Window {
                    name: field(window, "name", LONGEST_TITLE),
                    used: window["used"].as_f64()?.clamp(0., 100.).round(),
                    resets: window["resets"].as_u64(),
                })
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(beacon: Standing, lattice: Standing) -> Board {
        let folder =
            std::env::temp_dir().join(format!("agents-board-{:?}", std::thread::current().id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut projects = Projects::open(&folder, &Value::Null);
        let board = Board::new(&beacon, &lattice, &Programs::look(), &mut projects);
        std::fs::remove_dir_all(&folder).unwrap();
        board
    }

    #[test]
    fn what_another_program_says_is_cut_and_what_makes_no_sense_is_left_out() {
        let long = "x".repeat(10_000);
        let board = board(
            Standing::Here(json!({
                "sessions": [
                    {"session_id": "s1", "provider": "claude", "display_title": long, "state": "idle\u{7}", "last_message_preview": "a\nb"},
                    {"provider": "claude"},
                    {"session_id": "agent:cursor:c1", "provider": "external", "project": "duet", "state": "ended"},
                ],
                "pending": [
                    {"id": 7, "session_id": "s1", "kind": "tool", "tool_name": "Bash", "preview": long},
                    {"kind": "tool"},
                    {"id": 8, "session_id": "s1", "kind": "question", "tool_input": {"questions": [
                        {"question": "Which?", "options": [{"label": "A"}, {"label": "B"}, 3]},
                    ]}},
                ],
            })),
            Standing::Away(Away::Missing),
        );
        let first = board.session("s1").unwrap();
        assert_eq!(
            (first.title.chars().count(), first.state.as_str()),
            (LONGEST_TITLE + 1, "idle")
        );
        assert_eq!(
            (first.last.as_str(), first.agent.as_str()),
            ("a\nb", "Claude Code")
        );
        let other = board.session("agent:cursor:c1").unwrap();
        assert_eq!((other.agent.as_str(), other.name()), ("Cursor", "duet"));
        assert_eq!(
            board
                .requests
                .iter()
                .map(|request| request.id)
                .collect::<Vec<_>>(),
            [7, 8]
        );
        assert_eq!(
            board.requests[0].preview.chars().count(),
            LONGEST_PREVIEW + 1
        );
        assert_eq!(board.requests[1].questions[0].options, ["A", "B"]);
        assert!(board.problem.is_none() && board.note.is_none());
    }

    #[test]
    fn a_request_says_when_it_is_more_than_what_is_shown() {
        for (preview, given, is_more) in [
            (
                "npm test",
                json!({"command": "npm test", "description": "Run"}),
                false,
            ),
            (
                "npm test && rm...",
                json!({"command": "npm test && rm -rf build"}),
                true,
            ),
            ("C:\\a.rs", json!({"file_path": "C:\\a.rs"}), false),
            (
                "C:\\a.rs",
                json!({"file_path": "C:\\a.rs", "new_string": "b"}),
                true,
            ),
            ("C:\\a...", json!({"file_path": "C:\\a\\b.rs"}), true),
            ("mail/send", json!({"to": "ann"}), true),
            ("mail/list", json!({}), false),
            ("npm test", Value::Null, false),
        ] {
            let mut pending =
                json!({"id": 1, "kind": "tool", "preview": preview, "tool_input": given});
            assert_eq!(request(&pending).unwrap().is_part, is_more, "{preview}");
            pending["kind"] = "plan".into();
            assert!(!request(&pending).unwrap().is_part);
        }
    }

    #[test]
    fn an_agent_in_lattice_takes_messages_and_can_be_stopped() {
        let tracked = json!({"sessions": [
            {"session_id": "codex:c1", "provider": "codex", "state": "working"},
            {"session_id": "codex:c2", "provider": "codex", "state": "working"},
            {"session_id": "s1", "provider": "claude", "state": "working"},
            {"session_id": "s2", "provider": "claude", "state": "done", "can_wake": true},
        ]});
        let inside = |takes: Value| {
            Standing::Here(json!({
                "takes": takes,
                "sessions": [
                    {"id": "c1", "agent": "codex", "state": "Working", "terminal": true},
                    {"id": "only", "agent": "antigravity", "title": "Alone", "state": "Needs you", "terminal": true},
                ],
                "limits": [
                    {"name": "Claude", "windows": [{"name": "5 hours", "used": 140, "resets": 5}, {"name": "No value"}]},
                    {"name": "Empty", "windows": []},
                ],
            }))
        };
        let new = board(
            Standing::Here(tracked.clone()),
            inside(json!(["text", "say", "interrupt"])),
        );
        let ways = |board: &Board, id: &str| {
            let session = board.session(id).unwrap();
            (session.route, session.stops, session.in_lattice)
        };
        assert_eq!(ways(&new, "codex:c1"), (Some(Route::Say), true, true));
        assert_eq!(ways(&new, "codex:c2"), (None, false, false));
        assert_eq!(ways(&new, "s1"), (Some(Route::Prompt), false, false));
        assert_eq!(ways(&new, "s2"), (Some(Route::Prompt), false, false));
        assert_eq!(ways(&new, "only"), (Some(Route::Say), false, true));
        assert_eq!(new.sessions.len(), 5);
        assert_eq!(new.session("only").unwrap().state, "needs_input");
        assert_eq!(new.limits.len(), 1);
        assert_eq!(
            (new.limits[0].windows.len(), new.limits[0].windows[0].used),
            (1, 100.)
        );
        let old = board(Standing::Here(tracked), inside(Value::Null));
        assert_eq!(ways(&old, "codex:c1"), (None, false, true));
    }

    #[test]
    fn without_either_program_the_way_out_is_said() {
        let words = |beacon: Away, lattice: Away| {
            board(Standing::Away(beacon), Standing::Away(lattice))
                .problem
                .unwrap()
        };
        assert!(
            words(Away::Missing, Away::Missing).starts_with("Beacon isn't installed on your PC.")
        );
        assert!(words(Away::Closed, Away::Missing).starts_with("Beacon isn't running on your PC."));
        assert!(
            words(Away::Missing, Away::Closed).starts_with("Lattice isn't running on your PC.")
        );
        assert!(words(Away::Newer, Away::Closed).contains("newer Beacon"));
        let alone = board(Standing::Here(json!({})), Standing::Away(Away::Newer));
        assert!(alone.problem.is_none() && alone.note.unwrap().contains("newer Lattice"));
    }

    #[test]
    fn only_a_closed_program_can_still_know_a_session() {
        let closed = |beacon: Standing, lattice: Standing| board(beacon, lattice).closed;
        let away = Standing::Away;
        let here = || Standing::Here(json!({}));
        for lattice in [here(), away(Away::Closed)] {
            assert_eq!(
                closed(away(Away::Closed), lattice).unwrap(),
                "Beacon isn't running on your PC."
            );
        }
        assert_eq!(
            closed(away(Away::Missing), away(Away::Closed)).unwrap(),
            "Lattice isn't running on your PC."
        );
        assert_eq!(closed(here(), away(Away::Closed)), None);
        assert_eq!(closed(away(Away::Newer), away(Away::Closed)), None);
        assert_eq!(closed(away(Away::Missing), away(Away::Missing)), None);
    }

    #[test]
    fn a_new_agent_starts_where_the_last_one_worked() {
        let work = std::env::temp_dir().join(format!("agents-last-{}", std::process::id()));
        let folder = |name: &str| {
            let folder = work.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            folder.to_str().unwrap().to_owned()
        };
        let (first, last) = (folder("first"), folder("last"));
        let begun = |sessions: Value| {
            let lattice = json!({"takes": ["text"], "agents": ["newcomer", "other"], "folders": [first, last]});
            let board = board(
                Standing::Here(json!({"sessions": sessions})),
                Standing::Here(lattice),
            );
            (
                board.last_agent.clone().unwrap(),
                board.last_folder.clone().unwrap(),
                board,
            )
        };
        let (agent, folder, _) = begun(json!([
            {"session_id": "agent:other:1", "last_event_ms": 5, "cwd": first},
            {"session_id": "agent:other:2", "last_event_ms": 8, "cwd": last},
            {"session_id": "agent:unknown:3", "last_event_ms": 9, "cwd": "Z:\\gone"},
        ]));
        assert_eq!((agent.as_str(), &folder), ("other", &last));
        let (agent, folder, board) = begun(json!([]));
        assert_eq!(
            (Some(&agent), Some(&folder)),
            (board.agents.keys().next(), board.folders.first())
        );
        std::fs::remove_dir_all(&work).unwrap();
    }
}
