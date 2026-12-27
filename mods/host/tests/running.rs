mod common;

use common::{Desk, PATIENCE, Place, app, dice, eventually};
use graphite_mods::{App, Host};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

fn does(argument: &str) -> Value {
    let mut manifest = dice();
    manifest["arguments"] = json!([argument]);
    manifest
}

fn quick() -> Value {
    let mut about = app("desk");
    about["limits"] = json!({"answer": 500, "off": 500, "close": 700, "start": 500, "pause_first": 200, "linger": 300});
    about
}

#[test]
fn a_program_that_crashes_is_started_again_after_longer_and_longer_pauses() {
    let place = Place::new("crash");
    place.personal("dice", does("crash"));
    let mut desk = Desk::open(&place, quick());
    desk.turn_on("dice");
    let mut starts = Vec::new();
    for _ in 0..4 {
        desk.heard("dice", "hello");
        starts.push(Instant::now());
    }
    let pauses = starts
        .windows(2)
        .map(|two| (two[1] - two[0]).as_millis())
        .collect::<Vec<_>>();
    for (pause, least) in pauses.iter().zip([200, 400, 800]) {
        assert!((least..least + 700).contains(pause), "{pauses:?}");
    }
    let one = desk.state("dice", "trouble");
    assert_eq!(one["words"], "Dice stopped. It is started again by itself");
    assert_eq!(
        desk.press("dice", json!({})),
        Err("Dice stopped. It is started again by itself".to_owned())
    );
    desk.ok(json!({"do": "turn", "mod": "dice", "on": false}));
    desk.wait("what is left", |event| {
        event["e"] == "said" && event["bad"] == true
    });
    desk.state("dice", "off");
    desk.drain();
    desk.quiet(1000, |event| event["line"]["t"] == "hello");
}

