//! Translate audio output identifiers saved by the Electron app.

use std::path::Path;

#[derive(Debug, Clone)]
pub struct OutputDevice {
    pub raw_id: String,
    pub native_name: String,
}

pub fn is_electron_id(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn electron_id(origin: &str, raw_id: &str, salt: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut key = [0u8; 64];
    if origin.len() > 64 {
        key[..32].copy_from_slice(&Sha256::digest(origin.as_bytes()));
    } else {
        key[..origin.len()].copy_from_slice(origin.as_bytes());
    }
    let mut inner = Sha256::new();
    inner.update(key.map(|b| b ^ 0x36));
    inner.update(raw_id.as_bytes());
    inner.update(salt.as_bytes());
    let inner = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(key.map(|b| b ^ 0x5c));
    outer.update(inner);
    hex::encode(outer.finalize())
}

fn salts(data_dir: &Path) -> Vec<String> {
    let mut dirs = vec![data_dir.to_path_buf()];
    if let Some(parent) = data_dir.parent() {
        dirs.push(parent.join("table-dm"));
    }
    dirs.into_iter()
        .filter_map(|dir| {
            let raw = std::fs::read_to_string(dir.join("Preferences")).ok()?;
            let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
            value
                .get("media")?
                .get("device_id_salt")?
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .collect()
}

pub fn resolve(
    saved: &str,
    salts: &[String],
    devices: &[OutputDevice],
    extra_origins: &[String],
) -> Option<String> {
    if saved == "default" || saved == "communications" {
        return Some(String::new());
    }
    if !is_electron_id(saved) {
        return None;
    }
    let mut origins = vec![
        "file://".to_string(),
        "null".to_string(),
        "http://localhost:5173".to_string(),
        "http://127.0.0.1:5173".to_string(),
    ];
    origins.extend(extra_origins.iter().cloned());
    for salt in salts {
        for device in devices {
            for origin in &origins {
                if electron_id(origin, &device.raw_id, salt) == saved {
                    return Some(device.native_name.clone());
                }
            }
        }
    }
    None
}

/// Return the native output name when an Electron setting can be translated.
pub fn migrate(data_dir: &Path, saved: &str, native_devices: &[String]) -> Option<String> {
    if native_devices.iter().any(|name| name == saved) {
        return None;
    }
    if saved == "default" || saved == "communications" {
        return Some(String::new());
    }
    if !is_electron_id(saved) {
        return None;
    }
    let salts = salts(data_dir);
    if salts.is_empty() {
        return None;
    }
    let devices = platform_devices(native_devices);
    let mut origins = Vec::new();
    if let Ok(url) = std::env::var("ELECTRON_RENDERER_URL") {
        if let Ok(url) = url::Url::parse(&url) {
            origins.push(url.origin().ascii_serialization());
        }
    }
    resolve(saved, &salts, &devices, &origins)
}

#[cfg(target_os = "linux")]
fn platform_devices(native: &[String]) -> Vec<OutputDevice> {
    let mut devices: Vec<OutputDevice> = native
        .iter()
        .map(|name| OutputDevice {
            raw_id: name.clone(),
            native_name: name.clone(),
        })
        .collect();
    // Electron on Linux normally enumerates PulseAudio sinks.
    if let Ok(output) = std::process::Command::new("pactl")
        .args(["-f", "json", "list", "sinks"])
        .output()
    {
        if output.status.success() {
            if let Ok(serde_json::Value::Array(sinks)) = serde_json::from_slice(&output.stdout) {
                for sink in sinks {
                    let Some(id) = sink["name"].as_str() else {
                        continue;
                    };
                    if let Some(name) = linux_pulse_device(id, &sink["properties"], native) {
                        devices.push(OutputDevice {
                            raw_id: id.to_string(),
                            native_name: name,
                        });
                    }
                }
            }
        }
    }
    devices
}

#[cfg(target_os = "linux")]
fn linux_pulse_device(
    id: &str,
    properties: &serde_json::Value,
    native: &[String],
) -> Option<String> {
    if let Some(name) = native.iter().find(|name| name.as_str() == id) {
        return Some(name.clone());
    }
    let card = properties["alsa.card_id"]
        .as_str()
        .or_else(|| properties["alsa.id"].as_str());
    if let Some(card) = card {
        let matches: Vec<_> = native
            .iter()
            .filter(|name| {
                name.split_once(':').is_some_and(|(_, rest)| {
                    rest.split(',').any(|part| part == format!("CARD={card}"))
                })
            })
            .collect();
        if let Some(name) = matches
            .iter()
            .find(|name| name.starts_with("sysdefault:"))
            .or_else(|| matches.iter().find(|name| name.starts_with("plughw:")))
            .or_else(|| matches.first())
        {
            return Some((*name).clone());
        }
    }
    None
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn platform_devices(native: &[String]) -> Vec<OutputDevice> {
    native
        .iter()
        .map(|name| OutputDevice {
            raw_id: name.clone(),
            native_name: name.clone(),
        })
        .collect()
}

#[cfg(target_os = "windows")]
fn platform_devices(native: &[String]) -> Vec<OutputDevice> {
    windows_devices()
        .into_iter()
        .filter(|device| native.contains(&device.native_name))
        .collect()
}

#[cfg(target_os = "windows")]
fn windows_devices() -> Vec<OutputDevice> {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    #[repr(C)]
    struct PropertyKey {
        fmtid: Guid,
        pid: u32,
    }
    #[repr(C)]
    struct PropVariant {
        vt: u16,
        reserved: [u16; 3],
        data: [usize; 2],
    }
    #[repr(C)]
    struct Object {
        vtbl: *const *const c_void,
    }
    struct Com(*mut Object);
    impl Com {
        unsafe fn method(&self, index: usize) -> *const c_void {
            *(*self.0).vtbl.add(index)
        }
    }
    impl Drop for Com {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let release: unsafe extern "system" fn(*mut Object) -> u32 =
                        std::mem::transmute(self.method(2));
                    release(self.0);
                }
            }
        }
    }
    struct Apartment(bool);
    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
        fn CoUninitialize();
        fn CoCreateInstance(
            clsid: *const Guid,
            outer: *mut c_void,
            context: u32,
            iid: *const Guid,
            out: *mut *mut Object,
        ) -> i32;
        fn CoTaskMemFree(memory: *mut c_void);
        fn PropVariantClear(value: *mut PropVariant) -> i32;
    }

    const CLSID_ENUMERATOR: Guid = Guid(
        0xBCDE0395,
        0xE52F,
        0x467C,
        [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E],
    );
    const IID_ENUMERATOR: Guid = Guid(
        0xA95664D2,
        0x9614,
        0x4F35,
        [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6],
    );
    const FRIENDLY_NAME: PropertyKey = PropertyKey {
        fmtid: Guid(
            0xa45c254e,
            0xdf1c,
            0x4efd,
            [0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0],
        ),
        pid: 14,
    };

    unsafe fn wide(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }

    let mut devices = Vec::new();
    unsafe {
        let initialized = CoInitializeEx(null_mut(), 2);
        let _apartment = Apartment(initialized >= 0);
        let mut raw = null_mut();
        if CoCreateInstance(
            &CLSID_ENUMERATOR,
            null_mut(),
            23, // CLSCTX_ALL
            &IID_ENUMERATOR,
            &mut raw,
        ) < 0
            || raw.is_null()
        {
            return devices;
        }
        let enumerator = Com(raw);
        let enum_endpoints: unsafe extern "system" fn(
            *mut Object,
            i32,
            u32,
            *mut *mut Object,
        ) -> i32 = std::mem::transmute(enumerator.method(3));
        let mut raw = null_mut();
        if enum_endpoints(enumerator.0, 0, 1, &mut raw) < 0 || raw.is_null() {
            return devices;
        }
        let collection = Com(raw);
        let get_count: unsafe extern "system" fn(*mut Object, *mut u32) -> i32 =
            std::mem::transmute(collection.method(3));
        let item: unsafe extern "system" fn(*mut Object, u32, *mut *mut Object) -> i32 =
            std::mem::transmute(collection.method(4));
        let mut count = 0;
        if get_count(collection.0, &mut count) < 0 {
            return devices;
        }
        for index in 0..count {
            let mut raw = null_mut();
            if item(collection.0, index, &mut raw) < 0 || raw.is_null() {
                continue;
            }
            let device = Com(raw);
            let get_id: unsafe extern "system" fn(*mut Object, *mut *mut u16) -> i32 =
                std::mem::transmute(device.method(5));
            let mut id_ptr = null_mut();
            if get_id(device.0, &mut id_ptr) < 0 {
                continue;
            }
            let raw_id = wide(id_ptr);
            CoTaskMemFree(id_ptr as *mut c_void);

            let open_store: unsafe extern "system" fn(*mut Object, u32, *mut *mut Object) -> i32 =
                std::mem::transmute(device.method(4));
            let mut raw = null_mut();
            if open_store(device.0, 0, &mut raw) < 0 || raw.is_null() {
                continue;
            }
            let store = Com(raw);
            let get_value: unsafe extern "system" fn(
                *mut Object,
                *const PropertyKey,
                *mut PropVariant,
            ) -> i32 = std::mem::transmute(store.method(5));
            let mut value = PropVariant {
                vt: 0,
                reserved: [0; 3],
                data: [0; 2],
            };
            if get_value(store.0, &FRIENDLY_NAME, &mut value) >= 0 && value.vt == 31 {
                let name = wide(value.data[0] as *const u16);
                if !raw_id.is_empty() && !name.is_empty() {
                    devices.push(OutputDevice {
                        raw_id,
                        native_name: name,
                    });
                }
            }
            PropVariantClear(&mut value);
        }
    }
    devices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_electron_audio_ids_and_leaves_unknown_ids_unresolved() {
        let devices = vec![
            OutputDevice {
                raw_id: "{0.0.0.00000000}.{speakers}".into(),
                native_name: "Speakers".into(),
            },
            OutputDevice {
                raw_id: "{0.0.0.00000000}.{tv}".into(),
                native_name: "HDMI TV".into(),
            },
        ];
        let salt = vec!["test-salt".to_string()];
        let saved = electron_id("file://", &devices[1].raw_id, &salt[0]);
        assert_eq!(
            resolve(&saved, &salt, &devices, &[]).as_deref(),
            Some("HDMI TV")
        );
        assert_eq!(resolve(&saved, &["other".into()], &devices, &[]), None);
        assert_eq!(resolve("Speakers", &salt, &devices, &[]), None);
        assert_eq!(
            resolve("default", &salt, &devices, &[]).as_deref(),
            Some("")
        );
    }

    #[test]
    fn matches_standard_hmac_sha256_vector() {
        // RFC 4231, test case 2.
        assert_eq!(
            electron_id("Jefe", "what do ya want ", "for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }
}
