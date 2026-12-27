mod common;

use common::{Desk, Place, Server, app};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

fn lamp(server: &Server) -> Value {
    json!({
        "name": "Desk lamp",
        "address": server.address.replace("127.0.0.1", "localhost"),
        "state": "state", "press": "press", "dark": "Away", "viewing": "viewing",
        "keys": [{"id": "lamp", "title": "Lamp", "on": "Lamp"}, {"id": "away", "title": "Leave"}],
    })
}

fn page(value: Value) -> (u16, Vec<(String, String)>, Vec<u8>) {
    (200, Vec::new(), value.to_string().into())
}

fn quick() -> Value {
    let mut about = app("desk");
    about["limits"] = json!({"state": 400, "state_every": 100, "answer": 1000});
    about
}

#[test]
fn an_app_over_http_lights_its_keys_and_is_asked_only_while_they_are_shown() {
    let place = Place::new("lamp");
    let server = Server::new();
    let lit = Arc::<AtomicBool>::default();
    let (reading, pressing) = (lit.clone(), lit.clone());
    server.put("/state", move |method, heads, _| {
        assert_eq!(method, "GET");
        assert!(heads["host"].as_str().unwrap().starts_with("localhost:"));
        page(json!({"Lamp": reading.load(Ordering::SeqCst), "Away": false}))
    });
    server.put("/press", move |method, _, body| match (method, body) {
        ("POST", "lamp") => {
            pressing.store(true, Ordering::SeqCst);
            page(json!({"Say": "The lamp is on"}))
        }
        _ => page(json!({"Error": "The lamp did not answer"})),
    });
    let told = Arc::<Mutex<Vec<String>>>::default();
    let telling = told.clone();
    server.put("/viewing", move |_, _, body| {
        telling.lock().unwrap().push(body.to_owned());
        (200, Vec::new(), Vec::new())
    });
    place.personal("lamp", lamp(&server));
    let mut desk = Desk::open(&place, quick());
    thread::sleep(Duration::from_millis(200));
    assert_eq!(server.asked.lock().unwrap().len(), 0);
    desk.ready("lamp");
    let first = server.count("/state");
    assert!((1..=2).contains(&first));
    desk.wait("the light", |event| {
        event["e"] == "lights"
            && event["keys"] == json!({"lamp": false})
            && event["state"]["Away"] == false
    });
    assert_eq!(
        desk.ok(json!({"do": "key", "mod": "lamp", "key": "lamp"})),
        "The lamp is on"
    );
    desk.wait("the light", |event| event["keys"] == json!({"lamp": true}));
    assert_eq!(
        desk.why(json!({"do": "key", "mod": "lamp", "key": "away"})),
        "The lamp did not answer"
    );
    thread::sleep(Duration::from_millis(300));
    let still = server.count("/state");
    thread::sleep(Duration::from_millis(400));
    assert_eq!(server.count("/state"), still);
    desk.ok(json!({"do": "shown", "keys": ["lamp/lamp"]}));
    thread::sleep(Duration::from_millis(600));
    assert!((still + 3..=still + 8).contains(&server.count("/state")));
    desk.ok(json!({"do": "tell", "mod": "lamp", "path": "viewing", "text": "30"}));
    assert_eq!(*told.lock().unwrap(), ["30"]);
    assert!(
        desk.why(json!({"do": "tell", "mod": "lamp", "path": "other", "text": ""}))
            .contains("does not name")
    );
    assert_eq!(
        desk.press("lamp", json!({})),
        Err("Desk lamp cannot do press".to_owned())
    );
    desk.ok(json!({"do": "turn", "mod": "lamp", "on": false}));
    thread::sleep(Duration::from_millis(200));
    let still = server.count("/state");
    thread::sleep(Duration::from_millis(300));
    assert_eq!(server.count("/state"), still);
}

#[test]
fn an_app_over_http_that_is_old_or_away_is_said_to_be_so() {
    let place = Place::new("away");
    let server = Server::new();
    place.personal("lamp", lamp(&server));
    place.personal(
        "gone",
        json!({"name": "Fan", "address": "http://127.0.0.1:9", "state": "state"}),
    );
    let mut desk = Desk::open(&place, quick());
    desk.turn_on("lamp");
    assert!(
        desk.state("lamp", "trouble")["words"]
            .as_str()
            .unwrap()
            .starts_with("Update Desk lamp")
    );
    server.put("/state", |_, _, _| page(json!({})));
    assert_eq!(desk.ok(json!({"do": "check", "mod": "lamp"})), "Ready");
    desk.state("lamp", "ready");
    server.put("/state", |_, _, _| {
        thread::sleep(Duration::from_millis(200));
        page(json!({}))
    });
    let late = desk.start(json!({"do": "check", "mod": "lamp"}));
    desk.ok(json!({"do": "turn", "mod": "lamp", "on": false}));
    assert_eq!(
        desk.answer(late),
        Err("Desk lamp is switched off".to_owned())
    );
    desk.turn_on("gone");
    assert_eq!(desk.state("gone", "absent")["words"], "Fan is not running");
    assert_eq!(
        desk.why(json!({"do": "check", "mod": "gone"})),
        "Fan is not running"
    );
}

#[test]
fn every_mod_written_for_the_first_format_is_valid_and_means_the_same() {
    let read = |name: &str, text: &str| {
        graphite_mods::Manifest::parse(text).unwrap_or_else(|why| panic!("{name}: {why}"))
    };
    for (name, text) in [
        ("beacon", include_str!("slate/beacon.json")),
        ("coding-agents", include_str!("slate/coding-agents.json")),
        ("lattice", include_str!("slate/lattice.json")),
        ("assistant", include_str!("slate/assistant.json")),
        ("strata", include_str!("slate/strata.json")),
    ] {
        let one = read(name, text);
        let raw = serde_json::from_str::<Value>(text).unwrap();
        assert_eq!(one.name, raw["name"], "{name}");
        assert_eq!(one.run, raw["run"], "{name}");
        assert_eq!(
            one.settings.len(),
            raw["settings"].as_array().map_or(0, Vec::len),
            "{name}"
        );
        assert_eq!(
            one.widgets.len(),
            raw["widgets"].as_array().map_or(0, Vec::len),
            "{name}"
        );
        assert!(one.is_program() && !one.only_shown && !one.once, "{name}");
        for field in ["boards", "calendar", "voice", "dark", "spotify"] {
            assert_eq!(one.more.get(field), raw.get(field), "{name} {field}");
        }
    }
}
