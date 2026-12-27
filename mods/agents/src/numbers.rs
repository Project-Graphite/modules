use std::time::Duration;

pub const VERSION: u32 = 1;

pub const LONGEST_MESSAGE: usize = 8_000;
pub const LONGEST_SAID: usize = 16_384;
pub const LONGEST_PLAN: usize = 60_000;
pub const LONGEST_PREVIEW: usize = 4_000;
pub const LONGEST_QUESTION: usize = 2_000;
pub const LONGEST_LINE: usize = 500;
pub const LONGEST_STEP: usize = 256;
pub const LONGEST_TITLE: usize = 120;
pub const LONGEST_GIST: usize = 160;
pub const LONGEST_NOTICE: usize = 1_000;
pub const LONGEST_SNAPSHOT: usize = 32 * 1024 * 1024;

pub const MESSAGES_AT_ONCE: usize = 30;
pub const SESSIONS_SHOWN: usize = 50;
pub const EARLIER_SHOWN: usize = 4;
pub const BUSY_SHOWN: usize = 3;
pub const STEPS_SHOWN: usize = 12;
pub const QUICK_ANSWERS: usize = 3;
pub const PLAN_LINES: usize = 12;
pub const PREVIEW_LINES: usize = 4;
pub const PREVIEW_CHARACTERS: usize = 240;
pub const SENT_KEPT: usize = 40;
pub const FOLDERS_KEPT: usize = 12;
pub const FOLDERS_OFFERED: usize = 30;

pub const NEARLY_USED: f64 = 80.;
pub const AGE_STEP: u64 = 10_000;

pub const VIEW: usize = 1_000_000;
pub const VIEW_SPARE: usize = 8 * 1024;
pub const READING: usize = 64 * 1024;
pub const BLOCK: u64 = 512 * 1024;
pub const REACH: u64 = 32 * 1024 * 1024;

pub const SILENCE: u64 = 30 * 60_000;
pub const CLOCK_DRIFT: u64 = 2 * 60_000;

pub const CONNECTING: Duration = Duration::from_secs(2);
pub const ANSWERING: Duration = Duration::from_secs(10);
pub const REFRESHING: Duration = Duration::from_secs(3);
pub const RECONNECTING: Duration = Duration::from_secs(5);
pub const KNOWING: Duration = Duration::from_secs(3);
pub const LINGERING: Duration = Duration::from_secs(10);
