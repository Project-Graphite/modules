mod common;

use common::{Desk, Place, app, dice};
use serde_json::{Value, json};

#[test]
fn a_mod_is_off_until_the_person_agrees_and_then_answers() {
    let place = Place::new("first");
    place.personal("dice", dice());
    let mut desk = Desk::open(&place, app("desk"));
    let one = desk.one("dice");
    assert_eq!((&one["on"], &one["state"]), (&json!(false), &json!("off")));
    assert_eq!(
        desk.why(json!({"do": "key", "mod": "dice", "key": "throw"})),
        "Dice is switched off"
    );
    let one = desk.ready("dice");
    assert_eq!((&one["on"], &one["agreed"]), (&json!(true), &json!(true)));
    assert_eq!(
        desk.ok(json!({"do": "key", "mod": "dice", "key": "throw", "on": "pc"})),
        "Pressed throw"
    );
    assert_eq!(
        desk.why(json!({"do": "key", "mod": "dice", "key": "roll"})),
        "Dice has no key roll"
    );
    assert_eq!(
        desk.press("dice", json!({"say": {"close": true}})),
        Ok(json!({"close": true}))
    );
    assert_eq!(
        desk.press("dice", json!({"error": "No"})),
        Err("No".to_owned())
    );
    assert_eq!(
        desk.ok(json!({"do": "open", "mod": "dice", "with": 4})),
        json!({"rows": [{"text": 4}]})
    );
    desk.until("the words of the check", |desk| {
        desk.one("dice")["words"] == "All is well"
    });
    desk.ok(json!({"do": "turn", "mod": "dice", "on": false}));
    assert_eq!(desk.heard("dice", "ask")["what"], "check");
    desk.wait("off", |event| event["line"]["what"] == "off");
    assert_eq!(desk.state("dice", "off")["on"], Value::Bool(false));
    desk.close();
}

fn with(field: &str, value: Value) -> Value {
    let mut manifest = dice();
    manifest[field] = value;
    manifest
}

#[test]
fn hello_says_who_the_app_is_and_what_it_gives() {
    let place = Place::new("hello");
    let mut manifest = with("reads", json!(["phone", "media", "agents/sessions"]));
    manifest["does"] = json!(["open", "phone.ring", "other"]);
    manifest["settings"] = json!([
        {"key": "sides", "title": "Sides"},
        {"key": "loud", "title": "Loud", "ask": "switch"},
    ]);
    place.personal("dice", manifest);
    let mut about = app("desk");
    about["topics"] = json!([{"id": "phone", "about": "Your phone"}]);
    about["acts"] = json!([{"id": "phone", "about": "Rings your phone"}]);
    about["shows"] = json!(["keys", "widgets"]);
    about["hello"] = json!({"slate": "2.0.0", "app": "never"});
    about["limits"] = json!({"view": 5000});
    about["language"] = "de".into();
    let mut desk = Desk::open(&place, about);
    let asks = &desk.one("dice")["asks"];
    assert_eq!(
        asks["reads"],
        json!(["Your phone", "media", "agents/sessions"])
    );
    assert!(
        asks["runs"]
            .as_str()
            .unwrap()
            .contains("all the rights of your account")
    );
    desk.ok(json!({"do": "settings", "mod": "dice", "values": {"sides": "6", "loud": true}}));
    desk.ready("dice");
    let mut hello = desk.heard("dice", "hello");
    let folder = hello["folder"].take();
    assert!(
        folder
            .as_str()
            .unwrap()
            .replace('\\', "/")
            .ends_with("mods/.data/personal/dice")
    );
    assert_eq!(
        hello,
        json!({
            "t": "hello", "api": 1, "slate": "2.0.0", "folder": null, "language": "de",
            "app": {"id": "desk", "name": "Desk", "version": "1.0.0"},
            "settings": {"sides": "6", "loud": true},
            "topics": ["phone"], "acts": ["phone.ring", "open"],
            "shows": ["keys", "widgets"], "limits": {"view": 5000},
        })
    );
    assert_eq!(
        desk.heard("dice", "shown"),
        json!({"t": "shown", "widgets": [], "banners": false, "keys": [], "open": [], "topics": []})
    );
}

