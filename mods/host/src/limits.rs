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
    view Bytes MEGABYTE, "Maximum view size. Set this to the size the app can forward";
    answer Milliseconds 15 * SECOND, "Time to wait for a mod to respond";
    off Milliseconds 5 * SECOND, "Time allowed for a disabled mod to undo its changes and exit";
    start Milliseconds 3 * SECOND, "Startup timeout before a key press fails";
    close Milliseconds 5 * SECOND, "Time to wait for programs to exit when the host closes";
    pause_first Milliseconds SECOND, "Initial retry delay. The delay doubles after each failure";
    pause_longest Milliseconds MINUTE, "Maximum retry delay";
    pause_reset Milliseconds MINUTE, "Runtime needed to reset the retry delay to its initial value";
    unread Count 256, "Unread lines before the host pauses topic delivery or mods wait for the host";
    deaf Count 4096, "Unread lines before the host stops a mod that keeps requesting data without reading replies";
    views Count 30, "Views per widget per second. The latest view is always delivered";
    linger Milliseconds 10 * SECOND, "Delay before stopping a mod with `starts: shown` after its last visible item disappears";
    away Milliseconds 2 * MINUTE, "Inactivity period before the app treats the user as away for notices with `away`";
    files Count 2000, "Maximum files per zip";
    bytes Bytes 4 * GIGABYTE, "Maximum total uncompressed size of a zip";
    kept Count 200, "Responses saved for messages with `once`";
    kept_for Milliseconds DAY, "How long the host keeps each response";
    names Count 5000, "Message ids retained after the corresponding responses expire";
    catalogue_again Milliseconds DAY, "Catalogue refresh interval while a mod from that catalogue is enabled";
    page Bytes 8 * MEGABYTE, "Maximum size of a catalogue, GitHub response or local app HTTP response";
    state Milliseconds SECOND, "Timeout for an HTTP state request";
    state_every Milliseconds SECOND, "State polling interval while a key is visible";
    idle Milliseconds 30 * SECOND, "Time without download progress before retrying";
    redirects Count 5, "Maximum redirects per request";
    tries Count 10, "Consecutive download attempts without progress";
    progress Milliseconds SECOND / 4, "Interval between download progress reports";
    settle Milliseconds SECOND / 10, "Delay before processing a batch of changes in the mods folder";
    busy Milliseconds 6 * SECOND, "How long to retry access to a folder held by another program";
    log Count 400, "Maximum characters per mod log line";
}

pub fn time(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds)
}
