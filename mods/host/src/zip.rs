use crate::manifest::reserved;
use flate2::Crc;
use flate2::read::{DeflateDecoder, DeflateEncoder};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const END_64: u32 = 0x0606_4b50;
const LOCATOR_64: u32 = 0x0706_4b50;
const END_SIZE: u64 = 22;
const LOCATOR_SIZE: u64 = 20;
const LONGEST_COMMENT: u64 = u16::MAX as u64;
const LONGEST_NAME: usize = 260;
const LONGEST_ENTRY: u64 = 1024;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;
const ENCRYPTED: u16 = 1;
const UTF_8: u16 = 1 << 11;
const NEEDS: u16 = 20;
const UNIX: u16 = 3 << 8;
const FIRST_DAY: u16 = 0x21;
const FILE_MODE: u32 = 0o100_644;
const PROGRAM_MODE: u32 = 0o100_755;
const KIND: u32 = 0o170_000;
const LINK: u32 = 0o120_000;
const REPARSE_POINT: u32 = 0x400;

struct Entry {
    name: String,
    method: u16,
    crc: u32,
    packed: u64,
    size: u64,
    mode: u32,
    at: u64,
}

struct Cut<'a>(&'a [u8]);

impl<'a> Cut<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], String> {
        let (taken, rest) = self
            .0
            .split_at_checked(length)
            .ok_or("The zip is damaged")?;
        self.0 = rest;
        Ok(taken)
    }

    fn short(&mut self) -> Result<u16, String> {
        let bytes = self.take(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn word(&mut self) -> Result<u32, String> {
        Ok(u32::from(self.short()?) | u32::from(self.short()?) << 16)
    }

    fn long(&mut self) -> Result<u64, String> {
        Ok(u64::from(self.word()?) | u64::from(self.word()?) << 32)
    }
}

fn unread(error: io::Error) -> String {
    format!("Could not read the zip archive: {error}")
}

fn at(zip: &mut File, from: u64, length: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    zip.seek(SeekFrom::Start(from)).map_err(unread)?;
    zip.take(length).read_to_end(&mut bytes).map_err(unread)?;
    Ok(bytes)
}

fn directory(zip: &mut File) -> Result<(u64, u64), String> {
    let length = zip.metadata().map_err(unread)?.len();
    let from = length.saturating_sub(END_SIZE + LONGEST_COMMENT + LOCATOR_SIZE);
    let tail = at(zip, from, length - from)?;
    let end = tail
        .windows(4)
        .rposition(|bytes| bytes == END.to_le_bytes())
        .ok_or("This is not a zip")?;
    let mut cut = Cut(&tail[end..]);
    cut.take(12)?;
    let (size, start) = (cut.word()?, cut.word()?);
    if size != u32::MAX && start != u32::MAX {
        return Ok((start.into(), size.into()));
    }
    let locator = end
        .checked_sub(LOCATOR_SIZE as usize)
        .ok_or("The zip is damaged")?;
    let mut cut = Cut(&tail[locator..end]);
    if cut.word()? != LOCATOR_64 {
        return Err("The zip is damaged".to_owned());
    }
    cut.word()?;
    let record = at(zip, cut.long()?, 56)?;
    let mut cut = Cut(&record);
    if cut.word()? != END_64 {
        return Err("The zip is damaged".to_owned());
    }
    cut.take(36)?;
    let size = cut.long()?;
    Ok((cut.long()?, size))
}

fn entry(cut: &mut Cut) -> Result<Entry, String> {
    if cut.word()? != CENTRAL {
        return Err("The zip is damaged".to_owned());
    }
    cut.take(4)?;
    let (flags, method) = (cut.short()?, cut.short()?);
    cut.word()?;
    let crc = cut.word()?;
    let (packed, size) = (cut.word()?, cut.word()?);
    let (name, extra, comment) = (cut.short()?, cut.short()?, cut.short()?);
    cut.word()?;
    let attributes = cut.word()?;
    let start = cut.word()?;
    let name = std::str::from_utf8(cut.take(name.into())?)
        .map_err(|_| "A file path in the zip is not valid UTF-8")?
        .replace('\\', "/");
    let mut wide = [packed, size, start].map(u64::from);
    let mut extra = Cut(cut.take(extra.into())?);
    while !extra.0.is_empty() {
        let (kind, length) = (extra.short()?, extra.short()?);
        let mut field = Cut(extra.take(length.into())?);
        if kind == 1 {
            for value in wide
                .iter_mut()
                .filter(|value| **value == u64::from(u32::MAX))
            {
                *value = field.long()?;
            }
        }
    }
    cut.take(comment.into())?;
    if flags & ENCRYPTED != 0 || ![STORED, DEFLATED].contains(&method) {
        return Err(format!("Unsupported compression method for {name}"));
    }
    let mode = attributes >> 16;
    if mode & KIND == LINK || attributes & REPARSE_POINT != 0 {
        return Err(format!("{name} is a link, and a mod cannot have links"));
    }
    let [packed, size, at] = wide;
    Ok(Entry {
        name,
        method,
        crc,
        packed,
        size,
        mode,
        at,
    })
}

fn allowed(part: &str) -> bool {
    !part.is_empty()
        && !part.ends_with(['.', ' '])
        && !part.contains(['<', '>', ':', '"', '|', '?', '*'])
        && !part.chars().any(char::is_control)
        && !reserved(part)
}

#[derive(Default)]
struct Names(HashMap<String, (String, bool)>);

impl Names {
    fn take(&mut self, name: &str) -> Result<(), String> {
        let (path, is_folder) = match name.strip_suffix('/') {
            Some(path) => (path, true),
            None => (name, false),
        };
        if name.chars().count() > LONGEST_NAME {
            return Err(format!(
                "The zip has a name with more than {LONGEST_NAME} letters"
            ));
        }
        if !path.split('/').all(allowed) {
            return Err(format!("The zip has a name that is not allowed: {name}"));
        }
        let ends = path
            .match_indices('/')
            .map(|(at, _)| (at, true))
            .chain([(path.len(), is_folder)]);
        for (end, folder) in ends {
            let part = &path[..end];
            let before = self
                .0
                .insert(part.to_uppercase(), (part.to_owned(), folder));
            if before.is_some_and(|before| before != (part.to_owned(), true) || !folder) {
                return Err(format!(
                    "The zip has two names that Windows takes for one: {part}"
                ));
            }
        }
        Ok(())
    }
}

pub fn unpack(zip: &Path, into: &Path, files: u64, bytes: u64) -> Result<(), String> {
    let mut zip = File::open(zip).map_err(unread)?;
    let (start, size) = directory(&mut zip)?;
    if size > files * LONGEST_ENTRY {
        return Err(format!("The zip has more than {files} files"));
    }
    let list = at(&mut zip, start, size)?;
    let mut cut = Cut(&list);
    let (mut names, mut entries) = (Names::default(), Vec::new());
    while !cut.0.is_empty() {
        let entry = entry(&mut cut)?;
        names.take(&entry.name)?;
        entries.push(entry);
        if entries.len() as u64 > files {
            return Err(format!("The zip has more than {files} files"));
        }
    }
    let mut left = bytes;
    for entry in &entries {
        let unsaved = |error: io::Error| format!("Could not extract {}: {error}", entry.name);
        let place = into.join(&entry.name);
        if entry.name.ends_with('/') {
            fs::create_dir_all(place).map_err(unsaved)?;
            continue;
        }
        if let Some(folder) = place.parent() {
            fs::create_dir_all(folder).map_err(unsaved)?;
        }
        let head = at(&mut zip, entry.at, 30)?;
        let mut head = Cut(&head);
        if head.word()? != LOCAL {
            return Err("The zip is damaged".to_owned());
        }
        head.take(22)?;
        let skipped = u64::from(head.short()?) + u64::from(head.short()?);
        zip.seek(SeekFrom::Start(entry.at + 30 + skipped))
            .map_err(unread)?;
        let packed = (&mut zip).take(entry.packed);
        let mut from: Box<dyn Read> = match entry.method {
            STORED => Box::new(packed),
            _ => Box::new(DeflateDecoder::new(packed)),
        };
        let mut to = Counted {
            file: File::create_new(&place).map_err(unsaved)?,
            crc: Crc::new(),
        };
        let written =
            io::copy(&mut (&mut from).take(left.saturating_add(1)), &mut to).map_err(unsaved)?;
        left = left
            .checked_sub(written)
            .ok_or_else(|| format!("The zip holds more than {bytes} bytes"))?;
        if written != entry.size || to.crc.sum() != entry.crc {
            return Err(format!("{} in the zip is damaged", entry.name));
        }
        runnable(&place, entry.mode).map_err(unsaved)?;
    }
    Ok(())
}

struct Counted {
    file: File,
    crc: Crc,
}

impl Write for Counted {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.file.write(bytes)?;
        self.crc.update(&bytes[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(unix)]
fn runnable(place: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if mode & 0o111 == 0 {
        return Ok(());
    }
    fs::set_permissions(place, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn runnable(_: &Path, _: u32) -> io::Result<()> {
    Ok(())
}

fn gather(root: &Path, folder: &Path, into: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    for entry in fs::read_dir(folder).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let name = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if kind.is_symlink() {
            return Err(format!("{name} is a link, and a mod cannot have links"));
        }
        if kind.is_dir() {
            gather(root, &path, into)?;
        } else {
            into.push((name, path));
        }
    }
    Ok(())
}

struct Spool<'a> {
    to: &'a mut File,
    at: u64,
}

impl Spool<'_> {
    fn put(&mut self, parts: &[&[u8]]) -> io::Result<()> {
        for part in parts {
            self.to.write_all(part)?;
            self.at += part.len() as u64;
        }
        Ok(())
    }
}

fn narrow(number: u64) -> io::Result<u32> {
    u32::try_from(number).map_err(|_| io::Error::other("a mod and its zip must be under 4 GB"))
}

pub fn pack(
    folder: &Path,
    program: &str,
    into: &Path,
    files: u64,
    bytes: u64,
) -> Result<(), String> {
    let mut found = Vec::new();
    gather(folder, folder, &mut found)?;
    found.sort_unstable();
    let mut names = Names::default();
    for (name, _) in &found {
        names.take(name)?;
    }
    if found.len() as u64 > files {
        return Err(format!("The mod has more than {files} files"));
    }
    write(&found, program, into, bytes)
        .map_err(|error| format!("Could not write the zip archive: {error}"))
}

fn write(found: &[(String, PathBuf)], program: &str, into: &Path, bytes: u64) -> io::Result<()> {
    let mut zip = File::create(into)?;
    let mut spool = Spool {
        to: &mut zip,
        at: 0,
    };
    let (mut list, mut all) = (Vec::new(), 0);
    for (name, path) in found {
        let start = spool.at;
        let mut crc = Crc::new();
        let mut size = 0;
        let head = |crc: u32, packed: u32, size: u32| {
            [
                NEEDS.to_le_bytes().to_vec(),
                UTF_8.to_le_bytes().to_vec(),
                DEFLATED.to_le_bytes().to_vec(),
                0u16.to_le_bytes().to_vec(),
                FIRST_DAY.to_le_bytes().to_vec(),
                crc.to_le_bytes().to_vec(),
                packed.to_le_bytes().to_vec(),
                size.to_le_bytes().to_vec(),
                (name.len() as u16).to_le_bytes().to_vec(),
                0u16.to_le_bytes().to_vec(),
            ]
            .concat()
        };
        spool.put(&[&LOCAL.to_le_bytes(), &head(0, 0, 0), name.as_bytes()])?;
        let content = spool.at;
        let mut from = DeflateEncoder::new(
            Tapped {
                file: File::open(path)?,
                crc: &mut crc,
                size: &mut size,
            },
            flate2::Compression::best(),
        );
        spool.at += io::copy(&mut from, spool.to)?;
        all += size;
        if all > bytes {
            return Err(io::Error::other(format!(
                "the mod is larger than {bytes} bytes"
            )));
        }
        let head = head(crc.sum(), narrow(spool.at - content)?, narrow(size)?);
        spool.to.seek(SeekFrom::Start(start + 4))?;
        spool.to.write_all(&head)?;
        spool.to.seek(SeekFrom::Start(spool.at))?;
        let mode = if name == program {
            PROGRAM_MODE
        } else {
            FILE_MODE
        };
        list.extend(
            [
                &CENTRAL.to_le_bytes()[..],
                &(UNIX | NEEDS).to_le_bytes(),
                &head,
                &[0; 6],
                &(mode << 16).to_le_bytes(),
                &narrow(start)?.to_le_bytes(),
                name.as_bytes(),
            ]
            .concat(),
        );
    }
    let start = spool.at;
    let count = (found.len() as u16).to_le_bytes();
    spool.put(&[
        &list,
        &END.to_le_bytes(),
        &[0; 4],
        &count,
        &count,
        &narrow(list.len() as u64)?.to_le_bytes(),
        &narrow(start)?.to_le_bytes(),
        &[0; 2],
    ])
}

struct Tapped<'a> {
    file: File,
    crc: &'a mut Crc,
    size: &'a mut u64,
}

impl Read for Tapped<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.file.read(into)?;
        self.crc.update(&into[..read]);
        *self.size += read as u64;
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("graphite-zip-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("in").join("deep")).unwrap();
        folder
    }

    fn written(place: &Path, entries: &[(&str, u32, &[u8])]) -> PathBuf {
        let zip = place.join("made.zip");
        let (mut body, mut list) = (Vec::new(), Vec::new());
        for (name, attributes, bytes) in entries {
            let mut crc = Crc::new();
            crc.update(bytes);
            let size = (bytes.len() as u32).to_le_bytes();
            let head = [
                &NEEDS.to_le_bytes()[..],
                &[0; 8],
                &crc.sum().to_le_bytes(),
                &size,
                &size,
                &(name.len() as u16).to_le_bytes(),
                &[0; 2],
            ]
            .concat();
            let start = (body.len() as u32).to_le_bytes();
            body.extend([&LOCAL.to_le_bytes()[..], &head, name.as_bytes(), bytes].concat());
            list.extend(
                [
                    &CENTRAL.to_le_bytes()[..],
                    &UNIX.to_le_bytes(),
                    &head,
                    &[0; 6],
                    &attributes.to_le_bytes(),
                    &start,
                    name.as_bytes(),
                ]
                .concat(),
            );
        }
        let count = (entries.len() as u16).to_le_bytes();
        let end = [
            &END.to_le_bytes()[..],
            &[0; 4],
            &count,
            &count,
            &(list.len() as u32).to_le_bytes(),
            &(body.len() as u32).to_le_bytes(),
            &[0; 2],
        ]
        .concat();
        fs::write(&zip, [body, list, end].concat()).unwrap();
        zip
    }

    #[test]
    fn what_is_packed_comes_out_the_same_and_the_zip_never_differs() {
        let place = folder("whole");
        let from = place.join("in");
        fs::write(from.join("mod.json"), "{}").unwrap();
        fs::write(from.join("deep").join("Größe.txt"), "a".repeat(100_000)).unwrap();
        fs::write(from.join("empty"), "").unwrap();
        fs::write(from.join(".secret"), "no").unwrap();
        let (one, two) = (place.join("one.zip"), place.join("two.zip"));
        pack(&from, "mod.json", &one, 9, 1_000_000).unwrap();
        pack(&from, "mod.json", &two, 9, 1_000_000).unwrap();
        assert_eq!(fs::read(&one).unwrap(), fs::read(&two).unwrap());
        let out = place.join("out");
        unpack(&one, &out, 9, 1_000_000).unwrap();
        assert_eq!(
            fs::read(out.join("deep").join("Größe.txt")).unwrap().len(),
            100_000
        );
        assert!(out.join("empty").is_file() && !out.join(".secret").exists());
        assert!(
            unpack(&one, &place.join("few"), 2, 1_000_000)
                .unwrap_err()
                .contains("more than 2 files")
        );
        assert!(
            unpack(&one, &place.join("small"), 9, 99_999)
                .unwrap_err()
                .contains("more than 99999 bytes")
        );
        assert!(
            pack(&from, "", &two, 2, 1_000_000)
                .unwrap_err()
                .contains("more than 2 files")
        );
        assert!(
            pack(&from, "", &two, 9, 10)
                .unwrap_err()
                .contains("larger than 10")
        );
        fs::remove_dir_all(place).unwrap();
    }

    #[test]
    fn a_zip_that_wants_out_of_its_folder_is_refused_and_writes_nothing() {
        let place = folder("bad");
        for (entries, told) in [
            (&[("../out.txt", 0, &b"x"[..])][..], "not allowed"),
            (&[("a/../../out.txt", 0, b"x")], "not allowed"),
            (&[("..\\out.txt", 0, b"x")], "not allowed"),
            (&[("/out.txt", 0, b"x")], "not allowed"),
            (&[("C:/out.txt", 0, b"x")], "not allowed"),
            (&[("a.txt:hidden", 0, b"x")], "not allowed"),
            (&[("deep/CON", 0, b"x")], "not allowed"),
            (&[("nul.txt", 0, b"x")], "not allowed"),
            (&[("name.", 0, b"x")], "not allowed"),
            (&[("name ", 0, b"x")], "not allowed"),
            (&[("a//b", 0, b"x")], "not allowed"),
            (&[(&"a/".repeat(200), 0, b"")], "more than 260 letters"),
            (&[("link", LINK << 16, b"C:/")], "is a link"),
            (&[("link", REPARSE_POINT, b"C:/")], "is a link"),
            (
                &[("Read.me", 0, b"x"), ("read.ME", 0, b"y")],
                "takes for one",
            ),
            (&[("a", 0, b"x"), ("a", 0, b"y")], "takes for one"),
            (&[("A/x", 0, b"x"), ("a/y", 0, b"y")], "takes for one"),
            (&[("a", 0, b"x"), ("a/y", 0, b"y")], "takes for one"),
        ] {
            let out = place.join("out");
            let why = unpack(&written(&place, entries), &out, 9, 99).unwrap_err();
            assert!(why.contains(told), "{entries:?}: {why}");
            assert!(!out.exists() && !place.join("out.txt").exists());
        }
        let good = written(
            &place,
            &[("a/", 0, b""), ("a/x", 0, b"x"), ("a/y", 0, b"y")],
        );
        unpack(&good, &place.join("out"), 9, 99).unwrap();
        let mut bytes = fs::read(&good).unwrap();
        let at = bytes.windows(4).position(|part| part == b"a/xx").unwrap();
        bytes[at + 3] = b'z';
        fs::write(&good, &bytes).unwrap();
        assert!(
            unpack(&good, &place.join("again"), 9, 99)
                .unwrap_err()
                .contains("damaged")
        );
        fs::write(&good, "not a zip at all, but long enough to look at").unwrap();
        assert_eq!(
            unpack(&good, &place.join("again"), 9, 99),
            Err("This is not a zip".to_owned())
        );
        fs::remove_dir_all(place).unwrap();
    }
}