#[test]
fn a_mod_hears_what_is_shown_and_shows_it() {
    let place = Place::new("shown");
    place.personal("dice", dice());
    let mut desk = Desk::open(&place, app("desk"));
    desk.ready("dice");
    desk.heard("dice", "shown");
    let shown = json!({
        "do": "shown", "widgets": ["dice/last", "other/list"], "keys": ["dice/throw"],
        "notices": true, "open": [{"mod": "dice", "with": {"s": 1}}],
    });
    desk.ok(shown.clone());
    desk.ok(shown);
    assert_eq!(
        desk.heard("dice", "shown"),
        json!({
            "t": "shown", "widgets": ["last"], "banners": true, "keys": ["throw"],
            "open": [{"s": 1}], "topics": [],
        })
    );
    let view = |n: u32| json!({"t": "show", "widget": "last", "view": {"n": n}});
    let open = |s: u32| json!({"t": "show", "with": {"s": s}, "view": {"rows": []}});
    desk.press("dice", json!({"out": [view(1), view(1), open(1), open(2)]}))
        .unwrap();
    let mut views = [
        desk.wait("a view", |event| event["e"] == "view"),
        desk.wait("a view", |event| event["e"] == "view"),
    ];
    views.sort_by_key(|view| view["with"].is_object());
    assert_eq!(
        views[0],
        json!({"e": "view", "mod": "dice", "widget": "last", "view": {"n": 1}})
    );
    assert_eq!(
        views[1],
        json!({"e": "view", "mod": "dice", "with": {"s": 1}, "view": {"rows": []}})
    );
    desk.quiet(200, |event| event["e"] == "view");
    assert!(
        desk.drain()
            .iter()
            .all(|event| event["line"]["t"] != "shown")
    );
}

#[test]
fn notices_and_lights_come_whole_and_go_with_the_mod() {
    let place = Place::new("notices");
    place.personal("dice", dice());
    place.personal("lamp", dice());
    let mut desk = Desk::open(&place, app("desk"));
    desk.ready("dice");
    desk.ready("lamp");
    let asking = |id: &str| json!({"t": "asking", "asking": [{"id": id}, 5]});
    desk.press(
        "dice",
        json!({"out": [asking("a"), {"t": "state", "state": {"Lit": true, "Dark": 2}}]}),
    )
    .unwrap();
    desk.press("lamp", json!({"out": [asking("b")]})).unwrap();
    desk.wait("both notices", |event| {
        event["notices"] == json!([{"id": "a", "mod": "dice"}, {"id": "b", "mod": "lamp"}])
    });
    desk.wait("the light", |event| {
        *event == json!({"e": "lights", "mod": "dice", "keys": {"throw": true}, "state": {"Lit": true, "Dark": 2}})
    });
    desk.ok(json!({"do": "turn", "mod": "dice", "on": false}));
    desk.wait("one notice", |event| {
        event["notices"] == json!([{"id": "b", "mod": "lamp"}])
    });
    desk.wait("no light", |event| {
        event["e"] == "lights" && event["keys"] == json!({"throw": false})
    });
}

