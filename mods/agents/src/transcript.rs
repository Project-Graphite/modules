use crate::numbers::{BLOCK, LONGEST_SAID, LONGEST_STEP, MESSAGES_AT_ONCE, REACH};
use crate::words::{clip, folder_name, read_time};
use serde_json::Value;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Result, Seek, SeekFrom};
use std::path::Path;

const FOLLOW_UP: &str = "The user sent this follow-up from Beacon: ";
const REMINDER_END: &str = "</system-reminder>";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Role {
    Person,
    Agent,
    Step,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub id: u64,
    pub role: Role,
    pub text: String,
    pub at: Option<u64>,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Part {
    pub entries: Vec<Entry>,
    pub start: u64,
    pub end: u64,
    pub fresh: bool,
}

impl Part {
    pub fn join(&mut self, part: Self) {
        if part.fresh {
            *self = part;
        } else if part.start == self.end {
            self.entries.extend(part.entries);
            self.end = part.end;
        }
    }
}

pub fn readable(path: &str) -> bool {
    let path = Path::new(path);
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("jsonl"))
        && path.is_file()
}

fn said(entries: &[Entry]) -> usize {
    entries
        .iter()
        .filter(|entry| entry.role != Role::Step)
        .count()
}

pub fn before(path: &str, before: Option<u64>) -> Result<Part> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let last = before.unwrap_or(length).min(length);
    let mut part = Part {
        start: last,
        end: last,
        fresh: before.is_none(),
        ..Part::default()
    };
    let (mut from, mut size, mut cut) = (last, BLOCK, Vec::new());
    let mut is_last = true;
    while from > 0 && last - from < REACH && said(&part.entries) < MESSAGES_AT_ONCE {
        let start = from.saturating_sub(size);
        let mut block = vec![0; (from - start) as usize];
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut block)?;
        block.append(&mut cut);
        let whole = match start {
            0 => 0,
            _ => block
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(block.len(), |at| at + 1),
        };
        let (mut entries, read) = read(&block[whole..], start + whole as u64);
        if is_last && (whole < block.len() || start == 0) {
            part.end = read;
            is_last = false;
        }
        entries.append(&mut part.entries);
        part.entries = entries;
        part.start = if whole == block.len() {
            start
        } else {
            start + whole as u64
        };
        block.truncate(whole);
        (from, size, cut) = (start, size * 2, block);
    }
    let texts = said(&part.entries);
    if texts > MESSAGES_AT_ONCE
        && let Some(first) = part
            .entries
            .iter()
            .filter(|entry| entry.role != Role::Step)
            .nth(texts - MESSAGES_AT_ONCE)
    {
        part.start = first.id;
        part.entries.retain(|entry| entry.id >= part.start);
    }
    Ok(part)
}

pub fn after(path: &str, after: u64) -> Result<Part> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    if after > length || length - after > BLOCK {
        return before(path, None);
    }
    let mut block = vec![0; (length - after) as usize];
    file.seek(SeekFrom::Start(after))?;
    file.read_exact(&mut block)?;
    let (entries, end) = read(&block, after);
    Ok(Part {
        entries,
        start: after,
        end,
        fresh: false,
    })
}

pub fn steps(path: &str, from: u64) -> Result<Vec<String>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(from))?;
    let mut lines = BufReader::new(file.take(REACH));
    let (mut steps, mut line) = (Vec::new(), Vec::new());
    while lines.read_until(b'\n', &mut line)? > 0 {
        for entry in read(&line, from).0 {
            if entry.role == Role::Step {
                steps.push(entry.text);
            } else if !steps.is_empty() {
                return Ok(steps);
            }
        }
        line.clear();
    }
    Ok(steps)
}

fn read(block: &[u8], start: u64) -> (Vec<Entry>, u64) {
    let (mut entries, mut at) = (Vec::new(), start);
    for line in block.split_inclusive(|byte| *byte == b'\n') {
        if !line.ends_with(b"\n") {
            break;
        }
        let text = String::from_utf8_lossy(line);
        let speaks = ["\"assistant\"", "\"user\"", "_call\""]
            .iter()
            .any(|sign| text.contains(sign));
        if speaks
            && !text.contains("\"tool_result\"")
            && let Ok(line) = serde_json::from_str::<Value>(&text)
        {
            add(&mut entries, &line, at);
        }
        at += line.len() as u64;
    }
    (entries, at)
}

