use crate::numbers::{CONNECTING, LONGEST_SNAPSHOT, READING};
use crate::words::wide;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_PIPE_BUSY, HANDLE, WAIT_FAILED, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, ReadFile, WriteFile};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::WaitNamedPipeW;
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects,
};

pub struct Signal(OwnedHandle);

impl Signal {
    pub fn new() -> io::Result<Self> {
        let event = unsafe { CreateEventW(null(), 1, 0, null()) };
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(event) }))
    }

    pub fn set(&self) {
        unsafe { SetEvent(self.handle()) };
    }

    pub fn is_set(&self) -> bool {
        first(&[self.handle()], Some(Duration::ZERO)).is_ok_and(|came| came.is_some())
    }

    pub fn handle(&self) -> HANDLE {
        self.0.as_raw_handle()
    }
}

pub fn first(handles: &[HANDLE], patience: Option<Duration>) -> io::Result<Option<usize>> {
    let millis = patience.map_or(INFINITE, |patience| {
        patience.as_micros().div_ceil(1_000) as u32
    });
    match unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, millis) } {
        WAIT_TIMEOUT => Ok(None),
        WAIT_FAILED => Err(io::Error::last_os_error()),
        came => Ok(Some((came - WAIT_OBJECT_0) as usize)),
    }
}

pub struct Pipe {
    file: File,
    done: Signal,
    stop: Option<Arc<Signal>>,
    unread: Vec<u8>,
}

impl Pipe {
    pub fn open(name: &str, stop: Option<Arc<Signal>>) -> io::Result<Self> {
        let end = Instant::now() + CONNECTING;
        let file = loop {
            let opened = OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(FILE_FLAG_OVERLAPPED)
                .open(name);
            match opened {
                Err(error)
                    if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)
                        && Instant::now() < end =>
                {
                    unsafe { WaitNamedPipeW(wide(name).as_ptr(), CONNECTING.as_millis() as u32) };
                }
                other => break other?,
            }
        };
        Ok(Self {
            file,
            done: Signal::new()?,
            stop,
            unread: Vec::new(),
        })
    }

    fn finish(
        &self,
        begin: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32,
        end: Option<Instant>,
    ) -> io::Result<usize> {
        let file = self.file.as_raw_handle();
        let mut state = OVERLAPPED {
            hEvent: self.done.handle(),
            ..Default::default()
        };
        if begin(file, &mut state) == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                return Err(error);
            }
        }
        let mut handles = vec![self.done.handle()];
        handles.extend(self.stop.iter().map(|stop| stop.handle()));
        let left = end.map(|end| end.saturating_duration_since(Instant::now()));
        let came = first(&handles, left);
        if !matches!(came, Ok(Some(0))) {
            unsafe { CancelIoEx(file, &state) };
        }
        let mut moved = 0;
        if unsafe { GetOverlappedResult(file, &state, &mut moved, 1) } != 0 {
            return Ok(moved as usize);
        }
        let error = io::Error::last_os_error();
        match came? {
            Some(0) => Err(error),
            Some(_) => Err(io::ErrorKind::Interrupted.into()),
            None => Err(io::ErrorKind::TimedOut.into()),
        }
    }

    pub fn write(&self, bytes: &[u8], end: Option<Instant>) -> io::Result<()> {
        let mut rest = bytes;
        while !rest.is_empty() {
            let moved = self.finish(
                |file, state| unsafe {
                    WriteFile(file, rest.as_ptr(), rest.len() as u32, null_mut(), state)
                },
                end,
            )?;
            rest = &rest[moved..];
        }
        Ok(())
    }

    pub fn line(&mut self, end: Option<Instant>) -> io::Result<Vec<u8>> {
        let mut seen = 0;
        let mut block = vec![0; READING];
        loop {
            if let Some(at) = self.unread[seen..].iter().position(|byte| *byte == b'\n') {
                let rest = self.unread.split_off(seen + at + 1);
                return Ok(std::mem::replace(&mut self.unread, rest));
            }
            seen = self.unread.len();
            if seen > LONGEST_SNAPSHOT {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            let came = self.finish(
                |file, state| unsafe {
                    ReadFile(
                        file,
                        block.as_mut_ptr(),
                        block.len() as u32,
                        null_mut(),
                        state,
                    )
                },
                end,
            );
            match came {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(count) => self.unread.extend_from_slice(&block[..count]),
                Err(error) if error.raw_os_error() == Some(ERROR_BROKEN_PIPE as i32) => {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                Err(error) => return Err(error),
            }
        }
    }
}
