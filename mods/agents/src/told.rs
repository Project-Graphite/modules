use crate::asking::about;
use crate::board::{Board, Session};
use crate::markdown::plain;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct Told {
    states: BTreeMap<String, String>,
    ended: BTreeMap<String, u64>,
    pub notices: Vec<Value>,
}

impl Told {
    pub fn hear(&mut self, board: &Board, on_screen: &BTreeSet<String>, tells: bool, now: u64) {
        let sessions = || {
            board
                .sessions
                .iter()
                .filter(|session| !session.hidden || board.asks(session))
        };
        let mut states = BTreeMap::new();
        for session in sessions() {
            let before = self.states.get(session.own());
            let was_busy = before.is_some_and(|before| {
                matches!(before.as_str(), "working" | "starting") || before.starts_with("needs_")
            });
            let has_stopped = session.is_stopped() && !session.in_view;
            if has_stopped && was_busy && tells && !session.background {
                self.ended.insert(
                    session.own().to_owned(),
                    session
                        .ended_at
                        .filter(|_| session.state != "stalled")
                        .unwrap_or(now),
                );
            }
            let waits = session.is_stopped() && session.in_view;
            let state = before.filter(|_| waits).unwrap_or(&session.state).clone();
            states.insert(session.own().to_owned(), state);
        }
        self.states = states;
        self.ended.retain(|id, _| {
            tells
                && !on_screen.contains(id)
                && sessions()
                    .any(|session| session.own() == id && session.is_stopped() && !session.in_view)
        });
        self.notices = self
            .ended
            .iter()
            .filter_map(|(id, at)| Some(notice(board.session(id)?, *at)))
            .collect();
    }
}

fn notice(session: &Session, at: u64) -> Value {
    let name = match session.name() {
        "Session" => "An agent",
        name => name,
    };
    let text = if session.state == "error" && !session.error.is_empty() {
        session.error.clone()
    } else {
        plain(&session.last).trim().to_owned()
    };
    let reply = json!({
        "title": "Reply",
        "press": {"act": "say", "session": session.id},
        "write": {"hint": "Message", "send": "Send"},
        "guarded": true,
    });
    json!({
        "id": format!("ended/{}/{at}", session.own()),
        "title": match session.state.as_str() {
            "error" => format!("{name} stopped with an error"),
            "stalled" => format!("{name} seems stuck"),
            _ => format!("{name} finished"),
        },
        "text": text,
        "icon": if session.state == "done" { "check" } else { "bell" },
        "open": {"session": session.id},
        "buttons": session.route.map(|_| reply).into_iter().collect::<Vec<_>>(),
        "about": about(&session.id),
        "away": true,
        "at": at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, state: &str) -> Session {
        Session {
            id: id.to_owned(),
            state: state.to_owned(),
            ..Session::default()
        }
    }

    fn told(told: &mut Told, sessions: Vec<Session>) -> Vec<String> {
        let board = Board {
            sessions,
            ..Board::default()
        };
        told.hear(&board, &BTreeSet::new(), true, 7);
        told.ended.keys().cloned().collect()
    }

    #[test]
    fn only_a_turn_that_just_ended_is_worth_telling() {
        let mut told_so_far = Told::default();
        let before = [
            ("a", "working"),
            ("b", "needs_permission"),
            ("c", "idle"),
            ("d", "working"),
            ("e", "working"),
            ("f", "working"),
        ];
        assert!(
            told(
                &mut told_so_far,
                before.map(|(id, state)| session(id, state)).into()
            )
            .is_empty()
        );
        let now = vec![
            session("a", "done"),
            session("b", "error"),
            session("c", "done"),
            Session {
                in_view: true,
                ..session("d", "done")
            },
            Session {
                background: true,
                ..session("e", "done")
            },
            session("f", "working"),
            session("new", "done"),
        ];
        assert_eq!(told(&mut told_so_far, now), ["a", "b"]);
    }

    #[test]
    fn a_turn_that_ends_in_view_is_told_once_nobody_looks() {
        let mut so_far = Told::default();
        let seen = |id: &str, state: &str| Session {
            in_view: true,
            ..session(id, state)
        };
        told(&mut so_far, vec![session("a", "working")]);
        assert!(told(&mut so_far, vec![seen("a", "done")]).is_empty());
        assert_eq!(told(&mut so_far, vec![session("a", "done")]), ["a"]);
        assert!(told(&mut so_far, vec![seen("a", "done")]).is_empty());
        assert!(told(&mut so_far, vec![session("a", "done")]).is_empty());
    }

    #[test]
    fn a_turn_that_was_marked_as_seen_is_not_told() {
        let mut so_far = Told::default();
        let seen = |state: &str| Session {
            in_view: true,
            ..session("a", state)
        };
        told(&mut so_far, vec![session("a", "working")]);
        told(&mut so_far, vec![seen("done")]);
        told(&mut so_far, vec![seen("idle")]);
        assert!(told(&mut so_far, vec![session("a", "idle")]).is_empty());
    }

    #[test]
    fn a_turn_says_when_it_ended_and_a_stuck_one_when_that_was_seen() {
        let mut so_far = Told::default();
        let at = |state: &str| Session {
            ended_at: Some(3),
            ..session(state, state)
        };
        let busy = ["done", "stalled"].map(|id| session(id, "working"));
        told(&mut so_far, busy.into());
        told(&mut so_far, vec![at("done"), at("stalled")]);
        let times = so_far.ended.into_values().collect::<Vec<_>>();
        assert_eq!(times, [3, 7]);
    }

    #[test]
    fn a_turn_read_on_the_screen_or_told_to_nobody_does_not_come_back() {
        let ended = |on_screen: &[&str], tells: bool| {
            let mut so_far = Told::default();
            told(&mut so_far, vec![session("a", "working")]);
            let board = Board {
                sessions: vec![session("a", "done")],
                ..Board::default()
            };
            let on_screen = on_screen.iter().map(|id| (*id).to_owned()).collect();
            so_far.hear(&board, &on_screen, tells, 7);
            so_far.hear(&board, &BTreeSet::new(), true, 8);
            so_far.ended.len()
        };
        assert_eq!(
            (ended(&["a"], true), ended(&[], false), ended(&[], true)),
            (0, 0, 1)
        );
    }
}
