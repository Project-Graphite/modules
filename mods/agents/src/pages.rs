use crate::asking;
use crate::board::{Board, Limit, Section, Session};
use crate::markdown::plain;
use crate::numbers::{
    AGE_STEP, BUSY_SHOWN, EARLIER_SHOWN, LONGEST_LINE, LONGEST_MESSAGE, LONGEST_TITLE, NEARLY_USED,
    SESSIONS_SHOWN, STEPS_SHOWN,
};
use crate::words::{
    capitalised, clock, counted, duration, field, first_line, folder_name, joined, list,
};
use serde_json::{Value, json};

pub fn state_words(state: &str) -> String {
    match state {
        "needs_permission" => "Needs permission",
        "needs_answer" => "Has a question",
        "needs_plan_approval" => "Plan to approve",
        "needs_input" | "needs_mcp_input" => "Needs input",
        state => return capitalised(state),
    }
    .to_owned()
}

pub fn tone(state: &str) -> &'static str {
    match state {
        "working" | "starting" | "stalled" => "accent",
        "done" => "good",
        "error" => "danger",
        state if state.starts_with("needs_") => "accent",
        _ => "muted",
    }
}

fn icon(session: &Session) -> &'static str {
    match session.section() {
        Section::Attention => "bell",
        Section::Working => "bolt",
        Section::Finished => "check",
        Section::Earlier => "clock",
    }
}

fn line(session: &Session) -> Value {
    let state = session.state.as_str();
    let summary = match state {
        "error" if !session.error.is_empty() => session.error.clone(),
        _ if !session.doing.is_empty() => session.doing.clone(),
        _ => plain(&session.last),
    };
    let is_stuck = session.section() == Section::Attention && state != "error";
    let words = joined(&[
        if session.title.is_empty() {
            ""
        } else {
            &session.project
        },
        &(if is_stuck {
            state_words(state)
        } else {
            String::new()
        }),
        first_line(&summary),
    ]);
    json!({
        "id": format!("session/{}", session.own()),
        "title": session.name(),
        "sub": if words.is_empty() { &session.agent } else { &words },
        "at": (session.at > 0).then(|| session.at - session.at % AGE_STEP),
        "icon": icon(session),
        "tone": tone(&session.state),
        "open": {"session": session.id},
    })
}

fn limit_rows(limit: &Limit, now: u64) -> impl Iterator<Item = Value> {
    limit.windows.iter().map(move |window| {
        json!({
            "id": format!("limit/{}/{}", limit.name, window.name),
            "title": joined(&[&limit.name, &window.name]),
            "sub": window.resets.filter(|at| *at > now).map(|at| format!("Resets {}", clock(at, now))),
            "value": format!("{}%", window.used),
            "bar": window.used / 100.,
            "tone": if window.used >= NEARLY_USED { "danger" } else { "accent" },
        })
    })
}

fn problem(board: &Board) -> Option<Value> {
    board
        .problem
        .as_ref()
        .map(|problem| json!({"title": "Agents", "problem": problem}))
}

pub fn sessions(board: &Board, now: u64) -> Value {
    if let Some(problem) = problem(board) {
        return problem;
    }
    let mut rows = Vec::new();
    let mut left = SESSIONS_SHOWN;
    for (section, title) in [
        (Section::Attention, "Needs you"),
        (Section::Working, "Working"),
        (Section::Finished, "Finished"),
        (Section::Earlier, "Earlier"),
    ] {
        let mut inside = Vec::new();
        if section == Section::Attention {
            for request in &board.requests {
                inside.extend(asking::rows(board, request, false));
            }
        }
        let all = board.in_section(section).collect::<Vec<_>>();
        let most = if section == Section::Earlier {
            EARLIER_SHOWN
        } else {
            left
        };
        inside.extend(all.iter().take(most).map(|session| line(session)));
        left = left.saturating_sub(all.len());
        if section == Section::Earlier && all.len() > most {
            inside.push(json!({
                "id": "earlier",
                "title": format!("Show {} more", all.len().min(SESSIONS_SHOWN) - most),
                "tone": "muted",
                "here": true,
                "open": {"list": "earlier"},
            }));
        }
        if !inside.is_empty() {
            rows.push(json!({"id": format!("head/{title}"), "head": title}));
            rows.extend(inside);
        }
    }
    let limits = board
        .limits
        .iter()
        .flat_map(|limit| limit_rows(limit, now))
        .collect::<Vec<_>>();
    if !limits.is_empty() {
        rows.push(json!({"id": "head/limits", "head": "Plan limits"}));
        rows.extend(limits);
    }
    let mut buttons = Vec::new();
    if can_start(board) {
        buttons.push(
            json!({"title": "New agent", "icon": "plus", "strong": true, "open": {"new": true}}),
        );
    }
    if board
        .in_section(Section::Finished)
        .any(|session| session.followed)
    {
        buttons.push(json!({"title": "Clear finished", "press": {"act": "clear"}}));
    }
    json!({
        "title": "Agents",
        "note": board.note,
        "empty": "No sessions. Start an agent on your PC and it appears here.",
        "rows": rows,
        "buttons": buttons,
        "now": is_busy(board),
    })
}

