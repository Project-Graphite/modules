mod stand;

use serde_json::{Value, json};
use stand::{Desk, button, rows, until};
use std::fs;
use std::io::Write;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn session(id: &str, provider: &str, state: &str) -> Value {
    json!({
        "session_id": id,
        "provider": provider,
        "state": state,
        "display_title": format!("Title of {id}"),
        "project": "app",
        "last_event_ms": now(),
        "tasks_created": 3,
        "tasks_completed": 1,
    })
}

fn with(mut session: Value, more: Value) -> Value {
    for (key, value) in more.as_object().unwrap() {
        session[key] = value.clone();
    }
    session
}

fn tool(id: u64, session: &str) -> Value {
    json!({
        "id": id, "session_id": session, "kind": "tool", "tool_name": "Bash",
        "preview": "npm test", "created_ms": now(), "expires_ms": now() + 60_000,
    })
}

fn said(role: &str, text: &str) -> String {
    json!({
        "type": role,
        "timestamp": "2026-12-26T10:00:00.000Z",
        "message": {"role": role, "content": [{"type": "text", "text": text}]},
    })
    .to_string()
        + "\n"
}

#[test]
fn a_request_is_answered_from_the_page() {
    let desk = Desk::new();
    let question = json!({
        "id": 8, "session_id": "s1", "kind": "question", "tool_name": "AskUserQuestion", "preview": "",
        "tool_input": {"questions": [
            {"question": "Which **one**?", "multiSelect": true, "options": [{"label": "A"}, {"label": "B"}, {"label": "C"}]},
            {"question": "Sure?", "options": [{"label": "Yes"}, {"label": "No"}]},
        ]},
    });
    let plan = json!({"id": 9, "session_id": "s1", "kind": "plan", "preview": "", "plan": "# Do it\n\n1. First\n2. Then"});
    let snapshot = json!({
        "sessions": [session("s1", "claude", "needs_permission")],
        "pending": [tool(7, "s1"), question, plan],
    });
    let beacon = desk.beacon(snapshot);
    let mut agents = desk.run(json!({}));
    agents.shown(&["sessions", "waiting"], false, &[]);
    let page = agents.last("the requests", "sessions", |view| {
        view["rows"][0]["head"] == "Needs you"
    });
    assert_eq!(page["rows"][1]["title"], "Needs permission: Bash");
    assert_eq!(
        page["rows"][2],
        json!({"id": "request/7/what", "text": "npm test", "as": "code"})
    );
    let small = agents.last("the small widget", "waiting", |view| {
        view["rows"].is_array()
    });
    assert!(rows(&small).contains(&"3 need you".to_owned()), "{small:#}");

    let allow = button(&page, "Allow");
    let other = with(allow.clone(), json!({"session": "s2"}));
    assert_eq!(
        agents.press(other, json!({})),
        Err("That request or session is gone.".to_owned())
    );
    beacon.fail(Some("no request 7"));
    assert_eq!(
        agents.press(allow.clone(), json!({})),
        Err("no request 7".to_owned())
    );
    beacon.fail(None);
    agents.last("the card back", "sessions", |view| {
        view["rows"][1]["title"] == "Needs permission: Bash"
    });
    assert_eq!(
        agents.press(allow.clone(), json!({})).unwrap()["say"],
        "Allowed"
    );
    agents.last("the card gone", "sessions", |view| {
        view["rows"][1]["title"] == "Has a question"
    });
    assert!(agents.press(allow, json!({})).is_err());

    let answer = button(&page, "Send answer");
    let half = json!({"chosen": {"8/0": ["C", "A"]}});
    assert!(agents.press(answer.clone(), half).is_err());
    let whole = json!({"chosen": {"8/0": ["C", "A"], "8/1": ["No"]}});
    assert_eq!(agents.press(answer, whole).unwrap()["say"], "Answered");
    assert_eq!(
        agents.press(button(&page, "Reject"), json!({})).unwrap()["say"],
        "Rejected"
    );
    let decisions = beacon
        .asked()
        .iter()
        .skip(1)
        .map(|asked| asked["decision"].clone())
        .collect::<Vec<_>>();
    assert_eq!(
        decisions,
        [
            json!({"type": "allow"}),
            json!({"type": "answer", "answers": {"Which **one**?": "A, C", "Sure?": "No"}}),
            json!({"type": "deny"}),
        ]
    );
}

