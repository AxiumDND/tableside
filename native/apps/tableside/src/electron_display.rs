//! Map Electron's saved `playerDisplayId` onto a native monitor.

/// One display as Electron identified it, with the connector or device name
/// the native monitor list uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ElectronDisplay {
    pub id: i64,
    pub name: String,
}

/// Chromium's persistent hash, used for Windows display IDs.
pub(crate) fn persistent_hash(data: &[u8]) -> u32 {
    if data.is_empty() {
        return 0;
    }
    let mut hash = data.len() as u32;
    let mut offset = 0;
    let mut remaining = data.len() >> 2;
    while remaining > 0 {
        hash = hash.wrapping_add(u16::from_le_bytes([data[offset], data[offset + 1]]) as u32);
        let tmp = (u16::from_le_bytes([data[offset + 2], data[offset + 3]]) as u32) << 11 ^ hash;
        hash = (hash << 16) ^ tmp;
        offset += 4;
        hash = hash.wrapping_add(hash >> 11);
        remaining -= 1;
    }
    match data.len() & 3 {
        3 => {
            hash = hash.wrapping_add(u16::from_le_bytes([data[offset], data[offset + 1]]) as u32);
            hash ^= hash << 16;
            hash ^= (data[offset + 2] as i8 as u32) << 18;
            hash = hash.wrapping_add(hash >> 11);
        }
        2 => {
            hash = hash.wrapping_add(u16::from_le_bytes([data[offset], data[offset + 1]]) as u32);
            hash ^= hash << 11;
            hash = hash.wrapping_add(hash >> 17);
        }
        1 => {
            hash = hash.wrapping_add(data[offset] as i8 as u32);
            hash ^= hash << 10;
            hash = hash.wrapping_add(hash >> 1);
        }
        _ => {}
    }
    hash ^= hash << 3;
    hash = hash.wrapping_add(hash >> 5);
    hash ^= hash << 4;
    hash = hash.wrapping_add(hash >> 17);
    hash ^= hash << 25;
    hash = hash.wrapping_add(hash >> 6);
    hash
}

#[cfg(any(windows, test))]
pub(crate) fn windows_display_id(
    adapter_low: u32,
    adapter_high: i32,
    target_id: u32,
    device_name: &str,
    have_path: bool,
) -> i64 {
    let key = if have_path {
        format!("{adapter_low}/{adapter_high}/{target_id}")
    } else {
        device_name.to_string()
    };
    i64::from(persistent_hash(key.as_bytes()))
}

/// Chromium's X11 display ID. A missing EDID leaves the manufacturer at 0, so
/// the ID is the RandR output when that output fits in 8 bits.
pub(crate) fn linux_display_id(edid: &[u8], output: u32, output_index: usize) -> i64 {
    let generated = if output > 0xff {
        0
    } else {
        index_based_display_id(edid, output as u8)
    };
    if generated == 0 {
        output_index as i64
    } else {
        generated
    }
}

fn index_based_display_id(edid: &[u8], output_index: u8) -> i64 {
    let manufacturer = if edid.len() >= 10 {
        u16::from_be_bytes([edid[8], edid[9]])
    } else {
        0
    };
    let name = edid_display_name(edid);
    let product_hash = if name.is_empty() {
        0
    } else {
        persistent_hash(name.as_bytes())
    };
    ((manufacturer as i64) << 40) | ((product_hash as i64) << 8) | i64::from(output_index)
}

fn edid_display_name(edid: &[u8]) -> String {
    const DESCRIPTOR_OFFSET: usize = 54;
    const DESCRIPTOR_LENGTH: usize = 18;
    let mut name = String::new();
    for index in 0..4 {
        let offset = DESCRIPTOR_OFFSET + index * DESCRIPTOR_LENGTH;
        if edid.len() < offset + DESCRIPTOR_LENGTH {
            break;
        }
        let block = &edid[offset..offset + DESCRIPTOR_LENGTH];
        if block[0] == 0 && block[1] == 0 && block[2] == 0 && block[3] == 0xfc && block[4] == 0 {
            name = String::from_utf8_lossy(&block[5..]).into_owned();
            break;
        }
    }
    let trimmed = name.trim_end_matches(|c: char| c.is_ascii_whitespace());
    trimmed
        .chars()
        .map(|c| {
            if c.is_ascii() && !c.is_ascii_control() {
                c
            } else {
                ' '
            }
        })
        .collect()
}

