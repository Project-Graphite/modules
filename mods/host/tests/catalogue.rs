mod common;

use common::{Desk, Place, Shop, app, dice, eventually, make, versions};
use serde_json::{Value, json};
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

fn look(desk: &mut Desk) {
    desk.ok(json!({"do": "look", "fresh": true}));
}

fn get(desk: &mut Desk) -> Result<Value, String> {
    desk.ask(json!({"do": "get", "mod": "dice", "source": "shop"}))
}

#[test]
fn the_catalogue_is_shown_from_the_copy_and_refreshed_behind() {
    let place = Place::new("shelf");
    let shop = Shop::new();
    let mut manifest = dice();
    manifest["does"] = json!(["session"]);
    manifest["needs"] = json!(["session"]);
    shop.add("lamp", "1.0.0", manifest);
    shop.add("dice", "1.0.0", dice());
    let mut desk = Desk::open(&place, shop.app("desk"));
    assert_eq!(desk.mods["offers"], json!([]));
    assert_eq!(shop.server.count("/catalogue.json"), 0);
    desk.ok(json!({"do": "look"}));
    desk.until("the offers", |desk| !desk.offer("dice").is_null());
    let offer = desk.offer("dice");
    assert_eq!(
        (&offer["source"], &offer["here"]),
        (&json!("shop"), &Value::Null)
    );
    assert_eq!(
        (&offer["fits"], &offer["asks"]["runs"]),
        (&json!(true), &json!(true))
    );
    let lamp = desk.offer("lamp");
    assert_eq!(
        (&lamp["fits"], &lamp["why"]),
        (&json!(false), &json!("Not compatible with Desk"))
    );
    desk.close();
    shop.server
        .put("/catalogue.json", |_, _, _| (500, Vec::new(), Vec::new()));
    let mut desk = Desk::open(&place, shop.app("desk"));
    assert_eq!(desk.offer("dice")["version"], "1.0.0");
    assert_eq!(
        desk.why(json!({"do": "look", "fresh": true})),
        "The site returned HTTP 500"
    );
    assert_eq!(desk.offer("dice")["version"], "1.0.0");
}