#[test]
fn a_program_that_never_answers_is_given_up() {
    let place = Place::new("deaf");
    place.personal("dice", dice());
    place.personal("rock", does("deaf"));
    let mut about = quick();
    about["limits"]["start"] = 3000.into();
    let mut desk = Desk::open(&place, about);
    desk.ready("dice");
    desk.turn_on("rock");
    let began = Instant::now();
    assert_eq!(
        desk.press("rock", json!({})),
        Err("Dice did not answer".to_owned())
    );
    assert!(began.elapsed() < Duration::from_secs(3));
    assert_eq!(
        desk.press("dice", json!({"silent": true})),
        Err("Dice did not answer".to_owned())
    );
    assert_eq!(desk.press("dice", json!({"say": 1})), Ok(json!(1)));
    let began = Instant::now();
    desk.ok(json!({"do": "turn", "mod": "rock", "on": false}));
    let said = desk.wait("what is left", |event| event["e"] == "said");
    assert_eq!(said["bad"], true);
    assert!(
        said["text"]
            .as_str()
            .unwrap()
            .contains("may still be there")
    );
    desk.close();
    assert!(began.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_mod_that_does_not_read_gets_the_newest_topic_when_it_reads_again() {
    let place = Place::new("behind");
    let mut manifest = dice();
    manifest["reads"] = json!(["phone"]);
    place.personal("dice", manifest);
    let mut about = app("desk");
    about["topics"] = json!([{"id": "phone"}]);
    about["limits"] = json!({"unread": 4});
    let mut desk = Desk::open(&place, about);
    desk.ready("dice");
    desk.press(
        "dice",
        json!({"out": [{"t": "watch", "topics": {"phone": 1}}]}),
    )
    .unwrap();
    desk.wait("wants", |event| event["e"] == "wants");
    let slow = desk.start(json!({"do": "press", "mod": "dice", "with": {"wait": 1000}}));
    let long = "x".repeat(20_000);
    for number in 1..=200 {
        assert!(desk.send(json!({"do": "topic", "topic": "phone", "value": [number, long]})));
    }
    desk.answer(slow).unwrap();
    let mut heard = 0;
    loop {
        heard += 1;
        if desk.heard("dice", "topic")["value"][0] == 200 {
            break;
        }
    }
    assert!(heard < 50, "{heard} topics were kept for it");
}

#[test]
fn a_mod_that_asks_and_never_reads_the_answers_is_ended() {
    let place = Place::new("begs");
    place.personal("dice", does("begs"));
    let mut desk = Desk::open(&place, app("desk"));
    desk.turn_on("dice");
    desk.wait("the reason", |event| {
        event["text"]
            .as_str()
            .is_some_and(|text| text.contains("without reading the answers"))
    });
    desk.state("dice", "trouble");
}

#[test]
fn a_flood_reaches_the_app_as_the_newest_view_only() {
    let place = Place::new("flood");
    place.personal("dice", dice());
    let mut desk = Desk::open(&place, app("desk"));
    desk.ready("dice");
    desk.drain();
    let began = Instant::now();
    desk.press("dice", json!({"flood": 20_000, "say": 1}))
        .unwrap();
    desk.wait("the newest view", |event| event["view"]["n"] == 20_000);
    let time = began.elapsed().as_secs_f64();
    let views = desk
        .drain()
        .iter()
        .filter(|event| event["e"] == "view")
        .count();
    assert!(
        views as f64 <= time * 30.0 + 2.0,
        "{views} views in {time} s"
    );
}

#[test]
fn a_mod_that_floods_without_end_can_be_switched_off_and_others_go_on() {
    let place = Place::new("endless");
    place.personal("dice", dice());
    place.personal("tap", does("floods"));
    let mut desk = Desk::open(&place, quick());
    desk.ready("dice");
    desk.turn_on("tap");
    desk.wait("a view", |event| {
        event["mod"] == "tap" && event["e"] == "view"
    });
    for number in 0..20 {
        assert_eq!(
            desk.press("dice", json!({"say": number})),
            Ok(json!(number))
        );
    }
    desk.ok(json!({"do": "turn", "mod": "tap", "on": false}));
    desk.wait("what is left", |event| {
        event["e"] == "said" && event["mod"] == "tap"
    });
    desk.state("tap", "off");
}

#[test]
fn a_line_that_is_too_long_or_no_message_goes_to_the_log() {
    let place = Place::new("line");
    place.personal("dice", dice());
    let mut about = app("desk");
    about["limits"] = json!({"line": 20_000, "log": 10});
    let mut desk = Desk::open(&place, about);
    desk.ready("dice");
    assert_eq!(
        desk.press(
            "dice",
            json!({"long": 50_000, "log": "0123456789abc", "say": 1})
        ),
        Ok(json!(1))
    );
    desk.wait("the long line", |event| {
        event["text"] == "dice: said a line that is too long"
    });
    desk.wait("the cut line", |event| event["text"] == "dice: 0123456789");
    assert_eq!(
        desk.press("dice", json!({"long": 5, "say": 2})),
        Ok(json!(2))
    );
    desk.wait("the wrong line", |event| {
        event["text"]
            .as_str()
            .is_some_and(|text| text.contains("not a message"))
    });
    assert_eq!(
        desk.press("dice", json!({"say": "x".repeat(20_000)})),
        Err("That is too long".to_owned())
    );
}

#[test]
fn a_mod_that_runs_only_while_shown_starts_and_ends_by_itself() {
    let place = Place::new("lazy");
    let mut manifest = dice();
    manifest["starts"] = "shown".into();
    place.personal("dice", manifest);
    let mut desk = Desk::open(&place, quick());
    desk.ready("dice");
    desk.quiet(300, |event| event["line"]["t"] == "hello");
    desk.ok(json!({"do": "shown", "widgets": ["dice/last"]}));
    desk.heard("dice", "hello");
    desk.drain();
    desk.ok(json!({"do": "shown"}));
    desk.ok(json!({"do": "shown", "widgets": ["dice/last"]}));
    desk.quiet(500, |event| event["line"]["t"] == "hello");
    desk.ok(json!({"do": "shown"}));
    thread::sleep(Duration::from_millis(700));
    assert_eq!(
        desk.press("dice", json!({"say": "Woke"})),
        Ok(json!("Woke"))
    );
    desk.heard("dice", "hello");
    desk.until("the words of the check", |desk| {
        desk.one("dice")["words"] == "All is well"
    });
}

fn is_alive(id: u64) -> bool {
    let list = if cfg!(windows) {
        std::process::Command::new("tasklist")
            .args(["/fo", "csv", "/nh", "/fi", &format!("PID eq {id}")])
            .output()
    } else {
        std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &id.to_string()])
            .output()
    };
    let text = String::from_utf8_lossy(&list.unwrap().stdout).into_owned();
    if cfg!(windows) {
        text.contains(&format!("\"{id}\""))
    } else {
        !text.trim().is_empty() && !text.starts_with('Z')
    }
}

struct Free(u64);

impl Drop for Free {
    fn drop(&mut self) {
        let mut kill = if cfg!(windows) {
            let mut kill = std::process::Command::new("taskkill");
            kill.args(["/f", "/pid"]);
            kill
        } else {
            std::process::Command::new("kill")
        };
        kill.arg(self.0.to_string()).output().unwrap();
    }
}

fn child(desk: &mut Desk, is_free: bool) -> u64 {
    let id = desk.press("dice", json!({"child": is_free})).unwrap();
    assert!(is_alive(id.as_u64().unwrap()));
    id.as_u64().unwrap()
}

