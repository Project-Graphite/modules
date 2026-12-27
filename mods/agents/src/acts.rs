use crate::asking::choice;
use crate::board::{Board, Request, Route, Session, own};
use crate::link::{BEACON, LATTICE, Refusal};
use crate::numbers::{ANSWERING, LONGEST_MESSAGE};
use crate::room::{GONE, Room};
use crate::talk::Sent;
use crate::words::{list, now_ms};
use serde_json::{Map, Value, json};
use std::io;
use std::path::Path;

fn message_in(text: &str) -> Result<&str, String> {
    if text.trim().is_empty() {
        Err("Write a message first")
    } else if text.trim_start().starts_with('!') {
        Err("Remove the leading ! to send this as a message instead of a command")
    } else if text.chars().count() > LONGEST_MESSAGE {
        return Err(format!(
            "A message can be at most {LONGEST_MESSAGE} characters"
        ));
    } else {
        Ok(text)
    }
    .map_err(str::to_owned)
}

pub fn answers(request: &Request, with: &Value, chosen: &Value) -> Option<Map<String, Value>> {
    request
        .questions
        .iter()
        .enumerate()
        .map(|(at, question)| {
            let is_picked = |option: &str| {
                with["option"] == option
                    || list(chosen, &choice(request, at)).any(|picked| picked == option)
            };
            let picked = question
                .options
                .iter()
                .map(String::as_str)
                .filter(|option| is_picked(option))
                .collect::<Vec<_>>();
            let is_enough = if question.many {
                !picked.is_empty()
            } else {
                picked.len() == 1
            };
            is_enough.then(|| (question.asked.clone(), picked.join(", ").into()))
        })
        .collect()
}

fn opened(result: io::Result<()>) -> Result<(), Refusal> {
    result.map_err(|error| {
        eprintln!("An agent could not be opened: {error}");
        "Could not launch the agent on your PC.".into()
    })
}

impl Room {
    pub fn press(&self, board: &Board, message: &Value) -> Result<Value, String> {
        let (with, chosen) = (&message["with"], &message["chosen"]);
        let text = message["text"].as_str().unwrap_or_default();
        let session = || {
            with["session"]
                .as_str()
                .and_then(|id| board.session(id))
                .ok_or(GONE)
        };
        let act = with["act"].as_str().unwrap_or_default();
        let done = match act {
            "allow" | "deny" | "deny_and_stop" | "answer" => {
                let said = self.decide(board, with, chosen, act)?;
                return Ok(json!({"say": said, "close": with["close"] == true}));
            }
            "say" => {
                let id = with["session"].as_str().unwrap_or_default();
                return match self.say(board, id, text) {
                    Err(Refusal::Later(why)) if message["once"].is_string() => {
                        Ok(json!({"later": why}))
                    }
                    Err(refusal) => Err(refusal.into()),
                    Ok(()) if self.is_open(id) => Ok(Value::Null),
                    Ok(()) => Ok("Sent".into()),
                };
            }
            "stop" => {
                let session = session()?;
                if !session.stops {
                    return Err("It had already stopped.".to_owned());
                }
                LATTICE.ask(&json!({"op": "interrupt", "id": session.own()}), ANSWERING)?;
                return Ok("Told it to stop".into());
            }
            "clear" => {
                BEACON.ask(&json!({"op": "acknowledge_finished"}), ANSWERING)?;
                return Ok(Value::Null);
            }
            "show" => {
                let session = Some(session()?)
                    .filter(|session| session.in_lattice)
                    .ok_or(GONE)?;
                LATTICE.ask(
                    &json!({"op": "open", "id": session.own(), "resume": false}),
                    ANSWERING,
                )?;
                "Opened in Lattice on your PC"
            }
            "seen" => {
                let session = Some(session()?)
                    .filter(|session| session.followed)
                    .ok_or(GONE)?;
                BEACON.ask(
                    &json!({"op": "acknowledge", "session_id": session.id}),
                    ANSWERING,
                )?;
                "Marked as seen"
            }
            "start" => {
                self.begin(board, chosen, text)?;
                "Started on your PC"
            }
            _ => return Err("Action not supported by Agents.".to_owned()),
        };
        Ok(json!({"say": done, "close": true}))
    }

