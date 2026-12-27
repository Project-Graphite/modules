use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn mods(arguments: &[&str], typed: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_graphite-mods"))
        .args(arguments)
        .env("GRAPHITE_MODS", place("shared"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(typed.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn place(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("command-{}-{name}", std::process::id()))
}

fn example(name: &str) -> String {
    format!("{}/../examples/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn said(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap() + &String::from_utf8_lossy(&output.stderr)
}

#[test]
fn both_examples_are_valid_without_a_remark() {
    for (name, title) in [("dice", "Dice"), ("lamp", "Desk lamp")] {
        let output = mods(&["check", &example(name)], "");
        assert!(output.status.success());
        assert_eq!(said(&output).trim(), format!("{title} is valid"));
    }
}

#[test]
fn what_is_wrong_is_named_with_its_field() {
    let folder = place("wrong").join("fan");
    fs::create_dir_all(&folder).unwrap();
    let write = |text: &str| fs::write(folder.join("mod.json"), text).unwrap();
    let check = || mods(&["check", folder.to_str().unwrap()], "");
    write(
        r#"{"name": "Fan", "about": "Turns", "address": "http://localhost:1", "keys": [{"id": "A", "title": "x"}]}"#,
    );
    let output = check();
    assert!(!output.status.success());
    assert!(
        said(&output).contains("mod.json: keys[0].id: “A”"),
        "{}",
        said(&output)
    );
    write(r#"{"name": "Fan", "about": "Turns", "address": "http://localhost:1", "colour": "red"}"#);
    let output = check();
    assert!(output.status.success());
    assert!(
        said(&output).starts_with("Check: colour: "),
        "{}",
        said(&output)
    );
    assert!(!mods(&["dance"], "").status.success());
    fs::remove_dir_all(place("wrong")).unwrap();
}

#[test]
fn a_packed_mod_has_an_entry_that_fits_it_and_is_the_same_each_time() {
    let read = |into: &Path| {
        let entry = fs::read(into.join("dice.json")).unwrap();
        (
            serde_json::from_slice::<Value>(&entry).unwrap(),
            fs::read(into.join("dice.zip")).unwrap(),
        )
    };
    let (one, two) = (place("one"), place("two"));
    for into in [&one, &two] {
        let address = "https://example.com/dice.zip";
        let output = mods(
            &[
                "pack",
                &example("dice"),
                "--into",
                into.to_str().unwrap(),
                "--address",
                address,
            ],
            "",
        );
        assert!(output.status.success(), "{}", said(&output));
    }
    let (entry, zip) = read(&one);
    assert_eq!(read(&two), (entry.clone(), zip.clone()));
    assert_eq!(entry["size"], zip.len());
    assert_eq!(
        entry["asks"],
        json!({"runs": true, "reads": [], "does": [], "secrets": []})
    );
    assert_eq!(
        (&entry["id"], &entry["shows"]),
        (&json!("dice"), &json!(["keys", "widgets"]))
    );
    for into in [one, two] {
        fs::remove_dir_all(into).unwrap();
    }
}

#[test]
fn a_mod_is_tried_from_the_keyboard() {
    let output = mods(
        &["run", &example("dice")],
        "check\nset sides 1\ncheck\nset sides 20\nkey throw\nkey roll\npress \"throw\"\n",
    );
    let said = said(&output);
    assert!(output.status.success(), "{said}");
    for part in [
        "runs    Runs dice.py with python",
        "check   \"Ready to throw a die with 6 sides\"",
        "check   refused: Sides has to be a number from 2 up, not 1",
        "key     \"You threw a ",
        "key     refused: Dice has no key roll",
        "\"note\": \"of 20\"",
        "remove  {\"folder\":",
    ] {
        assert!(said.contains(part), "{part} is not in\n{said}");
    }
    assert!(!said.contains("Check: "), "{said}");
}

#[test]
fn an_app_that_was_never_there_leaves_without_a_problem() {
    let output = mods(&["leave", "desk"], "");
    assert!(output.status.success(), "{}", said(&output));
    assert_eq!(said(&output), "");
    fs::remove_dir_all(place("shared")).unwrap();
}
