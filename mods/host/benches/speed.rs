use graphite_mods::{App, Event, Host, Limits, Request};
use serde_json::{Map, Value, json};
use std::env;
use std::fs;
use std::io::{BufRead, Write, stdin, stdout};
use std::path::{Path, PathBuf};
use std::process::exit;
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

const SLOW_MACHINE: f64 = 3.0;
const FLOOD: Duration = Duration::from_secs(5);
const QUIET: Duration = Duration::from_secs(60);

fn be_a_mod() {
    let mut out = stdout();
    for line in stdin().lock().lines().map_while(Result::ok) {
        let message = serde_json::from_str::<Value>(&line).unwrap();
        if message["t"] != "ask" {
            continue;
        }
        if message["with"] == "flood" {
            let began = Instant::now();
            let mut number = 0;
            while began.elapsed() < FLOOD {
                while (number as f64) < began.elapsed().as_secs_f64() * 10_000.0 {
                    number += 1;
                    let view =
                        json!({"n": number, "rows": [{"title": "A row", "note": "x".repeat(200)}]});
                    writeln!(
                        out,
                        "{}",
                        json!({"t": "show", "widget": "last", "view": view})
                    )
                    .unwrap();
                }
                thread::sleep(Duration::from_millis(1));
            }
            writeln!(
                out,
                "{}",
                json!({"t": "answer", "id": message["id"], "value": number})
            )
            .unwrap();
        } else {
            writeln!(
                out,
                "{}",
                json!({"t": "answer", "id": message["id"], "value": null})
            )
            .unwrap();
        }
        out.flush().unwrap();
    }
}

#[cfg(windows)]
mod own {
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    use windows_sys::Win32::System::WindowsProgramming::QueryProcessCycleTime;

    fn cycles() -> u64 {
        let mut cycles = 0;
        unsafe { QueryProcessCycleTime(GetCurrentProcess(), &mut cycles) };
        cycles
    }

    pub struct Clock {
        cycles: u64,
        in_a_millisecond: f64,
    }

    impl Clock {
        pub fn start() -> Self {
            let (began, before) = (Instant::now(), cycles());
            while began.elapsed() < Duration::from_millis(200) {
                std::hint::spin_loop();
            }
            let now = cycles();
            Self {
                cycles: now,
                in_a_millisecond: (now - before) as f64 / 200.0,
            }
        }

        pub fn milliseconds(&self) -> f64 {
            (cycles() - self.cycles) as f64 / self.in_a_millisecond
        }
    }

    pub fn memory() -> f64 {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
        let size = size_of_val(&counters) as u32;
        let into = (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>();
        assert_ne!(
            unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), into, size) },
            0
        );
        counters.PrivateUsage as f64 / 1_048_576.0
    }
}

#[cfg(target_os = "linux")]
mod own {
    pub struct Clock(f64);

    fn used() -> f64 {
        let mut usage = unsafe { std::mem::zeroed::<libc::rusage>() };
        assert_eq!(
            unsafe { libc::getrusage(libc::RUSAGE_SELF, &raw mut usage) },
            0
        );
        [usage.ru_utime, usage.ru_stime]
            .iter()
            .map(|time| time.tv_sec as f64 * 1000.0 + time.tv_usec as f64 / 1000.0)
            .sum()
    }

    impl Clock {
        pub fn start() -> Self {
            Self(used())
        }

        pub fn milliseconds(&self) -> f64 {
            used() - self.0
        }
    }

    pub fn memory() -> f64 {
        std::fs::read_to_string("/proc/self/status")
            .unwrap()
            .lines()
            .find_map(|line| line.strip_prefix("RssAnon:"))
            .and_then(|line| line.split_whitespace().next()?.parse::<f64>().ok())
            .unwrap()
            / 1024.0
    }
}

struct Desk {
    host: Host,
    events: Receiver<(Instant, Event)>,
}

impl Desk {
    fn open(root: PathBuf) -> Self {
        let app = App {
            id: "desk".to_owned(),
            name: "Desk".to_owned(),
            catalogues: Vec::new(),
            limits: Limits {
                answer: 60_000,
                ..Limits::default()
            },
            ..App::default()
        };
        let (telling, events) = channel();
        let host = Host::open_in(root, app, move |event| {
            let _ = telling.send((Instant::now(), event));
        })
        .unwrap();
        host.send(Request::Start);
        Self { host, events }
    }

    fn wait<T>(&self, mut is: impl FnMut(Instant, Event) -> Option<T>) -> T {
        loop {
            let (at, event) = self.events.recv_timeout(Duration::from_secs(60)).unwrap();
            if let Some(found) = is(at, event) {
                return found;
            }
        }
    }

    fn first(&self) -> Instant {
        self.wait(|at, event| matches!(event, Event::Mods { .. }).then_some(at))
    }

    fn turn_on(&self, id: &str) {
        let agreed = self.wait(|_, event| match event {
            Event::Mods { mods, .. } => mods
                .into_iter()
                .find(|one| one.id == id && !one.fingerprint.is_empty())
                .map(|one| one.fingerprint),
            _ => None,
        });
        self.host.send(Request::Turn {
            mod_id: id.to_owned(),
            on: true,
            agreed,
        });
        self.press("");
    }