fn add(entries: &mut Vec<Entry>, line: &Value, id: u64) {
    let at = line["timestamp"].as_str().and_then(read_time);
    let mut push = |role, text: Option<String>| {
        if let Some(text) = text {
            entries.push(Entry { id, role, text, at });
        }
    };
    let item = &line["payload"];
    match line["type"].as_str() {
        Some(kind @ ("user" | "assistant"))
            if line["isSidechain"] != true && line["isCompactSummary"] != true =>
        {
            let automatic = line["isMeta"] == true;
            let role = role(kind);
            let content = &line["message"]["content"];
            push(
                role,
                content
                    .as_str()
                    .and_then(|text| words(role, text, automatic)),
            );
            for part in content.as_array().into_iter().flatten() {
                match part["type"].as_str() {
                    Some("text") => push(
                        role,
                        part["text"]
                            .as_str()
                            .and_then(|text| words(role, text, automatic)),
                    ),
                    Some("tool_use") if !automatic => push(Role::Step, Some(step(part))),
                    _ => {}
                }
            }
        }
        Some("response_item") => match (item["type"].as_str(), item["role"].as_str()) {
            (Some("message"), Some(kind @ ("user" | "assistant"))) => {
                let text = item["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|part| part["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                push(role(kind), words(role(kind), &text, false));
            }
            (Some(kind), _) if kind.ends_with("_call") => push(Role::Step, Some(step(item))),
            _ => {}
        },
        _ => {}
    }
}

fn role(kind: &str) -> Role {
    if kind == "user" {
        Role::Person
    } else {
        Role::Agent
    }
}

fn step(part: &Value) -> String {
    let name = part["name"].as_str().unwrap_or("Tool");
    let input = &part["input"];
    let about = input["description"]
        .as_str()
        .or_else(|| input["file_path"].as_str().map(folder_name))
        .filter(|about| !about.trim().is_empty());
    clip(
        &about.map_or_else(|| name.to_owned(), |about| format!("{name}: {about}")),
        LONGEST_STEP,
    )
}

fn words(role: Role, text: &str, automatic: bool) -> Option<String> {
    let text = match (role, follow_up(text)) {
        (Role::Person, Some(sent)) => sent.to_owned(),
        _ if automatic => return None,
        (Role::Person, None) => match command(text) {
            Some(command) => command,
            None => unwrapped(text),
        },
        _ => text.to_owned(),
    };
    let text = text.trim();
    let is_instructions = role == Role::Person && text.starts_with("# AGENTS.md instructions");
    (!text.is_empty() && !is_instructions).then(|| clip(text, LONGEST_SAID))
}

fn follow_up(text: &str) -> Option<&str> {
    let hooked = text.starts_with('<') || text.starts_with("Stop hook feedback");
    let (_, sent) = text.split_once(FOLLOW_UP).filter(|_| hooked)?;
    let sent = sent.trim_end();
    Some(sent.strip_suffix(REMINDER_END).unwrap_or(sent))
}

fn between<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(&format!("<{tag}>"))?;
    Some(rest.split_once(&format!("</{tag}>"))?.0)
}

fn command(text: &str) -> Option<String> {
    let text = text.trim_start();
    if !text.starts_with("<command-name>") && !text.starts_with("<command-message>") {
        return None;
    }
    let arguments = between(text, "command-args").unwrap_or_default();
    Some(format!(
        "{} {}",
        between(text, "command-name")?.trim(),
        arguments.trim()
    ))
}

fn wraps(tag: &str) -> bool {
    matches!(
        tag,
        "system-reminder"
            | "task-notification"
            | "user-prompt-submit-hook"
            | "environment_context"
            | "user_instructions"
    ) || tag.starts_with("ide_")
        || tag.starts_with("local-command-")
}

