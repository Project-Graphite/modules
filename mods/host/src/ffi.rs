use crate::api::{API, App};
use crate::host::Host;
use std::ffi::{CStr, CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

type Heard = extern "C" fn(*const c_char, *mut c_void);

struct With(*mut c_void);

unsafe impl Send for With {}
unsafe impl Sync for With {}

impl With {
    fn get(&self) -> *mut c_void {
        self.0
    }
}

fn text<'a>(text: *const c_char) -> Option<&'a str> {
    if text.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(text) }.to_str().ok()
}

fn open(app: *const c_char, heard: Heard, with: With) -> Option<Host> {
    let app = serde_json::from_str::<App>(text(app)?).ok()?;
    Host::open(app, move |event| {
        if let Ok(event) = serde_json::to_vec(&event).map(CString::new)
            && let Ok(event) = event
        {
            heard(event.as_ptr(), with.get());
        }
    })
    .ok()
}

#[unsafe(no_mangle)]
extern "C" fn graphite_mods_open(
    app: *const c_char,
    heard: Option<Heard>,
    with: *mut c_void,
) -> *mut c_void {
    let Some(heard) = heard else {
        return ptr::null_mut();
    };
    let with = With(with);
    catch_unwind(AssertUnwindSafe(|| open(app, heard, with)))
        .ok()
        .flatten()
        .map_or(ptr::null_mut(), |host| Box::into_raw(Box::new(host)).cast())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn graphite_mods_send(host: *mut c_void, request: *const c_char) -> u8 {
    let sent = catch_unwind(AssertUnwindSafe(|| {
        let host = unsafe { host.cast::<Host>().as_ref() }?;
        Some(host.send_json(text(request)?))
    }));
    u8::from(sent.is_ok_and(|sent| sent == Some(true)))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn graphite_mods_close(host: *mut c_void) {
    if !host.is_null() {
        let host = unsafe { Box::from_raw(host.cast::<Host>()) };
        let _ = catch_unwind(AssertUnwindSafe(|| drop(host)));
    }
}

#[unsafe(no_mangle)]
extern "C" fn graphite_mods_api() -> u32 {
    API
}