fn is_busy(board: &Board) -> bool {
    !board.requests.is_empty()
        || [Section::Attention, Section::Working]
            .into_iter()
            .any(|section| board.in_section(section).next().is_some())
}

pub fn earlier(board: &Board) -> Value {
    let rest = board
        .in_section(Section::Earlier)
        .take(SESSIONS_SHOWN)
        .skip(EARLIER_SHOWN);
    json!({"title": "Earlier", "rows": rest.map(line).collect::<Vec<_>>()})
}

pub fn waiting(board: &Board) -> Value {
    if let Some(problem) = problem(board) {
        return problem;
    }
    let mut rows = Vec::new();
    if let Some(request) = board.requests.first() {
        rows.extend(asking::rows(board, request, false));
    }
    let asked = board.requests.len();
    if asked > 1 {
        rows.push(json!({"id": "more", "title": format!("{asked} need you"), "tone": "accent", "open": {"list": "all"}}));
    }
    rows.extend(
        board
            .in_section(Section::Attention)
            .chain(board.in_section(Section::Working))
            .take(BUSY_SHOWN)
            .map(line),
    );
    let working = board.in_section(Section::Working).count();
    json!({
        "title": "Waiting agents",
        "note": (working > 0).then(|| format!("{working} working")),
        "empty": "Nothing waits for you.",
        "rows": rows,
        "now": is_busy(board),
    })
}

pub fn can_start(board: &Board) -> bool {
    !board.agents.is_empty() && !board.folders.is_empty()
}

pub fn new_agent(board: &Board) -> Value {
    if !can_start(board) {
        return json!({
            "title": "New agent",
            "problem": "Can't start an agent now. Your PC needs an agent or Lattice, used at least once.",
        });
    }
    let mut rows = Vec::new();
    if board.agents.len() > 1 {
        let from = board
            .agents
            .iter()
            .map(|(key, name)| json!({"id": key, "title": name}))
            .collect::<Vec<_>>();
        rows.push(json!({"id": "head/agent", "head": "Agent"}));
        rows.push(json!({
            "id": "agent",
            "choose": {"id": "agent", "from": from},
            "chosen": [board.last_agent],
        }));
    }
    let from = board
        .folders
        .iter()
        .map(|folder| json!({"id": folder, "title": folder_name(folder), "sub": folder}))
        .collect::<Vec<_>>();
    rows.push(
        json!({"id": "head/folder", "head": "Folder", "note": "Projects your agents used lately"}),
    );
    rows.push(json!({
        "id": "folder",
        "choose": {"id": "folder", "from": from},
        "chosen": [board.last_folder],
    }));
    rows.push(json!({
        "id": "text",
        "write": {"hint": "What should it do?", "lines": 4, "send": "Start", "press": {"act": "start"}},
        "most": LONGEST_MESSAGE,
    }));
    json!({"title": "New agent", "rows": rows})
}

fn mark(status: &str) -> (&'static str, &'static str) {
    match status {
        "running" => ("bolt", "accent"),
        "failed" => ("close", "danger"),
        "stopped" | "waiting" => ("clock", "muted"),
        _ => ("check", "muted"),
    }
}

