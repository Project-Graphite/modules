use crate::api::{Json, json};
use crate::limits::Limits;
use crate::store;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Line {
    name: String,
    at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<Json>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    gone: bool,
}

pub struct Sent {
    file: PathBuf,
    names: HashMap<String, Line>,
    order: VecDeque<String>,
    written: usize,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

pub fn unsure() -> Json {
    json(&json!({"unsure": true}))
}

impl Sent {
    pub fn open(file: PathBuf) -> io::Result<Self> {
        let mut sent = Self {
            file,
            names: HashMap::new(),
            order: VecDeque::new(),
            written: 0,
        };
        let text = match fs::read_to_string(&sent.file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            read => read?,
        };
        for line in text.lines() {
            if let Ok(line) = serde_json::from_str(line) {
                sent.keep(line);
            }
        }
        Ok(sent)
    }

    fn keep(&mut self, line: Line) {
        self.written += 1;
        let name = line.name.clone();
        if line.gone {
            self.names.remove(&name);
            self.order.retain(|other| *other != name);
        } else if self.names.insert(name.clone(), line).is_none() {
            self.order.push_back(name);
        }
    }

    pub fn look(&self, name: &str, limits: &Limits) -> Option<Result<Json, String>> {
        let line = self.names.get(name)?;
        let fresh = line.at + limits.kept_for > now();
        Some(match (&line.value, &line.error) {
            (Some(value), _) if fresh => Ok(value.clone()),
            (_, Some(why)) if fresh => Err(why.clone()),
            _ => Ok(unsure()),
        })
    }

    fn add(&mut self, line: Line, safely: bool) -> io::Result<()> {
        let mut text = serde_json::to_vec(&line)?;
        text.push(b'\n');
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut file = File::options().create(true).append(true).open(&self.file)?;
        file.write_all(&text)?;
        if safely {
            file.sync_data()?;
        }
        self.keep(line);
        Ok(())
    }

    pub fn ask(&mut self, name: &str) -> io::Result<()> {
        let line = Line {
            name: name.to_owned(),
            at: now(),
            value: None,
            error: None,
            gone: false,
        };
        self.add(line, true)
    }

    pub fn answer(
        &mut self,
        name: &str,
        answer: &Result<Json, String>,
        limits: &Limits,
    ) -> io::Result<()> {
        let line = Line {
            name: name.to_owned(),
            at: now(),
            value: answer.as_ref().ok().cloned(),
            error: answer.as_ref().err().cloned(),
            gone: false,
        };
        self.add(line, false)?;
        self.tidy(limits)
    }

    pub fn forget(&mut self, name: &str) -> io::Result<()> {
        let line = Line {
            name: name.to_owned(),
            at: now(),
            value: None,
            error: None,
            gone: true,
        };
        self.add(line, false)
    }

    fn tidy(&mut self, limits: &Limits) -> io::Result<()> {
        while self.order.len() as u64 > limits.names {
            if let Some(name) = self.order.pop_front() {
                self.names.remove(&name);
            }
        }
        let old = self.order.len().saturating_sub(limits.kept as usize);
        for name in self.order.iter().take(old) {
            if let Some(line) = self.names.get_mut(name) {
                (line.value, line.error) = (None, None);
            }
        }
        if (self.written as u64) < limits.names * 2 {
            return Ok(());
        }
        let mut text = Vec::new();
        for name in &self.order {
            serde_json::to_writer(&mut text, &self.names[name])?;
            text.push(b'\n');
        }
        self.written = self.order.len();
        store::write(&self.file, &text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_remembered_longer_than_its_answer_and_over_a_restart() {
        let file = std::env::temp_dir().join(format!("graphite-sent-{}", std::process::id()));
        let _ = fs::remove_file(&file);
        let limits = Limits {
            kept: 2,
            names: 4,
            ..Limits::default()
        };
        let said = |look: Option<Result<Json, String>>| {
            look.map(|answer| answer.map(|value| value.get().to_owned()))
        };
        let mut sent = Sent::open(file.clone()).unwrap();
        assert!(sent.look("a", &limits).is_none());
        sent.ask("a").unwrap();
        assert_eq!(
            said(sent.look("a", &limits)),
            Some(Ok(r#"{"unsure":true}"#.to_owned()))
        );
        sent.answer("a", &Ok(json(&"Sent")), &limits).unwrap();
        sent.ask("lost").unwrap();
        sent.ask("early").unwrap();
        sent.forget("early").unwrap();
        let mut sent = Sent::open(file.clone()).unwrap();
        assert_eq!(
            said(sent.look("a", &limits)),
            Some(Ok(r#""Sent""#.to_owned()))
        );
        assert_eq!(
            said(sent.look("lost", &limits)),
            Some(Ok(r#"{"unsure":true}"#.to_owned()))
        );
        assert!(sent.look("early", &limits).is_none());
        for name in ["b", "c"] {
            sent.ask(name).unwrap();
            sent.answer(name, &Err("No".to_owned()), &limits).unwrap();
        }
        assert_eq!(
            said(sent.look("a", &limits)),
            Some(Ok(r#"{"unsure":true}"#.to_owned()))
        );
        assert_eq!(said(sent.look("c", &limits)), Some(Err("No".to_owned())));
        for name in ["d", "e", "f"] {
            sent.ask(name).unwrap();
            sent.answer(name, &Ok(json(&1)), &limits).unwrap();
        }
        assert!(sent.look("a", &limits).is_none());
        assert_eq!(
            fs::read_to_string(&file).unwrap().lines().count(),
            sent.written
        );
        let past = Limits {
            kept_for: 0,
            ..limits
        };
        assert_eq!(
            said(sent.look("f", &past)),
            Some(Ok(r#"{"unsure":true}"#.to_owned()))
        );
        fs::remove_file(file).unwrap();
    }
}
