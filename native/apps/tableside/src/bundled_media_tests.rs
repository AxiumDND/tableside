use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(crate) struct TempDir(pub PathBuf);

impl TempDir {
    pub(crate) fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "tableside media test {} {} {}",
            std::process::id(),
            unique,
            NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn available() -> bool {
    let path = tableside_core::paths::find_ffmpeg();
    if path.is_absolute() || path.components().count() > 1 {
        return path.is_file();
    }
    assert!(
        std::env::var_os("TABLESIDE_REQUIRE_BUNDLED_FFMPEG").is_none(),
        "CI requires the bundled FFmpeg; run node native/ffmpeg/fetch.mjs"
    );
    let found = Command::new(&path)
        .arg("-version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false);
    if !found {
        eprintln!("Skipping media test: run node native/ffmpeg/fetch.mjs to download FFmpeg.");
    }
    found
}

fn generate(output: &Path, args: &[&str]) {
    let result = super::ffmpeg_command()
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x240:rate=10",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=44100",
            "-t",
            "0.5",
        ])
        .args(args)
        .arg(output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "Could not generate {}: {}",
        output.display(),
        String::from_utf8_lossy(&result.stderr)
    );
}

pub(crate) fn fixtures(dir: &Path) -> Vec<PathBuf> {
    let cases: &[(&str, &[&str])] = &[
        (
            "video h264.mp4",
            &["-c:v", "libopenh264", "-pix_fmt", "yuv420p", "-c:a", "aac"],
        ),
        (
            "video vp9.webm",
            &[
                "-c:v",
                "libvpx-vp9",
                "-deadline",
                "realtime",
                "-c:a",
                "libopus",
            ],
        ),
        ("video.mov", &["-c:v", "mpeg4", "-c:a", "aac"]),
        ("audio opus.webm", &["-vn", "-c:a", "libopus"]),
        ("audio vorbis.webm", &["-vn", "-c:a", "libvorbis"]),
    ];
    cases
        .iter()
        .map(|(name, args)| {
            let path = dir.join(name);
            generate(&path, args);
            path
        })
        .collect()
}

fn check_audio(path: &Path) {
    let converted =
        super::convert_audio(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let decoder = super::open_decoder(&converted).unwrap();
    let samples: Vec<i16> = decoder.collect();
    assert!(
        !samples.is_empty(),
        "No audio decoded from {}",
        path.display()
    );
    assert!(
        samples.iter().any(|sample| *sample != 0),
        "Silent audio decoded from {}",
        path.display()
    );
    let _ = fs::remove_file(converted);
}

#[test]
fn converts_video_sound_and_webm_audio() {
    if !available() {
        return;
    }
    let temp = TempDir::new();
    for path in fixtures(&temp.0) {
        check_audio(&path);
    }
    let invalid = temp.0.join("invalid.webm");
    fs::write(&invalid, b"not media").unwrap();
    assert!(super::convert_audio(&invalid).is_err());
}

#[test]
fn packaged_layout_child() {
    let Some(root) = std::env::var_os("TABLESIDE_TEST_MEDIA_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    let expected = PathBuf::from(std::env::var_os("TABLESIDE_TEST_EXPECTED_FFMPEG").unwrap());
    let found = tableside_core::paths::find_ffmpeg();
    assert_eq!(
        found.canonicalize().unwrap(),
        expected.canonicalize().unwrap()
    );
    for entry in fs::read_dir(root.join("media")).unwrap() {
        let path = entry.unwrap().path();
        check_audio(&path);
        let name = path.file_name().unwrap().to_string_lossy();
        if name.starts_with("video") {
            let output = super::ffmpeg_command()
                .args(["-hide_banner", "-loglevel", "error", "-i"])
                .arg(&path)
                .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
                .output()
                .unwrap();
            assert!(output.status.success());
            assert_eq!(output.stdout.len(), 320 * 240 * 4);
        }
    }
    fs::write(root.join("child-success"), b"ok").unwrap();
}

fn link_or_copy(source: &Path, dest: &Path) {
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    if fs::hard_link(source, dest).is_err() {
        fs::copy(source, dest).unwrap();
    }
}

#[test]
fn packaged_layouts_decode_media_without_system_ffmpeg() {
    if !available() {
        return;
    }
    let ffmpeg = tableside_core::paths::find_ffmpeg();
    if !ffmpeg.is_file() {
        // A system FFmpeg found through PATH is unavailable to the child process.
        return;
    }
    let temp = TempDir::new();
    let media = temp.0.join("media");
    fs::create_dir_all(&media).unwrap();
    fixtures(&media);

    let current = std::env::current_exe().unwrap();
    let suffix = std::env::consts::EXE_SUFFIX;
    let binary = format!("ffmpeg{suffix}");
    let test_name = format!(
        "{}::packaged_layout_child",
        module_path!().split_once("::").unwrap().1
    );

    for (layout, exe, resources) in [
        ("windows", "Tableside", "ffmpeg"),
        ("linux-dm", "usr/bin/Tableside", "usr/lib/Tableside/ffmpeg"),
        (
            "linux-player",
            "usr/bin/Tableside-Player",
            "usr/lib/Tableside-Player/ffmpeg",
        ),
    ] {
        let root = temp.0.join(layout);
        let exe = root.join(format!("{exe}{suffix}"));
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        // Copy the test executable so current_exe() resolves to this layout.
        fs::copy(&current, &exe).unwrap();
        let bundled = root.join(resources).join(&binary);
        link_or_copy(&ffmpeg, &bundled);

        let marker = temp.0.join("child-success");
        let _ = fs::remove_file(&marker);
        let start = Instant::now();
        loop {
            let result = Command::new(&exe)
                .args(["--exact", &test_name, "--nocapture", "--test-threads=1"])
                .current_dir(&media)
                .env("PATH", "")
                .env("TABLESIDE_TEST_MEDIA_ROOT", &temp.0)
                .env("TABLESIDE_TEST_EXPECTED_FFMPEG", &bundled)
                .output();
            match result {
                Err(error)
                    if error.kind() == std::io::ErrorKind::ExecutableFileBusy
                        && start.elapsed() < Duration::from_secs(5) =>
                {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(error) => panic!("Could not run {}: {error}", exe.display()),
                Ok(output) => {
                    assert!(
                        output.status.success(),
                        "{layout} failed:\n{}\n{}",
                        String::from_utf8_lossy(&output.stdout),
                        String::from_utf8_lossy(&output.stderr)
                    );
                    assert!(marker.is_file(), "{layout} child test did not run");
                    break;
                }
            }
        }
        fs::remove_file(&exe).unwrap();
    }
}
