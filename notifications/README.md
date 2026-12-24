![Notifications of three Graphite apps: a finished recording, a permission request with Allow and Deny, and an incoming call](.images/cards.png)

# graphite-notifications

The one kind of notification that every Project Graphite app shows on Windows, instead of Windows' own notifications. Lattice, Beacon, Duet and Slate use it, so a message looks and works the same whichever app sends it.

## What it does

- Shows a small card over other windows with the app's name, a title, text, a sign or picture, buttons and a reply field with ready answers.
- Stacks the cards of all apps in one place. The oldest is at the edge, and at most four show at once.
- Keeps one place, screen and time for all apps. Dragging a card moves every app's cards, also to another screen.
- Never moves a card while the pointer is on the stack, and ignores a click on a button that has only just appeared or moved, so a new card can't take a click meant for another.
- Waits while the PC is locked or its screen is off, and during a presentation. An urgent card, such as an incoming call, doesn't wait for a presentation.
- Shows in Do Not Disturb, so you can leave that on to silence Windows' own notifications.
- Follows the text size and the animation setting in Windows, and tells screen readers about each card.
- Uses nothing while no card shows: its thread starts with the first card and ends after the last.

## How long a card stays

| Card | Stays |
| --- | --- |
| A short result with nothing to press | As long as the settings say, 4 seconds at first |
| One that opens something or has buttons | At least 6 seconds, and longer the more text it has |
| One that `lasts`, such as a permission request | Until it is answered, closed or taken back by the app |

The pointer on a card keeps it open.

## Settings

All apps read and write `%LOCALAPPDATA%\Graphite\notifications.json`, and a change works at once in every app that is running.

| Name | Meaning | At first |
| --- | --- | --- |
| `place` | `top-start`, `top`, `top-end`, `bottom-start`, `bottom` or `bottom-end` | `bottom-end` |
| `across`, `down` | Distance from that edge | `16`, `16` |
| `screen` | The screen's device path, or empty for the one in use | empty |
| `seconds` | How long a short result stays | `4` |
| `games` | Whether cards show over full-screen games and videos | `true` |

Settings that a version doesn't know are kept. No app removes the file when it is uninstalled, because the others may still use it.

## Use it from Rust

```toml
graphite-notifications = { git = "https://github.com/Project-Graphite/modules", tag = "notifications/v0.2.0" }
```

```rust
use graphite_notifications::{Button, Card, Event, Tone, dismiss, show, start};

start("Beacon", |event| match event {
    Event::Pressed { tag, button, .. } => println!("{button} on {tag}"),
    Event::Opened { tag } => println!("open {tag}"),
    _ => {}
});
show(Card {
    tag: "request 7".to_owned(),
    tone: Tone::Asks,
    title: "duet needs permission".to_owned(),
    opens: true,
    lasts: true,
    buttons: vec![Button { id: "allow".to_owned(), label: "Allow".to_owned(), replies: false }],
    ..Card::default()
});
dismiss("request 7");
```

`start` is called once. The events arrive on the module's own thread. A card with the tag of one that already shows takes its place.

## Use it from another language

Each [release](https://github.com/Project-Graphite/modules/releases) has `graphite_notifications.dll` for 64-bit Windows. Text goes in as UTF-8 and comes back as UTF-16.

| Function | Does |
| --- | --- |
| `graphite_notifications_start(app, heard)` | Names the app and sets the function that hears events |
| `graphite_notifications_show(card)` | Shows a card written as JSON with the field names above |
| `graphite_notifications_dismiss(tag)` | Takes a card back |
| `graphite_notifications_example()` | Shows a card to look at and drag |
| `graphite_notifications_settings(into, room)` | Copies the settings as JSON and returns their length |
| `graphite_notifications_change(change)` | Saves a new `place`, `seconds` or `games` written as JSON, and leaves the rest as it is |

`heard(what, tag, button, reply)` gets `0` for opened, `1` for pressed, `2` for closed, `3` for moved and `4` for failed, with the reason in `reply`.

## How apps share the stack

Each card is a top-level window of the class `GraphiteNotification`. Its window properties `GraphiteSince`, `GraphiteTall`, `GraphiteLift`, `GraphiteScreen` and `GraphiteLasts` say when it came, how high it is, how far it is from the edge, which screen it is on and whether it waits for an answer. Every app reads the others' and places only its own, so no app depends on another. Changing the class or these properties breaks the shared stack with older versions.

## Develop

Run these in this folder:

```powershell
cargo fmt -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo run --example show -- Slate
```

The tests put their windows on a hidden desktop. The example shows cards on your screen. Both keep their settings in `target\data`.

The cards began as Slate's own messages.

## Licence

[MIT](LICENSE)