#[test]
fn what_nobody_knows_is_handed_on_both_ways() {
    let place = Place::new("unknown");
    let mut manifest = with("boards", json!(true));
    manifest["for"] = json!({"desk": {"color": "red"}, "other": {"color": "blue"}});
    place.personal("dice", manifest);
    let mut desk = Desk::open(&place, app("desk"));
    let one = desk.ready("dice");
    assert_eq!(
        (&one["more"], &one["for"]),
        (&json!({"boards": true}), &json!({"color": "red"}))
    );
    assert_eq!(
        desk.why(json!({"do": "ask", "mod": "dice", "what": "range", "from": 3})),
        "I cannot range"
    );
    desk.wait("range", |event| {
        event["line"]["what"] == "range" && event["line"]["from"] == 3
    });
    assert_eq!(
        desk.why(json!({"do": "wake", "mod": "dice", "word": "hey"})),
        "I cannot wake"
    );
    desk.wait("wake", |event| {
        event["line"]["what"] == "wake" && event["line"]["word"] == "hey"
    });
    assert!(desk.why(json!({"do": "dance"})).contains("dance"));
    let boards = json!({"t": "boards", "id": "b7", "device": "tab"});
    desk.press("dice", json!({"out": [boards, {"t": "glow", "far": true}]}))
        .unwrap();
    let asked = desk.wait("boards", |event| event["e"] == "do");
    assert_eq!(
        asked,
        json!({"e": "do", "id": asked["id"], "mod": "dice", "t": "boards", "device": "tab"})
    );
    desk.ok(
        json!({"do": "done", "id": asked["id"], "value": {"pages": 2}})
            .as_object()
            .map(|done| {
                assert!(desk.send(Value::Object(done.clone())));
                json!({"do": "look"})
            })
            .unwrap(),
    );
    assert_eq!(
        desk.heard("dice", "answer"),
        json!({"t": "answer", "id": "b7", "value": {"pages": 2}})
    );
    desk.wait("glow", |event| {
        *event == json!({"e": "other", "mod": "dice", "t": "glow", "far": true})
    });
}

#[test]
fn a_view_above_the_limit_is_refused_and_not_cut() {
    let place = Place::new("long");
    place.personal("dice", dice());
    let mut about = app("desk");
    about["limits"] = json!({"view": 100, "views": 1000});
    let mut desk = Desk::open(&place, about);
    desk.ready("dice");
    let view = json!({"title": "x".repeat(100)});
    desk.press(
        "dice",
        json!({"out": [{"t": "show", "widget": "last", "view": view}]}),
    )
    .unwrap();
    let shown = desk.wait("a view", |event| event["e"] == "view");
    assert_eq!(shown["view"], json!({"problem": "Too long to show here"}));
    let refused = desk.heard("dice", "refused");
    assert_eq!(refused["widget"], "last");
    assert!(refused["why"].as_str().unwrap().contains("100 bytes"));
    desk.press(
        "dice",
        json!({"out": [{"t": "show", "widget": "last", "view": {"title": "short"}}]}),
    )
    .unwrap();
    desk.wait("the short view", |event| event["view"]["title"] == "short");
    let long = json!("x".repeat(100));
    assert_eq!(
        desk.ok(json!({"do": "open", "mod": "dice", "with": long})),
        json!({"problem": "Too long to show here"})
    );
    assert_eq!(desk.heard("dice", "refused")["with"], long);
    let pressed = json!({"say": {"say": "Done", "view": {"title": long}}});
    assert_eq!(
        desk.press("dice", pressed.clone()),
        Ok(json!({"say": "Done", "view": {"problem": "Too long to show here"}}))
    );
    assert_eq!(desk.heard("dice", "refused")["with"], pressed);
}

#[test]
fn a_view_said_again_after_an_answer_brought_another_is_shown() {
    let place = Place::new("again");
    place.personal("dice", dice());
    let mut about = app("desk");
    about["limits"] = json!({"views": 1000});
    let mut desk = Desk::open(&place, about);
    desk.ready("dice");
    desk.ok(json!({"do": "shown", "open": [{"mod": "dice", "with": 1}]}));
    let calm = json!({"t": "show", "with": 1, "view": {"title": "calm"}});
    let is_calm = |event: &Value| event["view"]["title"] == "calm";
    desk.press("dice", json!({"out": [calm]})).unwrap();
    desk.wait("the first view", is_calm);
    desk.press("dice", json!({"say": {"view": {"title": "thrown"}}}))
        .unwrap();
    desk.press("dice", json!({"out": [calm]})).unwrap();
    desk.wait("the same view again", is_calm);
}

