use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::UI::Notifications::{ToastNotificationManager, ToastNotificationMode};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, POWERBROADCAST_SETTING,
    PowerSettingRegisterNotification, PowerSettingUnregisterNotification,
};
use windows::Win32::System::RemoteDesktop::{
    WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTSFreeMemory, WTSINFOEXW,
    WTSQuerySessionInformationW, WTSSessionInfoEx,
};
use windows::Win32::UI::Shell::{
    QUERY_USER_NOTIFICATION_STATE, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
    SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, FindWindowW};
use windows::core::{GUID, PWSTR, w};

const CONSOLE_DISPLAY_STATE: GUID = GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);
const AGAIN: Duration = Duration::from_secs(1);

static DARK: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn display_changed(
    _: *const core::ffi::c_void,
    _: u32,
    setting: *const core::ffi::c_void,
) -> u32 {
    if let Some(setting) = unsafe { setting.cast::<POWERBROADCAST_SETTING>().as_ref() } {
        DARK.store(setting.Data[0] == 0, Ordering::Relaxed);
    }
    0
}

pub struct Attention {
    display: *mut core::ffi::c_void,
    looked: Option<Instant>,
    away: bool,
}

impl Attention {
    pub fn new() -> Self {
        let mut display = null_mut();
        let asked = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(display_changed),
            Context: null_mut(),
        };
        unsafe {
            let _ = PowerSettingRegisterNotification(
                &CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_CALLBACK,
                HANDLE((&raw const asked).cast_mut().cast()),
                &mut display,
            );
        }
        Self {
            display,
            looked: None,
            away: false,
        }
    }

    pub fn nobody_looks(&mut self) -> bool {
        if self.looked.is_none_or(|looked| looked.elapsed() >= AGAIN) {
            self.looked = Some(Instant::now());
            self.away = DARK.load(Ordering::Relaxed) || locked();
        }
        self.away
    }
}

impl Drop for Attention {
    fn drop(&mut self) {
        if !self.display.is_null() {
            let _ = unsafe { PowerSettingUnregisterNotification(HPOWERNOTIFY(self.display as _)) };
        }
    }
}

fn locked() -> bool {
    let (mut about, mut size) = (PWSTR::null(), 0);
    unsafe {
        if WTSQuerySessionInformationW(
            None,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut about,
            &mut size,
        )
        .is_err()
        {
            return false;
        }
        let known = about.0.cast::<WTSINFOEXW>();
        let locked = size as usize >= size_of::<WTSINFOEXW>()
            && (*known).Level == 1
            && (*known).Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_LOCK as i32;
        WTSFreeMemory(about.0.cast());
        locked
    }
}

pub fn quiet(games: bool) -> bool {
    held(
        unsafe { SHQueryUserNotificationState() }.ok(),
        unsafe { FindWindowW(w!("screenClass"), None) }.is_ok(),
        games,
        do_not_disturb(),
    )
}

fn held(
    state: Option<QUERY_USER_NOTIFICATION_STATE>,
    slide_show: bool,
    games: bool,
    undisturbed: bool,
) -> bool {
    match state {
        _ if slide_show => true,
        Some(QUNS_PRESENTATION_MODE) => true,
        Some(QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN) => !games,
        _ => undisturbed,
    }
}

fn do_not_disturb() -> bool {
    ToastNotificationManager::GetDefault()
        .and_then(|toasts| toasts.NotificationMode())
        .is_ok_and(|mode| mode != ToastNotificationMode::Unrestricted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_wait_for_a_presentation_and_do_not_disturb_but_not_for_a_game_that_may_show_them() {
        let normal = QUERY_USER_NOTIFICATION_STATE::default();
        assert!(held(Some(QUNS_PRESENTATION_MODE), false, true, false));
        assert!(held(Some(QUNS_BUSY), true, true, false));
        assert!(!held(Some(QUNS_BUSY), false, true, true));
        assert!(!held(Some(QUNS_RUNNING_D3D_FULL_SCREEN), false, true, true));
        assert!(held(Some(QUNS_BUSY), false, false, false));
        assert!(held(Some(normal), false, true, true));
        assert!(!held(Some(normal), false, false, false));
    }
}
