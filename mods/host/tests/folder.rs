mod common;

use common::{Desk, Place, Shop, app, dice, eventually, make, versions};
use graphite_mods::any_on;
use serde_json::{Value, json};
use std::fs;
use std::thread;
use std::time::Duration;

fn with(field: &str, value: Value) -> Value {
    let mut manifest = dice();
    manifest[field] = value;
    manifest
}

fn quick(id: &str) -> Value {
    let mut about = app(id);
    about["limits"] = json!({"off": 1000, "close": 1000, "pause_first": 200});
    about
}

#[test]
fn a_mod_is_a_folder_with_a_plain_name_and_a_right_file() {
    let place = Place::new("names");
    place.personal("dice", dice());
    place.personal("My Dice", dice());
    make(&place.root().join("broken"), dice());
    fs::write(
        place.root().join("broken/mod.json"),
        r#"{"name": "Broken"}"#,
    )
    .unwrap();
    make(
        &place.0.join("older/lamp"),
        json!({"name": "Lamp", "address": "http://localhost:1"}),
    );
    make(
        &place.0.join("older/dice"),
        with("name", json!("Older dice")),
    );
    fs::create_dir_all(place.root().join("empty")).unwrap();
    let mut about = app("desk");
    about["older_folder"] = json!(place.0.join("older"));
    let mut desk = Desk::open(&place, about);
    let ids = desk.mods["mods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| &one["id"])
        .collect::<Vec<_>>();
    assert_eq!(ids, ["broken", "dice", "lamp"]);
    assert_eq!(desk.one("dice")["name"], "Dice");
    assert_eq!(
        (&desk.one("lamp")["kind"], &desk.one("lamp")["source"]),
        (&json!("personal"), &json!("personal"))
    );
    let broken = desk.one("broken");
    assert_eq!(
        (&broken["state"], &broken["words"]),
        (&json!("trouble"), &json!("mod.json: about: is missing"))
    );
    assert_eq!(
        desk.why(json!({"do": "turn", "mod": "broken", "on": true, "agreed": ""})),
        "mod.json: about: is missing"
    );
    desk.wait("the wrong name", |event| {
        event["text"]
            .as_str()
            .is_some_and(|text| text.contains("My Dice"))
    });
}

#[test]
fn a_mod_put_in_changed_and_taken_out_while_the_app_runs_is_noticed() {
    let place = Place::new("changes");
    let mut desk = Desk::open(&place, quick("desk"));
    place.personal("dice", dice());
    desk.state("dice", "off");
    let one = desk.ready("dice");
    assert_eq!(
        desk.why(json!({"do": "turn", "mod": "dice", "on": true, "agreed": "other"})),
        "Dice changed. Review its permissions again"
    );
    desk.heard("dice", "hello");
    desk.until("the words of the check", |desk| {
        desk.one("dice")["words"] == "All is well"
    });
    fs::create_dir_all(place.root().join("dice/.git")).unwrap();
    fs::write(place.root().join("dice/.git/index"), "1").unwrap();
    desk.drain();
    desk.quiet(500, |event| {
        event["line"]["t"] == "hello" || event["line"]["what"] == "off" || event["e"] == "mods"
    });
    assert_eq!(desk.press("dice", json!({"say": 1})), Ok(json!(1)));
    fs::write(place.root().join("dice/more.txt"), "1").unwrap();
    desk.until("a new fingerprint", |desk| {
        desk.one("dice")["fingerprint"] != one["fingerprint"]
    });
    let changed = desk.state("dice", "off");
    assert_eq!(
        (&changed["on"], &changed["agreed"]),
        (&json!(false), &json!(false))
    );
    assert_eq!(
        changed["words"],
        "Dice changed. Review its permissions and enable it again"
    );
    assert_eq!(
        desk.press("dice", json!({})),
        Err("Dice is disabled".to_owned())
    );
    desk.drain();
    desk.ready("dice");
    desk.heard("dice", "hello");
    desk.ok(json!({"do": "turn", "mod": "dice", "on": false}));
    desk.state("dice", "off");
    eventually("the folder is free", || {
        fs::remove_dir_all(place.root().join("dice")).is_ok()
    });
    desk.until("no mod", |desk| desk.one("dice").is_null());
}

#[test]
fn an_app_remembers_what_is_on_and_each_app_asks_for_itself() {
    let place = Place::new("apart");
    place.personal("dice", dice());
    let mut desk = Desk::open(&place, quick("desk"));
    let mut phone = Desk::open(&place, quick("phone"));
    let print = desk.ready("dice")["fingerprint"].clone();
    assert_eq!(phone.one("dice")["on"], false);
    phone.quiet(300, |event| event["line"]["t"] == "hello");
    assert_eq!(
        place.read(".apps/desk.json"),
        json!({"name": "Desk", "mods": {"personal/dice": {"on": true, "agreed": print}}})
    );
    desk.close();
    let mut desk = Desk::open(&place, quick("desk"));
    desk.state("dice", "ready");
    assert_eq!(desk.press("dice", json!({"say": 1})), Ok(json!(1)));
    phone.ready("dice");
    assert_eq!(phone.press("dice", json!({"say": 2})), Ok(json!(2)));
}

#[test]
fn settings_reach_a_running_mod_from_every_app_and_none_is_lost() {
    let place = Place::new("settings");
    let keys = (0..40)
        .map(|number| format!("s{number}"))
        .collect::<Vec<_>>();
    let settings = keys
        .iter()
        .map(|key| json!({"key": key, "title": key}))
        .collect::<Vec<_>>();
    place.personal("dice", with("settings", settings.into()));
    let mut desk = Desk::open(&place, quick("desk"));
    let mut phone = Desk::open(&place, quick("phone"));
    desk.ready("dice");
    let set = |desk: &mut Desk, keys: &[String]| {
        for key in keys {
            desk.ok(json!({"do": "settings", "mod": "dice", "values": {key: key}}));
        }
    };
    thread::scope(|scope| {
        scope.spawn(|| set(&mut desk, &keys[..20]));
        scope.spawn(|| set(&mut phone, &keys[20..]));
    });
    let all = keys
        .iter()
        .map(|key| (key.clone(), json!(key)))
        .collect::<serde_json::Map<_, _>>();
    assert_eq!(
        place.read(".settings/personal/dice.json"),
        Value::Object(all.clone())
    );
    desk.wait("all settings", |event| {
        event["line"]["t"] == "settings" && event["line"]["settings"] == Value::Object(all.clone())
    });
    for one in [&mut desk, &mut phone] {
        one.until("the values", |desk| {
            desk.one("dice")["settings"]
                .as_array()
                .unwrap()
                .iter()
                .all(|one| one["value"] == one["key"])
        });
    }
    assert_eq!(
        desk.why(json!({"do": "settings", "mod": "dice", "values": {"other": "x"}})),
        "Dice has no setting other"
    );
    assert!(
        desk.why(json!({"do": "settings", "mod": "dice", "values": {"s1": true}}))
            .contains("Invalid value for")
    );
}

#[test]
fn a_needed_setting_comes_first_and_a_secret_stays_out_of_the_files() {
    let place = Place::new("secret");
    let settings = json!([
        {"key": "token", "title": "Token", "ask": "secret", "needed": true},
        {"key": "rooms", "title": "Rooms", "ask": "lines", "needed": true},
    ]);
    place.personal("dice", with("settings", settings));
    let mut desk = Desk::open(&place, quick("desk"));
    desk.turn_on("dice");
    assert_eq!(
        desk.state("dice", "setup")["words"],
        "Fill in: Token, Rooms"
    );
    let secret = "a made-up secret";
    desk.ok(
        json!({"do": "settings", "mod": "dice", "values": {"token": secret, "rooms": "hall\nden"}}),
    );
    let one = desk.state("dice", "ready");
    assert_eq!(one["settings"][0]["set"], true);
    assert_eq!(one["settings"][1]["value"], "hall\nden");
    assert!(!desk.mods.to_string().contains(secret));
    assert!(
        !place
            .read(".settings/personal/dice.json")
            .to_string()
            .contains(secret)
    );
    assert_eq!(
        desk.heard("dice", "hello")["settings"],
        json!({"token": secret, "rooms": "hall\nden"})
    );
    desk.ok(json!({"do": "settings", "mod": "dice", "values": {"token": "another"}}));
    let changed = desk.heard("dice", "settings");
    assert_eq!(changed["settings"]["token"], "another");
    let gone = desk.ok(json!({"do": "remove", "mod": "dice", "data": true}));
    assert_eq!(
        gone,
        json!({"gone": false, "folder": place.root().join("dice")})
    );
    assert!(!place.has(".settings/personal/dice.json") && !place.has(".data/personal/dice"));
    desk.turn_on("dice");
    desk.state("dice", "setup");
    assert_eq!(desk.one("dice")["settings"][0]["set"], false);
}

#[test]
fn a_forgotten_secret_is_gone_everywhere_and_a_lost_one_is_asked_for_again() {
    let place = Place::new("forgotten");
    let settings = json!([
        {"key": "token", "title": "Token", "ask": "secret"},
        {"key": "rooms", "title": "Rooms"},
    ]);
    place.personal("dice", with("settings", settings));
    let mut desk = Desk::open(&place, quick("desk"));
    desk.ready("dice");
    let fill = |token: Value| json!({"do": "settings", "mod": "dice", "values": {"token": token}});
    desk.ok(fill(json!("made-up")));
    assert_eq!(
        desk.heard("dice", "settings")["settings"]["token"],
        "made-up"
    );
    for number in 0..20 {
        desk.start(fill(json!(format!("made-up {number}"))));
    }
    desk.wait("the last one", |event| {
        event["line"]["t"] == "settings" && event["line"]["settings"]["token"] == "made-up 19"
    });
    desk.drain();
    desk.quiet(200, |event| event["line"]["t"] == "settings");
    let file = place.root().join(".settings/personal/dice.json");
    let kept = fs::read(&file).unwrap();
    desk.ok(fill(Value::Null));
    assert_eq!(desk.heard("dice", "settings")["settings"]["token"], "");
    desk.ok(json!({"do": "turn", "mod": "dice", "on": false}));
    fs::write(&file, kept).unwrap();
    desk.until("the old mark", |desk| {
        desk.one("dice")["settings"][0]["set"] == true
    });
    desk.turn_on("dice");
    let words = desk.state("dice", "trouble")["words"].clone();
    assert!(
        words
            .as_str()
            .unwrap()
            .contains("token is no longer saved on this PC"),
        "{words}"
    );
    desk.ok(fill(json!("another")));
    desk.state("dice", "ready");
    desk.ok(json!({"do": "remove", "mod": "dice", "data": true}));
}

#[test]
fn a_mod_that_may_run_once_waits_for_the_other_app() {
    let place = Place::new("single");
    place.personal("dice", with("once", json!(true)));
    let mut desk = Desk::open(&place, quick("desk"));
    let mut phone = Desk::open(&place, quick("phone"));
    desk.ready("dice");
    phone.turn_on("dice");
    assert_eq!(
        phone.state("dice", "trouble")["words"],
        "Already enabled in Desk. Disable it there first"
    );
    assert_eq!(
        phone.press("dice", json!({})),
        Err("Already enabled in Desk. Disable it there first".to_owned())
    );
    desk.ok(json!({"do": "turn", "mod": "dice", "on": false}));
    phone.state("dice", "ready");
    assert_eq!(phone.press("dice", json!({"say": 1})), Ok(json!(1)));
}

#[test]
fn an_app_can_see_whether_a_mod_is_on_before_it_opens_the_host() {
    let place = Place::new("any-on");
    let root = place.root();
    assert!(!any_on(&root, "desk"));
    assert!(!root.join(".apps").exists());
    place.personal("dice", dice());
    let mut desk = Desk::open(&place, quick("desk"));
    assert!(!any_on(&root, "desk"));
    desk.turn_on("dice");
    assert_eq!(
        (any_on(&root, "desk"), any_on(&root, "phone")),
        (true, false)
    );
    desk.ok(json!({"do": "turn", "mod": "dice", "on": false}));
    assert!(!any_on(&root, "desk"));
}

#[test]
fn a_mod_that_cannot_run_here_says_why_and_is_not_started() {
    let place = Place::new("reasons");
    place.personal("lost", with("with", json!("no-such-program")));
    let mut needy = with("does", json!(["session.start"]));
    needy["needs"] = json!(["session.start"]);
    place.personal("needy", needy);
    make(&place.root().join("else"), dice());
    let file = place.root().join("else/mod.json");
    let text = fs::read_to_string(&file).unwrap();
    let other = if cfg!(windows) { "windows" } else { "linux" };
    fs::write(
        &file,
        text.replace(&format!("\"{other}\""), "\"windows\"")
            .replace(
                "\"windows\"",
                if cfg!(windows) {
                    "\"linux\""
                } else {
                    "\"windows\""
                },
            ),
    )
    .unwrap();
    let mut desk = Desk::open(&place, quick("desk"));
    desk.turn_on("lost");
    assert_eq!(
        desk.state("lost", "absent")["words"],
        "Needs no-such-program"
    );
    assert_eq!(desk.one("needy")["words"], "Not compatible with Desk");
    desk.turn_on("needy");
    desk.state("needy", "unfit");
    assert!(
        desk.one("else")["words"]
            .as_str()
            .unwrap()
            .starts_with("Works only on")
    );
    let mut about = quick("phone");
    about["acts"] = json!([{"id": "session"}]);
    let mut phone = Desk::open(&place, about);
    phone.ready("needy");
}

#[test]
fn an_error_while_switching_off_keeps_the_mod_until_it_is_removed_twice() {
    let place = Place::new("held");
    let shop = Shop::new();
    shop.add("dice", "1.0.0", with("arguments", json!(["holds"])));
    let mut about = shop.app("desk");
    about["limits"] = json!({"off": 1000});
    let mut desk = Desk::open(&place, about);
    desk.ok(json!({"do": "look", "fresh": true}));
    desk.ok(json!({"do": "get", "mod": "dice", "source": "shop"}));
    desk.ready("dice");
    desk.press("dice", json!({"say": 1})).unwrap();
    assert_eq!(
        desk.why(json!({"do": "remove", "mod": "dice"})),
        "The lamp is still red. Remove it again to force removal"
    );
    assert_eq!(desk.state("dice", "ready")["on"], true);
    assert_eq!(desk.press("dice", json!({"say": 2})), Ok(json!(2)));
    assert_eq!(
        desk.ok(json!({"do": "remove", "mod": "dice"})),
        json!({"gone": true, "on_in": []})
    );
    assert!(desk.one("dice").is_null() && !place.has(".got/dice"));
    assert!(place.has(".data/shop/dice"));
}

#[test]
fn a_got_mod_goes_as_soon_as_nothing_holds_it() {
    let place = Place::new("held");
    let shop = Shop::new();
    shop.add("dice", "1.0.0", dice());
    let mut desk = Desk::open(&place, shop.app("desk"));
    desk.ok(json!({"do": "look", "fresh": true}));
    desk.ok(json!({"do": "get", "mod": "dice", "source": "shop"}));
    let lock = fs::File::options()
        .write(true)
        .open(place.root().join(".got/dice/1.0.0.lock"))
        .unwrap();
    lock.lock_shared().unwrap();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        drop(lock);
    });
    desk.ok(json!({"do": "remove", "mod": "dice"}));
    assert!(!place.has(".got/dice"));
}