#[test]
fn what_is_closed_and_opened_again_is_drawn_again() {
    let place = Place::new("again");
    place.personal("dice", dice());
    let mut about = app("desk");
    about["limits"] = json!({"views": 1});
    let mut desk = Desk::open(&place, about);
    desk.ready("dice");
    let open = |all: Value| json!({"do": "shown", "open": all});
    let one = json!([{"mod": "dice", "with": {"s": 1}}]);
    let view = |n: u32| json!({"t": "show", "with": {"s": 1}, "view": {"n": n}});
    desk.ok(open(one.clone()));
    desk.press("dice", json!({"out": [view(1)]})).unwrap();
    desk.wait("the first view", |event| event["view"]["n"] == 1);
    desk.press("dice", json!({"out": [view(2)]})).unwrap();
    desk.ok(open(json!([])));
    desk.ok(open(one));
    desk.press("dice", json!({"out": [view(3)]})).unwrap();
    desk.wait("the newest view", |event| event["view"]["n"] == 3);
}

#[test]
fn a_family_of_rights_is_shown_as_what_it_holds() {
    let place = Place::new("family");
    let mut manifest = with("reads", json!(["phone"]));
    manifest["does"] = json!(["phone", "lamp/light", "dance"]);
    place.personal("dice", manifest);
    place.personal(
        "lamp",
        json!({"name": "Lamp", "offers": {"acts": [
            {"id": "light.on", "about": "switch it on"},
            {"id": "light.off", "about": "switch it off"},
        ]}}),
    );
    let mut about = app("desk");
    about["topics"] = json!([{"id": "phone", "about": "your phone's name"}]);
    about["acts"] = json!([
        {"id": "phone.ring", "about": "ring your phone"},
        {"id": "phone.clip"},
        {"id": "other", "about": "do something else"},
    ]);
    let mut desk = Desk::open(&place, about);
    desk.until("both mods", |desk| {
        !desk.one("dice").is_null() && !desk.one("lamp").is_null()
    });
    let asks = desk.one("dice")["asks"].clone();
    assert_eq!(asks["reads"], json!(["your phone's name"]));
    assert_eq!(
        asks["does"],
        json!([
            "ring your phone",
            "phone.clip",
            "Uses Lamp to switch it on",
            "Uses Lamp to switch it off",
            "dance",
        ])
    );
}

#[test]
fn an_answer_that_is_not_right_harms_nobody() {
    let place = Place::new("wrong-answer");
    place.personal("dice", with("reads", json!(["phone"])));
    let mut about = app("desk");
    about["topics"] = json!([{"id": "phone"}]);
    let mut desk = Desk::open(&place, about);
    desk.ready("dice");
    let read = json!({"t": "read", "id": 9, "topics": ["phone"]});
    for wrong in [json!(true), json!("text"), Value::Null] {
        desk.press("dice", json!({"out": [read]})).unwrap();
        let asked = desk.wait("read", |event| event["e"] == "read");
        assert!(desk.send(json!({"do": "done", "id": asked["id"], "value": wrong})));
        assert_eq!(
            desk.heard("dice", "answer"),
            json!({"t": "answer", "id": 9, "error": "Desk did not answer with values"})
        );
    }
}

