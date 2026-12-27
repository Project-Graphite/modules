use crate::board::{Board, Request, Session};
use crate::markdown::plain;
use crate::numbers::{
    LONGEST_GIST, LONGEST_NOTICE, LONGEST_PREVIEW, PLAN_LINES, PREVIEW_CHARACTERS, PREVIEW_LINES,
    QUICK_ANSWERS,
};
use crate::pages::state_words;
use crate::words::{clip, first_line, joined};
use serde_json::{Value, json};

const PART: &str = "Some details are missing here. Review the full request in Beacon on your PC.";

fn asks(request: &Request) -> &'static str {
    match request.kind.as_str() {
        "question" => "Has a question",
        "plan" => "Plan to approve",
        _ => "Needs permission",
    }
}

fn gist(request: &Request) -> String {
    match request.kind.as_str() {
        "question" => {
            let question = request
                .questions
                .first()
                .map_or("", |question| &question.text);
            clip(plain(question).trim(), LONGEST_GIST)
        }
        "plan" => clip(first_line(&plain(&request.plan)), LONGEST_GIST),
        _ => {
            let tool = if request.tool.is_empty() {
                "Tool"
            } else {
                &request.tool
            };
            let gist = clip(&format!("{tool}: {}", request.preview), LONGEST_NOTICE);
            if request.is_part {
                format!("{gist}\n{PART}")
            } else {
                gist
            }
        }
    }
}

fn cut(text: &str, lines: usize, characters: usize) -> Option<String> {
    let begin = text.lines().take(lines).collect::<Vec<_>>().join("\n");
    let short = clip(&begin, characters);
    if short != begin {
        return Some(short);
    }
    (text.lines().count() > lines).then(|| format!("{begin}\n…"))
}

fn act(request: &Request, act: &str) -> Value {
    json!({"act": act, "request": request.id, "session": request.session})
}

fn button(title: &str, request: &Request, what: &str) -> Value {
    json!({"title": title, "press": act(request, what), "guarded": true})
}

fn decisions(request: &Request, agent: &str) -> Vec<Value> {
    let (yes, no) = match request.kind.as_str() {
        "question" => {
            let mut send = button("Send answer", request, "answer");
            send["strong"] = true.into();
            return vec![send, button("Dismiss", request, "deny")];
        }
        "plan" => ("Approve plan", "Reject"),
        _ => ("Allow", "Deny"),
    };
    let mut allow = button(yes, request, "allow");
    allow["strong"] = true.into();
    let mut stop = button("Deny and stop", request, "deny_and_stop");
    stop["danger"] = true.into();
    stop["confirm"] = format!("Deny and stop {agent}? This ends the current turn.").into();
    vec![allow, button(no, request, "deny"), stop]
}

fn body(request: &Request, is_whole: bool) -> Vec<Value> {
    let id = format!("request/{}", request.id);
    match request.kind.as_str() {
        "question" => request
            .questions
            .iter()
            .enumerate()
            .flat_map(|(at, question)| {
                let from = question
                    .options
                    .iter()
                    .map(|option| json!({"id": option, "title": plain(option)}))
                    .collect::<Vec<_>>();
                let many = question.many.then(
                    || json!({"id": format!("{id}/{at}/any"), "text": "Select all that apply", "as": "quiet"}),
                );
                [json!({"id": format!("{id}/{at}"), "text": question.text, "as": "markdown"})]
                    .into_iter()
                    .chain(many)
                    .chain([json!({
                        "id": format!("{id}/{at}/options"),
                        "choose": {"id": choice(request, at), "many": question.many, "from": from},
                    })])
            })
            .collect(),
        kind => {
            let (text, look, more, (lines, characters)) = if kind == "plan" {
                let most = (PLAN_LINES, LONGEST_PREVIEW);
                (&request.plan, "markdown", "Read the whole plan", most)
            } else {
                let most = (PREVIEW_LINES, PREVIEW_CHARACTERS);
                (&request.preview, "code", "Show all", most)
            };
            let begin = cut(text, lines, characters).filter(|_| !is_whole);
            let what = format!("{id}/what");
            let line = begin.is_some().then(|| {
                json!({
                    "id": format!("{id}/more"),
                    "title": more,
                    "tone": "muted",
                    "here": what,
                    "open": {"request": request.id, "session": request.session, "text": true},
                })
            });
            let part = request
                .is_part
                .then(|| json!({"id": format!("{id}/part"), "text": PART, "as": "quiet"}));
            [json!({"id": what, "text": begin.as_ref().unwrap_or(text), "as": look})]
                .into_iter()
                .chain(line)
                .chain(part)
                .collect()
        }
    }
}

