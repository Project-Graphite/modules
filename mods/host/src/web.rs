use crate::limits::{Limits, time};
use crate::manifest::port;
use crate::print::Sum;
use serde_json::Value;
use std::fs::File;
use std::io::{self, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use ureq::http::{Response, header};
use ureq::tls::TlsConfig;
use ureq::{Agent, Body};

pub const OFFLINE: &str = "Check the internet connection";
pub const NOTHING: &str = "Nothing is there";

pub struct Wanted {
    pub name: String,
    pub address: String,
    pub sha256: String,
    pub size: u64,
}

pub fn secure(address: &str) -> bool {
    address.starts_with("https://") || (cfg!(debug_assertions) && on_this_pc(address))
}

fn on_this_pc(address: &str) -> bool {
    address
        .strip_prefix("http://127.0.0.1:")
        .is_some_and(|rest| {
            rest.split('/')
                .next()
                .is_some_and(|port| port.parse::<u16>().is_ok())
        })
}

pub struct Web {
    limits: Arc<Limits>,
    agent: OnceLock<Agent>,
}

impl Web {
    pub fn new(limits: Arc<Limits>) -> Self {
        Self {
            limits,
            agent: OnceLock::new(),
        }
    }

    #[expect(deprecated, reason = "only its lack of post-quantum algorithms is")]
    fn agent(&self) -> &Agent {
        self.agent.get_or_init(|| {
            let idle = Some(time(self.limits.idle));
            Agent::config_builder()
                .tls_config(
                    TlsConfig::builder()
                        .unversioned_rustls_crypto_provider(Arc::new(
                            rustls::crypto::ring::default_provider(),
                        ))
                        .build(),
                )
                .timeout_connect(idle)
                .timeout_recv_response(idle)
                .timeout_per_read(idle)
                .max_redirects(0)
                .max_redirects_will_error(false)
                .http_status_as_error(false)
                .user_agent("graphite-mods")
                .build()
                .into()
        })
    }

    fn open(&self, address: &str, range: Option<u64>) -> Result<Response<Body>, String> {
        let mut address = address.to_owned();
        for _ in 0..=self.limits.redirects {
            if !secure(&address) {
                return Err(format!(
                    "{address} does not start with https://, so it is not read"
                ));
            }
            let mut call = self.agent().get(&address);
            if let Some(from) = range {
                call = call.header(header::RANGE, format!("bytes={from}-"));
            }
            let answer = call.call().map_err(|_| OFFLINE.to_owned())?;
            if !answer.status().is_redirection() {
                return Ok(answer);
            }
            let next = answer
                .headers()
                .get(header::LOCATION)
                .and_then(|next| next.to_str().ok())
                .ok_or("The address leads nowhere")?;
            address = match next.strip_prefix('/') {
                Some(path) => {
                    let origin = address.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
                    format!("{origin}/{path}")
                }
                None => next.to_owned(),
            };
        }
        Err("The address leads from one place to the next and never ends".to_owned())
    }

    pub fn page(&self, address: &str) -> Result<Vec<u8>, String> {
        let mut answer = self.open(address, None)?;
        match answer.status().as_u16() {
            200 => answer
                .body_mut()
                .with_config()
                .limit(self.limits.page)
                .read_to_vec()
                .map_err(|_| OFFLINE.to_owned()),
            404 => Err(NOTHING.to_owned()),
            403 | 429 => {
                Err("The site takes no more questions for now. Try again in an hour".to_owned())
            }
            code => Err(format!("The site answered {code}")),
        }
    }

    fn piece(
        &self,
        wanted: &Wanted,
        file: &mut File,
        sum: &mut Sum,
        done: &mut u64,
        told: &impl Fn(u64) -> bool,
    ) -> Result<(), Broken> {
        let answer = self
            .open(&wanted.address, (*done > 0).then_some(*done))
            .map_err(|why| {
                if why == OFFLINE {
                    Broken::Off
                } else {
                    Broken::Told(why)
                }
            })?;
        match answer.status().as_u16() {
            206 => {}
            200 => {
                file.set_len(0).map_err(unsaved(wanted))?;
                io::Seek::rewind(file).map_err(unsaved(wanted))?;
                (*sum, *done) = (Sum::default(), 0);
            }
            404 => {
                return Err(Broken::Told(format!(
                    "{} is not there any more",
                    wanted.name
                )));
            }
            _ => return Err(Broken::Off),
        }
        let mut body = io::BufReader::new(answer.into_body().into_reader());
        loop {
            let bytes = io::BufRead::fill_buf(&mut body).map_err(|_| Broken::Off)?;
            if bytes.is_empty() {
                return if *done == wanted.size {
                    Ok(())
                } else {
                    Err(Broken::Off)
                };
            }
            *done += bytes.len() as u64;
            if *done > wanted.size {
                return Err(Broken::Told(altered(&wanted.name)));
            }
            file.write_all(bytes)
                .and_then(|()| sum.write_all(bytes))
                .map_err(unsaved(wanted))?;
            let length = bytes.len();
            io::BufRead::consume(&mut body, length);
            if !told(*done) {
                return Err(Broken::Told(format!("{} was cancelled", wanted.name)));
            }
        }
    }

    pub fn download(
        &self,
        wanted: &Wanted,
        place: &Path,
        told: impl Fn(u64) -> bool,
    ) -> Result<(), String> {
        let mut file = File::create_new(place)
            .map_err(|error| format!("{} was not saved: {error}", wanted.name))?;
        let (mut sum, mut done, mut tries, mut pause) =
            (Sum::default(), 0, 0, self.limits.pause_first);
        loop {
            let before = done;
            match self.piece(wanted, &mut file, &mut sum, &mut done, &told) {
                Ok(()) => break,
                Err(Broken::Told(why)) => return Err(why),
                Err(Broken::Off) => {}
            }
            if done > before {
                (tries, pause) = (0, self.limits.pause_first);
            }
            tries += 1;
            if tries >= self.limits.tries {
                return Err(format!("{} could not be fetched. {OFFLINE}", wanted.name));
            }
            thread::sleep(time(pause));
            pause = (pause * 2).min(self.limits.pause_longest);
            if !told(done) {
                return Err(format!("{} was cancelled", wanted.name));
            }
        }
        if sum.done().eq_ignore_ascii_case(&wanted.sha256) {
            Ok(())
        } else {
            Err(altered(&wanted.name))
        }
    }
}

enum Broken {
    Off,
    Told(String),
}

fn unsaved(wanted: &Wanted) -> impl Fn(io::Error) -> Broken + '_ {
    |error| Broken::Told(format!("{} was not saved: {error}", wanted.name))
}