#[test]
fn a_got_mod_goes_when_the_last_app_lets_it_go() {
    let place = Place::new("last");
    let shop = Shop::new();
    shop.add("dice", "1.0.0", dice());
    let mut desk = Desk::open(&place, shop.app("desk"));
    let mut phone = Desk::open(&place, shop.app("phone"));
    desk.ok(json!({"do": "look", "fresh": true}));
    desk.ok(json!({"do": "get", "mod": "dice", "source": "shop"}));
    assert_eq!(desk.one("dice")["on"], false);
    desk.ready("dice");
    phone.ready("dice");
    assert_eq!(
        desk.ok(json!({"do": "remove", "mod": "dice", "data": true})),
        json!({"gone": false, "on_in": ["Phone"]})
    );
    assert!(place.has(".data/shop/dice"));
    assert_eq!(phone.press("dice", json!({"say": 1})), Ok(json!(1)));
    phone.ok(json!({"do": "leave"}));
    assert!(!place.has(".got/dice"));
    assert!(!place.has(".apps/phone.json"));
    phone.wait("off", |event| event["line"]["what"] == "off");
    desk.until("no mod", |desk| desk.one("dice").is_null());
}

#[test]
fn an_app_is_taken_out_from_outside_and_each_mod_is_told() {
    let place = Place::new("leave");
    place.personal("dice", with("arguments", json!(["holds"])));
    let mut lazy = with("starts", json!("shown"));
    lazy["does"] = json!(["session.start"]);
    lazy["needs"] = json!(["session.start"]);
    place.personal("lamp", lazy);
    let mut about = quick("desk");
    about["acts"] = json!([{"id": "session"}]);
    let mut desk = Desk::open(&place, about);
    desk.ready("dice");
    desk.ready("lamp");
    desk.close();
    let problems = graphite_mods::leave(Some(place.root()), "desk").unwrap();
    assert_eq!(problems, ["The lamp is still red"]);
    assert!(!place.has(".apps/desk.json"));
    assert_eq!(
        graphite_mods::leave(Some(place.root()), "desk"),
        Ok(Vec::new())
    );
}