#[test]
fn an_entry_that_is_not_right_is_left_out_and_a_newer_format_says_so() {
    let place = Place::new("entries");
    let shop = Shop::new();
    shop.add("dice", "1.0.0", dice());
    let good = shop.entries.lock().unwrap()[0].clone();
    for (field, value) in [
        ("id", json!("Bad Id")),
        ("sha256", json!("12")),
        ("size", json!("5")),
    ] {
        let mut bad = good.clone();
        bad["id"] = json!("other");
        bad[field] = value;
        shop.entries.lock().unwrap().push(bad);
    }
    let mut desk = Desk::open(&place, shop.app("desk"));
    look(&mut desk);
    assert_eq!(desk.mods["offers"].as_array().unwrap().len(), 1);
    shop.server.put("/catalogue.json", |_, _, _| {
        (200, Vec::new(), r#"{"format": 2, "mods": []}"#.into())
    });
    assert_eq!(
        desk.why(json!({"do": "look", "fresh": true})),
        "The catalogue needs a newer app. Update this app"
    );
}

#[test]
fn a_file_that_is_not_the_published_one_is_never_opened() {
    let place = Place::new("wrong");
    let shop = Shop::new();
    let (entry, zip) = shop.pack("dice", "1.0.0", dice());
    let mut desk = Desk::open(&place, shop.app("desk"));
    let refused = |desk: &mut Desk, entry: Value, zip: Vec<u8>, why: &str| {
        shop.put(entry, zip);
        look(desk);
        let said = get(desk).unwrap_err();
        assert!(said.contains(why), "{said} is not about {why}");
        assert!(desk.one("dice").is_null() && versions(&place, "dice").is_empty());
    };
    let with = |field: &str, value: Value| {
        let mut entry = entry.clone();
        entry[field] = value;
        entry
    };
    refused(
        &mut desk,
        with("sha256", "0".repeat(64).into()),
        zip.clone(),
        "match the published file",
    );
    let mut other = zip.clone();
    let middle = other.len() / 2;
    other[middle] ^= 1;
    refused(&mut desk, entry.clone(), other, "match the published file");
    refused(
        &mut desk,
        with("size", json!(zip.len() - 1)),
        zip.clone(),
        "match the published file",
    );
    refused(
        &mut desk,
        with("version", json!("1.0.1")),
        zip.clone(),
        "Found version 1.0.0, expected 1.0.1",
    );
    let mut less = entry.clone();
    less["asks"]["runs"] = json!(false);
    refused(
        &mut desk,
        less,
        zip.clone(),
        "asks for more than the catalogue lists (to run a program)",
    );
    eventually("nothing is left", || {
        !place
            .root()
            .join(".parts")
            .read_dir()
            .is_ok_and(|mut all| all.next().is_some())
    });
    shop.put(entry, zip);
    look(&mut desk);
    assert_eq!(get(&mut desk), Ok(Value::Null));
    assert_eq!(
        (&desk.one("dice")["kind"], &desk.one("dice")["on"]),
        (&json!("got"), &json!(false))
    );
}

#[test]
fn a_mod_cannot_ask_for_more_than_the_catalogue_says() {
    let place = Place::new("more");
    let shop = Shop::new();
    let mut manifest = dice();
    manifest["reads"] = json!(["phone"]);
    manifest["does"] = json!(["session.say", "open"]);
    manifest["settings"] = json!([{"key": "token", "title": "Token", "ask": "secret"}]);
    let (entry, zip) = shop.pack("dice", "1.0.0", manifest);
    let mut desk = Desk::open(&place, shop.app("desk"));
    for (field, allowed, extra) in [
        ("reads", json!([]), "phone"),
        ("does", json!(["open"]), "session.say"),
        ("secrets", json!([]), "token"),
    ] {
        let mut less = entry.clone();
        less["asks"][field] = allowed;
        shop.put(less, zip.clone());
        look(&mut desk);
        let why = get(&mut desk).unwrap_err();
        assert!(why.contains(&format!("({extra})")), "{why}");
    }
    let mut family = entry;
    family["asks"]["does"] = json!(["session", "open"]);
    shop.put(family, zip);
    look(&mut desk);
    assert_eq!(get(&mut desk), Ok(Value::Null));
}

#[test]
fn a_zip_that_reaches_outside_its_folder_is_refused_whole() {
    let place = Place::new("outside");
    let shop = Shop::new();
    let folder = shop.place.0.join("1.0.0/dice/aa");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("evil.txt"), "evil").unwrap();
    let (mut entry, mut zip) = shop.pack("dice", "1.0.0", dice());
    let name = b"aa/evil.txt";
    let places = zip
        .windows(name.len())
        .enumerate()
        .filter(|(_, part)| part == name)
        .map(|(at, _)| at)
        .collect::<Vec<_>>();
    assert_eq!(places.len(), 2);
    for at in places {
        zip[at..at + 2].copy_from_slice(b"..");
    }
    let file = shop.place.0.join("evil.zip");
    fs::write(&file, &zip).unwrap();
    entry["sha256"] = sha256(&shop, &zip).into();
    shop.put(entry, zip);
    let mut desk = Desk::open(&place, shop.app("desk"));
    look(&mut desk);
    let why = get(&mut desk).unwrap_err();
    assert!(why.contains("../evil.txt"), "{why}");
    assert!(desk.one("dice").is_null() && !place.has(".parts/evil.txt") && !place.has("evil.txt"));
}