pub(crate) fn ids_match(saved: f64, id: i64) -> bool {
    saved.is_finite() && (saved == id as f64 || saved == (id as u64) as f64)
}

/// Find the native monitor whose name matches the Electron display ID.
pub(crate) fn monitor_index_for_display(
    saved_id: f64,
    displays: &[ElectronDisplay],
    monitor_names: &[String],
) -> Option<usize> {
    let display = displays
        .iter()
        .find(|display| ids_match(saved_id, display.id))?;
    monitor_names
        .iter()
        .position(|name| !name.is_empty() && name == &display.name)
}

pub(crate) fn current_displays() -> Vec<ElectronDisplay> {
    #[cfg(windows)]
    {
        return windows_displays();
    }
    #[cfg(target_os = "linux")]
    {
        return linux_displays();
    }
    #[allow(unreachable_code)]
    Vec::new()
}

#[cfg(windows)]
fn windows_displays() -> Vec<ElectronDisplay> {
    platform_windows::electron_displays()
}

#[cfg(target_os = "linux")]
fn linux_displays() -> Vec<ElectronDisplay> {
    platform_linux::electron_displays()
}

#[cfg(windows)]
mod platform_windows {
    use super::{windows_display_id, ElectronDisplay};
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct MonitorInfoExW {
        size: u32,
        monitor: Rect,
        work: Rect,
        flags: u32,
        device: [u16; 32],
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Luid {
        low: u32,
        high: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct PathInfo {
        source_adapter: Luid,
        source_id: u32,
        source_mode: u32,
        source_flags: u32,
        target_adapter: Luid,
        target_id: u32,
        target_rest: [u32; 9],
        flags: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct ModeInfo {
        data: [u64; 8],
    }

    #[repr(C)]
    struct SourceName {
        kind: u32,
        size: u32,
        adapter: Luid,
        id: u32,
        name: [u16; 32],
    }

    type MonitorEnumProc = unsafe extern "system" fn(
        monitor: *mut c_void,
        hdc: *mut c_void,
        rect: *mut Rect,
        data: isize,
    ) -> i32;

    #[link(name = "user32")]
    extern "system" {
        fn EnumDisplayMonitors(
            hdc: *mut c_void,
            clip: *const Rect,
            callback: MonitorEnumProc,
            data: isize,
        ) -> i32;
        fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MonitorInfoExW) -> i32;
        fn GetDisplayConfigBufferSizes(flags: u32, paths: *mut u32, modes: *mut u32) -> i32;
        fn QueryDisplayConfig(
            flags: u32,
            path_count: *mut u32,
            paths: *mut PathInfo,
            mode_count: *mut u32,
            modes: *mut ModeInfo,
            topology: *mut c_void,
        ) -> i32;
        fn DisplayConfigGetDeviceInfo(header: *mut SourceName) -> i32;
    }

    fn wide(value: &[u16]) -> String {
        let end = value.iter().position(|&c| c == 0).unwrap_or(value.len());
        String::from_utf16_lossy(&value[..end])
    }

    fn active_paths() -> Vec<PathInfo> {
        const ACTIVE: u32 = 2;
        for _ in 0..3 {
            let (mut path_count, mut mode_count) = (0, 0);
            let mut paths;
            // SAFETY: pointers refer to initialized counts or buffers sized from them.
            unsafe {
                if GetDisplayConfigBufferSizes(ACTIVE, &mut path_count, &mut mode_count) != 0 {
                    return Vec::new();
                }
                paths = vec![PathInfo::default(); path_count as usize];
                let mut modes = vec![ModeInfo::default(); mode_count as usize];
                let result = QueryDisplayConfig(
                    ACTIVE,
                    &mut path_count,
                    paths.as_mut_ptr(),
                    &mut mode_count,
                    modes.as_mut_ptr(),
                    std::ptr::null_mut(),
                );
                if result == 122 {
                    continue;
                }
                if result != 0 {
                    return Vec::new();
                }
                paths.truncate(path_count as usize);
                return paths;
            }
        }
        Vec::new()
    }

    fn path_for_device(device: &str) -> Option<(u32, i32, u32)> {
        for path in active_paths() {
            let mut source = SourceName {
                kind: 1,
                size: std::mem::size_of::<SourceName>() as u32,
                adapter: path.source_adapter,
                id: path.source_id,
                name: [0; 32],
            };
            // SAFETY: the header fields match DISPLAYCONFIG_SOURCE_DEVICE_NAME.
            let ok = unsafe { DisplayConfigGetDeviceInfo(&mut source) == 0 };
            if ok && wide(&source.name) == device {
                return Some((
                    path.target_adapter.low,
                    path.target_adapter.high,
                    path.target_id,
                ));
            }
        }
        None
    }

    unsafe extern "system" fn collect(
        monitor: *mut c_void,
        _hdc: *mut c_void,
        _rect: *mut Rect,
        data: isize,
    ) -> i32 {
        let displays = &mut *(data as *mut Vec<ElectronDisplay>);
        let mut info = MonitorInfoExW {
            size: std::mem::size_of::<MonitorInfoExW>() as u32,
            monitor: Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            work: Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            flags: 0,
            device: [0; 32],
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return 1;
        }
        let device = wide(&info.device);
        let path = path_for_device(&device);
        let (low, high, target, have_path) = match path {
            Some((low, high, target)) => (low, high, target, true),
            None => (0, 0, 0, false),
        };
        displays.push(ElectronDisplay {
            id: windows_display_id(low, high, target, &device, have_path),
            name: device,
        });
        1
    }

    pub(super) fn electron_displays() -> Vec<ElectronDisplay> {
        let mut displays = Vec::new();
        // SAFETY: the callback only writes to `displays`, which stays alive for the call.
        unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                collect,
                &mut displays as *mut Vec<ElectronDisplay> as isize,
            );
        }
        displays
    }
}