    fn start_press(&self, with: &str) {
        self.host.ask(
            1,
            Request::Press {
                mod_id: "dice".to_owned(),
                rest: Map::from_iter([("with".to_owned(), with.into())]),
            },
        );
    }

    fn press(&self, with: &str) -> Value {
        self.start_press(with);
        self.wait(|_, event| match event {
            Event::Answer { answer, .. } => {
                Some(serde_json::from_str(answer.unwrap().get()).unwrap())
            }
            _ => None,
        })
    }
}

fn put(root: &Path, id: &str) {
    let folder = root.join(id);
    fs::create_dir_all(&folder).unwrap();
    let name = format!("speed{}", env::consts::EXE_SUFFIX);
    fs::copy(env::current_exe().unwrap(), folder.join(&name)).unwrap();
    let text = json!({
        "name": id, "about": "Throws dice", "version": "1.0.0", "platforms": ["windows", "linux"],
        "run": name, "arguments": ["mod"],
        "keys": [{"id": "throw", "title": "Throw"}],
        "widgets": [{"id": "last", "name": "Last throw"}],
        "settings": [{"key": "sides", "title": "Sides"}],
    });
    fs::write(folder.join("mod.json"), text.to_string()).unwrap();
}

struct Report(bool);

impl Report {
    fn say(&mut self, what: &str, figure: f64, limit: f64, unit: &str) {
        let is_right = figure <= limit * SLOW_MACHINE;
        self.0 &= is_right;
        let words = match (is_right, figure <= limit) {
            (true, true) => "",
            (true, false) => "  over the limit, within the margin for a slow machine",
            _ => "  TOO MUCH",
        };
        println!("{what:<58} {figure:>8.2} {unit:<5} limit {limit}{words}");
    }
}

fn at(sorted: &[f64], part: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * part) as usize]
}

fn milliseconds(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

fn main() {
    if env::args().any(|one| one == "mod") {
        return be_a_mod();
    }
    let place =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("speed-{}", std::process::id()));
    let mut report = Report(true);

    let before = own::memory();
    let desk = Desk::open(place.join("none"));
    desk.first();
    thread::sleep(Duration::from_secs(1));
    report.say("memory with no mod on", own::memory() - before, 10.0, "MB");
    desk.host.close();

    let many = place.join("many");
    for number in 0..20 {
        put(&many, &format!("dice-{number}"));
    }
    let mut starts = (0..20)
        .map(|_| {
            let began = Instant::now();
            let desk = Desk::open(many.clone());
            let time = desk.first() - began;
            desk.host.close();
            milliseconds(time)
        })
        .collect::<Vec<_>>();
    starts.sort_by(f64::total_cmp);
    report.say(
        "open and start with 20 mods, middle of 20",
        at(&starts, 0.5),
        30.0,
        "ms",
    );
    report.say(
        "open and start with 20 mods, slowest of 20",
        at(&starts, 1.0),
        30.0,
        "ms",
    );

    let one = place.join("one");
    put(&one, "dice");
    let desk = Desk::open(one);
    desk.turn_on("dice");
    let mut presses = (0..2000)
        .map(|_| {
            let began = Instant::now();
            desk.press("");
            milliseconds(began.elapsed())
        })
        .collect::<Vec<_>>();
    presses.sort_by(f64::total_cmp);
    println!(
        "a press and its answer, middle of 2000: {:.3} ms",
        at(&presses, 0.5)
    );
    report.say(
        "a press and its answer, 95 of 100",
        at(&presses, 0.95),
        5.0,
        "ms",
    );

    let before = own::memory();
    let clock = own::Clock::start();
    desk.start_press("flood");
    let (mut views, mut last, mut most) = (0, Value::Null, before);
    let said = loop {
        let (_, event) = desk.events.recv_timeout(Duration::from_secs(60)).unwrap();
        most = most.max(own::memory());
        match event {
            Event::View { view, .. } => {
                views += 1;
                last = serde_json::from_str::<Value>(view.get()).unwrap()["n"].take();
            }
            Event::Answer { answer, .. } => {
                break serde_json::from_str::<Value>(answer.unwrap().get()).unwrap();
            }
            _ => {}
        }
    };
    while last != said {
        last = desk.wait(|_, event| match event {
            Event::View { view, .. } => {
                Some(serde_json::from_str::<Value>(view.get()).unwrap()["n"].take())
            }
            _ => None,
        });
        views += 1;
    }
    println!(
        "{said} views from the mod in {} s, the newest came last",
        FLOOD.as_secs()
    );
    println!("processor time for them: {:.0} ms", clock.milliseconds());
    report.say(
        "views a second in the app",
        f64::from(views - 1) / FLOOD.as_secs_f64(),
        30.0,
        "",
    );
    report.say("memory added by them at most", most - before, 10.0, "MB");

    thread::sleep(Duration::from_secs(2));
    let clock = own::Clock::start();
    thread::sleep(QUIET);
    report.say(
        "processor time in 60 quiet seconds, one mod on",
        clock.milliseconds(),
        10.0,
        "ms",
    );
    desk.host.close();

    fs::remove_dir_all(&place).unwrap();
    if !report.0 {
        exit(1);
    }
}