#[test]
fn an_update_lies_beside_the_version_that_runs_elsewhere() {
    let place = Place::new("update");
    let shop = Shop::new();
    shop.add("dice", "1.0.0", dice());
    let mut desk = Desk::open(&place, shop.app("desk"));
    desk.ok(json!({"do": "look", "fresh": true}));
    desk.ok(json!({"do": "get", "mod": "dice", "source": "shop"}));
    desk.ready("dice");
    let mut phone = Desk::open(&place, shop.app("phone"));
    phone.ready("dice");
    desk.drain();
    shop.add("dice", "1.1.0", dice());
    desk.ok(json!({"do": "look", "fresh": true}));
    assert_eq!(desk.one("dice")["newer"], "1.1.0");
    assert_eq!(desk.offer("dice")["here"], "1.0.0");
    let slow =
        phone.start(json!({"do": "press", "mod": "dice", "with": {"wait": 1500, "say": "Old"}}));
    thread::sleep(Duration::from_millis(200));
    desk.ok(json!({"do": "update", "mod": "dice"}));
    assert_eq!(
        (&desk.one("dice")["version"], &desk.one("dice")["on"]),
        (&json!("1.1.0"), &json!(true))
    );
    assert_eq!(versions(&place, "dice"), ["1.0.0", "1.1.0"]);
    assert_eq!(phone.answer(slow), Ok("Old".into()));
    for one in [&mut desk, &mut phone] {
        one.until("the new version", |desk| {
            desk.one("dice")["version"] == "1.1.0" && desk.one("dice")["state"] == "ready"
        });
        assert_eq!(one.press("dice", json!({"say": "New"})), Ok("New".into()));
        assert!(
            one.drain()
                .iter()
                .all(|event| event["line"]["what"] != "off")
        );
    }
    eventually("the old version goes", || {
        versions(&place, "dice") == ["1.1.0"]
    });
    let mut more = dice();
    more["does"] = json!(["open"]);
    shop.add("dice", "2.0.0", more);
    desk.ok(json!({"do": "look", "fresh": true}));
    desk.ok(json!({"do": "update", "mod": "dice"}));
    for one in [&mut desk, &mut phone] {
        one.until("a new question", |desk| {
            desk.one("dice")["version"] == "2.0.0" && desk.one("dice")["state"] == "off"
        });
        assert_eq!(one.one("dice")["agreed"], false);
        assert_eq!(one.one("dice")["asks"]["does"], json!(["open"]));
    }
}

#[test]
fn versions_left_by_a_crash_are_gone_after_the_next_start() {
    let place = Place::new("left");
    let shop = Shop::new();
    shop.add("dice", "1.0.0", dice());
    let mut desk = Desk::open(&place, shop.app("desk"));
    desk.ok(json!({"do": "look", "fresh": true}));
    desk.ok(json!({"do": "get", "mod": "dice", "source": "shop"}));
    desk.close();
    fs::create_dir_all(place.root().join(".got/dice/0.9.0/deep")).unwrap();
    fs::create_dir_all(place.root().join(".parts/1-1/new")).unwrap();
    let _desk = Desk::open(&place, shop.app("desk"));
    eventually("old folders go", || {
        versions(&place, "dice") == ["1.0.0"] && !place.has(".parts/1-1")
    });
}