#[cfg(target_os = "linux")]
mod platform_linux {
    use super::{linux_display_id, ElectronDisplay};
    use std::ffi::{c_char, c_int, c_long, c_uchar, c_ulong, c_void, CStr};

    type Display = c_void;
    type Window = c_ulong;
    type Atom = c_ulong;
    type RROutput = c_ulong;
    type RRCrtc = c_ulong;
    type Time = c_ulong;

    const RR_CONNECTED: c_int = 0;
    const ANY_PROPERTY_TYPE: Atom = 0;

    #[repr(C)]
    struct ScreenResources {
        timestamp: Time,
        config_timestamp: Time,
        ncrtc: c_int,
        crtcs: *mut RRCrtc,
        noutput: c_int,
        outputs: *mut RROutput,
        nmode: c_int,
        modes: *mut c_void,
    }

    #[repr(C)]
    struct OutputInfo {
        timestamp: Time,
        crtc: RRCrtc,
        name: *mut c_char,
        name_len: c_int,
        mm_width: c_ulong,
        mm_height: c_ulong,
        connection: c_int,
        subpixel_order: c_int,
        ncrtc: c_int,
        crtcs: *mut RRCrtc,
        nclone: c_int,
        clones: *mut RROutput,
        nmode: c_int,
        npreferred: c_int,
        modes: *mut c_ulong,
    }

    #[link(name = "X11")]
    extern "C" {
        fn XOpenDisplay(name: *const c_char) -> *mut Display;
        fn XCloseDisplay(display: *mut Display) -> c_int;
        fn XDefaultRootWindow(display: *mut Display) -> Window;
        fn XInternAtom(display: *mut Display, name: *const c_char, only_if_exists: c_int) -> Atom;
        fn XFree(data: *mut c_void) -> c_int;
    }

    #[link(name = "Xrandr")]
    extern "C" {
        fn XRRGetScreenResourcesCurrent(
            display: *mut Display,
            window: Window,
        ) -> *mut ScreenResources;
        fn XRRFreeScreenResources(resources: *mut ScreenResources);
        fn XRRGetOutputInfo(
            display: *mut Display,
            resources: *mut ScreenResources,
            output: RROutput,
        ) -> *mut OutputInfo;
        fn XRRFreeOutputInfo(info: *mut OutputInfo);
        fn XRRGetOutputProperty(
            display: *mut Display,
            output: RROutput,
            property: Atom,
            offset: c_long,
            length: c_long,
            pending: c_int,
            delete: c_int,
            req_type: Atom,
            actual_type: *mut Atom,
            actual_format: *mut c_int,
            nitems: *mut c_ulong,
            bytes_after: *mut c_ulong,
            prop: *mut *mut c_uchar,
        ) -> c_int;
    }

