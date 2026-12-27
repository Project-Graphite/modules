use crate::limits::{Limits, time};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;
use std::{io, thread};

pub struct Secret {
    pub key: String,
    pub name: String,
    pub mark: Value,
}

pub fn name(place: Option<&Path>, source: &str, id: &str, key: &str) -> String {
    let place = place.map_or("Graphite mods".into(), Path::to_string_lossy);
    format!("{place}/{source}/{id}/{key}")
}

fn patiently<T>(
    limits: &Limits,
    does: impl Fn() -> io::Result<Option<T>>,
) -> io::Result<Option<T>> {
    let until = Instant::now() + time(limits.busy);
    loop {
        match does()? {
            None if Instant::now() < until => thread::sleep(time(limits.settle)),
            done => return Ok(done),
        }
    }
}

pub fn read(limits: &Limits, name: &str, mark: &Value) -> io::Result<Option<String>> {
    let start = format!("{mark} ");
    patiently(limits, || {
        let kept = keep::read(name)?;
        Ok(kept.and_then(|kept| kept.strip_prefix(&start).map(str::to_owned)))
    })
}

pub fn write(limits: &Limits, name: &str, mark: &Value, secret: &str) -> io::Result<()> {
    let text = format!("{mark} {secret}");
    patiently(limits, || {
        keep::write(name, &text)?;
        Ok((keep::read(name)?.as_ref() == Some(&text)).then_some(()))
    })?
    .ok_or_else(|| io::Error::other("this PC did not keep it"))
}

pub fn delete(limits: &Limits, name: &str) -> io::Result<()> {
    patiently(limits, || {
        keep::delete(name)?;
        thread::sleep(time(limits.settle));
        Ok(keep::read(name)?.is_none().then_some(()))
    })?
    .ok_or_else(|| io::Error::other("this PC still keeps it"))
}

pub fn all(limits: &Limits, secrets: &[Secret]) -> Result<BTreeMap<String, String>, String> {
    let mut found = BTreeMap::new();
    for Secret { key, name, mark } in secrets {
        let secret = read(limits, name, mark)
            .map_err(|error| format!("{key} cannot be read: {error}"))?
            .ok_or_else(|| format!("{key} is no longer kept on this PC. Fill it in again"))?;
        found.insert(key.clone(), secret);
    }
    Ok(found)
}

#[cfg(windows)]
use windows as keep;

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::io;
    use std::ptr;
    use windows_sys::Win32::Foundation::ERROR_NOT_FOUND;
    use windows_sys::Win32::Security::Credentials::{
        CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
        CredDeleteW, CredFree, CredReadW, CredWriteW,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    fn unless_missing(done: i32) -> io::Result<bool> {
        if done != 0 {
            return Ok(true);
        }
        match io::Error::last_os_error() {
            error if error.raw_os_error() == Some(ERROR_NOT_FOUND as i32) => Ok(false),
            error => Err(error),
        }
    }

    pub fn read(name: &str) -> io::Result<Option<String>> {
        let mut found = ptr::null_mut::<CREDENTIALW>();
        let there = unless_missing(unsafe {
            CredReadW(wide(name).as_ptr(), CRED_TYPE_GENERIC, 0, &mut found)
        })?;
        if !there {
            return Ok(None);
        }
        let secret = unsafe {
            let entry = &*found;
            let bytes = match entry.CredentialBlobSize {
                0 => Vec::new(),
                size => std::slice::from_raw_parts(entry.CredentialBlob, size as usize).to_vec(),
            };
            CredFree(found.cast::<c_void>());
            bytes
        };
        String::from_utf8(secret)
            .map(Some)
            .map_err(io::Error::other)
    }

    pub fn write(name: &str, secret: &str) -> io::Result<()> {
        if secret.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return Err(io::Error::other(
                "it exceeds the Windows credential size limit",
            ));
        }
        let mut target = wide(name);
        let entry = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            CredentialBlobSize: secret.len() as u32,
            CredentialBlob: secret.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..unsafe { std::mem::zeroed() }
        };
        unless_missing(unsafe { CredWriteW(&entry, 0) }).map(drop)
    }

    pub fn delete(name: &str) -> io::Result<()> {
        unless_missing(unsafe { CredDeleteW(wide(name).as_ptr(), CRED_TYPE_GENERIC, 0) }).map(drop)
    }
}

#[cfg(target_os = "linux")]
use linux as keep;

#[cfg(target_os = "linux")]
mod linux {
    use std::io::{self, Write};
    use std::process::{Command, Output, Stdio};

    fn tool(arguments: &[&str], secret: &str) -> io::Result<Output> {
        let mut tool = Command::new("secret-tool")
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => io::Error::other(
                    "secret-tool is not installed. Install libsecret-tools or libsecret",
                ),
                _ => error,
            })?;
        if let Some(mut input) = tool.stdin.take() {
            input.write_all(secret.as_bytes())?;
        }
        let done = tool.wait_with_output()?;
        if done.status.success() || done.stderr.is_empty() {
            Ok(done)
        } else {
            Err(io::Error::other(
                String::from_utf8_lossy(&done.stderr).trim().to_owned(),
            ))
        }
    }

    pub fn read(name: &str) -> io::Result<Option<String>> {
        let found = tool(&["lookup", "target", name], "")?;
        found
            .status
            .success()
            .then(|| String::from_utf8(found.stdout).map_err(io::Error::other))
            .transpose()
    }

    pub fn write(name: &str, secret: &str) -> io::Result<()> {
        tool(&["store", "--label", name, "target", name], secret).map(drop)
    }

    pub fn delete(name: &str) -> io::Result<()> {
        tool(&["clear", "target", name], "").map(drop)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_secret_belongs_to_a_source_and_an_id() {
        let place = std::env::temp_dir().join(format!("graphite-secret-{}", std::process::id()));
        let of = |source: &str| name(Some(&place), source, "dice", "token");
        let limits = Limits {
            busy: 300,
            settle: 20,
            ..Limits::default()
        };
        let (old, new) = (Value::from(1), Value::from(12));
        let read = |source: &str, mark: &Value| read(&limits, &of(source), mark).unwrap();
        assert_eq!(read("personal", &old), None);
        write(&limits, &of("personal"), &old, "made-up").unwrap();
        assert_eq!(read("personal", &old).as_deref(), Some("made-up"));
        assert_eq!(read("personal", &new), None);
        write(&limits, &of("personal"), &new, "made up again").unwrap();
        assert_eq!(read("personal", &new).as_deref(), Some("made up again"));
        assert_eq!(read("personal", &old), None);
        assert_eq!(read("graphite", &new), None);
        delete(&limits, &of("personal")).unwrap();
        delete(&limits, &of("personal")).unwrap();
        assert_eq!(read("personal", &new), None);
        assert!(write(&limits, &of("personal"), &old, &"x".repeat(3000)).is_err());
        assert_eq!(
            name(None, "graphite", "dice", "token"),
            "Graphite mods/graphite/dice/token"
        );
    }
}