fn sha256(shop: &Shop, bytes: &[u8]) -> String {
    let place = shop.place.0.join("sum/sum");
    make(&place, dice());
    fs::write(shop.place.0.join("sum.bin"), bytes).unwrap();
    let output = if cfg!(windows) {
        std::process::Command::new("certutil")
            .args([
                "-hashfile",
                shop.place.0.join("sum.bin").to_str().unwrap(),
                "SHA256",
            ])
            .output()
    } else {
        std::process::Command::new("sha256sum")
            .arg(shop.place.0.join("sum.bin"))
            .output()
    };
    String::from_utf8_lossy(&output.unwrap().stdout)
        .split_whitespace()
        .find(|word| word.len() == 64 && word.bytes().all(|one| one.is_ascii_hexdigit()))
        .unwrap()
        .to_owned()
}

#[test]
fn a_download_goes_on_where_it_broke_off_and_can_be_cancelled() {
    let place = Place::new("broken-off");
    let shop = Shop::new();
    let (entry, zip) = shop.pack("dice", "1.0.0", dice());
    shop.put(entry.clone(), zip.clone());
    let path = "/dice-1.0.0.zip";
    let tries = Arc::<AtomicUsize>::default();
    let (trying, whole) = (tries.clone(), zip.clone());
    shop.server.put(path, move |_, heads, _| {
        let number = trying.fetch_add(1, Ordering::SeqCst);
        let from = heads.get("range").map_or(0, |range| {
            range
                .as_str()
                .unwrap()
                .trim_start_matches("bytes=")
                .trim_end_matches('-')
                .parse::<usize>()
                .unwrap()
        });
        assert_eq!(from > 0, number > 0);
        let to = (from + whole.len() / 3 + 1).min(whole.len());
        let length = (
            "Content-Length".to_owned(),
            (whole.len() - from).to_string(),
        );
        (
            if from > 0 { 206 } else { 200 },
            vec![length],
            whole[from..to].to_vec(),
        )
    });
    let mut about = shop.app("desk");
    about["limits"] = json!({"idle": 300, "pause_first": 50, "progress": 0});
    let mut desk = Desk::open(&place, about.clone());
    look(&mut desk);
    let asked = desk.start(json!({"do": "get", "mod": "dice", "source": "shop"}));
    desk.until("how far it is", |desk| {
        desk.offer("dice")["getting"]
            .as_f64()
            .is_some_and(|part| part > 0.0)
    });
    assert_eq!(desk.answer(asked), Ok(Value::Null));
    assert_eq!(tries.load(Ordering::SeqCst), 3);
    desk.ok(json!({"do": "remove", "mod": "dice"}));
    shop.server.put(path, move |_, _, _| {
        (
            200,
            vec![("Content-Length".to_owned(), zip.len().to_string())],
            zip[..10].to_vec(),
        )
    });
    let asked = desk.start(json!({"do": "get", "mod": "dice", "source": "shop"}));
    desk.until("the start", |desk| desk.offer("dice")["getting"].is_f64());
    assert!(
        get(&mut desk)
            .unwrap_err()
            .contains("is already downloading")
    );
    desk.ok(json!({"do": "cancel", "mod": "dice"}));
    assert_eq!(desk.answer(asked), Err("Dice was cancelled".to_owned()));
    assert_eq!(desk.offer("dice")["getting"], Value::Null);
}