fn unwrapped(text: &str) -> String {
    let (mut kept, mut rest) = (String::new(), text);
    while let Some(at) = rest.find('<') {
        kept.push_str(&rest[..at]);
        rest = &rest[at..];
        let name = rest[1..].trim_start_matches('/');
        let name = &name[..name
            .find(|letter: char| !letter.is_ascii_alphanumeric() && !matches!(letter, '-' | '_'))
            .unwrap_or(name.len())];
        let end = format!("</{name}>");
        if name == "pasted_content"
            && let Some((_, after)) = rest.split_once('>')
        {
            rest = after;
        } else if wraps(name)
            && !rest.starts_with("</")
            && let Some((_, after)) = rest.split_once(&end)
        {
            rest = after;
        } else {
            kept.push('<');
            rest = &rest[1..];
        }
    }
    kept + rest
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;

    struct Record(PathBuf);

    impl Record {
        fn new(name: &str, lines: &[Value]) -> Self {
            let path =
                std::env::temp_dir().join(format!("agents-{name}-{}.jsonl", std::process::id()));
            fs::write(
                &path,
                lines
                    .iter()
                    .map(|line| format!("{line}\n"))
                    .collect::<String>(),
            )
            .unwrap();
            Self(path)
        }

        fn path(&self) -> &str {
            self.0.to_str().unwrap()
        }
    }

    impl Drop for Record {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn line(kind: &str, content: Value) -> Value {
        json!({"type": kind, "timestamp": "2026-12-23T01:00:00.000Z", "message": {"role": kind, "content": content}})
    }

    fn spoken(part: &Part) -> Vec<String> {
        part.entries
            .iter()
            .map(|entry| {
                let role = match entry.role {
                    Role::Person => "me",
                    Role::Agent => "agent",
                    Role::Step => "step",
                };
                format!("{role}={}", entry.text)
            })
            .collect()
    }

    #[test]
    fn reminders_thinking_and_tool_output_stay_on_the_pc() {
        let record = Record::new(
            "private",
            &[
                line(
                    "user",
                    json!("<system-reminder>hidden</system-reminder>Fix the build"),
                ),
                json!({"type": "user", "isMeta": true, "message": {"content": "a skill's own text"}}),
                line(
                    "assistant",
                    json!([{"type": "thinking", "thinking": "private"}]),
                ),
                line(
                    "assistant",
                    json!([{"type": "tool_use", "name": "Bash", "input": {"command": "echo raw-secret", "description": "Run the tests"}}]),
                ),
                line(
                    "user",
                    json!([{"type": "tool_result", "content": "raw output"}]),
                ),
                line(
                    "assistant",
                    json!([{"type": "tool_use", "name": "Read", "input": {"file_path": "C:\\work\\a.rs"}}]),
                ),
                line(
                    "assistant",
                    json!([{"type": "text", "text": "All **green** now"}]),
                ),
                json!({"type": "assistant", "isSidechain": true, "message": {"content": "side"}}),
                json!({"type": "user", "isCompactSummary": true, "message": {"content": "Summary"}}),
            ],
        );
        let part = before(record.path(), None).unwrap();
        assert_eq!(
            spoken(&part),
            [
                "me=Fix the build",
                "step=Bash: Run the tests",
                "step=Read: a.rs",
                "agent=All **green** now"
            ]
        );
        assert_eq!(part.start, 0);
        assert_eq!(part.end, fs::metadata(record.path()).unwrap().len());
        assert_eq!(part.entries[0].at, Some(1_797_987_600_000));
        assert_eq!(
            steps(record.path(), part.entries[1].id).unwrap(),
            ["Bash: Run the tests", "Read: a.rs"]
        );
    }

    #[test]
    fn only_what_is_new_is_read_and_an_unfinished_line_waits() {
        let record = Record::new("new", &[line("user", json!("Fix the build"))]);
        let mut talk = before(record.path(), None).unwrap();
        let mut text = fs::read_to_string(record.path()).unwrap();
        text += &format!("{}\n", line("user", json!("Now ship it")));
        text += "{\"type\":\"assistant\",\"half";
        fs::write(record.path(), text).unwrap();
        let part = after(record.path(), talk.end).unwrap();
        assert!(!part.fresh && part.end < fs::metadata(record.path()).unwrap().len());
        assert_eq!(spoken(&part), ["me=Now ship it"]);
        talk.join(part);
        assert_eq!(spoken(&talk), ["me=Fix the build", "me=Now ship it"]);
        let apart = Part {
            start: 9_999,
            end: 10_000,
            ..talk.clone()
        };
        let known = talk.clone();
        talk.join(Part {
            fresh: false,
            ..apart
        });
        assert_eq!(talk, known);
        fs::write(record.path(), format!("{}\n", line("user", json!("New")))).unwrap();
        talk.join(after(record.path(), talk.end).unwrap());
        assert_eq!(spoken(&talk), ["me=New"]);
    }

    #[test]
    fn messages_sent_through_beacon_are_the_persons_own_words() {
        let sent = format!(
            "<task-notification>\n<summary>Stop hook feedback</summary>\n</task-notification>\n<system-reminder>\nStop hook blocking error from command \"Stop\": {FOLLOW_UP}yes, go\n</system-reminder>"
        );
        let meta =
            |text: String| json!({"type": "user", "isMeta": true, "message": {"content": text}});
        let record = Record::new(
            "sent",
            &[
                line("user", json!(sent)),
                meta(format!("Stop hook feedback:\n{FOLLOW_UP}and\nthen stop")),
                meta("Stop hook feedback:\nThe lint failed".to_owned()),
                line("assistant", json!(format!("It says: {FOLLOW_UP}yes"))),
            ],
        );
        assert_eq!(
            spoken(&before(record.path(), None).unwrap()),
            [
                "me=yes, go".to_owned(),
                "me=and\nthen stop".to_owned(),
                format!("agent=It says: {FOLLOW_UP}yes")
            ]
        );
    }

    #[test]
    fn the_latest_thirty_come_first_and_the_thirty_before_them_next() {
        let lines = (0..100)
            .map(|number| line("user", json!(format!("Message {number}"))))
            .collect::<Vec<_>>();
        let record = Record::new("thirty", &lines);
        let latest = before(record.path(), None).unwrap();
        assert_eq!(latest.entries.len(), 30);
        assert_eq!(latest.entries[0].text, "Message 70");
        assert_eq!(latest.entries[29].text, "Message 99");
        let earlier = before(record.path(), Some(latest.start)).unwrap();
        assert_eq!(earlier.entries.len(), 30);
        assert_eq!(earlier.entries[29].text, "Message 69");
        assert_eq!(earlier.end, latest.start);
        let first = before(
            record.path(),
            Some(before(record.path(), Some(earlier.start)).unwrap().start),
        )
        .unwrap();
        assert_eq!((first.entries.len(), first.start), (10, 0));
    }

    #[test]
    fn what_was_said_before_a_long_output_is_still_found() {
        let record = Record::new(
            "long",
            &[
                line("user", json!("Fix it")),
                line(
                    "user",
                    json!([{"type": "tool_result", "content": "é".repeat(1024 * 1024)}]),
                ),
                line("assistant", json!("It is \"tool_result\": a")),
            ],
        );
        let part = before(record.path(), None).unwrap();
        assert_eq!(
            spoken(&part),
            ["me=Fix it", "agent=It is \"tool_result\": a"]
        );
        assert_eq!(
            (part.start, part.end),
            (0, fs::metadata(record.path()).unwrap().len())
        );
    }

    #[test]
    fn codex_commands_and_pasted_text_read_as_what_was_typed() {
        let item = |payload: Value| json!({"type": "response_item", "payload": payload});
        let record = Record::new(
            "codex",
            &[
                item(
                    json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "# AGENTS.md instructions for C:\\work"}]}),
                ),
                item(
                    json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "<environment_context>\n<cwd>C:\\work</cwd>\n</environment_context>"}]}),
                ),
                item(
                    json!({"type": "message", "role": "developer", "content": [{"text": "rules"}]}),
                ),
                item(
                    json!({"type": "message", "role": "user", "content": [{"text": "Add a < b"}]}),
                ),
                item(
                    json!({"type": "function_call", "name": "shell", "arguments": "{\"command\":\"raw\"}"}),
                ),
                item(
                    json!({"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "From Codex"}]}),
                ),
                line(
                    "user",
                    json!(
                        "<command-message>review</command-message>\n<command-name>/review</command-name>\n<command-args>the last commit</command-args>"
                    ),
                ),
                line(
                    "user",
                    json!("<pasted_content id=\"4\">\nA log\n</pasted_content>\nWhat is this?"),
                ),
            ],
        );
        assert_eq!(
            spoken(&before(record.path(), None).unwrap()),
            [
                "me=Add a < b",
                "step=shell",
                "agent=From Codex",
                "me=/review the last commit",
                "me=A log\n\nWhat is this?"
            ]
        );
    }
}