#[test]
fn topics_and_acts_of_the_app_need_a_right() {
    let place = Place::new("rights");
    let mut manifest = with("reads", json!(["phone", "missing"]));
    manifest["does"] = json!(["phone", "open", "dance"]);
    place.personal("dice", manifest);
    let mut about = app("desk");
    about["topics"] = json!([{"id": "phone"}, {"id": "secret"}]);
    about["acts"] = json!([{"id": "phone.ring"}, {"id": "secret"}]);
    let mut desk = Desk::open(&place, about);
    desk.ready("dice");
    let topic = |value: u32| json!({"do": "topic", "topic": "phone", "value": {"battery": value}});
    desk.ok(topic(1));
    let watch = json!({"t": "watch", "topics": {"phone": 500, "secret": 100, "missing": 100}});
    desk.press("dice", json!({"out": [watch]})).unwrap();
    desk.wait("wants", |event| {
        *event == json!({"e": "wants", "topics": {"phone": 500}})
    });
    desk.wait("a word in the log", |event| {
        event["text"]
            .as_str()
            .is_some_and(|text| text.contains("secret"))
    });
    desk.ok(topic(2));
    desk.ok(topic(2));
    assert_eq!(
        desk.heard("dice", "topic"),
        json!({"t": "topic", "topic": "phone", "value": {"battery": 2}})
    );
    let act = |id: u32, act: Value| json!({"t": "do", "id": id, "do": act});
    let read =
        json!({"t": "read", "id": 9, "topics": ["phone", "secret", "missing"], "fresh": true});
    desk.press(
        "dice",
        json!({"out": [
            act(1, json!({"act": "phone.ring", "loud": true})),
            act(2, json!({"act": "secret"})),
            act(3, json!({"act": "dance"})),
            act(4, json!({"act": "open", "link": "file:///C:/"})),
            act(5, json!({"act": "open", "link": "https://example.com"})),
            read,
        ]}),
    )
    .unwrap();
    let ring = desk.wait("ring", |event| event["act"] == "phone.ring");
    assert_eq!(
        ring,
        json!({"e": "do", "id": ring["id"], "mod": "dice", "act": "phone.ring", "loud": true})
    );
    assert_eq!(
        desk.wait("open", |event| event["act"] == "open")["link"],
        "https://example.com"
    );
    let asked = desk.wait("read", |event| event["e"] == "read");
    assert_eq!(
        (&asked["topics"], &asked["fresh"]),
        (&json!(["phone"]), &json!(true))
    );
    for (number, why) in [
        (2, "does not ask"),
        (3, "Desk cannot do dance"),
        (4, "https://"),
    ] {
        let answer = desk.wait("a refusal", |event| {
            event["line"]["t"] == "answer" && event["line"]["id"] == number
        });
        assert!(
            answer["line"]["error"].as_str().unwrap().contains(why),
            "{answer}"
        );
    }
    assert!(desk.send(json!({"do": "done", "id": ring["id"], "error": "It is off"})));
    assert!(desk.send(
        json!({"do": "done", "id": asked["id"], "value": {"values": {"phone": 1}, "off": {}}})
    ));
    assert_eq!(
        desk.heard("dice", "answer"),
        json!({"t": "answer", "id": 1, "error": "It is off"})
    );
    let read = desk.heard("dice", "answer");
    assert_eq!(read["value"]["values"], json!({"phone": 1}));
    assert_eq!(
        read["value"]["off"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["missing", "secret"]
    );
    desk.press("dice", json!({"out": [{"t": "watch", "topics": {}}]}))
        .unwrap();
    desk.wait("no wants", |event| {
        *event == json!({"e": "wants", "topics": {}})
    });
}

#[test]
fn a_page_of_this_pc_opens_and_a_command_runs_where_the_app_has_terminals() {
    let place = Place::new("terminal");
    place.personal("dice", with("does", json!(["open", "terminal.run"])));
    let mut about = app("desk");
    about["acts"] = json!([{"id": "terminal.run", "about": "run commands in a tab"}]);
    let mut desk = Desk::open(&place, about);
    assert_eq!(
        desk.ready("dice")["asks"]["does"],
        json!(["open", "run commands in a tab"])
    );
    let act = |id: u32, act: Value| json!({"t": "do", "id": id, "do": act});
    let run = |folder: &str| json!({"act": "terminal.run", "title": "Logs", "folder": folder, "run": ["git", "log"]});
    let here = place.0.to_string_lossy().into_owned();
    desk.press(
        "dice",
        json!({"out": [
            act(1, json!({"act": "open", "link": "http://localhost:3099/#logs"})),
            act(2, run(&here)),
            act(3, run("nowhere")),
        ]}),
    )
    .unwrap();
    assert_eq!(
        desk.wait("open", |event| event["act"] == "open")["link"],
        "http://localhost:3099/#logs"
    );
    let asked = desk.wait("run", |event| event["act"] == "terminal.run");
    assert_eq!(
        (&asked["title"], &asked["folder"], &asked["run"]),
        (&json!("Logs"), &json!(here), &json!(["git", "log"]))
    );
    assert_eq!(
        desk.heard("dice", "answer"),
        json!({"t": "answer", "id": 3, "error": "There is no folder nowhere"})
    );
}

#[test]
fn a_command_runs_in_a_window_of_its_own_where_the_app_has_no_terminals() {
    let place = Place::new("window");
    place.personal("dice", with("does", json!(["terminal.run"])));
    let mut desk = Desk::open(&place, app("desk"));
    assert_eq!(
        desk.ready("dice")["asks"]["does"],
        json!(["run commands in a terminal"])
    );
    assert_eq!(desk.heard("dice", "hello")["acts"], json!(["terminal.run"]));
    let run = json!({"act": "terminal.run", "folder": place.0, "run": ["no-such-program"]});
    desk.press("dice", json!({"out": [{"t": "do", "id": 1, "do": run}]}))
        .unwrap();
    assert_eq!(
        desk.heard("dice", "answer"),
        json!({"t": "answer", "id": 1, "error": "There is no program no-such-program"})
    );
    desk.quiet(100, |event| event["e"] == "do");
}

#[test]
fn a_mod_uses_the_topic_and_the_act_of_another_one() {
    let place = Place::new("between");
    let mut agents = with("name", json!("Agents"));
    agents["offers"] = json!({
        "topics": [{"id": "sessions", "about": "Your agents"}],
        "acts": [{"id": "message", "about": "send messages to your agents"}],
    });
    place.personal("agents", agents);
    let mut manifest = with("reads", json!(["agents/sessions"]));
    manifest["does"] = json!(["agents/message", "agents/stop", "dice/throw"]);
    manifest["needs"] = json!(["agents/message"]);
    place.personal("dice", manifest);
    let mut desk = Desk::open(&place, app("desk"));
    assert_eq!(
        desk.one("dice")["asks"]["does"][0],
        "Uses Agents to send messages to your agents"
    );
    assert_eq!(
        desk.one("dice")["asks"]["reads"][0],
        "Reads from Agents: Your agents"
    );
    desk.turn_on("dice");
    let one = desk.state("dice", "absent");
    assert_eq!(one["words"], "Needs the mod Agents. Switch it on first");
    desk.ready("agents");
    desk.state("dice", "ready");
    let topic = |value: u32| json!({"t": "topic", "topic": "sessions", "value": [value]});
    desk.press(
        "agents",
        json!({"out": [topic(1), topic(1), {"t": "topic", "topic": "other", "value": 1}]}),
    )
    .unwrap();
    desk.press(
        "dice",
        json!({"out": [{"t": "watch", "topics": {"agents/sessions": 1000}}]}),
    )
    .unwrap();
    let heard = |value: u32| json!({"t": "topic", "topic": "agents/sessions", "value": [value]});
    assert_eq!(desk.heard("dice", "topic"), heard(1));
    desk.wait("the watched topic", |event| {
        event["mod"] == "agents" && event["line"]["topics"] == json!(["sessions"])
    });
    desk.press("agents", json!({"out": [topic(2)]})).unwrap();
    assert_eq!(desk.heard("dice", "topic"), heard(2));
    let act = |id: u32, act: Value| json!({"t": "do", "id": id, "do": act});
    desk.press(
        "dice",
        json!({"out": [
            act(1, json!({"act": "agents/message", "text": "Hi"})),
            act(2, json!({"act": "agents/stop"})),
            act(3, json!({"act": "dice/throw"})),
            act(4, json!({"act": "agents/message", "from": "someone"})),
            {"t": "read", "id": 5, "topics": ["agents/sessions"]},
        ]}),
    )
    .unwrap();
    let mut answers = (0..5)
        .map(|_| desk.heard("dice", "answer"))
        .collect::<Vec<_>>();
    answers.sort_by_key(|answer| answer["id"].as_u64());
    assert_eq!(
        answers[0]["value"],
        json!({"act": "message", "from": "dice", "text": "Hi"})
    );
    assert_eq!(answers[1]["error"], "Agents cannot do stop");
    assert_eq!(answers[2]["error"], "A mod cannot ask itself");
    assert!(answers[3]["error"].as_str().unwrap().contains("from"));
    assert_eq!(
        answers[4]["value"],
        json!({"values": {"agents/sessions": [2]}, "off": {}})
    );
    desk.ok(json!({"do": "turn", "mod": "agents", "on": false}));
    desk.state("dice", "absent");
}

#[test]
fn a_kept_text_is_never_sent_twice() {
    let place = Place::new("once");
    place.personal("dice", dice());
    let mut about = app("desk");
    about["limits"] = json!({"answer": 2500, "pause_first": 100});
    let mut desk = Desk::open(&place, about.clone());
    desk.ready("dice");
    let press = |once: &str, with: Value| json!({"do": "press", "mod": "dice", "with": with, "text": "Hi", "once": once});
    let first = desk.start(press("a", json!({"wait": 300, "say": "Sent"})));
    let second = desk.start(press("a", json!({"wait": 300, "say": "Again"})));
    assert_eq!(desk.answer(first), Ok("Sent".into()));
    assert_eq!(desk.answer(second), Ok("Sent".into()));
    assert_eq!(desk.ok(press("a", json!({"say": "Again"}))), "Sent");
    assert_eq!(desk.why(press("b", json!({"error": "No"}))), "No");
    assert_eq!(desk.why(press("b", json!({"say": "Now"}))), "No");
    let later = json!({"later": "The lamp is not there"});
    assert_eq!(desk.ok(press("c", json!({"say": later}))), later);
    assert_eq!(desk.ok(press("c", json!({"say": "Sent"}))), "Sent");
    assert_eq!(
        desk.ok(press("d", json!({"silent": true}))),
        json!({"unsure": true})
    );
    assert_eq!(
        desk.ok(press("d", json!({"say": "Sent"}))),
        json!({"unsure": true})
    );
    assert_eq!(
        desk.ok(press("e", json!({"exit": true}))),
        json!({"unsure": true})
    );
    assert_eq!(
        desk.ok(press("e", json!({"say": "Sent"}))),
        json!({"unsure": true})
    );
    desk.ok(json!({"do": "turn", "mod": "dice", "on": false}));
    assert_eq!(
        desk.why(press("f", json!({"say": "Sent"}))),
        "Dice is switched off"
    );
    desk.ready("dice");
    assert_eq!(desk.ok(press("f", json!({"say": "Sent"}))), "Sent");
    let presses = |desk: &mut Desk| {
        desk.drain()
            .iter()
            .filter(|event| event["line"]["what"] == "press")
            .count()
    };
    assert_eq!(presses(&mut desk), 7);
    desk.close();
    let mut desk = Desk::open(&place, about);
    desk.state("dice", "ready");
    assert_eq!(desk.ok(press("a", json!({"say": "Again"}))), "Sent");
    assert_eq!(
        desk.ok(press("d", json!({"say": "Again"}))),
        json!({"unsure": true})
    );
    assert_eq!(presses(&mut desk), 0);
}
