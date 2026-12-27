use crate::api::Event;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

pub fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Waiting<T> {
    queue: VecDeque<T>,
    app_left: bool,
    over: bool,
}

pub struct Inbox<T> {
    waiting: Mutex<Waiting<T>>,
    filled: Condvar,
    emptied: Condvar,
    most: usize,
}

impl<T> Inbox<T> {
    pub fn new(most: u64) -> Self {
        Self {
            waiting: Mutex::new(Waiting {
                queue: VecDeque::new(),
                app_left: false,
                over: false,
            }),
            filled: Condvar::new(),
            emptied: Condvar::new(),
            most: most as usize,
        }
    }

    pub fn put(&self, one: T) {
        let mut waiting = locked(&self.waiting);
        if !waiting.over {
            waiting.queue.push_back(one);
            self.filled.notify_one();
        }
    }

    pub fn put_from_app(&self, one: T, last: bool) -> bool {
        let mut waiting = locked(&self.waiting);
        if waiting.app_left {
            return false;
        }
        waiting.app_left = last;
        waiting.queue.push_back(one);
        self.filled.notify_one();
        true
    }

    pub fn put_when_there_is_room(&self, one: T) -> bool {
        let mut waiting = self
            .emptied
            .wait_while(locked(&self.waiting), |waiting| {
                waiting.queue.len() >= self.most && !waiting.over
            })
            .unwrap_or_else(PoisonError::into_inner);
        if !waiting.over {
            waiting.queue.push_back(one);
            self.filled.notify_one();
        }
        !waiting.over
    }

    pub fn take(&self, until: Option<Instant>) -> Option<T> {
        let mut waiting = locked(&self.waiting);
        loop {
            if let Some(one) = waiting.queue.pop_front() {
                if waiting.queue.len() + 1 == self.most {
                    self.emptied.notify_all();
                }
                return Some(one);
            }
            waiting = match until {
                None => self
                    .filled
                    .wait(waiting)
                    .unwrap_or_else(PoisonError::into_inner),
                Some(until) => {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return None;
                    }
                    self.filled
                        .wait_timeout(waiting, left)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
            };
        }
    }

    pub fn is_empty(&self) -> bool {
        locked(&self.waiting).queue.is_empty()
    }

    pub fn end(&self) {
        let mut waiting = locked(&self.waiting);
        (waiting.app_left, waiting.over) = (true, true);
        waiting.queue.clear();
        self.emptied.notify_all();
    }
}

fn replaces(new: &Event, old: &Event) -> bool {
    match (new, old) {
        (Event::Mods { .. }, Event::Mods { .. })
        | (Event::Notices { .. }, Event::Notices { .. })
        | (Event::Wants { .. }, Event::Wants { .. }) => true,
        (Event::Lights { mod_id: new, .. }, Event::Lights { mod_id: old, .. }) => new == old,
        (
            Event::View {
                mod_id: new, place, ..
            },
            Event::View {
                mod_id: old,
                place: other,
                ..
            },
        ) => new == old && place == other,
        _ => false,
    }
}

#[derive(Default)]
struct Told {
    events: VecDeque<Event>,
    over: bool,
    left_out: usize,
}

pub struct Outbox {
    told: Mutex<Told>,
    filled: Condvar,
    most: usize,
}

impl Outbox {
    pub fn new(most: u64) -> Self {
        Self {
            told: Mutex::default(),
            filled: Condvar::new(),
            most: most as usize,
        }
    }

    pub fn tell(&self, event: Event) {
        let mut told = locked(&self.told);
        if let Event::Log { text } = event {
            if told.events.len() >= self.most {
                told.left_out += 1;
                return;
            }
            let text = match std::mem::take(&mut told.left_out) {
                0 => text,
                lines => format!("{text} ({lines} lines before this one were left out)"),
            };
            told.events.push_back(Event::Log { text });
        } else {
            let answered = told
                .events
                .iter()
                .rposition(|old| matches!(old, Event::Answer { .. }))
                .map_or(0, |at| at + 1);
            if let Some(at) =
                (answered..told.events.len()).find(|&at| replaces(&event, &told.events[at]))
            {
                told.events.remove(at);
            }
            told.events.push_back(event);
        }
        self.filled.notify_one();
    }

