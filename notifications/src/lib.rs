#![cfg(windows)]

mod attention;
mod colours;
mod ffi;
mod picture;
mod screens;
mod settings;
mod stack;

pub use colours::Colours;
pub use screens::{Screen, all as screens};
pub use settings::{Change, Place, Settings};

use serde::Deserialize;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;

const KEPT: usize = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    Done,
    Problem,
    #[default]
    News,
    Asks,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Card {
    pub tag: String,
    pub tone: Tone,
    pub title: String,
    pub text: String,
    pub image: Option<PathBuf>,
    pub opens: bool,
    pub lasts: bool,
    pub urgent: bool,
    pub buttons: Vec<Button>,
    pub choices: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Button {
    pub id: String,
    pub label: String,
    pub replies: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Opened {
        tag: String,
    },
    Pressed {
        tag: String,
        button: String,
        reply: String,
    },
    Closed {
        tag: String,
    },
    Moved,
    Failed {
        why: String,
    },
}

struct App {
    name: String,
    heard: Box<dyn Fn(Event) + Send + Sync>,
}

static APP: OnceLock<App> = OnceLock::new();

#[derive(Default)]
struct Queue {
    said: Vec<Card>,
    gone: Vec<String>,
    showing: bool,
}

impl Queue {
    fn say(&mut self, card: Card) {
        if !card.tag.is_empty() {
            self.said.retain(|older| older.tag != card.tag);
        }
        self.said.push(card);
        if self.said.len() > KEPT {
            self.said.remove(0);
        }
    }

    fn forget(&mut self, tag: &str) {
        self.said.retain(|card| card.tag != tag);
        if self.showing {
            self.gone.push(tag.to_owned());
        }
    }
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    said: Vec::new(),
    gone: Vec::new(),
    showing: false,
});

fn queue() -> MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn start(app: &str, heard: impl Fn(Event) + Send + Sync + 'static) {
    let _ = APP.set(App {
        name: app.to_owned(),
        heard: Box::new(heard),
    });
}

pub fn show(card: Card) {
    let Some(app) = APP.get() else { return };
    let mut queue = queue();
    queue.say(card);
    if !queue.showing {
        queue.showing = true;
        thread::spawn(|| stack::run(app));
    }
}

pub fn dismiss(tag: &str) {
    queue().forget(tag);
}

pub fn example() {
    show(Card {
        tag: "graphite example".to_owned(),
        title: "Notifications appear here".to_owned(),
        text: "Drag card to move notifications, even to another screen.".to_owned(),
        urgent: true,
        ..Card::default()
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(tag: &str, title: &str) -> Card {
        Card {
            tag: tag.to_owned(),
            title: title.to_owned(),
            ..Card::default()
        }
    }

    #[test]
    fn a_tag_holds_one_card_and_a_long_queue_forgets_its_oldest() {
        let mut queue = Queue::default();
        queue.say(card("mail", "One new"));
        queue.say(card("", "Saved"));
        queue.say(card("", "Saved"));
        queue.say(card("mail", "Two new"));
        let titles = |queue: &Queue| {
            queue
                .said
                .iter()
                .map(|card| card.title.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(titles(&queue), ["Saved", "Saved", "Two new"]);
        queue.forget("mail");
        assert_eq!(titles(&queue), ["Saved", "Saved"]);
        for number in 0..KEPT {
            queue.say(card("", &number.to_string()));
        }
        assert_eq!((queue.said.len(), &*queue.said[0].title), (KEPT, "0"));
    }
}