#[test]
fn a_mod_that_came_or_was_cancelled_meanwhile_is_not_replaced() {
    let place = Place::new("meanwhile");
    let (shop, other) = (Shop::new(), Shop::new());
    shop.add("dice", "1.0.0", dice());
    let (entry, zip) = other.pack("dice", "1.0.0", dice());
    other.put(entry, zip.clone());
    let (letting, let_go) = std::sync::mpsc::channel::<()>();
    other.server.put("/dice-1.0.0.zip", move |_, _, _| {
        let_go.recv().unwrap();
        (200, Vec::new(), zip.clone())
    });
    let mut about = shop.app("desk");
    about["catalogues"] = json!([shop.catalogue("shop")[0], other.catalogue("other")[0]]);
    let mut desk = Desk::open(&place, about);
    look(&mut desk);
    let mut phone = Desk::open(&place, shop.app("phone"));
    look(&mut phone);
    let late = desk.start(json!({"do": "get", "mod": "dice", "source": "other"}));
    get(&mut phone).unwrap();
    letting.send(()).unwrap();
    let why = desk.answer(late).unwrap_err();
    assert!(why.contains("from shop"), "{why}");
    assert_eq!(place.read(".got/dice/got.json")["source"], "shop");
    phone.ok(json!({"do": "remove", "mod": "dice"}));
    phone.until("it is gone", |phone| phone.one("dice").is_null());
    let lock = fs::File::create(place.root().join(".lock")).unwrap();
    let held = |phone: &mut Desk| {
        lock.lock().unwrap();
        let before = shop.server.count("/dice-1.0.0.zip");
        let asked = phone.start(json!({"do": "get", "mod": "dice", "source": "shop"}));
        eventually("the download", || {
            shop.server.count("/dice-1.0.0.zip") > before
        });
        std::thread::sleep(Duration::from_millis(500));
        asked
    };
    let asked = held(&mut phone);
    phone.ok(json!({"do": "cancel", "mod": "dice"}));
    lock.unlock().unwrap();
    assert_eq!(phone.answer(asked), Err("Dice was cancelled".to_owned()));
    let asked = held(&mut phone);
    place.personal("dice", dice());
    lock.unlock().unwrap();
    let why = phone.answer(asked).unwrap_err();
    assert!(why.contains("Your own mod dice"), "{why}");
    assert!(!place.has(".got/dice/got.json"));
}

#[test]
fn a_known_name_from_somewhere_else_gets_nothing_of_the_first_one() {
    let place = Place::new("sources");
    let (shop, other) = (Shop::new(), Shop::new());
    let mut manifest = dice();
    manifest["settings"] = json!([{"key": "sides", "title": "Sides"}]);
    shop.add("dice", "1.0.0", manifest.clone());
    manifest["name"] = json!("Other dice");
    other.add("dice", "1.0.0", manifest);
    let mut about = shop.app("desk");
    about["catalogues"] = json!([shop.catalogue("shop")[0], other.catalogue("other")[0]]);
    let mut desk = Desk::open(&place, about);
    look(&mut desk);
    assert_eq!(desk.mods["offers"].as_array().unwrap().len(), 2);
    get(&mut desk).unwrap();
    desk.ok(json!({"do": "settings", "mod": "dice", "values": {"sides": "6"}}));
    desk.ready("dice");
    let mut get_other = json!({"do": "get", "mod": "dice", "source": "other"});
    let why = desk.why(get_other.clone());
    assert!(why.contains("from shop"), "{why}");
    assert_eq!(desk.one("dice")["name"], "Dice");
    get_other["replace"] = json!(true);
    desk.ok(get_other);
    let one = desk.state("dice", "off");
    assert_eq!(
        (&one["name"], &one["source"]),
        (&json!("Other dice"), &json!("other"))
    );
    assert_eq!((&one["on"], &one["agreed"]), (&json!(false), &json!(false)));
    assert_eq!(one["settings"][0]["value"], "");
    desk.ready("dice");
    assert_ne!(
        desk.press("dice", json!({"say": 1})),
        Err("Dice stopped".to_owned())
    );
    desk.ok(json!({"do": "get", "mod": "dice", "source": "shop", "replace": true}));
    let one = desk.state("dice", "ready");
    assert_eq!(
        (&one["source"], &one["settings"][0]["value"]),
        (&json!("shop"), &json!("6"))
    );
    place.personal("dice", dice());
    desk.until("the own mod", |desk| {
        desk.one("dice")["source"] == "personal"
    });
    assert_eq!(desk.one("dice")["on"], false);
    let why = get(&mut desk).unwrap_err();
    assert!(why.contains("Your own mod dice"), "{why}");
}

fn release(shop: &Shop, version: &str, entry: &Value) {
    let page = json!({
        "tag_name": format!("v{version}"), "name": "Dice for all",
        "assets": [{"name": "notes.txt"}, {
            "name": "dice.zip", "size": entry["size"], "browser_download_url": entry["address"],
            "digest": format!("sha256:{}", entry["sha256"].as_str().unwrap()),
        }],
    });
    shop.server
        .file("/repos/ann/lamps/releases/latest", page.to_string().into());
}