#[test]
fn buttons_that_decide_ask_for_the_lock_and_stopping_asks_twice() {
    let desk = Desk::new();
    let _beacon = desk.beacon(json!({"sessions": [session("s1", "claude", "needs_permission")], "pending": [tool(7, "s1")]}));
    let mut agents = desk.run(json!({}));
    let view = agents.open(json!({"list": "all"}));
    let decide = view["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "request/7/decide")
        .unwrap();
    let buttons = decide["buttons"].as_array().unwrap();
    assert!(buttons.iter().all(|button| button["guarded"] == true));
    assert_eq!(buttons[2]["title"], "Deny and stop");
    assert!(
        buttons[2]["confirm"]
            .as_str()
            .unwrap()
            .starts_with("Deny and stop Claude Code?")
    );
}

#[test]
fn an_open_conversation_grows_by_itself() {
    let desk = Desk::new();
    let record = desk.path("s1.jsonl");
    let step = json!({"type": "assistant", "timestamp": "2026-12-26T10:00:01.000Z", "message": {"content": [
        {"type": "thinking", "thinking": "Secret thoughts"},
        {"type": "tool_use", "name": "Bash", "input": {"description": "Run the tests", "command": "npm test --token hidden"}},
    ]}});
    let output = json!({"type": "user", "message": {"content": [{"type": "tool_result", "content": "Secret output"}]}});
    fs::write(
        &record,
        format!(
            "{}{step}\n{output}\n{}",
            said("user", "Fix the build"),
            said("assistant", "All **green** now")
        ),
    )
    .unwrap();
    let working = |doing: &str| {
        let session = session("s1", "claude", "working");
        json!({"sessions": [with(session, json!({"transcript_path": record, "activity": doing, "model": "opus"}))], "pending": []})
    };
    let beacon = desk.beacon(working("Running tests"));
    let mut agents = desk.run(json!({}));
    let open = json!({"session": "s1"});
    let view = agents.open(open.clone());
    let whole = view.to_string();
    assert!(
        !whole.contains("Secret") && !whole.contains("hidden"),
        "{whole}"
    );
    let read = rows(&view);
    let end = [
        "Running tests",
        "The agent reads it when it finishes this turn",
    ];
    assert_eq!(
        read[1..],
        [
            "me: Fix the build",
            "Bash: Run the tests",
            "agent: All **green** now",
            end[0],
            end[1]
        ]
    );
    assert_eq!(
        (&view["about"], &view["now"], &view["note"]),
        (
            &json!("session/s1"),
            &json!(true),
            &json!("Claude Code · opus · app")
        )
    );
    assert!(
        view["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["id"].is_string())
    );
    let write = view["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["write"].is_object())
        .unwrap();
    assert_eq!(
        (&write["keep"], &write["write"]["send"], &write["most"]),
        (&json!(true), &json!("Send"), &json!(8_000))
    );

    agents.shown(&[], false, std::slice::from_ref(&open));
    agents.last("the open conversation", "open", |view| rows(view) == read);
    let press = write["write"]["press"].clone();
    assert_eq!(
        agents.press(press, json!({"text": "Now ship it"})),
        Ok(Value::Null)
    );
    assert_eq!(
        beacon.asked().last().unwrap(),
        &json!({"op": "queue_prompt", "session_id": "s1", "text": "Now ship it"})
    );
    let sent = agents.last("what was sent", "open", |view| {
        rows(view).contains(&"Sent".to_owned())
    });
    assert_eq!(rows(&sent)[4..6], ["me: Now ship it", "Sent"]);
    let mut file = fs::OpenOptions::new().append(true).open(&record).unwrap();
    let arrived =
        said("user", "Now ship it").replace("2026-12-26T10:00:00.000Z", "2999-01-01T00:00:00.000Z");
    write!(file, "{arrived}{}", said("assistant", "Half").trim_end()).unwrap();
    beacon.publish(working("Shipping"));
    let grown = agents.last("what was read", "open", |view| {
        rows(view).contains(&"Shipping".to_owned())
    });
    let all = rows(&grown);
    assert!(
        !all.contains(&"Sent".to_owned()) && !all.contains(&"agent: Half".to_owned()),
        "{all:?}"
    );
    assert_eq!(
        all.iter().filter(|row| *row == "me: Now ship it").count(),
        1
    );
    writeln!(file).unwrap();
    agents.last(
        "the finished line without another word from Beacon",
        "open",
        |view| rows(view).contains(&"agent: Half".to_owned()),
    );

    beacon.publish(json!({"sessions": [], "pending": []}));
    let ended = agents.last("the end", "open", |view| {
        rows(view).contains(&"This session has ended".to_owned())
    });
    assert!(rows(&ended).contains(&"me: Fix the build".to_owned()));
}

#[test]
fn a_long_conversation_comes_in_parts() {
    let desk = Desk::new();
    let record = desk.path("s1.jsonl");
    fs::write(
        &record,
        (0..100)
            .map(|at| said("user", &format!("Message {at}")))
            .collect::<String>(),
    )
    .unwrap();
    let _beacon = desk.beacon(json!({"sessions": [with(session("s1", "claude", "idle"), json!({"transcript_path": record}))]}));
    let mut agents = desk.run(json!({}));
    let mine = |view: &Value| {
        rows(view)
            .into_iter()
            .filter(|row| row.starts_with("me: "))
            .collect::<Vec<_>>()
    };
    let latest = agents.open(json!({"session": "s1"}));
    assert_eq!(
        (mine(&latest).len(), mine(&latest)[0].as_str()),
        (30, "me: Message 70")
    );
    let earlier = agents.open(latest["earlier"].clone());
    assert_eq!(
        (mine(&earlier).len(), mine(&earlier)[29].as_str()),
        (30, "me: Message 69")
    );
    let ids = |view: &Value| {
        let ids = view["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["from"].is_string());
        ids.map(|row| row["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert!(ids(&earlier).iter().all(|id| !ids(&latest).contains(id)));

    let mut small = desk.run(json!({"limits": {"view": 9_200}}));
    let cut = small.open(json!({"session": "s1"}));
    assert!(cut.to_string().len() < 9_200 && mine(&cut).len() < 30 && cut["earlier"].is_object());
    assert_eq!(mine(&cut).last().unwrap(), "me: Message 99");
}

#[test]
fn an_agent_without_a_record_shows_its_steps() {
    let desk = Desk::new();
    let beacon = desk.beacon(json!({"sessions": [session("copilot:g1", "copilot", "done")]}));
    let mut agents = desk.run(json!({}));
    let view = agents.open(json!({"session": "copilot:g1"}));
    assert_eq!(rows(&view), ["agent: Done", "Run tests"]);
    assert_eq!(view["rows"][1]["note"], "1.2s");
    let about = agents.open(button(&view, "About this session"));
    let facts = rows(&about);
    assert_eq!(facts[..3], ["State", "Agent", "Folder"]);
    assert_eq!(
        facts[3..],
        [
            "Tasks",
            "Review the queue",
            "Check the build",
            "Write the summary",
            "Activity",
            "Run tests"
        ]
    );
    assert_eq!(about["rows"][3]["note"], "1 of 3 tasks");
    assert_eq!(
        beacon.requests(),
        [json!({"op": "detail", "session_id": "copilot:g1"})]
    );
    let seen = agents
        .press(button(&about, "Mark as seen"), json!({}))
        .unwrap();
    assert_eq!(seen, json!({"say": "Marked as seen", "close": true}));
    assert_eq!(
        beacon.asked(),
        [json!({"op": "acknowledge", "session_id": "copilot:g1"})]
    );
}

#[test]
fn with_both_programs_no_session_is_there_twice() {
    let desk = Desk::new();
    let other = desk.path("other");
    fs::create_dir_all(&other).unwrap();
    let deep = desk.path("app\\src\\deep");
    fs::create_dir_all(&deep).unwrap();
    let beacon = desk.beacon(json!({"sessions": [
        with(session("codex:c1", "codex", "working"), json!({"cwd": deep, "last_event_ms": now() + 1_000})),
        with(session("antigravity:a1", "antigravity", "done"), json!({"cwd": deep})),
        with(session("s1", "claude", "working"), json!({"cwd": deep})),
    ]}));
    let mut state = json!({
        "sessions": [
            {"id": "c1", "agent": "codex", "title": "Codex", "folder": deep, "at": 5, "state": "Working", "terminal": true},
            {"id": "a1", "agent": "antigravity", "title": "Antigravity", "folder": deep, "at": 4, "resumable": true},
            {"id": "old", "agent": "claude", "title": "An old one", "folder": other, "at": 3, "resumable": true},
        ],
        "folders": [desk.path("app"), other],
        "agents": ["claude", "codex", "antigravity"],
        "limits": [{"name": "Claude", "windows": [{"name": "5 hours", "used": 62.6, "resets": now() + 3_600_000}, {"name": "Week", "used": 12, "resets": null}]}],
    });
    let lattice = desk.lattice(state.clone());
    let mut agents = desk.run(json!({}));
    agents.shown(&["sessions"], false, &[]);
    let page = agents.last("both", "sessions", |view| {
        rows(view).contains(&"Plan limits".to_owned()) && rows(view).len() > 8
    });
    assert_eq!(
        rows(&page),
        [
            "Working",
            "Title of codex:c1",
            "Title of s1",
            "Finished",
            "Title of antigravity:a1",
            "Earlier",
            "An old one",
            "Plan limits",
            "Claude · 5 hours",
            "Claude · Week"
        ]
    );
    assert_eq!(page["rows"][8]["value"], "63%");
    assert!(
        !page.to_string().contains("New agent"),
        "an older Lattice would lose the message"
    );

    state["takes"] = json!(["text", "say", "interrupt"]);
    lattice.publish(state);
    let page = agents.last("a newer Lattice", "sessions", |view| {
        view.to_string().contains("New agent")
    });
    let form = agents.open(button(&page, "New agent"));
    let offered = |at: usize| {
        let from = form["rows"][at]["choose"]["from"].as_array().unwrap();
        from.iter()
            .map(|one| one["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(offered(1), ["antigravity", "claude", "codex"]);
    assert_eq!(offered(3), [desk.path("app"), other.clone()]);
    let chosen = |at: usize| form["rows"][at]["chosen"].clone();
    assert_eq!(
        (chosen(1), chosen(3)),
        (json!(["codex"]), json!([desk.path("app")]))
    );
    assert_eq!(form["rows"][1]["choose"]["from"][1]["title"], "Claude Code");

    let say = |session: &str| json!({"act": "say", "session": session});
    assert_eq!(
        agents.press(say("codex:c1"), json!({"text": "Tests too"})),
        Ok(json!("Sent"))
    );
    let stop = json!({"act": "stop", "session": "codex:c1"});
    assert_eq!(agents.press(stop, json!({})), Ok(json!("Told it to stop")));
    let show = json!({"act": "show", "session": "antigravity:a1"});
    assert_eq!(
        agents.press(show, json!({})).unwrap()["say"],
        "Opened in Lattice on your PC"
    );
    assert_eq!(
        agents.press(say("antigravity:a1"), json!({"text": "Go on"})),
        Ok(json!("Sent"))
    );
    let begin = |agent: &str, folder: &str| json!({"text": "Begin", "chosen": {"agent": [agent], "folder": [folder]}});
    let start = json!({"act": "start"});
    assert_eq!(
        agents
            .press(start.clone(), begin("antigravity", &other))
            .unwrap(),
        json!({"say": "Started on your PC", "close": true})
    );
    assert_eq!(
        lattice.asked(),
        [
            json!({"op": "say", "id": "c1", "text": "Tests too"}),
            json!({"op": "interrupt", "id": "c1"}),
            json!({"op": "open", "id": "a1", "resume": false}),
            json!({"op": "open", "id": "a1", "resume": true, "text": "Go on", "quiet": true}),
            json!({"op": "start", "agent": "antigravity", "folder": other, "text": "Begin", "quiet": true}),
        ]
    );
    let count = lattice.asked().len();
    assert_eq!(
        agents.press(say("codex:c1"), json!({"text": "refuse this"})),
        Err("That session is not open any more".to_owned())
    );
    let stop = json!({"act": "stop", "session": "antigravity:a1"});
    assert_eq!(
        agents.press(stop, json!({})),
        Err("It had already stopped.".to_owned())
    );
    let show = json!({"act": "show", "session": "s1"});
    assert_eq!(
        agents.press(show, json!({})),
        Err("That request or session is gone.".to_owned())
    );
    assert!(
        agents
            .press(start.clone(), begin("antigravity", &desk.path("home")))
            .is_err()
    );
    assert!(
        agents
            .press(start.clone(), begin("notepad", &other))
            .is_err()
    );
    assert!(
        agents
            .press(say("codex:c1"), json!({"text": "!del"}))
            .is_err()
    );
    fs::remove_dir_all(&other).unwrap();
    assert_eq!(
        agents.press(start, begin("claude", &other)),
        Err("That folder is no longer on your PC.".to_owned())
    );
    assert_eq!(lattice.asked().len(), count + 1);
    assert_eq!(beacon.asked(), [] as [Value; 0]);
}

#[test]
fn lattice_alone_is_enough() {
    let desk = Desk::new();
    let lattice = desk.lattice(json!({
        "takes": ["text", "say", "interrupt"],
        "sessions": [{"id": "n1", "agent": "newcomer", "title": "Build it", "folder": desk.path("app"), "at": now(), "state": "Working", "doing": "Reading", "terminal": true}],
        "folders": [desk.path("app")],
        "agents": ["newcomer"],
    }));
    let mut agents = desk.run(json!({}));
    agents.shown(&["sessions"], false, &[]);
    let page = agents.last("the session", "sessions", |view| {
        rows(view).contains(&"Build it".to_owned())
    });
    assert_eq!(page["rows"][1]["sub"], "app · Reading");
    let talk = agents.open(json!({"session": "n1"}));
    assert!(rows(&talk).contains(&"Reading".to_owned()));
    assert_eq!(
        agents.press(button(&talk, "Stop"), json!({})),
        Ok(json!("Told it to stop"))
    );
    let form = agents.open(json!({"new": true}));
    assert_eq!(form["rows"][0]["head"], "Folder");
    assert!(
        agents
            .press(json!({"act": "start"}), json!({"text": "Begin"}))
            .is_ok()
    );
    assert_eq!(lattice.asked()[1]["agent"], "newcomer");
    assert_eq!(
        agents.ask("check", json!({})),
        Ok(json!("Connected to Lattice"))
    );
}

#[test]
fn a_session_in_lattice_alone_says_that_it_needs_you() {
    let desk = Desk::new();
    let _lattice = desk.lattice(json!({
        "takes": ["text", "say", "interrupt"],
        "sessions": [{"id": "n1", "agent": "newcomer", "title": "Build it", "at": now(), "state": "Needs you", "terminal": true}],
    }));
    let mut agents = desk.run(json!({}));
    agents.shown(&[], true, &[]);
    let raised = |notices: &Value| !notices[0].is_null();
    let notices = agents.last("the notice", "asking", raised);
    assert_eq!(notices[0]["title"], "Build it: needs input");
    assert_eq!(notices[0]["open"], json!({"session": "n1"}));
}

#[test]
fn an_agent_starts_and_goes_on_in_its_own_window() {
    let desk = Desk::new();
    desk.install("claude.exe");
    let app = desk.path("app");
    let record = desk.root.join("account/projects/app/s1.jsonl");
    fs::create_dir_all(record.parent().unwrap()).unwrap();
    fs::write(&record, said("user", "Fix the build")).unwrap();
    let idle = |state: &str| json!({"sessions": [with(session("s1", "claude", state), json!({"cwd": app, "transcript_path": record}))]});
    let beacon = desk.beacon(idle("idle"));
    let mut agents = desk.run(json!({}));
    agents.shown(&["sessions"], false, &[]);
    agents.last("the session", "sessions", |view| {
        rows(view).contains(&"Title of s1".to_owned())
    });
    let say = json!({"act": "say", "session": "s1"});
    let sent = agents.press(say.clone(), json!({"text": "--say \"hi\" \\"}));
    assert_eq!(sent, Ok(json!("Sent")));
    let started = desk.started();
    assert_eq!(
        started["arguments"],
        json!(["--resume", "s1", "--", "--say \"hi\" \\"])
    );
    assert_eq!(
        (&started["folder"], &started["account"]),
        (&json!(app), &json!(desk.path("account")))
    );
    let elsewhere = json!({"text": "Start here", "chosen": {"folder": [desk.path("gone")]}});
    assert_eq!(
        agents.press(json!({"act": "start"}), elsewhere),
        Err("Choose a folder first".to_owned())
    );
    let begin = json!({"text": "Start here", "chosen": {"folder": [app]}});
    assert_eq!(
        agents.press(json!({"act": "start"}), begin).unwrap()["say"],
        "Started on your PC"
    );
    let started = desk.started();
    assert_eq!(
        (&started["arguments"], &started["account"]),
        (&json!(["--", "Start here"]), &Value::Null)
    );
    beacon.publish(idle("working"));
    agents.last("it at work", "sessions", |view| {
        view["rows"][0]["head"] == "Working"
    });
    assert_eq!(
        agents.press(say, json!({"text": "Tests too"})),
        Ok(json!("Sent"))
    );
    assert_eq!(beacon.asked().last().unwrap()["op"], "queue_prompt");
    assert!(
        !desk.root.join("started.json").exists(),
        "a session at work is not opened twice"
    );
}

#[test]
fn only_folders_the_agents_used_are_offered() {
    let desk = Desk::new();
    desk.install("claude.exe");
    let (kept, gone) = (desk.path("kept"), desk.path("gone"));
    fs::create_dir_all(&kept).unwrap();
    let _beacon = desk.beacon(json!({"sessions": []}));
    let offered = |agents: &mut stand::Running| {
        let form = agents.open(json!({"new": true}));
        rows(&form);
        form["rows"][1]["choose"]["from"].clone()
    };
    let mut agents = desk.run(json!({"carried": {"folders": [kept, gone]}}));
    assert_eq!(
        offered(&mut agents),
        json!([{"id": kept, "title": "kept", "sub": kept}])
    );
    drop(agents);
    let mut again = desk.run(json!({}));
    assert_eq!(offered(&mut again)[0]["id"], json!(kept));
}

#[test]
fn a_request_raises_a_notice_and_an_ended_turn_only_when_asked_for() {
    let desk = Desk::new();
    let state = |first: &str, second: Value, pending: Value| {
        json!({
            "sessions": [with(session("s1", "claude", first), json!({"turn_ended_ms": 1_700_000_000_000_u64, "last_message_preview": "All **green**", "last_error": "Out of tokens"})), second],
            "pending": pending,
        })
    };
    let watched = with(
        session("s2", "claude", "needs_permission"),
        json!({"in_view": true}),
    );
    let beacon = desk.beacon(state(
        "working",
        watched.clone(),
        json!([tool(7, "s1"), tool(8, "s2")]),
    ));
    let mut agents = desk.run(json!({"settings": {"finished": true}}));
    agents.shown(&[], true, &[]);
    let notices = agents.last("the notice", "asking", |notices| {
        notices.as_array().is_some_and(|all| !all.is_empty())
    });
    assert_eq!(
        notices.as_array().unwrap().len(),
        1,
        "a session in view on the PC raises none"
    );
    let notice = &notices[0];
    assert_eq!(
        (&notice["title"], &notice["text"]),
        (
            &json!("Title of s1: needs permission"),
            &json!("Bash: npm test")
        )
    );
    assert_eq!(
        (&notice["away"], &notice["about"], &notice["at"]),
        (&json!(true), &json!("session/s1"), &Value::Null)
    );
    assert!(notice["until"].is_u64());
    assert_eq!(
        agents.press(button(notice, "Deny"), json!({})).unwrap()["say"],
        "Denied"
    );
    agents.last("it gone", "asking", |notices| *notices == json!([]));

    beacon.publish(state("done", watched.clone(), json!([])));
    let ended = agents.last("the end of the turn", "asking", |notices| {
        notices[0]["title"] == "Title of s1 finished"
    });
    assert_eq!(
        (&ended[0]["text"], &ended[0]["at"]),
        (&json!("All green"), &json!(1_700_000_000_000_u64))
    );
    assert_eq!(
        (&ended[0]["away"], ended[0]["buttons"].is_null()),
        (&json!(true), true)
    );
    agents.shown(&[], true, &[json!({"session": "s1"})]);
    agents.last("it read", "asking", |notices| *notices == json!([]));
    agents.shown(&[], true, &[]);

    beacon.publish(state("working", watched.clone(), json!([])));
    beacon.publish(state(
        "working",
        with(watched.clone(), json!({"last_event_ms": 1})),
        json!([]),
    ));
    thread::sleep(Duration::from_millis(100));
    beacon.publish(state("error", watched.clone(), json!([])));
    let failed = agents.last("the error", "asking", |notices| {
        notices[0]["title"] == "Title of s1 stopped on an error"
    });
    assert_eq!(failed[0]["text"], "Out of tokens");
    agents.say(&json!({"t": "settings", "settings": {"finished": false}}));
    agents.last("the setting to count", "asking", |notices| {
        *notices == json!([])
    });
    beacon.publish(state("working", watched.clone(), json!([])));
    thread::sleep(Duration::from_millis(100));
    let before = agents.heard().len();
    beacon.publish(state("done", watched, json!([])));
    thread::sleep(Duration::from_millis(300));
    assert!(
        agents.heard()[before..]
            .iter()
            .all(|message| message["t"] != "asking")
    );
}

#[test]
fn a_reply_and_a_quick_answer_come_from_the_notice() {
    let desk = Desk::new();
    let state = |state: &str, pending: Value| json!({"sessions": [with(session("s1", "claude", state), json!({"can_wake": true}))], "pending": pending});
    let ask = json!([{"id": 4, "session_id": "s1", "kind": "question", "preview": "", "tool_input": {"questions": [
        {"question": "Which?", "options": [{"label": "A"}, {"label": "B"}]},
    ]}}]);
    let beacon = desk.beacon(state("needs_answer", ask));
    let mut agents = desk.run(json!({"settings": {"finished": true}}));
    agents.shown(&[], true, &[]);
    let asked = agents.last("the question", "asking", |notices| {
        notices[0]["text"] == "Which?"
    });
    assert_eq!(
        agents.press(button(&asked, "B"), json!({})).unwrap()["say"],
        "Answered"
    );
    assert_eq!(
        beacon.asked()[0]["decision"],
        json!({"type": "answer", "answers": {"Which?": "B"}})
    );
    beacon.publish(state("done", json!([])));
    let ended = agents.last("the end of the turn", "asking", |notices| {
        notices[0]["buttons"][0]["title"] == "Reply"
    });
    assert_eq!(
        ended[0]["buttons"][0]["write"],
        json!({"hint": "Message", "send": "Send"})
    );
    assert_eq!(ended[0]["buttons"][0]["guarded"], true);
    assert_eq!(
        agents.press(button(&ended, "Reply"), json!({"text": "Go on"})),
        Ok(json!("Sent"))
    );
    assert_eq!(
        beacon.asked()[1],
        json!({"op": "queue_prompt", "session_id": "s1", "text": "Go on"})
    );
}

#[test]
fn it_says_plainly_what_is_missing_and_finds_what_comes_later() {
    let desk = Desk::new();
    let mut agents = desk.run(json!({}));
    agents.shown(&["sessions", "waiting"], false, &[]);
    let problem = |words: &'static str| {
        move |view: &Value| {
            view["problem"]
                .as_str()
                .is_some_and(|problem| problem.contains(words))
        }
    };
    agents.last("the way out", "sessions", problem("Lattice isn't running"));
    let beacon = desk.beacon(json!({"sessions": [session("s1", "claude", "idle")]}));
    agents.last("the session", "sessions", |view| {
        rows(view).contains(&"Title of s1".to_owned())
    });
    beacon.close(true);
    agents.last("Beacon gone", "sessions", problem("Beacon isn't running"));
    let error = agents
        .press(
            json!({"act": "say", "session": "s1"}),
            json!({"text": "Hello"}),
        )
        .unwrap_err();
    assert!(error.contains("Beacon isn't running"), "{error}");
    let kept = json!({"text": "Hello", "once": "a1"});
    let say = json!({"act": "say", "session": "s2"});
    assert_eq!(
        agents.press(say.clone(), kept.clone()),
        Ok(json!({"later": "Beacon isn't running on your PC."}))
    );
    let command = json!({"text": "!rm", "once": "a2"});
    assert!(agents.press(say.clone(), command).is_err());
    let talk = agents.open(json!({"session": "s2"}));
    assert_eq!(talk["empty"], "Beacon isn't running on your PC.");
    let wakes = with(session("s2", "claude", "idle"), json!({"can_wake": true}));
    let again = desk.beacon(json!({"sessions": [wakes]}));
    agents.last("another Beacon", "sessions", |view| {
        rows(view).contains(&"Title of s2".to_owned())
    });
    assert_eq!(agents.press(say, kept.clone()), Ok(json!("Sent")));
    assert_eq!(
        again.asked(),
        [json!({"op": "queue_prompt", "session_id": "s2", "text": "Hello"})]
    );
    let gone = agents.press(json!({"act": "say", "session": "s9"}), kept);
    assert_eq!(gone, Err("That request or session is gone.".to_owned()));
    again.close(true);
    let _newer = stand::Server::open(&desk.root.join("beacon"), "BCC1", Some(2), json!({}));
    agents.last("a newer Beacon", "sessions", problem("newer Beacon"));
    let error = agents.ask("check", json!({})).unwrap_err();
    assert!(error.contains("Update Agents"), "{error}");
}

#[test]
fn a_newer_lattice_is_left_alone_and_named() {
    let desk = Desk::new();
    let _beacon = desk.beacon(json!({"sessions": [session("s1", "claude", "idle")]}));
    let lattice = stand::Server::open(
        &desk.root.join("lattice"),
        "LAT1",
        Some(2),
        json!({"sessions": []}),
    );
    let mut agents = desk.run(json!({}));
    agents.shown(&["sessions"], false, &[]);
    let page = agents.last("the note", "sessions", |view| view["note"].is_string());
    assert!(page["note"].as_str().unwrap().contains("newer Lattice"));
    assert!(rows(&page).contains(&"Title of s1".to_owned()));
    assert_eq!(lattice.followers(), 0);
}

#[test]
fn nothing_is_followed_while_nobody_looks() {
    let desk = Desk::new();
    let idle = session("s1", "claude", "idle");
    let beacon = desk.beacon(json!({"sessions": [idle]}));
    let mut agents = desk.run(json!({}));
    thread::sleep(Duration::from_millis(300));
    assert_eq!((beacon.followers(), agents.heard().len()), (0, 0));
    agents.shown(&["sessions"], false, &[]);
    until("somebody to follow", || {
        (beacon.followers() == 1).then_some(())
    });
    agents.last("the page", "sessions", |view| {
        rows(view).contains(&"Title of s1".to_owned())
    });
    let count = agents.heard().len();
    beacon.publish(json!({"sessions": [with(idle, json!({"unknown_field": 1}))]}));
    thread::sleep(Duration::from_millis(200));
    assert_eq!(
        agents.heard().len(),
        count,
        "nothing is said when nothing changed"
    );
    agents.shown(&[], false, &[]);
    until("nobody to follow", || {
        (beacon.followers() == 0).then_some(())
    });
    agents.shown(&["sessions"], false, &[]);
    until("somebody to follow again", || {
        (beacon.followers() == 1).then_some(())
    });
}

#[test]
fn other_mods_hear_of_the_sessions_and_send_messages() {
    let desk = Desk::new();
    let beacon = desk.beacon(json!({
        "sessions": [with(session("s1", "claude", "needs_permission"), json!({"cwd": "C:\\app"})), with(session("s2", "claude", "done"), json!({"dismissed": true}))],
        "pending": [tool(7, "s1")],
    }));
    let mut agents = desk.run(json!({}));
    agents.shown(&["waiting"], false, &[]);
    agents.last("the widget", "waiting", |view| view["rows"].is_array());
    assert!(
        agents.heard().iter().all(|message| message["t"] != "topic"),
        "a topic nobody watches is not said"
    );
    let watched = |topics: Value| json!({"t": "shown", "widgets": [], "banners": false, "topics": topics, "open": []});
    agents.say(&watched(json!(["sessions"])));
    let topic = agents.last("the topic", "topic", |value| value.is_array());
    assert_eq!(
        topic,
        json!([{"id": "s1", "title": "Title of s1", "agent": "claude", "folder": "C:\\app", "state": "needs_permission", "waiting": true}])
    );
    let message =
        |text: &str| json!({"act": "message", "from": "strata", "session": "s1", "text": text});
    assert_eq!(agents.ask("do", message("Go on")), Ok(Value::Null));
    assert_eq!(
        beacon.asked(),
        [json!({"op": "queue_prompt", "session_id": "s1", "text": "Go on"})]
    );
    assert!(agents.ask("do", message("!rm")).is_err());
    assert!(
        agents
            .ask("do", json!({"act": "allow", "session": "s1", "request": 7}))
            .is_err()
    );
    assert_eq!(beacon.asked().len(), 1);
}

#[test]
fn the_topic_stays_fresh_only_while_another_mod_watches_it() {
    let desk = Desk::new();
    let state = |state: &str| json!({"sessions": [session("s1", "claude", state)]});
    let beacon = desk.beacon(state("working"));
    let mut agents = desk.run(json!({}));
    let watched = |topics: Value| json!({"t": "shown", "widgets": [], "banners": false, "topics": topics, "open": []});
    let says = |state: &'static str| move |value: &Value| value[0]["state"] == state;
    agents.say(&watched(json!(["sessions"])));
    agents.last("the topic", "topic", says("working"));
    beacon.publish(state("done"));
    agents.last("the topic kept fresh", "topic", says("done"));
    agents.say(&watched(json!([])));
    until("nobody to follow for", || {
        (beacon.followers() == 0).then_some(())
    });
    let count = agents.heard().len();
    beacon.publish(state("error"));
    thread::sleep(Duration::from_millis(200));
    assert_eq!(agents.heard().len(), count);
    agents.say(&watched(json!(["sessions"])));
    agents.last("the topic fresh again", "topic", says("error"));
}

#[test]
fn steps_unfold_in_place_and_grow_with_the_agent() {
    let desk = Desk::new();
    let record = desk.path("s1.jsonl");
    let step = |text: &str| {
        let tool = json!({"type": "tool_use", "name": "Bash", "input": {"description": text}});
        let line = json!({"type": "assistant", "timestamp": "2026-12-26T10:00:01.000Z", "message": {"content": [tool]}});
        format!("{line}\n")
    };
    let begin = said("user", "Fix it") + &step("Read a") + &step("Edit a");
    fs::write(&record, begin).unwrap();
    let working = |doing: &str| {
        let more = json!({"transcript_path": record, "activity": doing});
        json!({"sessions": [with(session("s1", "claude", "working"), more)]})
    };
    let beacon = desk.beacon(working("Editing"));
    let mut agents = desk.run(json!({}));
    let talk = json!({"session": "s1"});
    let view = agents.open(talk.clone());
    let line = view["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["title"] == "2 steps")
        .unwrap();
    assert_eq!(line["here"], true);
    let steps = line["open"].clone();
    let shown = rows(&agents.open(steps.clone()));
    assert_eq!(shown, ["Bash: Read a", "Bash: Edit a"]);
    agents.shown(&[], false, &[talk, steps.clone()]);
    let mut file = fs::OpenOptions::new().append(true).open(&record).unwrap();
    write!(file, "{}", step("Run the tests")).unwrap();
    beacon.publish(working("Testing"));
    agents.wait("the third step below the line", |messages| {
        let grown = messages
            .iter()
            .rev()
            .find(|message| message["with"] == steps)?;
        (rows(&grown["view"]).last()? == "Bash: Run the tests").then_some(())
    });
}

#[test]
fn many_steps_without_a_record_unfold_too() {
    let desk = Desk::new();
    let _beacon = desk.beacon(json!({"sessions": [session("copilot:long", "copilot", "done")]}));
    let mut agents = desk.run(json!({}));
    let view = agents.open(json!({"session": "copilot:long"}));
    assert_eq!(view["note"], "GitHub Copilot · app");
    let more = &view["rows"][1];
    assert_eq!(
        (&more["title"], &more["here"]),
        (&json!("Show earlier (3)"), &json!(true))
    );
    let hidden = agents.open(more["open"].clone());
    let names = |view: &Value| {
        let rows = view["rows"].as_array().unwrap().iter();
        rows.filter_map(|row| row["id"].as_str().filter(|id| id.starts_with("step/")))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&hidden), ["step/0", "step/1", "step/2"]);
    assert_eq!(
        (names(&view).len(), names(&view)[0].as_str()),
        (12, "step/3")
    );
}

#[test]
fn a_minute_that_passes_is_not_worth_a_word() {
    let desk = Desk::new();
    let at = now() - 59_500;
    let old = with(
        session("s1", "claude", "working"),
        json!({"last_event_ms": at}),
    );
    let asked = with(tool(7, "s1"), json!({"created_ms": at}));
    let _beacon = desk.beacon(json!({"sessions": [old], "pending": [asked]}));
    let mut agents = desk.run(json!({}));
    agents.shown(&["sessions", "waiting"], false, &[json!({"session": "s1"})]);
    let page = agents.last("the page", "sessions", |view| view["rows"].is_array());
    assert_eq!(
        (&page["rows"][1]["at"], &page["rows"][1]["note"]),
        (&json!(at), &Value::Null)
    );
    agents.last("the conversation", "open", |view| view["rows"].is_array());
    let count = agents.heard().len();
    thread::sleep(Duration::from_millis(1_500));
    assert_eq!(agents.heard().len(), count);
}

#[test]
fn a_message_waits_for_lattice_too() {
    let desk = Desk::new();
    let lattice = desk.lattice(json!({
        "takes": ["text", "say", "interrupt"],
        "sessions": [{"id": "n1", "agent": "newcomer", "title": "Build it", "at": now(), "state": "Working", "terminal": true}],
    }));
    let mut agents = desk.run(json!({}));
    agents.shown(&["sessions"], false, &[]);
    agents.last("the session", "sessions", |view| {
        rows(view).contains(&"Build it".to_owned())
    });
    let say = json!({"act": "say", "session": "n1"});
    let later = Ok(json!({"later": "Lattice isn't running on your PC."}));
    let kept = |text: &str| json!({"text": text, "once": text});
    let refused = agents.press(say.clone(), kept("refuse this"));
    assert_eq!(refused, Err("That session is not open any more".to_owned()));

    let endpoint = desk.root.join("lattice/endpoint");
    let written = fs::read_to_string(&endpoint).unwrap();
    fs::write(&endpoint, written.replace("agents-test-", "agents-gone-")).unwrap();
    assert_eq!(agents.press(say.clone(), kept("Go on")), later);
    let other = json!({"act": "message", "session": "n1", "text": "Go on"});
    assert_eq!(
        agents.ask("do", other),
        Err("Lattice isn't running on your PC.".to_owned())
    );
    fs::write(&endpoint, written).unwrap();
    assert_eq!(agents.press(say.clone(), kept("Go on")), Ok(json!("Sent")));
    assert_eq!(lattice.asked().last().unwrap()["text"], "Go on");

    lattice.close(false);
    agents.last("Lattice gone", "sessions", |view| {
        view["problem"].is_string()
    });
    assert_eq!(agents.press(say, kept("And on")), later);
}
