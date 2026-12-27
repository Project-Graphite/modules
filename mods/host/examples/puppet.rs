use serde_json::{Value, json};
use std::env;
use std::io::{self, BufRead, Write};
use std::process::{Command, exit};
use std::thread;
use std::time::Duration;

fn say(message: &Value) {
    let mut out = io::stdout().lock();
    if writeln!(out, "{message}")
        .and_then(|()| out.flush())
        .is_err()
    {
        exit(0);
    }
}

#[cfg(windows)]
fn start(is_free: bool) -> u32 {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    const BREAKAWAY: u32 = 0x0100_0000;
    let flags = if is_free {
        NO_WINDOW | BREAKAWAY
    } else {
        NO_WINDOW
    };
    spawn(Command::new(env::current_exe().unwrap()).creation_flags(flags))
}

#[cfg(unix)]
fn start(is_free: bool) -> u32 {
    let own = env::current_exe().unwrap();
    if is_free {
        spawn(Command::new("setsid").arg(own))
    } else {
        spawn(&mut Command::new(own))
    }
}

fn spawn(command: &mut Command) -> u32 {
    use std::process::Stdio;
    command
        .arg("sleep")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
        .id()
}

fn press(id: &Value, message: &Value) {
    let with = &message["with"];
    for line in with["out"].as_array().into_iter().flatten() {
        say(line);
    }
    if let Some(number) = with["flood"].as_u64() {
        for number in 1..=number {
            say(&json!({"t": "show", "widget": "last", "view": {"n": number}}));
        }
    }
    if let Some(long) = with["long"].as_u64() {
        println!("{}", "x".repeat(long as usize));
    }
    if let Some(text) = with["log"].as_str() {
        eprintln!("{text}");
    }
    if let Some(wait) = with["wait"].as_u64() {
        thread::sleep(Duration::from_millis(wait));
    }
    if let Some(is_free) = with["child"].as_bool() {
        say(&json!({"t": "answer", "id": id, "value": start(is_free)}));
    }
    if with["exit"] == true {
        exit(3);
    }
    if with["silent"] == true {
        return;
    }
    let answer = match (with["error"].as_str(), with.get("say")) {
        (Some(why), _) => json!({"t": "answer", "id": id, "error": why}),
        (None, Some(said)) => json!({"t": "answer", "id": id, "value": said}),
        (None, None) => json!({"t": "answer", "id": id, "value": message["text"]}),
    };
    say(&answer);
}

fn main() {
    let arguments = env::args().skip(1).collect::<Vec<_>>();
    let is = |name: &str| arguments.iter().any(|one| one == name);
    if is("sleep") {
        thread::sleep(Duration::from_secs(60));
        return;
    }
    if is("deaf") {
        thread::sleep(Duration::from_secs(60));
    }
    if is("begs") {
        loop {
            say(&json!({"t": "read", "id": 1, "topics": ["phone"]}));
        }
    }
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let message = serde_json::from_str::<Value>(&line).unwrap();
        if !is("quiet") {
            say(&json!({"t": "heard", "line": message}));
        }
        if message["t"] == "hello" {
            if is("crash") {
                exit(3);
            }
            if is("floods") {
                for number in 0..=u64::MAX {
                    say(&json!({"t": "show", "widget": "last", "view": {"n": number}}));
                }
            }
        }
        if message["t"] != "ask" {
            continue;
        }
        let id = &message["id"];
        let answer = |value: Value| say(&json!({"t": "answer", "id": id, "value": value}));
        match message["what"].as_str().unwrap() {
            "check" => answer("All is well".into()),
            "key" => answer(format!("Pressed {}", message["key"].as_str().unwrap()).into()),
            "open" => answer(json!({"rows": [{"text": message["with"]}]})),
            "press" => press(id, &message),
            "off" if is("holds") => {
                say(&json!({"t": "answer", "id": id, "error": "The lamp is still red"}));
            }
            "off" if is("mute") => {}
            "off" => answer(Value::Null),
            "do" => answer(
                json!({"act": message["act"], "from": message["from"], "text": message["text"]}),
            ),
            other => say(&json!({"t": "answer", "id": id, "error": format!("I cannot {other}")})),
        }
    }
    if is("stubborn") {
        thread::sleep(Duration::from_secs(60));
    }
}