#[test]
fn a_mod_comes_from_the_newest_release_of_a_repository() {
    let place = Place::new("github");
    let shop = Shop::new();
    shop.add("dice", "1.0.0", dice());
    let entry = shop.entries.lock().unwrap()[0].clone();
    release(&shop, "1.0.0", &entry);
    let mut about = app("desk");
    about["github"] = shop.server.address.clone().into();
    let mut desk = Desk::open(&place, about);
    let found = desk.ok(json!({"do": "find", "link": "https://github.com/Ann/Lamps"}));
    assert_eq!(
        (&found["id"], &found["version"]),
        (&json!("dice"), &json!("1.0.0"))
    );
    assert_eq!(
        (&found["source"], &found["sha256"]),
        (&json!("github.ann.lamps"), &entry["sha256"])
    );
    assert!(
        desk.why(json!({"do": "find", "link": "nobody/nothing"}))
            .contains("nobody/nothing is not on GitHub")
    );
    desk.ok(json!({"do": "get", "ticket": found["ticket"]}));
    assert!(
        desk.why(json!({"do": "get", "ticket": "other"}))
            .contains("again")
    );
    desk.ready("dice");
    shop.add("dice", "1.1.0", dice());
    let entry = shop.entries.lock().unwrap()[0].clone();
    release(&shop, "1.1.0", &entry);
    look(&mut desk);
    assert_eq!(desk.one("dice")["newer"], "1.1.0");
    desk.ok(json!({"do": "update", "mod": "dice"}));
    assert_eq!(
        (&desk.one("dice")["version"], &desk.one("dice")["newer"]),
        (&json!("1.1.0"), &Value::Null)
    );
    assert_eq!(desk.mods["offers"], json!([]));
    let mut silent = entry;
    silent["sha256"] = json!("");
    release(&shop, "1.2.0", &silent);
    assert!(
        desk.ask(json!({"do": "find", "link": "ann/lamps"}))
            .is_err()
    );
}

#[test]
fn what_was_built_in_comes_as_a_mod_once_and_keeps_what_it_knew() {
    let place = Place::new("had");
    let shop = Shop::new();
    let mut about = shop.app("desk");
    about["had"] = json!([{"mod": "dice", "name": "Dice", "carried": {"sides": 6}}]);
    about["limits"] = json!({"pause_first": 100});
    shop.server
        .put("/catalogue.json", |_, _, _| (500, Vec::new(), Vec::new()));
    let mut desk = Desk::open(&place, about.clone());
    assert_eq!(desk.mods["taken"], json!(["dice"]));
    let one = desk.one("dice");
    assert_eq!(
        (&one["state"], &one["on"]),
        (&json!("starting"), &json!(true))
    );
    assert_eq!(one["words"], "Dice is now a mod. Installing it");
    eventually("it tries again", || {
        shop.server.count("/catalogue.json") > 2
    });
    shop.add("dice", "1.0.0", dice());
    let entries = shop.entries.clone();
    shop.server.put("/catalogue.json", move |_, _, _| {
        (
            200,
            Vec::new(),
            json!({"format": 1, "mods": *entries.lock().unwrap()})
                .to_string()
                .into(),
        )
    });
    desk.state("dice", "ready");
    assert_eq!(desk.heard("dice", "hello")["carried"], json!({"sides": 6}));
    assert_eq!(desk.press("dice", json!({"say": 1})), Ok(json!(1)));
    desk.close();
    let mut desk = Desk::open(&place, about.clone());
    desk.state("dice", "ready");
    assert_eq!(desk.heard("dice", "hello")["carried"], Value::Null);
    desk.ok(json!({"do": "remove", "mod": "dice"}));
    desk.close();
    let mut desk = Desk::open(&place, about);
    desk.ok(json!({"do": "look", "fresh": true}));
    desk.until("the offer", |desk| !desk.offer("dice").is_null());
    desk.quiet(300, |event| event["line"]["t"] == "hello");
    assert!(desk.one("dice").is_null());
    assert_eq!(desk.mods["taken"], json!(["dice"]));
}

