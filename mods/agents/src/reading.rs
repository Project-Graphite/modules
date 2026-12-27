use crate::asking::{self, about};
use crate::board::{Board, Route, Section, Session, own};
use crate::link::BEACON;
use crate::numbers::{
    ANSWERING, LINGERING, LONGEST_MESSAGE, LONGEST_SAID, STEPS_SHOWN, VIEW, VIEW_SPARE,
};
use crate::pages::{state_words, step_rows, tone};
use crate::room::{GONE, Room};
use crate::talk::{Sent, chunks, fit};
use crate::transcript::{self, Part, readable};
use crate::words::{counted, field, joined};
use serde_json::{Value, json};
use std::time::Instant;

pub struct Kept {
    looked: Instant,
    record: Option<(String, Part)>,
    detail: Option<(u64, Value)>,
}

impl Default for Kept {
    fn default() -> Self {
        Self {
            looked: Instant::now(),
            record: None,
            detail: None,
        }
    }
}

fn record(board: &Board, id: &str) -> Result<String, String> {
    board
        .session(id)
        .and_then(|session| session.record.clone())
        .filter(|record| readable(record))
        .ok_or_else(|| GONE.to_owned())
}

impl Room {
    pub fn forget(&self) {
        let open = self.open_sessions();
        self.kept
            .lock()
            .unwrap()
            .retain(|id, kept| open.contains(id) || kept.looked.elapsed() < LINGERING);
    }

    fn room(&self) -> usize {
        self.app.hello()["limits"]["view"]
            .as_u64()
            .map_or(VIEW, |view| view as usize)
            .saturating_sub(VIEW_SPARE)
    }

    pub fn detail(&self, session: &Session) -> Value {
        if !session.followed {
            return Value::Null;
        }
        let known = self
            .kept
            .lock()
            .unwrap()
            .get(session.own())
            .and_then(|kept| kept.detail.clone());
        if let Some((at, detail)) = &known
            && *at == session.at
        {
            return detail.clone();
        }
        match BEACON.ask(
            &json!({"op": "detail", "session_id": session.id}),
            ANSWERING,
        ) {
            Ok(mut reply) => {
                let detail = reply["detail"].take();
                let mut kept = self.kept.lock().unwrap();
                let kept = kept.entry(session.own().to_owned()).or_default();
                kept.looked = Instant::now();
                kept.detail = Some((session.at, detail.clone()));
                detail
            }
            Err(error) => {
                eprintln!("No details of a session: {error:?}");
                known.map(|(_, detail)| detail).unwrap_or_default()
            }
        }
    }

    pub fn steps(&self, board: &Board, id: &str, from: u64) -> Result<Value, String> {
        let steps = transcript::steps(&record(board, id)?, from).map_err(|_| GONE)?;
        Ok(json!({
            "title": counted(steps.len(), "step", "steps"),
            "rows": steps.iter().enumerate().map(|(at, step)| json!({"id": format!("step/{at}"), "text": step, "as": "quiet"})).collect::<Vec<_>>(),
        }))
    }

    pub fn earlier(&self, board: &Board, id: &str, before: u64, now: u64) -> Result<Value, String> {
        let part = transcript::before(&record(board, id)?, Some(before)).map_err(|_| GONE)?;
        let (rows, start) = fit(chunks(id, &part.entries, &[], now), part.start, self.room());
        Ok(
            json!({"rows": rows, "earlier": (start > 0).then(|| json!({"session": id, "before": start}))}),
        )
    }

    pub fn conversation(&self, board: &Board, sent: &[Sent], id: &str, now: u64) -> Value {
        let session = board.session(id);
        let mut tail = Vec::new();
        for request in board
            .requests
            .iter()
            .filter(|request| own(&request.session) == own(id))
        {
            tail.extend(asking::rows(board, request, true));
        }
        let ended = board.closed.as_deref().unwrap_or("This session has ended");
        tail.extend(session.map_or_else(
            || vec![json!({"id": "now", "text": ended, "as": "quiet"})],
            ending,
        ));
        let (rows, start) = self.said(session, sent, id, now, &tail);
        if rows.is_empty() && session.is_none() {
            let empty = board
                .closed
                .as_deref()
                .unwrap_or("This session has ended. It is no longer on your PC's list.");
            return json!({"title": "Session", "empty": empty});
        }
        let glimpse = session
            .filter(|_| start.is_none())
            .map(|session| self.glimpse(session));
        let rows = glimpse
            .into_iter()
            .flatten()
            .chain(rows)
            .chain(tail)
            .collect::<Vec<_>>();
        json!({
            "title": session.map_or("Session", Session::name),
            "note": session.map(|session| joined(&[&session.agent, &session.model, &session.project])),
            "about": about(id),
            "rows": rows,
            "earlier": start.filter(|start| *start > 0).map(|start| json!({"session": id, "before": start})),
            "buttons": session.map(|session| json!([{"title": "About this session", "icon": "info", "open": {"about": session.id}}])),
            "now": session.is_some_and(|session| session.section() == Section::Working),
        })
    }