    pub fn end(&self) {
        let mut told = locked(&self.told);
        told.over = true;
        told.events.clear();
        self.filled.notify_one();
    }

    pub fn run(&self, heard: impl Fn(Event)) {
        loop {
            let mut told = self
                .filled
                .wait_while(locked(&self.told), |told| {
                    told.events.is_empty() && !told.over
                })
                .unwrap_or_else(PoisonError::into_inner);
            let Some(event) = told.events.pop_front() else {
                return;
            };
            drop(told);
            heard(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Place, json};
    use serde_json::json as value;
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn a_mod_waits_for_room_and_the_app_never_does() {
        let inbox = Arc::new(Inbox::new(2));
        let filling = inbox.clone();
        let filled = thread::spawn(move || {
            for number in 0..100 {
                assert!(filling.put_when_there_is_room(number));
            }
        });
        thread::sleep(Duration::from_millis(50));
        assert!(!filled.is_finished());
        assert!(inbox.put_from_app(1000, false) && inbox.put_from_app(1001, true));
        assert!(!inbox.put_from_app(1002, false));
        let taken = (0..102)
            .map(|_| inbox.take(None).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(taken.iter().filter(|&&one| one < 1000).count(), 100);
        filled.join().unwrap();
        assert_eq!(inbox.take(Some(Instant::now())), None);
        inbox.end();
        inbox.put(1);
        assert!(!inbox.put_when_there_is_room(2));
        assert!(inbox.is_empty());
    }

    #[test]
    fn an_app_that_is_slow_gets_the_newest_and_a_short_log() {
        let outbox = Outbox::new(3);
        let view = |place: &str, number: u32| Event::View {
            mod_id: "dice".to_owned(),
            place: Place::Widget(place.to_owned()),
            view: json(&number),
        };
        outbox.tell(view("a", 1));
        outbox.tell(view("b", 1));
        outbox.tell(view("a", 2));
        for number in 0..5 {
            outbox.tell(Event::Log {
                text: number.to_string(),
            });
        }
        let heard = Mutex::new(Vec::new());
        let taking = |event| {
            let mut heard = locked(&heard);
            heard.push(serde_json::to_string(&event).unwrap());
            if heard.len() == 3 {
                outbox.tell(Event::Log {
                    text: "last".to_owned(),
                });
            }
            if heard.len() == 4 {
                outbox.end();
            }
        };
        outbox.run(taking);
        assert_eq!(
            *locked(&heard),
            [
                r#"{"e":"view","mod":"dice","widget":"b","view":1}"#,
                r#"{"e":"view","mod":"dice","widget":"a","view":2}"#,
                r#"{"e":"log","text":"0"}"#,
                r#"{"e":"log","text":"last (4 lines before this one were left out)"}"#,
            ]
        );
    }

    #[test]
    fn what_was_told_before_an_answer_stays_before_it() {
        let outbox = Outbox::new(3);
        let wants = |topic: &str| Event::Wants {
            topics: [(topic.to_owned(), 1)].into(),
        };
        outbox.tell(wants("a"));
        outbox.tell(wants("b"));
        outbox.tell(Event::Answer {
            id: value!(1),
            answer: Ok(json(&())),
        });
        outbox.tell(wants("c"));
        outbox.tell(wants("d"));
        let last = serde_json::to_string(&wants("d")).unwrap();
        let heard = Mutex::new(Vec::new());
        outbox.run(|event| {
            let mut heard = locked(&heard);
            heard.push(serde_json::to_string(&event).unwrap());
            if heard.last() == Some(&last) {
                outbox.end();
            }
        });
        assert_eq!(
            *locked(&heard),
            [
                r#"{"e":"wants","topics":{"b":1}}"#,
                r#"{"e":"answer","id":1,"value":null}"#,
                r#"{"e":"wants","topics":{"d":1}}"#,
            ]
        );
    }
}
