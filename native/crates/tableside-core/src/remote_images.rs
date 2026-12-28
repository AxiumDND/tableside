//! Download and cache HTTP(S) images embedded in notes and scenes.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const PREFIX: &str = ".tableside-remote-images";
const MAX_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Default)]
struct Entry {
    url: String,
    loading: bool,
    failed: Option<Instant>,
}

fn entries() -> &'static Mutex<HashMap<String, Entry>> {
    static ENTRIES: OnceLock<Mutex<HashMap<String, Entry>>> = OnceLock::new();
    ENTRIES.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn parse(reference: &str) -> Option<String> {
    let mut text = reference.trim();
    if let Some(inner) = text.strip_prefix('<') {
        text = inner.split('>').next()?.trim();
    } else if let Some((url, title)) = text.split_once(char::is_whitespace) {
        let title = title.trim();
        if title.starts_with('"') || title.starts_with('\'') || title.starts_with('(') {
            text = url;
        }
    }
    let lower = text.get(..8).unwrap_or(text).to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return None;
    }
    let url = url::Url::parse(text).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.host_str().is_some()).then(|| url.to_string())
}

fn id(url: &str) -> String {
    use sha1::{Digest, Sha1};
    hex::encode(Sha1::digest(url.as_bytes()))
}

/// Register a remote image and return a key usable wherever campaign image paths are used.
pub fn register(reference: &str) -> Option<String> {
    let url = parse(reference)?;
    let id = id(&url);
    let mut map = entries().lock().unwrap_or_else(|e| e.into_inner());
    map.entry(id.clone()).or_insert_with(|| Entry {
        url,
        ..Default::default()
    });
    Some(format!("{PREFIX}/{id}"))
}

fn path_id(path: &Path) -> Option<String> {
    let mut components = path.components().rev();
    let last = components.next()?.as_os_str().to_str()?;
    let parent = components.next()?.as_os_str().to_str()?;
    (parent == PREFIX && last.len() == 40 && last.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| last.to_string())
}

pub fn url_for_path(path: &Path) -> Option<String> {
    let id = path_id(path)?;
    entries()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .map(|e| e.url.clone())
}

fn cache_path(url: &str) -> PathBuf {
    std::env::temp_dir()
        .join(format!("tableside-remote-images-{}", std::process::id()))
        .join(format!("{}.img", id(url)))
}

fn download(url: &str) -> Result<PathBuf, String> {
    let path = cache_path(url);
    if path.is_file() {
        return Ok(path);
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .get(url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    if response.content_length().is_some_and(|len| len > MAX_BYTES) {
        return Err("Remote image is too large.".into());
    }
    let mut bytes = Vec::new();
    response
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Remote image is too large.".into());
    }
    crate::images::decode(&bytes)?;
    let parent = path.parent().ok_or("Invalid image cache path.")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let partial = path.with_extension(format!("{seq}.partial"));
    std::fs::write(&partial, &bytes).map_err(|e| e.to_string())?;
    if let Err(error) = std::fs::rename(&partial, &path) {
        let _ = std::fs::remove_file(&partial);
        if !path.is_file() {
            return Err(error.to_string());
        }
    }
    Ok(path)
}

/// Return the cached file, starting a background download when needed.
pub fn cached_or_fetch(url: &str, on_done: impl FnOnce() + Send + 'static) -> Option<PathBuf> {
    let url = parse(url)?;
    let path = cache_path(&url);
    if path.is_file() {
        return Some(path);
    }
    let id = id(&url);
    {
        let mut map = entries().lock().unwrap_or_else(|e| e.into_inner());
        let entry = map.entry(id.clone()).or_insert_with(|| Entry {
            url: url.clone(),
            ..Default::default()
        });
        if entry.loading
            || entry
                .failed
                .is_some_and(|failed| failed.elapsed() < Duration::from_secs(30))
        {
            return None;
        }
        entry.loading = true;
    }
    std::thread::spawn(move || {
        let result = download(&url);
        {
            let mut map = entries().lock().unwrap_or_else(|e| e.into_inner());
            if let Some(entry) = map.get_mut(&id) {
                entry.loading = false;
                entry.failed = result.as_ref().err().map(|_| Instant::now());
            }
        }
        on_done();
    });
    None
}

pub fn failed(url: &str) -> bool {
    let Some(url) = parse(url) else {
        return false;
    };
    entries()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id(&url))
        .is_some_and(|e| e.failed.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn accepts_only_http_and_https_images() {
        assert_eq!(
            parse("<https://example.com/a.gif>").as_deref(),
            Some("https://example.com/a.gif")
        );
        assert_eq!(
            parse("http://example.com/a.png \"Title\"").as_deref(),
            Some("http://example.com/a.png")
        );
        for value in [
            "file:///tmp/a.png",
            "Art/a.png",
            "data:image/png;base64,AA",
            "https://",
        ] {
            assert_eq!(parse(value), None, "{value}");
        }
        let key = register("https://example.com/map.png").unwrap();
        assert_eq!(
            url_for_path(&Path::new("/campaign").join(&key)).as_deref(),
            Some("https://example.com/map.png")
        );
        assert_eq!(url_for_path(Path::new("/campaign/Art/map.png")), None);
    }

    #[test]
    fn downloads_and_caches_remote_images() {
        let image = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            2,
            2,
            image::Rgba([10, 20, 30, 255]),
        ));
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let body = png.into_inner();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/image", listener.local_addr().unwrap());
        let expected = body.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 2048];
            let _ = stream.read(&mut request);
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(&body).unwrap();
        });
        let (tx, rx) = std::sync::mpsc::channel();
        assert!(cached_or_fetch(&url, move || {
            let _ = tx.send(());
        })
        .is_none());
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        server.join().unwrap();
        let path = cached_or_fetch(&url, || {}).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), expected);
        let _ = std::fs::remove_file(path);
    }
}