pub fn choice(request: &Request, question: usize) -> String {
    format!("{}/{question}", request.id)
}

pub fn rows(board: &Board, request: &Request, is_inside: bool) -> Vec<Value> {
    let session = board.session(&request.session);
    let id = format!("request/{}", request.id);
    let agent = session.map_or("the agent", |session| &session.agent);
    let who = session.map_or(String::new(), |session| {
        if is_inside {
            String::new()
        } else {
            joined(&[session.name(), &session.agent])
        }
    });
    let mut head = json!({
        "id": id,
        "title": if request.kind == "tool" && !request.tool.is_empty() {
            format!("{}: {}", asks(request), request.tool)
        } else {
            asks(request).to_owned()
        },
        "sub": who,
        "at": request.at,
        "icon": "bell",
        "tone": "accent",
    });
    if let Some(session) = session.filter(|_| !is_inside) {
        head["open"] = json!({"session": session.id});
    }
    let mut rows = vec![head];
    rows.extend(body(request, false));
    rows.push(json!({
        "id": format!("{id}/decide"),
        "title": match request.kind.as_str() {
            "question" => "Your answer",
            "plan" => "Approve this plan?",
            _ => "Allow this?",
        },
        "buttons": decisions(request, agent),
    }));
    rows
}

pub fn text(request: &Request) -> Value {
    json!({"title": asks(request), "rows": body(request, true)})
}

pub fn whole(board: &Board, request: &Request) -> Value {
    let session = board.session(&request.session);
    let mut buttons = decisions(
        request,
        session.map_or("the agent", |session| &session.agent),
    );
    for button in &mut buttons {
        button["press"]["close"] = true.into();
    }
    json!({
        "title": if request.kind == "plan" { "Plan" } else { asks(request) },
        "note": session.map_or_else(String::new, |session| joined(&[session.name(), &session.agent])),
        "rows": body(request, true),
        "buttons": buttons,
    })
}

pub fn about(session: &str) -> String {
    format!("session/{}", crate::board::own(session))
}

pub fn notice(request: &Request, session: Option<&Session>) -> Value {
    let buttons = match (request.kind.as_str(), request.questions.as_slice()) {
        ("tool", _) => decisions(request, "").into_iter().take(2).collect(),
        ("question", [question]) if !question.many && question.options.len() <= QUICK_ANSWERS => {
            let answer = |option: &String| {
                let mut answer = button(&plain(option), request, "answer");
                answer["press"]["option"] = option.as_str().into();
                answer
            };
            question.options.iter().map(answer).collect()
        }
        _ => Vec::new(),
    };
    let name = session.map_or("An agent", Session::name);
    let mut notice = json!({
        "id": format!("request/{}/{}", request.id, request.at.unwrap_or_default()),
        "title": format!("{name}: {}", asks(request).to_lowercase()),
        "text": gist(request),
        "icon": "bell",
        "open": match session {
            Some(session) => json!({"session": session.id}),
            None => json!({"request": request.id, "session": request.session}),
        },
        "buttons": buttons,
        "about": about(&request.session),
        "away": true,
    });
    if let Some(until) = request.until {
        notice["until"] = until.into();
    }
    notice
}

pub fn needs_you(session: &Session) -> Value {
    json!({
        "id": format!("needs/{}", session.own()),
        "title": format!("{}: {}", session.name(), state_words(&session.state).to_lowercase()),
        "text": session.doing,
        "icon": "bell",
        "open": {"session": session.id},
        "about": about(&session.id),
        "away": true,
    })
}
