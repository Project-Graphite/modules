use serde::{Deserialize, Serialize};
use std::fmt::Write;
use std::time::Duration;

macro_rules! limits {
    ($($name:ident $unit:ident $value:expr, $about:literal;)*) => {
        #[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
        #[serde(default)]
        pub struct Limits {
            $(pub $name: u64,)*
        }

        impl Default for Limits {
            fn default() -> Self {
                Self { $($name: $value,)* }
            }
        }

        impl Limits {
            pub fn table() -> String {
                let mut table = "| Name | Limit | Default |\n| --- | --- | --- |\n".to_owned();
                $(
                    let _ = writeln!(
                        table,
                        "| `{}` | {} | {} |",
                        stringify!($name),
                        $about,
                        Unit::$unit.say($value)
                    );
                )*
                table
            }
        }
    };
}

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;
const DAY: u64 = 24 * 60 * MINUTE;
const MEGABYTE: u64 = 1024 * 1024;
const GIGABYTE: u64 = 1024 * MEGABYTE;

enum Unit {
    Bytes,
    Milliseconds,
    Count,
}

impl Unit {
    fn say(&self, value: u64) -> String {
        match self {
            Self::Bytes => match value {
                GIGABYTE.. => format!("{value} bytes ({} GB)", value / GIGABYTE),
                _ => format!("{value} bytes ({} MB)", value / MEGABYTE),
            },
            Self::Milliseconds => match value {
                DAY.. => format!("{value} ms ({} day)", value / DAY),
                SECOND.. => format!("{value} ms ({} s)", value / SECOND),
                _ => format!("{value} ms"),
            },
            Self::Count => value.to_string(),
        }
    }
}

limits! {
    line Bytes 8 * MEGABYTE, "A line between the host and a mod";
    view Bytes MEGABYTE, "A view. Set it to what the app can really pass on";
    answer Milliseconds 15 * SECOND, "Waiting for an answer of a mod";
    off Milliseconds 5 * SECOND, "Waiting for a mod that is switched off to put things back, and then to end";
    start Milliseconds 3 * SECOND, "Waiting for a program to start before a press on it fails";
    close Milliseconds 5 * SECOND, "Waiting for the programs to end when the app closes the host";
    pause_first Milliseconds SECOND, "The first pause before something that failed is tried again. Each next one is twice as long";
    pause_longest Milliseconds MINUTE, "The longest of these pauses";
    pause_reset Milliseconds MINUTE, "A program that ran this long starts again after the first pause";
    unread Count 256, "Lines a mod has not read before topics wait, and lines the host has not read before mods wait";
    deaf Count 4096, "Lines a mod has not read before it is ended, because it asks and does not read the answers";
    views Count 30, "Views of one widget in a second. The newest always comes";
    linger Milliseconds 10 * SECOND, "A mod with `starts: shown` ends this long after nothing of it is shown";
    away Milliseconds 2 * MINUTE, "No input for this long means that nobody uses the PC. The app uses it for notices with `away`";
    files Count 2000, "Files in a zip";
    bytes Bytes 4 * GIGABYTE, "All files of a zip together, unpacked";
    kept Count 200, "Answers kept for texts with a `once`";
    kept_for Milliseconds DAY, "How long such an answer is kept";
    names Count 5000, "Names of such texts that are remembered after their answer is gone";
    catalogue_again Milliseconds DAY, "A catalogue is read again after this long while a mod from it is on";
    page Bytes 8 * MEGABYTE, "A catalogue, an answer of GitHub or an answer of an app over HTTP";
    state Milliseconds SECOND, "Waiting for the state of an app over HTTP";
    state_every Milliseconds SECOND, "How often that state is read while one of its keys is shown";
    idle Milliseconds 30 * SECOND, "A download that brings nothing for this long is tried again";
    redirects Count 5, "How often an address may lead to another one";
    tries Count 10, "Tries of a download in a row that bring nothing";
    progress Milliseconds SECOND / 4, "Pause between two reports of how far a download is";
    settle Milliseconds SECOND / 10, "Changes in the mods folder are read together after this long";
    busy Milliseconds 6 * SECOND, "How long a folder that another program holds is tried again";
    log Count 400, "Letters of a line of a mod in the log";
}

pub fn time(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds)
}