    fn said(
        &self,
        session: Option<&Session>,
        sent: &[Sent],
        id: &str,
        now: u64,
        tail: &[Value],
    ) -> (Vec<Value>, Option<u64>) {
        let mut kept = self.kept.lock().unwrap();
        let kept = kept.entry(own(id).to_owned()).or_default();
        kept.looked = Instant::now();
        if let Some(path) = session
            .and_then(|session| session.record.as_ref())
            .filter(|path| readable(path))
        {
            let known = kept.record.take().filter(|(known, _)| known == path);
            let read = match &known {
                Some((_, part)) => transcript::after(path, part.end),
                None => transcript::before(path, None),
            };
            let mut part = known.map(|(_, part)| part).unwrap_or_default();
            match read {
                Ok(new) => part.join(new),
                Err(error) => eprintln!("A conversation could not be read: {error}"),
            }
            kept.record = Some((path.clone(), part));
        }
        let Some((_, part)) = kept
            .record
            .as_mut()
            .filter(|(_, part)| !part.entries.is_empty())
        else {
            return (
                chunks(id, &[], sent, now)
                    .into_iter()
                    .flat_map(|chunk| chunk.rows)
                    .collect(),
                None,
            );
        };
        let from = part
            .entries
            .iter()
            .find_map(|entry| entry.at)
            .filter(|_| part.start > 0)
            .unwrap_or_default();
        let sent = sent
            .iter()
            .filter(|sent| sent.at >= from)
            .cloned()
            .collect::<Vec<_>>();
        let room = self
            .room()
            .saturating_sub(tail.iter().map(|row| row.to_string().len() + 1).sum());
        let (rows, start) = fit(chunks(id, &part.entries, &sent, now), part.start, room);
        part.entries.retain(|entry| entry.id >= start);
        part.start = start;
        (rows, Some(start))
    }

    pub fn hidden(&self, session: &Session) -> Value {
        let mut rows = step_rows(&self.detail(session));
        rows.truncate(rows.len().saturating_sub(STEPS_SHOWN));
        json!({"title": counted(rows.len(), "step", "steps"), "rows": rows})
    }

    fn glimpse(&self, session: &Session) -> Vec<Value> {
        if !session.followed {
            return vec![json!({
                "id": "unread",
                "text": "With Beacon running on your PC you can read here what was said.",
                "as": "quiet",
            })];
        }
        let detail = self.detail(session);
        let last = [
            field(&detail, "last_message", LONGEST_SAID),
            session.last.clone(),
        ];
        let mut rows = last
            .into_iter()
            .find(|last| !last.is_empty())
            .map(|last| json!({"id": "last", "text": last, "as": "markdown", "from": "other"}))
            .into_iter()
            .collect::<Vec<_>>();
        let all = step_rows(&detail);
        let hidden = all.len().saturating_sub(STEPS_SHOWN);
        if hidden > 0 {
            rows.push(json!({
                "id": "more",
                "title": format!("Show earlier ({hidden})"),
                "tone": "muted",
                "here": true,
                "open": {"session": session.id, "hidden": true},
            }));
        }
        if all.is_empty() {
            rows.push(json!({"id": "none", "text": "No steps yet.", "as": "quiet"}));
        }
        rows.extend(all.into_iter().skip(hidden));
        rows
    }
}

fn ending(session: &Session) -> Vec<Value> {
    let mut rows = Vec::new();
    let is_working = session.section() == Section::Working;
    let stop = json!({
        "title": "Stop",
        "icon": "pause",
        "press": {"act": "stop", "session": session.id},
        "guarded": true,
    });
    if is_working || session.stops {
        rows.push(json!({
            "id": "now",
            "title": if session.doing.is_empty() { state_words(&session.state) } else { session.doing.clone() },
            "icon": "bolt",
            "tone": tone(&session.state),
            "buttons": session.stops.then(|| json!([stop])),
        }));
    } else if session.state == "error" {
        rows.push(json!({"id": "now", "title": session.error, "icon": "bell", "tone": "danger"}));
        rows.retain(|_| !session.error.is_empty());
    }
    let note = match session.route {
        Some(Route::Resume) => "Continues in Lattice on your PC",
        Some(Route::Reopen) => "Continues in a new window on your PC",
        Some(Route::Say | Route::Prompt) if is_working => {
            "The agent reads it when it finishes this turn"
        }
        None if !session.rests() => {
            "To message this agent while it works, run it in Lattice on your PC."
        }
        _ => "",
    };
    if session.route.is_some() {
        rows.push(json!({
            "id": "message",
            "write": {"hint": "Message", "lines": 1, "send": "Send", "press": {"act": "say", "session": session.id}},
            "most": LONGEST_MESSAGE,
            "keep": true,
            "about": about(&session.id),
        }));
    }
    if !note.is_empty() {
        rows.push(json!({"id": "note", "text": note, "as": "quiet"}));
    }
    rows
}
