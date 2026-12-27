use serde_json::Value;
use std::ptr::null;
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
const EPOCH: u64 = 11_644_473_600_000;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

pub fn list<'a>(from: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    from[key].as_array().into_iter().flatten()
}

pub fn clip(text: &str, most: usize) -> String {
    let mut clipped = text
        .chars()
        .filter(|letter| !letter.is_control() || matches!(letter, '\n' | '\t'))
        .take(most + 1)
        .collect::<String>();
    if let Some((at, _)) = clipped.char_indices().nth(most) {
        clipped.truncate(at);
        clipped.push('…');
    }
    clipped
}

pub fn field(from: &Value, key: &str, most: usize) -> String {
    from[key]
        .as_str()
        .map_or_else(String::new, |text| clip(text, most))
}

pub fn first_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

pub fn joined(parts: &[&str]) -> String {
    parts
        .iter()
        .copied()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn counted(count: usize, one: &str, more: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { more })
}

pub fn capitalised(key: &str) -> String {
    let words = key.replace(['-', '_'], " ");
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

pub fn folder_name(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
}

pub fn duration(millis: u64) -> String {
    match millis {
        ..10_000 => format!("{:.1}s", millis as f64 / 1_000.),
        10_000..MINUTE => format!("{}s", millis / 1_000),
        MINUTE..HOUR => format!("{}m{:02}s", millis / MINUTE, millis / 1_000 % 60),
        _ => format!("{}h{:02}m", millis / HOUR, millis / MINUTE % 60),
    }
}

pub fn read_time(stamp: &str) -> Option<u64> {
    let number = |from: usize, to: usize| stamp.get(from..to)?.parse::<u64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (years, months) = if month > 2 {
        (year, month - 3)
    } else {
        (year.checked_sub(1)?, month + 9)
    };
    let days = (365 * years + years / 4 - years / 100 + years / 400 + (153 * months + 2) / 5 + day)
        .checked_sub(719_469)?;
    let rest = stamp.get(19..)?;
    let fraction = rest.strip_prefix('.').map_or("", |rest| {
        &rest[..rest
            .find(|letter: char| !letter.is_ascii_digit())
            .unwrap_or(rest.len())]
    });
    let millis = format!("{:0<3}", fraction).get(..3)?.parse::<u64>().ok()?;
    Some(
        days * DAY
            + number(11, 13)? * HOUR
            + number(14, 16)? * MINUTE
            + number(17, 19)? * 1_000
            + millis,
    )
}

fn local(millis: u64) -> SYSTEMTIME {
    let ticks = (millis + EPOCH) * 10_000;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut world, mut here) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&file, &mut world);
        SystemTimeToTzSpecificLocalTime(null(), &world, &mut here);
    }
    here
}

fn written(format: impl Fn(*mut u16, i32) -> i32) -> String {
    let mut text = [0; 80];
    let length = format(text.as_mut_ptr(), text.len() as i32);
    String::from_utf16_lossy(&text[..length.saturating_sub(1).max(0) as usize])
}

pub fn clock(at: u64, now: u64) -> String {
    let when = local(at);
    let day = |time: &SYSTEMTIME| (time.wYear, time.wMonth, time.wDay);
    let time = written(|text, room| unsafe {
        GetTimeFormatEx(null(), TIME_NOSECONDS, &when, null(), text, room)
    });
    if day(&when) == day(&local(now)) {
        return time;
    }
    if day(&when) == day(&local(now.saturating_sub(DAY))) {
        return format!("Yesterday, {time}");
    }
    let pattern = wide("ddd d MMM");
    let date = written(|text, room| unsafe {
        GetDateFormatEx(null(), 0, &when, pattern.as_ptr(), text, room, null())
    });
    format!("{date}, {time}")
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_short() {
        let durations = [1_234, 45_000, 187_000, 7_500_000].map(duration);
        assert_eq!(durations, ["1.2s", "45s", "3m07s", "2h05m"]);
    }

    #[test]
    fn a_time_stamp_is_read_as_the_moment_it_names() {
        assert_eq!(read_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            read_time("2026-12-26T10:20:30.123Z"),
            Some(1_798_280_430_123)
        );
        assert_eq!(read_time("2024-02-29T00:00:00.5Z"), Some(1_709_164_800_500));
        assert_eq!(read_time("yesterday"), None);
    }

    #[test]
    fn a_time_is_said_with_its_day_only_when_that_is_another_one() {
        let noon = 1_798_286_400_000;
        let time = clock(noon, noon);
        assert!(!time.contains(','), "{time}");
        assert_eq!(clock(noon, noon + DAY), format!("Yesterday, {time}"));
        let old = clock(noon, noon + 5 * DAY);
        assert!(old.ends_with(&time) && old.len() > time.len() + 5, "{old}");
    }

    #[test]
    fn text_from_elsewhere_is_cut_and_cleaned() {
        assert_eq!(clip("idle\u{7}", 10), "idle");
        assert_eq!(clip("a\nb", 10), "a\nb");
        assert_eq!(clip("ééé", 2), "éé…");
        assert_eq!(first_line("\n  \n one \ntwo"), "one");
        assert_eq!(folder_name("C:\\work\\app\\"), "app");
        assert_eq!(capitalised("something_new"), "Something new");
    }
}