fn altered(name: &str) -> String {
    format!("{name} is not the file that was published, so it was not used. Try again later")
}

#[derive(Clone, Debug, PartialEq)]
pub enum Silent {
    Away,
    Old,
    Told(String),
}

impl Silent {
    pub fn words(&self, name: &str) -> String {
        match self {
            Self::Away => format!("{name} is not running"),
            Self::Old => format!("Update {name}. This version does not answer the mod"),
            Self::Told(why) => format!("{name} {why}"),
        }
    }
}

pub struct Local {
    host: String,
    port: u16,
    found: Mutex<Option<SocketAddr>>,
    agent: OnceLock<Agent>,
    busy: AtomicBool,
}

impl Local {
    pub fn new(address: &str) -> Option<Self> {
        Some(Self {
            host: address.strip_prefix("http://")?.to_owned(),
            port: port(address)?,
            found: Mutex::default(),
            agent: OnceLock::new(),
            busy: AtomicBool::new(false),
        })
    }

    pub fn begin(&self) -> bool {
        !self.busy.swap(true, Ordering::AcqRel)
    }

    pub fn end(&self) {
        self.busy.store(false, Ordering::Release);
    }

    fn look(&self, patience: u64) -> Option<SocketAddr> {
        let four = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let six = self
            .host
            .starts_with("localhost")
            .then(|| SocketAddr::from((Ipv6Addr::LOCALHOST, self.port)));
        let (found, first) = channel();
        for place in [Some(four), six].into_iter().flatten() {
            let found = found.clone();
            thread::spawn(move || {
                if TcpStream::connect_timeout(&place, time(patience)).is_ok() {
                    let _ = found.send(place);
                }
            });
        }
        drop(found);
        first.recv().ok()
    }

    pub fn ask(
        &self,
        limits: &Limits,
        path: &str,
        text: Option<&str>,
        patience: u64,
    ) -> Result<Value, Silent> {
        let known = *self.found.lock().unwrap_or_else(PoisonError::into_inner);
        let place = match known {
            Some(place) => place,
            None => self.look(patience.min(limits.state)).ok_or(Silent::Away)?,
        };
        let answer = self.call(limits, place, path, text, patience);
        *self.found.lock().unwrap_or_else(PoisonError::into_inner) =
            (!matches!(answer, Err(Silent::Away))).then_some(place);
        answer
    }

    fn call(
        &self,
        limits: &Limits,
        place: SocketAddr,
        path: &str,
        text: Option<&str>,
        patience: u64,
    ) -> Result<Value, Silent> {
        let agent = self.agent.get_or_init(|| {
            Agent::config_builder()
                .proxy(None)
                .max_redirects(0)
                .build()
                .into()
        });
        let address = format!("http://{place}/{}", path.trim_start_matches('/'));
        let answer = match text {
            None => agent
                .get(address)
                .header(header::HOST, &self.host)
                .config()
                .timeout_global(Some(time(patience)))
                .build()
                .call(),
            Some(text) => agent
                .post(address)
                .header(header::HOST, &self.host)
                .config()
                .timeout_global(Some(time(patience)))
                .build()
                .send(text),
        };
        let body = answer
            .and_then(|mut answer| {
                answer
                    .body_mut()
                    .with_config()
                    .limit(limits.page)
                    .read_to_string()
            })
            .map_err(|error| match error {
                ureq::Error::StatusCode(404) => Silent::Old,
                ureq::Error::StatusCode(code) => Silent::Told(format!("answered {code}")),
                _ => Silent::Away,
            })?;
        Ok(serde_json::from_str(&body).unwrap_or(Value::String(body)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_is_read_from_the_internet() {
        for address in [
            "http://example.com/a.zip",
            "http://127.0.0.1.example.com/a.zip",
            "http://127.0.0.1:80@example.com/a.zip",
            "http://localhost:80/a.zip",
            "ftp://example.com/a.zip",
            "file:///C:/a.zip",
            "",
        ] {
            assert!(!secure(address), "{address}");
            assert!(
                Web::new(Arc::default())
                    .open(address, None)
                    .is_err_and(|why| why.contains("https://"))
            );
        }
        assert!(secure("https://example.com/a.zip"));
        assert_eq!(
            secure("http://127.0.0.1:8000/a.zip"),
            cfg!(debug_assertions)
        );
    }
}