pub fn step_rows(detail: &Value) -> Vec<Value> {
    list(detail, "steps")
        .enumerate()
        .map(|(at, step)| {
            let label = [
                field(step, "label", LONGEST_LINE),
                field(step, "kind", LONGEST_TITLE),
            ];
            let (icon, tone) = mark(step["status"].as_str().unwrap_or_default());
            json!({
                "id": format!("step/{at}"),
                "title": label.iter().find(|label| !label.is_empty()),
                "note": step["duration_ms"].as_u64().map(duration),
                "icon": icon,
                "tone": tone,
            })
        })
        .collect()
}

pub fn about(session: &Session, detail: &Value) -> Value {
    let mut rows = [
        ("State", &state_words(&session.state)),
        ("Agent", &session.agent),
        ("Model", &session.model),
        ("Folder", &session.project),
        ("Branch", &session.branch),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .map(|(title, value)| json!({"id": format!("fact/{title}"), "title": title, "value": value}))
    .collect::<Vec<_>>();
    let tasks = list(detail, "tasks")
        .map(|task| (field(task, "subject", LONGEST_LINE), task["done"] == true))
        .filter(|(subject, _)| !subject.trim().is_empty())
        .collect::<Vec<_>>();
    if !tasks.is_empty() {
        let (done, all) = session.tasks;
        rows.push(json!({
            "id": "head/tasks",
            "head": "Tasks",
            "note": (all > 0).then(|| format!("{} of {}", done.min(all), counted(all as usize, "task", "tasks"))),
        }));
        rows.extend(tasks.iter().enumerate().map(|(at, (subject, is_done))| {
            let (icon, tone) = mark(if *is_done { "done" } else { "waiting" });
            json!({"id": format!("task/{at}"), "title": plain(subject), "icon": icon, "tone": tone})
        }));
    }
    let steps = step_rows(detail);
    if !steps.is_empty() {
        rows.push(json!({"id": "head/steps", "head": "Activity"}));
        let hidden = steps.len().saturating_sub(STEPS_SHOWN);
        rows.extend(steps.into_iter().skip(hidden));
    }
    let mut buttons = Vec::new();
    if session.in_lattice {
        buttons.push(json!({
            "title": "Show in Lattice on your PC",
            "icon": "monitor",
            "press": {"act": "show", "session": session.id},
        }));
    }
    if session.followed && session.is_stopped() {
        buttons.push(json!({"title": "Mark as seen", "icon": "check", "press": {"act": "seen", "session": session.id}}));
    }
    json!({"title": session.name(), "rows": rows, "buttons": buttons})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Question, Request, Window};

    fn session(id: &str, state: &str, at: u64) -> Session {
        Session {
            id: id.to_owned(),
            title: id.to_owned(),
            agent: "Claude".to_owned(),
            state: state.to_owned(),
            at,
            followed: true,
            ..Session::default()
        }
    }

    fn request(id: u64, session: &str) -> Request {
        Request {
            id,
            session: session.to_owned(),
            kind: "tool".to_owned(),
            tool: "Bash".to_owned(),
            preview: "cargo test".to_owned(),
            is_part: false,
            plan: String::new(),
            questions: Vec::new(),
            at: None,
            until: None,
        }
    }

    fn titles(view: &Value) -> Vec<&str> {
        list(view, "rows")
            .filter_map(|row| ["head", "title"].iter().find_map(|key| row[*key].as_str()))
            .collect()
    }

    #[test]
    fn states_read_as_words_with_a_tone() {
        let words = [
            "needs_permission",
            "needs_answer",
            "needs_plan_approval",
            "needs_mcp_input",
            "stalled",
            "something_new",
        ];
        assert_eq!(
            words.map(state_words),
            [
                "Needs permission",
                "Has a question",
                "Plan to approve",
                "Needs input",
                "Stalled",
                "Something new"
            ]
        );
        let tones = [
            "needs_answer",
            "stalled",
            "working",
            "done",
            "error",
            "idle",
        ]
        .map(tone);
        assert_eq!(
            tones,
            ["accent", "accent", "accent", "good", "danger", "muted"]
        );
    }

    #[test]
    fn what_needs_you_comes_first_and_nothing_comes_twice() {
        let mut hidden = session("hidden", "done", 9);
        hidden.hidden = true;
        let board = Board {
            sessions: vec![
                session("two", "working", 8),
                session("one", "working", 7),
                hidden,
                session("asks", "needs_permission", 6),
                session("broken", "error", 5),
                session("ready", "done", 4),
                session("old", "ended", 3),
            ],
            requests: vec![request(1, "asks")],
            ..Board::default()
        };
        let view = sessions(&board, 10);
        assert_eq!(
            titles(&view),
            [
                "Needs you",
                "Needs permission: Bash",
                "Allow this?",
                "broken",
                "Working",
                "two",
                "one",
                "Finished",
                "ready",
                "Earlier",
                "old"
            ]
        );
        assert_eq!(view["now"], true);
        assert_eq!(view["buttons"][0]["title"], "Clear finished");
        let small = waiting(&board);
        assert_eq!(
            titles(&small),
            [
                "Needs permission: Bash",
                "Allow this?",
                "broken",
                "two",
                "one"
            ]
        );
        assert_eq!(small["note"], "2 working");
    }

    #[test]
    fn old_sessions_stay_out_of_the_way() {
        let board = Board {
            sessions: (0..20)
                .map(|at| session(&format!("s{at}"), "ended", 100 - at))
                .collect(),
            ..Board::default()
        };
        let view = sessions(&board, 200);
        assert_eq!(
            titles(&view),
            ["Earlier", "s0", "s1", "s2", "s3", "Show 16 more"]
        );
        let more = &view["rows"][5];
        assert_eq!(
            (&more["open"], &more["here"]),
            (&json!({"list": "earlier"}), &json!(true))
        );
        let rest = earlier(&board);
        assert_eq!(titles(&rest).len(), 16);
        assert_eq!(titles(&rest)[0], "s4");
    }

    #[test]
    fn a_line_says_when_and_leaves_the_counting_to_the_app() {
        let board = Board {
            sessions: vec![
                session("new", "working", 29_999),
                session("never", "working", 0),
            ],
            requests: vec![
                Request {
                    at: Some(5),
                    ..request(1, "new")
                },
                request(2, "new"),
            ],
            ..Board::default()
        };
        let line = |at: usize| line(&board.sessions[at]);
        assert_eq!(
            (&line(0)["at"], &line(1)["at"]),
            (&json!(20_000), &Value::Null)
        );
        let head = |at: usize| asking::rows(&board, &board.requests[at], false)[0].clone();
        assert_eq!((&head(0)["at"], &head(1)["at"]), (&json!(5), &Value::Null));
        for row in [line(0), head(0)] {
            assert_eq!(row["note"], Value::Null);
        }
        assert_eq!(sessions(&board, 10), sessions(&board, 10 * 60 * 60_000));
    }

    #[test]
    fn plan_limits_say_how_much_is_used_and_when_they_start_again() {
        let window = |name: &str, used: f64, resets: Option<u64>| Window {
            name: name.to_owned(),
            used,
            resets,
        };
        let board = Board {
            limits: vec![Limit {
                name: "Claude".to_owned(),
                windows: vec![
                    window("5 hours", 63., Some(3_600_000)),
                    window("Week", 91., None),
                ],
            }],
            ..Board::default()
        };
        let view = sessions(&board, 0);
        let (first, last) = (&view["rows"][1], &view["rows"][2]);
        assert_eq!(
            (&first["title"], &first["sub"]),
            (
                &json!("Claude · 5 hours"),
                &json!(format!("Resets {}", clock(3_600_000, 0)))
            )
        );
        assert_eq!(
            (&first["value"], &first["bar"], &first["tone"]),
            (&json!("63%"), &json!(0.63), &json!("accent"))
        );
        assert_eq!(
            (&last["value"], &last["sub"], &last["tone"]),
            (&json!("91%"), &Value::Null, &json!("danger"))
        );
    }

    #[test]
    fn a_question_offers_its_options_and_a_long_plan_opens_whole() {
        let mut asks = request(4, "s1");
        asks.kind = "question".to_owned();
        asks.questions = vec![Question {
            text: "Which **one**?".to_owned(),
            asked: "Which **one**?".to_owned(),
            options: vec!["A".to_owned(), "B".to_owned()],
            many: true,
        }];
        let mut plan = request(5, "s1");
        plan.kind = "plan".to_owned();
        plan.plan = (0..40).map(|line| format!("Step {line}\n")).collect();
        let board = Board {
            sessions: vec![session("s1", "needs_answer", 1)],
            requests: vec![asks, plan],
            ..Board::default()
        };
        let question = asking::rows(&board, &board.requests[0], false);
        assert_eq!(question[3]["choose"]["id"], "4/0");
        assert_eq!(question[3]["choose"]["many"], true);
        assert_eq!(question[4]["buttons"][0]["title"], "Send answer");
        let short = asking::rows(&board, &board.requests[1], true);
        assert!(!short[1]["text"].as_str().unwrap().contains("Step 12"));
        assert_eq!(
            (&short[2]["title"], &short[2]["here"]),
            (&json!("Read the whole plan"), &short[1]["id"])
        );
        assert_eq!(short[3]["buttons"][0]["title"], "Approve plan");
        let read = asking::text(&board.requests[1]);
        assert_eq!(read["rows"][0]["text"], board.requests[1].plan);
        assert_eq!(read["buttons"], Value::Null);
        let whole = asking::whole(&board, &board.requests[1]);
        assert!(
            whole["rows"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Step 39")
        );
        assert_eq!(whole["buttons"][0]["press"]["close"], true);
        assert_eq!(short[0]["open"], Value::Null);
    }

    #[test]
    fn a_long_command_unfolds_whole_and_a_short_one_has_nothing_to_unfold() {
        let shown = |command: &str| {
            let mut asks = request(1, "s1");
            asks.preview = command.to_owned();
            let rows = asking::rows(&Board::default(), &asks, false);
            assert_eq!(asking::text(&asks)["rows"][0]["text"], command);
            let more = rows.iter().find(|row| row["here"] == "request/1/what");
            (
                rows[1]["text"].as_str().unwrap().to_owned(),
                more.map(|more| more["open"].clone()),
            )
        };
        let four = "one\ntwo\nthree\nfour";
        assert_eq!(shown(four), (four.to_owned(), None));
        let whole = Some(json!({"request": 1, "session": "s1", "text": true}));
        assert_eq!(
            shown(&format!("{four}\nfive")),
            (format!("{four}\n…"), whole.clone())
        );
        let long = "x".repeat(241);
        assert_eq!(shown(&long[1..]), (long[1..].to_owned(), None));
        assert_eq!(shown(&long), (format!("{}…", &long[1..]), whole));
        let mut asks = request(1, "s1");
        let parts = |asks: &Request| {
            let rows = asking::rows(&Board::default(), asks, false);
            rows.iter()
                .filter(|row| row["id"] == "request/1/part")
                .count()
        };
        assert_eq!(parts(&asks), 0);
        asks.is_part = true;
        assert_eq!(parts(&asks), 1);
        let told = asking::notice(&asks, None)["text"]
            .as_str()
            .map(str::to_owned);
        assert!(told.unwrap().contains("Beacon on your PC"));
    }

    #[test]
    fn a_new_agent_begins_with_what_was_used_last() {
        let board = Board {
            agents: [("a", "One"), ("b", "Two")]
                .map(|(key, name)| (key.to_owned(), name.to_owned()))
                .into(),
            folders: vec!["C:\\x".to_owned(), "C:\\y".to_owned()],
            last_agent: Some("b".to_owned()),
            last_folder: Some("C:\\y".to_owned()),
            ..Board::default()
        };
        let form = new_agent(&board);
        assert_eq!(form["rows"][1]["chosen"], json!(["b"]));
        assert_eq!(form["rows"][1]["choose"]["from"][1]["title"], "Two");
        assert_eq!(form["rows"][3]["chosen"], json!(["C:\\y"]));
        assert_eq!(form["rows"][4]["most"], LONGEST_MESSAGE);
    }
}
