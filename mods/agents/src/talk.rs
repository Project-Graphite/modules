use crate::board::own;
use crate::numbers::{CLOCK_DRIFT, SILENCE};
use crate::transcript::{Entry, Role};
use crate::words::{clock, counted};
use serde_json::{Value, json};

#[derive(Clone)]
pub struct Sent {
    pub at: u64,
    pub session: String,
    pub text: String,
}

pub struct Chunk {
    pub cut: Option<u64>,
    pub rows: Vec<Value>,
}

pub fn undelivered<'a>(sent: &'a [Sent], entries: &[Entry]) -> Vec<&'a Sent> {
    sent.iter()
        .filter(|sent| {
            !entries.iter().any(|entry| {
                entry.role == Role::Person
                    && entry.at.is_some_and(|at| at + CLOCK_DRIFT > sent.at)
                    && entry.text.contains(sent.text.trim())
            })
        })
        .collect()
}

fn leaving(sent: &Sent) -> Chunk {
    let id = format!("sent/{}", sent.at);
    Chunk {
        cut: None,
        rows: vec![
            json!({"id": id, "text": sent.text, "from": "person"}),
            json!({"id": format!("{id}/state"), "text": "Sent", "as": "quiet"}),
        ],
    }
}

fn worked(session: &str, steps: &[(String, &Entry)]) -> Value {
    let [(id, first), ..] = steps else {
        return Value::Null;
    };
    let last = &steps[steps.len() - 1].1.text;
    if steps.len() == 1 {
        return json!({"id": id, "text": last, "as": "quiet"});
    }
    json!({
        "id": id,
        "title": counted(steps.len(), "step", "steps"),
        "sub": last,
        "tone": "muted",
        "here": true,
        "open": {"session": session, "steps": first.id},
    })
}

pub fn chunks(session: &str, entries: &[Entry], sent: &[Sent], now: u64) -> Vec<Chunk> {
    let sent = sent
        .iter()
        .filter(|sent| sent.session == own(session))
        .cloned()
        .collect::<Vec<_>>();
    let mut waiting = undelivered(&sent, entries).into_iter().peekable();
    let mut chunks = Vec::<Chunk>::new();
    let (mut previous, mut part, mut last) = (None, 0, None::<u64>);
    let mut rest = entries.iter().peekable();
    while let Some(entry) = rest.next() {
        let mut name = |entry: &Entry| {
            part = if previous == Some(entry.id) {
                part + 1
            } else {
                0
            };
            previous = Some(entry.id);
            format!("{}/{part}", entry.id)
        };
        let id = name(entry);
        let cut = id.ends_with("/0").then_some(entry.id);
        let mut rows = Vec::new();
        let is_apart =
            |at: u64, last: Option<u64>| last.is_none_or(|last| at.saturating_sub(last) >= SILENCE);
        if let Some(at) = entry.at {
            while let Some(sent) = waiting.next_if(|sent| sent.at < at) {
                chunks.push(leaving(sent));
            }
            if is_apart(at, last) {
                rows.push(json!({"id": format!("at/{id}"), "text": clock(at, now), "as": "quiet"}));
            }
            last = Some(at);
        }
        rows.push(match entry.role {
            Role::Person => json!({"id": id, "text": entry.text, "from": "person"}),
            Role::Agent => json!({"id": id, "text": entry.text, "as": "markdown", "from": "other"}),
            Role::Step => {
                let mut steps = vec![(id, entry)];
                while let Some(step) = rest.next_if(|next| {
                    next.role == Role::Step
                        && next.at.is_none_or(|at| {
                            !is_apart(at, last) && waiting.peek().is_none_or(|sent| sent.at >= at)
                        })
                }) {
                    last = step.at.or(last);
                    steps.push((name(step), step));
                }
                worked(session, &steps)
            }
        });
        chunks.push(Chunk { cut, rows });
    }
    chunks.extend(waiting.map(leaving));
    chunks
}