    fn decide(
        &self,
        board: &Board,
        with: &Value,
        chosen: &Value,
        act: &str,
    ) -> Result<&'static str, String> {
        let request = board
            .requests
            .iter()
            .find(|request| with["request"] == request.id && with["session"] == request.session)
            .ok_or(GONE)?;
        let (decision, said) = match (act, request.kind.as_str()) {
            ("answer", "question") => {
                let answers = answers(request, with, chosen)
                    .filter(|answers| !answers.is_empty())
                    .ok_or("Answer every question first")?;
                (json!({"type": "answer", "answers": answers}), "Answered")
            }
            ("allow", "question") | ("answer", _) => {
                return Err("Beacon didn't allow that.".to_owned());
            }
            (act, kind) => (
                json!({"type": act}),
                match (act, kind) {
                    ("allow", "plan") => "Approved",
                    ("allow", _) => "Allowed",
                    ("deny", "plan") => "Rejected",
                    ("deny", "question") => "Dismissed",
                    _ => "Denied",
                },
            ),
        };
        self.answer_is(request.id, true);
        BEACON
            .ask(
                &json!({"op": "decide", "id": request.id, "decision": decision}),
                ANSWERING,
            )
            .inspect_err(|_| self.answer_is(request.id, false))?;
        Ok(said)
    }

    fn answer_is(&self, request: u64, given: bool) {
        let mut state = self.state();
        if given {
            state.answered.insert(request);
        } else {
            state.answered.remove(&request);
        }
        state.build();
        drop(state);
        self.look();
    }

    pub fn say(&self, board: &Board, id: &str, text: &str) -> Result<(), Refusal> {
        let text = message_in(text)?;
        let session = board
            .session(id)
            .ok_or_else(|| match (&board.closed, &board.problem) {
                (Some(why), _) => Refusal::Later(why.clone()),
                (None, Some(why)) => Refusal::No(why.clone()),
                (None, None) => GONE.into(),
            })?;
        let own = session.own();
        let at = now_ms();
        match session
            .route
            .ok_or("Send the prompt from the session's own app.")?
        {
            Route::Say => LATTICE
                .ask(&json!({"op": "say", "id": own, "text": text}), ANSWERING)
                .map(drop),
            Route::Prompt => BEACON
                .ask(
                    &json!({"op": "queue_prompt", "session_id": session.id, "text": text}),
                    ANSWERING,
                )
                .map(drop),
            Route::Resume => LATTICE
                .ask(
                    &json!({"op": "open", "id": own, "resume": true, "text": text, "quiet": true}),
                    ANSWERING,
                )
                .map(drop),
            Route::Reopen => self.reopen(session, text),
        }?;
        self.state().sent.push(Sent {
            at,
            session: own.to_owned(),
            text: text.to_owned(),
        });
        Ok(())
    }

    fn reopen(&self, session: &Session, text: &str) -> Result<(), Refusal> {
        let folder = session.folder.as_deref().unwrap_or_default();
        opened(self.state().programs.resume(
            &session.key,
            folder,
            own(&session.id),
            session.record.as_deref(),
            text,
        ))
    }

    fn begin(&self, board: &Board, chosen: &Value, text: &str) -> Result<(), Refusal> {
        let text = message_in(text)?;
        let is_picked = |key: &str, one: &str, count: usize| {
            list(chosen, key)
                .find_map(Value::as_str)
                .map_or(count == 1, |picked| picked == one)
        };
        let agent = board
            .agents
            .keys()
            .find(|agent| is_picked("agent", agent, board.agents.len()))
            .ok_or("Choose an agent first")?;
        let folder = board
            .folders
            .iter()
            .find(|folder| is_picked("folder", folder, board.folders.len()))
            .ok_or("Choose a folder first")?;
        if !Path::new(folder).is_dir() {
            return Err("That folder is no longer on your PC.".into());
        }
        if board.starts_in_lattice.contains(agent) {
            let request = json!({"op": "start", "agent": agent, "folder": folder, "text": text, "quiet": true});
            LATTICE.ask(&request, ANSWERING).map(drop)
        } else {
            opened(self.state().programs.start(agent, folder, text))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Question;

    fn request(questions: &[(&str, &[&str], bool)]) -> Request {
        Request {
            id: 8,
            session: "s1".to_owned(),
            kind: "question".to_owned(),
            tool: String::new(),
            preview: String::new(),
            is_part: false,
            plan: String::new(),
            questions: questions
                .iter()
                .map(|(text, options, many)| Question {
                    text: (*text).to_owned(),
                    asked: (*text).to_owned(),
                    options: options.iter().map(|option| (*option).to_owned()).collect(),
                    many: *many,
                })
                .collect(),
            at: None,
            until: None,
        }
    }

    #[test]
    fn answers_need_every_question_and_keep_the_order_of_the_options() {
        let request = request(&[
            ("Which?", &["A", "B", "C"], true),
            ("Sure?", &["Yes", "No"], false),
        ]);
        assert_eq!(
            answers(&request, &Value::Null, &json!({"8/0": ["C", "A"]})),
            None
        );
        assert_eq!(
            answers(
                &request,
                &Value::Null,
                &json!({"8/0": ["C", "A"], "8/1": ["Yes", "No"]})
            ),
            None
        );
        assert_eq!(
            answers(
                &request,
                &Value::Null,
                &json!({"8/0": ["C", "A"], "8/1": ["Maybe"]})
            ),
            None
        );
        assert_eq!(
            answers(
                &request,
                &Value::Null,
                &json!({"8/0": ["C", "A"], "8/1": ["No"]})
            )
            .map(Value::Object),
            Some(json!({"Which?": "A, C", "Sure?": "No"}))
        );
    }

    #[test]
    fn messages_that_would_do_harm_are_refused() {
        assert_eq!(message_in("Tests too"), Ok("Tests too"));
        assert!(message_in(" \n").is_err());
        assert!(message_in(" !del").is_err());
        assert!(message_in(&"x".repeat(LONGEST_MESSAGE)).is_ok());
        assert!(message_in(&"x".repeat(LONGEST_MESSAGE + 1)).is_err());
    }
}
