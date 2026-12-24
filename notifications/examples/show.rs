use graphite_notifications::{Button, Card, Event, Settings, Tone, example, show, start};
use std::env::args;
use std::thread::sleep;
use std::time::Duration;

fn main() {
    let name = args().nth(1).unwrap_or_else(|| "Example".to_owned());
    start(&name, |event: Event| println!("{event:?}"));
    println!("{:?}", Settings::load());
    let button = |id: &str, label: &str, replies| Button {
        id: id.to_owned(),
        label: label.to_owned(),
        replies,
    };
    show(Card {
        tone: Tone::Done,
        title: "Recording saved".to_owned(),
        ..Card::default()
    });
    show(Card {
        tag: "7".to_owned(),
        tone: Tone::Asks,
        title: "duet needs permission".to_owned(),
        text: "Bash: cargo test --locked".to_owned(),
        opens: true,
        lasts: true,
        buttons: vec![
            button("allow", "Allow", false),
            button("deny", "Deny", false),
        ],
        ..Card::default()
    });
    show(Card {
        tag: "sms".to_owned(),
        title: "Anna".to_owned(),
        text: "The meeting moved to eight. Are you coming?".to_owned(),
        opens: true,
        buttons: vec![
            button("reply", "Reply", true),
            button("read", "Mark as read", false),
        ],
        choices: vec!["On my way".to_owned(), "I'll call you later".to_owned()],
        ..Card::default()
    });
    example();
    sleep(Duration::from_secs(60));
}