pub fn fit(chunks: Vec<Chunk>, start: u64, room: usize) -> (Vec<Value>, u64) {
    let mut left = room;
    let mut from = chunks.len();
    for (at, chunk) in chunks.iter().enumerate().rev() {
        let size = chunk
            .rows
            .iter()
            .map(|row| row.to_string().len() + 1)
            .sum::<usize>();
        if size > left {
            break;
        }
        left -= size;
        from = at;
    }
    if from == 0 {
        return (
            chunks.into_iter().flat_map(|chunk| chunk.rows).collect(),
            start,
        );
    }
    let cut = |chunk: &Chunk| chunk.cut.is_some();
    let from = chunks[from..]
        .iter()
        .position(cut)
        .map_or(chunks.len(), |at| from + at);
    let start = chunks
        .get(from)
        .and_then(|chunk| chunk.cut)
        .unwrap_or(start);
    (
        chunks
            .into_iter()
            .skip(from)
            .flat_map(|chunk| chunk.rows)
            .collect(),
        start,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 3_600_000;

    fn entry(id: u64, role: Role, text: &str, at: u64) -> Entry {
        Entry {
            id,
            role,
            text: text.to_owned(),
            at: Some(at),
        }
    }

    fn sent(at: u64, text: &str) -> Sent {
        Sent {
            at,
            session: "s".to_owned(),
            text: text.to_owned(),
        }
    }

    fn rows(entries: &[Entry], sent: &[Sent]) -> Vec<Value> {
        fit(chunks("s", entries, sent, 0), 0, usize::MAX).0
    }

    fn words(entries: &[Entry], sent: &[Sent]) -> Vec<String> {
        rows(entries, sent)
            .iter()
            .map(|row| match (row["title"].as_str(), row["from"].as_str()) {
                (Some(title), _) => format!("{title}, {}", row["sub"].as_str().unwrap()),
                (None, Some("person")) => format!("me: {}", row["text"].as_str().unwrap()),
                (None, Some(_)) => format!("agent: {}", row["text"].as_str().unwrap()),
                (None, None) if row["id"].as_str().unwrap().starts_with("at/") => "time".to_owned(),
                (None, None) => row["text"].as_str().unwrap().to_owned(),
            })
            .collect()
    }

    #[test]
    fn steps_between_messages_become_one_row() {
        let entries = [
            entry(1, Role::Person, "Fix it", 1),
            entry(2, Role::Step, "Read a", 2),
            entry(3, Role::Step, "Edit a", 3),
            entry(4, Role::Agent, "Done", 4),
            entry(5, Role::Step, "Run tests", 5),
        ];
        assert_eq!(
            words(&entries, &[]),
            [
                "time",
                "me: Fix it",
                "2 steps, Edit a",
                "agent: Done",
                "Run tests"
            ]
        );
        let steps = &rows(&entries, &[])[2];
        assert_eq!(
            (&steps["open"], &steps["here"]),
            (&json!({"session": "s", "steps": 2}), &json!(true))
        );
    }

    #[test]
    fn entries_from_the_same_line_keep_their_own_names() {
        let rows = rows(
            &[
                entry(1, Role::Agent, "a", 1),
                entry(1, Role::Step, "b", 1),
                entry(1, Role::Step, "c", 1),
                entry(1, Role::Agent, "d", 1),
                entry(2, Role::Agent, "e", 1),
            ],
            &[],
        );
        let ids = rows
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(ids, ["at/1/0", "1/0", "1/1", "1/3", "2/0"]);
    }

    #[test]
    fn a_long_pause_shows_the_time_again() {
        let entries = [
            entry(1, Role::Person, "a", HOUR),
            entry(2, Role::Agent, "b", HOUR + 60_000),
            entry(3, Role::Person, "c", 3 * HOUR),
        ];
        assert_eq!(
            words(&entries, &[]),
            ["time", "me: a", "agent: b", "time", "me: c"]
        );
    }

    #[test]
    fn a_message_stays_until_the_conversation_shows_it() {
        let gone = [sent(5_000_000, "Also run the tests")];
        let said = entry(1, Role::Person, "Fix it", 4_000_000);
        assert_eq!(
            words(std::slice::from_ref(&said), &gone),
            ["time", "me: Fix it", "me: Also run the tests", "Sent"]
        );
        let shown = [
            said,
            entry(2, Role::Person, "Also run the tests", 5_001_000),
        ];
        assert_eq!(
            words(&shown, &gone),
            ["time", "me: Fix it", "me: Also run the tests"]
        );
        let old = [entry(2, Role::Person, "Also run the tests", 4_000_001)];
        assert_eq!(undelivered(&gone, &old).len(), 1);
        let later = [
            entry(1, Role::Step, "Read", 4_999_999),
            entry(2, Role::Step, "Edit", 5_000_001),
        ];
        assert_eq!(
            words(&later, &gone),
            ["time", "Read", "me: Also run the tests", "Sent", "Edit"]
        );
    }

    #[test]
    fn what_does_not_fit_is_left_for_earlier() {
        let entries = (0..10)
            .map(|id| entry(id * 100, Role::Agent, &"x".repeat(100), 1))
            .chain([entry(900, Role::Agent, "same line", 1)])
            .collect::<Vec<_>>();
        let (rows, start) = fit(chunks("s", &entries, &[], 0), 0, 1_000);
        assert!(
            rows.iter()
                .map(|row| row.to_string().len() + 1)
                .sum::<usize>()
                <= 1_000
        );
        assert!(start > 0 && rows[0]["id"] == format!("{start}/0"));
        assert_eq!(rows.last().unwrap()["text"], "same line");
        assert_eq!(fit(chunks("s", &entries, &[], 0), 7, 100_000).1, 7);
    }
}