    fn edid_for(display: *mut Display, output: RROutput, atom: Atom) -> Vec<u8> {
        let mut actual_type = 0;
        let mut actual_format = 0;
        let mut nitems = 0;
        let mut bytes_after = 0;
        let mut prop = std::ptr::null_mut();
        // SAFETY: the output property call writes into the provided locals.
        let status = unsafe {
            XRRGetOutputProperty(
                display,
                output,
                atom,
                0,
                128,
                0,
                0,
                ANY_PROPERTY_TYPE,
                &mut actual_type,
                &mut actual_format,
                &mut nitems,
                &mut bytes_after,
                &mut prop,
            )
        };
        if status != 0 || prop.is_null() || actual_format != 8 {
            if !prop.is_null() {
                unsafe { XFree(prop as *mut c_void) };
            }
            return Vec::new();
        }
        let bytes = unsafe { std::slice::from_raw_parts(prop, nitems as usize) }.to_vec();
        unsafe { XFree(prop as *mut c_void) };
        bytes
    }

    pub(super) fn electron_displays() -> Vec<ElectronDisplay> {
        // SAFETY: XOpenDisplay returns null when no X server is available.
        let display = unsafe { XOpenDisplay(std::ptr::null()) };
        if display.is_null() {
            return Vec::new();
        }
        let displays = unsafe { read_displays(display) };
        unsafe { XCloseDisplay(display) };
        displays
    }

    unsafe fn read_displays(display: *mut Display) -> Vec<ElectronDisplay> {
        let root = XDefaultRootWindow(display);
        let resources = XRRGetScreenResourcesCurrent(display, root);
        if resources.is_null() {
            return Vec::new();
        }
        let edid_atom = XInternAtom(display, c"EDID".as_ptr(), 0);
        let count = (*resources).noutput.max(0) as usize;
        let outputs = if (*resources).outputs.is_null() {
            &[]
        } else {
            std::slice::from_raw_parts((*resources).outputs, count)
        };
        let mut displays = Vec::new();
        for (index, output) in outputs.iter().copied().enumerate() {
            let info = XRRGetOutputInfo(display, resources, output);
            if info.is_null() {
                continue;
            }
            let connected = (*info).connection == RR_CONNECTED && (*info).crtc != 0;
            let name = if (*info).name.is_null() {
                String::new()
            } else {
                CStr::from_ptr((*info).name).to_string_lossy().into_owned()
            };
            XRRFreeOutputInfo(info);
            if !connected || name.is_empty() {
                continue;
            }
            let edid = if edid_atom == 0 {
                Vec::new()
            } else {
                edid_for(display, output, edid_atom)
            };
            displays.push(ElectronDisplay {
                id: linux_display_id(&edid, output as u32, index),
                name,
            });
        }
        XRRFreeScreenResources(resources);
        displays
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persistent_hash_matches_chromium() {
        assert_eq!(persistent_hash(b"123/0/256"), 2341918900);
        assert_eq!(persistent_hash(br"\\.\DISPLAY1"), 2528732444);
    }

    #[test]
    fn windows_display_id_uses_the_adapter_path() {
        assert_eq!(
            windows_display_id(123, 0, 256, r"\\.\DISPLAY1", true),
            2341918900
        );
        assert_eq!(
            windows_display_id(0, 0, 0, r"\\.\DISPLAY1", false),
            2528732444
        );
    }

    #[test]
    fn linux_display_id_falls_back_to_the_randr_output() {
        assert_eq!(linux_display_id(&[], 0x3b, 0), 0x3b);
        assert_eq!(linux_display_id(&[], 0x100, 2), 2);
    }

    #[test]
    fn linux_display_id_includes_the_edid_name() {
        let mut edid = vec![0; 128];
        edid[8] = 0x12;
        edid[9] = 0x34;
        edid[54] = 0;
        edid[55] = 0;
        edid[56] = 0;
        edid[57] = 0xfc;
        edid[58] = 0;
        edid[59..72].copy_from_slice(b"Panel Name\n  ");
        let id = linux_display_id(&edid, 3, 0);
        let name_hash = persistent_hash(b"Panel Name");
        let expected = (0x1234i64 << 40) | ((name_hash as i64) << 8) | 3;
        assert_eq!(id, expected);
    }

    #[test]
    fn saved_display_id_selects_the_named_monitor() {
        let displays = [ElectronDisplay {
            id: 59,
            name: "HDMI-1".into(),
        }];
        let names = ["eDP-1".into(), "HDMI-1".into()];
        assert_eq!(monitor_index_for_display(59.0, &displays, &names), Some(1));
        assert_eq!(monitor_index_for_display(7.0, &displays, &names), None);
    }
}
