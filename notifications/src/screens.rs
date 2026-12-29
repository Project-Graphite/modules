use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_DEVICE_INFO_TYPE, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME,
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS,
    QueryDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MONITORINFOEXW, MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows::core::{BOOL, w};

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub id: String,
    pub name: String,
}

struct Path {
    source: String,
    id: String,
    name: String,
}

fn wide(text: &[u16]) -> String {
    String::from_utf16_lossy(text.split(|unit| *unit == 0).next().unwrap_or_default())
}

unsafe extern "system" fn gather(monitor: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> BOOL {
    unsafe { (*(found.0 as *mut Vec<HMONITOR>)).push(monitor) };
    true.into()
}

fn attached() -> Vec<(HMONITOR, String)> {
    let mut monitors = Vec::<HMONITOR>::new();
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(gather),
            LPARAM((&raw mut monitors) as isize),
        )
    };
    monitors
        .into_iter()
        .filter_map(|monitor| {
            let mut about = MONITORINFOEXW::default();
            about.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            unsafe { GetMonitorInfoW(monitor, (&raw mut about).cast::<MONITORINFO>()) }
                .as_bool()
                .then(|| (monitor, wide(&about.szDevice)))
        })
        .collect()
}

fn paths() -> Vec<Path> {
    let (mut paths, mut modes) = (0, 0);
    if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) }
        != ERROR_SUCCESS
    {
        return Vec::new();
    }
    let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
    let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
    if unsafe {
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut paths,
            path.as_mut_ptr(),
            &mut modes,
            mode.as_mut_ptr(),
            None,
        )
    } != ERROR_SUCCESS
    {
        return Vec::new();
    }
    let header = |kind: DISPLAYCONFIG_DEVICE_INFO_TYPE, size, adapter, id| {
        DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: kind,
            size: size as u32,
            adapterId: adapter,
            id,
        }
    };
    path.iter()
        .take(paths as usize)
        .filter_map(|path| {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: header(
                    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(),
                    path.sourceInfo.adapterId,
                    path.sourceInfo.id,
                ),
                ..Default::default()
            };
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: header(
                    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(),
                    path.targetInfo.adapterId,
                    path.targetInfo.id,
                ),
                ..Default::default()
            };
            (unsafe { DisplayConfigGetDeviceInfo(&mut source.header) } == 0
                && unsafe { DisplayConfigGetDeviceInfo(&mut target.header) } == 0)
                .then(|| Path {
                    source: wide(&source.viewGdiDeviceName),
                    id: wide(&target.monitorDevicePath),
                    name: wide(&target.monitorFriendlyDeviceName),
                })
        })
        .collect()
}

fn known() -> impl Iterator<Item = (HMONITOR, Screen)> {
    let paths = paths();
    attached().into_iter().map(move |(monitor, source)| {
        let path = paths.iter().find(|path| path.source == source);
        let screen = Screen {
            name: path.map(|path| path.name.clone()).unwrap_or_default(),
            id: path.map_or(source, |path| path.id.clone()),
        };
        (monitor, screen)
    })
}

fn main() -> HMONITOR {
    unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }
}

pub fn all() -> Vec<Screen> {
    let main = main();
    let mut known = known().collect::<Vec<_>>();
    known.sort_by_key(|(monitor, _)| *monitor != main);
    known.into_iter().map(|(_, screen)| screen).collect()
}

pub fn id(monitor: HMONITOR) -> Option<String> {
    known()
        .find(|(one, _)| *one == monitor)
        .map(|(_, screen)| screen.id)
}

pub fn chosen(screen: &str) -> HMONITOR {
    if screen.is_empty() {
        return unsafe { MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY) };
    }
    known()
        .find(|(_, one)| one.id == screen)
        .map_or_else(main, |(monitor, _)| monitor)
}

pub fn room(monitor: HMONITOR) -> Option<(RECT, f32)> {
    let mut about = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut across, mut down) = (96, 96);
    unsafe {
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut across, &mut down);
        GetMonitorInfoW(monitor, &mut about)
    }
    .as_bool()
    .then(|| (about.rcWork, across as f32 / 96.0))
}

pub fn text_size() -> f32 {
    let (mut percent, mut size) = (0u32, size_of::<u32>() as u32);
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Accessibility"),
            w!("TextScaleFactor"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut percent).cast()),
            Some(&mut size),
        )
    };
    if read == ERROR_SUCCESS {
        percent.clamp(100, 225) as f32 / 100.0
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_screen_can_be_chosen_and_the_main_one_comes_first() {
        let screens = all();
        let chosen = screens.iter().map(|screen| chosen(&screen.id));
        let chosen = chosen.collect::<Vec<_>>();
        assert_eq!(chosen.len(), attached().len());
        assert_eq!(chosen.first(), Some(&main()));
        for (screen, monitor) in screens.iter().zip(chosen) {
            assert_eq!(id(monitor).as_ref(), Some(&screen.id));
        }
    }
}