#[test]
fn what_was_built_in_brings_its_settings_and_replaces_none() {
    let place = Place::new("had-settings");
    let shop = Shop::new();
    let mut manifest = dice();
    manifest["settings"] = json!([
        {"key": "loud", "title": "Loud", "ask": "switch"},
        {"key": "sides", "title": "Sides"}
    ]);
    shop.add("dice", "1.0.0", manifest);
    let had = |loud: bool, sides: &str| json!([{"mod": "dice", "settings": {"loud": loud, "sides": sides}}]);
    let mut about = shop.app("desk");
    about["had"] = had(true, "6");
    let mut desk = Desk::open(&place, about);
    desk.state("dice", "ready");
    assert_eq!(
        desk.heard("dice", "hello")["settings"],
        json!({"loud": true, "sides": "6"})
    );
    desk.ok(json!({"do": "settings", "mod": "dice", "values": {"sides": null}}));
    desk.close();
    let mut about = shop.app("shelf");
    about["had"] = had(false, "8");
    let mut shelf = Desk::open(&place, about);
    shelf.state("dice", "ready");
    let settings = &shelf.heard("dice", "hello")["settings"];
    assert_eq!(settings["loud"], true);
    assert_eq!(settings["sides"], "8");
}

#[test]
fn what_was_built_in_does_not_switch_on_a_mod_from_somewhere_else() {
    let place = Place::new("had-other");
    let (shop, other) = (Shop::new(), Shop::new());
    shop.add("dice", "1.0.0", dice());
    other.add("dice", "1.0.0", dice());
    let mut about = app("desk");
    about["catalogues"] = other.catalogue("other");
    let mut desk = Desk::open(&place, about);
    look(&mut desk);
    desk.ok(json!({"do": "get", "mod": "dice", "source": "other"}));
    desk.close();
    let mut about = shop.app("desk");
    about["had"] = json!([{"mod": "dice", "carried": {"sides": 6}}]);
    let mut desk = Desk::open(&place, about);
    look(&mut desk);
    let one = desk.state("dice", "off");
    assert_eq!(
        (&one["source"], &one["on"]),
        (&json!("other"), &json!(false))
    );
    assert!(
        desk.offer("dice")["why"]
            .as_str()
            .unwrap()
            .contains("Replaces the mod with the same name from other")
    );
    desk.ok(json!({"do": "get", "mod": "dice", "source": "shop", "replace": true}));
    desk.ready("dice");
    assert_eq!(desk.heard("dice", "hello")["carried"], json!({"sides": 6}));
}

#[test]
fn an_own_mod_from_the_older_folder_stays_on_only_when_it_runs_nothing() {
    let place = Place::new("had-own");
    let older = place.0.join("older");
    make(
        &older.join("lamp"),
        json!({"name": "Lamp", "address": "http://127.0.0.1:9"}),
    );
    make(
        &older.join("fan"),
        json!({"name": "Fan", "address": "http://127.0.0.1:9", "for": {"desk": {"a": 1}}}),
    );
    make(&older.join("dice"), dice());
    place.personal(
        "other",
        json!({"name": "Other", "address": "http://127.0.0.1:9"}),
    );
    let mut about = app("desk");
    about["older_folder"] = json!(older);
    about["had"] = ["lamp", "fan", "dice", "other", "missing"]
        .iter()
        .map(|id| json!({"mod": id, "personal": true}))
        .collect();
    let mut desk = Desk::open(&place, about);
    desk.until("the lamp is on", |desk| desk.one("lamp")["on"] == true);
    desk.quiet(300, |event| event["line"]["t"] == "hello");
    for id in ["fan", "dice", "other"] {
        assert_eq!(desk.one(id)["on"], false, "{id}");
    }
    assert!(desk.one("missing").is_null());
    std::thread::sleep(Duration::from_millis(10));
}
