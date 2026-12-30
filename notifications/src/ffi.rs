use crate::{Card, Change, Colours, Event, Settings, dismiss, example, show, start};
use std::ffi::{CStr, c_char};
use windows::core::PCWSTR;

type Heard = extern "system" fn(what: i32, tag: PCWSTR, button: PCWSTR, reply: PCWSTR);

const OPENED: i32 = 0;
const PRESSED: i32 = 1;
const CLOSED: i32 = 2;
const MOVED: i32 = 3;
const FAILED: i32 = 4;

fn text<'a>(text: *const c_char) -> Option<&'a str> {
    (!text.is_null())
        .then(|| unsafe { CStr::from_ptr(text) })?
        .to_str()
        .ok()
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[unsafe(no_mangle)]
extern "system" fn graphite_notifications_start(app: *const c_char, heard: Heard) -> bool {
    let Some(app) = text(app) else { return false };
    start(app, move |event| {
        let (what, tag, button, reply) = match event {
            Event::Opened { tag } => (OPENED, tag, String::new(), String::new()),
            Event::Pressed { tag, button, reply } => (PRESSED, tag, button, reply),
            Event::Closed { tag } => (CLOSED, tag, String::new(), String::new()),
            Event::Moved => (MOVED, String::new(), String::new(), String::new()),
            Event::Failed { why } => (FAILED, String::new(), String::new(), why),
        };
        let (tag, button, reply) = (wide(&tag), wide(&button), wide(&reply));
        heard(
            what,
            PCWSTR(tag.as_ptr()),
            PCWSTR(button.as_ptr()),
            PCWSTR(reply.as_ptr()),
        );
    });
    true
}

#[unsafe(no_mangle)]
extern "system" fn graphite_notifications_show(card: *const c_char) -> bool {
    let card = text(card).and_then(|card| serde_json::from_str::<Card>(card).ok());
    let read = card.is_some();
    if let Some(card) = card {
        show(card);
    }
    read
}

#[unsafe(no_mangle)]
extern "system" fn graphite_notifications_dismiss(tag: *const c_char) {
    if let Some(tag) = text(tag) {
        dismiss(tag);
    }
}

#[unsafe(no_mangle)]
extern "system" fn graphite_notifications_wear(colours: *const c_char) -> bool {
    text(colours)
        .and_then(|colours| serde_json::from_str::<Colours>(colours).ok())
        .map(Colours::wear)
        .is_some()
}

#[unsafe(no_mangle)]
extern "system" fn graphite_notifications_example() {
    example();
}

#[unsafe(no_mangle)]
extern "system" fn graphite_notifications_settings(into: *mut u8, room: usize) -> usize {
    let Ok(settings) = serde_json::to_vec(&Settings::load()) else {
        return 0;
    };
    if !into.is_null() && settings.len() <= room {
        unsafe { into.copy_from_nonoverlapping(settings.as_ptr(), settings.len()) };
    }
    settings.len()
}

#[unsafe(no_mangle)]
extern "system" fn graphite_notifications_change(change: *const c_char) -> bool {
    text(change)
        .and_then(|change| serde_json::from_str::<Change>(change).ok())
        .is_some_and(|change| Settings::change(|settings| settings.apply(change)).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Button, Tone};

    #[test]
    fn a_card_written_by_another_language_is_read_and_what_it_leaves_out_is_off() {
        let card = serde_json::from_str::<Card>(
            r#"{"tag":"call","tone":"asks","title":"Anna","lasts":true,"buttons":[{"id":"end","label":"Decline"}],"later":1}"#,
        )
        .unwrap();
        assert_eq!(
            card,
            Card {
                tag: "call".to_owned(),
                tone: Tone::Asks,
                title: "Anna".to_owned(),
                lasts: true,
                buttons: vec![Button {
                    id: "end".to_owned(),
                    label: "Decline".to_owned(),
                    replies: false,
                }],
                ..Card::default()
            }
        );
        assert!(!graphite_notifications_show(c"not a card".as_ptr()));
        assert!(!graphite_notifications_show(std::ptr::null()));
    }
}