#[test]
fn a_mod_ends_with_what_it_started_but_not_with_what_it_let_go() {
    let place = Place::new("children");
    let mut manifest = dice();
    manifest["once"] = json!(true);
    place.personal("dice", manifest);
    let mut desk = Desk::open(&place, quick());
    desk.ready("dice");
    desk.heard("dice", "hello");
    let own = child(&mut desk, false);
    let free = Free(child(&mut desk, true));
    let began = Instant::now();
    desk.press("dice", json!({"exit": true})).unwrap_err();
    desk.heard("dice", "hello");
    assert!(
        began.elapsed() < Duration::from_secs(3),
        "{:?}",
        began.elapsed()
    );
    eventually("the child ends with the mod", || !is_alive(own));
    let own = child(&mut desk, false);
    desk.ok(json!({"do": "turn", "mod": "dice", "on": false}));
    let mut about = quick();
    about["id"] = json!("phone");
    let mut phone = Desk::open(&place, about);
    let began = Instant::now();
    phone.ready("dice");
    phone.heard("dice", "hello");
    assert!(
        began.elapsed() < Duration::from_secs(3),
        "{:?}",
        began.elapsed()
    );
    eventually("the child ends with the mod", || !is_alive(own));
    let began = Instant::now();
    phone.close();
    assert!(
        began.elapsed() < Duration::from_secs(1),
        "{:?}",
        began.elapsed()
    );
    assert!(is_alive(free.0));
}

#[test]
fn a_mod_that_runs_only_while_shown_runs_while_another_one_watches_it() {
    let place = Place::new("watched");
    let mut lazy = dice();
    lazy["starts"] = "shown".into();
    lazy["offers"] = json!({"topics": [{"id": "sessions", "about": "Your agents"}]});
    place.personal("agents", lazy);
    let mut manifest = dice();
    manifest["reads"] = json!(["agents/sessions", "agents/other"]);
    place.personal("dice", manifest);
    let mut desk = Desk::open(&place, quick());
    desk.ready("agents");
    desk.ready("dice");
    let watch = |topics: Value| json!({"out": [{"t": "watch", "topics": topics}]});
    desk.press("dice", watch(json!({"agents/other": 1})))
        .unwrap();
    desk.quiet(300, |event| {
        event["mod"] == "agents" && event["line"]["t"] == "hello"
    });
    desk.press("dice", watch(json!({"agents/sessions": 1})))
        .unwrap();
    desk.heard("agents", "hello");
    assert_eq!(desk.heard("agents", "shown")["topics"], json!(["sessions"]));
    desk.quiet(600, |event| {
        event["mod"] == "agents" && event["line"]["t"] == "hello"
    });
    desk.press("dice", watch(json!({}))).unwrap();
    thread::sleep(Duration::from_millis(800));
    desk.press("agents", json!({})).unwrap();
    desk.heard("agents", "hello");
}

#[test]
fn closing_ends_programs_that_do_not_want_to_end_and_takes_no_more_requests() {
    let place = Place::new("close");
    place.personal("dice", dice());
    place.personal("mule", does("stubborn"));
    place.personal("tap", does("floods"));
    let (count, is_closed) = (Arc::<AtomicUsize>::default(), Arc::<AtomicBool>::default());
    let (counting, closed) = (count.clone(), is_closed.clone());
    let own = Arc::<OnceLock<Host>>::default();
    let sending = Arc::downgrade(&own);
    let about = serde_json::from_value::<App>(quick()).unwrap();
    let host = Host::open_in(place.root(), about, move |event| {
        assert!(!closed.load(Ordering::SeqCst), "an event came after close");
        counting.fetch_add(1, Ordering::SeqCst);
        let event = serde_json::to_value(event).unwrap();
        for one in event["mods"].as_array().into_iter().flatten() {
            if one["on"] == false && one["fingerprint"] != "" {
                let turn = json!({"do": "turn", "mod": one["id"], "on": true, "agreed": one["fingerprint"]});
                assert!(sending.upgrade().unwrap().get().unwrap().send_json(&turn.to_string()));
            }
        }
        thread::sleep(Duration::from_millis(5));
    })
    .unwrap();
    assert!(own.set(host).is_ok());
    assert!(own.get().unwrap().send_json(r#"{"do":"start"}"#));
    let until = Instant::now() + PATIENCE;
    while count.load(Ordering::SeqCst) < 60 && Instant::now() < until {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(count.load(Ordering::SeqCst) >= 60);
    let mut own = own;
    let host = loop {
        match Arc::try_unwrap(own) {
            Ok(host) => break host.into_inner().unwrap(),
            Err(still) => own = still,
        }
    };
    let began = Instant::now();
    host.close();
    is_closed.store(true, Ordering::SeqCst);
    let time = began.elapsed();
    assert!(
        (Duration::from_millis(600)..Duration::from_secs(3)).contains(&time),
        "{time:?}"
    );
}

#[test]
fn an_app_that_opens_and_closes_at_once_gets_no_event() {
    let place = Place::new("nothing");
    let about = serde_json::from_value::<App>(app("desk")).unwrap();
    let host = Host::open_in(place.root(), about, |event| panic!("{event:?}")).unwrap();
    host.close();
    let wrong = serde_json::from_value::<App>(json!({"id": "My App"})).unwrap();
    assert!(Host::open_in(place.root(), wrong, |_| {}).is_err());
}
