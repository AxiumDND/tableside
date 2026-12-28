use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use base64::Engine;
use tableside_core::paths::player_data_dir;
use tableside_core::update::{
    channel_update_offer, linux_prefers_appimage, preferred_package_kind, release_has_native_app,
    select_beta_release, NativeApp, NativeRelease, PackageKind, ReleaseAsset, UpdateChannel,
    UpdateOffer,
};
use tableside_core::version::APP_VERSION;

const LATEST: &str = "https://api.github.com/repos/AxiumDND/tableside/releases/latest";
const RELEASES: &str = "https://api.github.com/repos/AxiumDND/tableside/releases";

pub fn channel() -> UpdateChannel {
    UpdateChannel::load(&player_data_dir())
}

pub fn save_channel(channel: UpdateChannel) -> std::io::Result<()> {
    channel.save(&player_data_dir())
}

#[derive(Debug, Clone)]
pub enum UpdateCheck {
    Development,
    Current,
    Available(UpdateOffer),
    Unsigned { version: String },
    NoNativeRelease,
    Failed(String),
}

pub fn running_packaged() -> bool {
    if std::env::var_os("TABLESIDE_FORCE_UPDATE_CHECK").is_some() {
        return true;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let path = exe.to_string_lossy();
    !(path.contains("/target/debug/")
        || path.contains("/target/release/")
        || path.contains("\\target\\debug\\")
        || path.contains("\\target\\release\\"))
}

pub fn check_for_update() -> UpdateCheck {
    if !running_packaged() {
        return UpdateCheck::Development;
    }
    let channel = channel();
    match fetch_release(channel) {
        Ok(Some(release)) => decide_for_channel(&release, channel),
        Ok(None) => UpdateCheck::NoNativeRelease,
        Err(error) => UpdateCheck::Failed(error),
    }
}

#[cfg(test)]
pub fn decide(release: &NativeRelease) -> UpdateCheck {
    decide_for_channel(release, UpdateChannel::Stable)
}

pub fn decide_for_channel(release: &NativeRelease, channel: UpdateChannel) -> UpdateCheck {
    if !release_has_native_app(release, NativeApp::Player) {
        return UpdateCheck::NoNativeRelease;
    }
    let kind = preferred_package_kind(cfg!(windows), linux_prefers_appimage());
    match channel_update_offer(release, NativeApp::Player, kind, APP_VERSION, channel) {
        Some(offer) if offer.signature_url.is_some() => UpdateCheck::Available(offer),
        Some(offer) => UpdateCheck::Unsigned {
            version: offer.version,
        },
        None => UpdateCheck::Current,
    }
}

pub fn install_offer(offer: &UpdateOffer) -> Result<String, String> {
    check_offer_channel(offer, channel())?;
    let Some(signature_url) = &offer.signature_url else {
        return Err(format!(
            "Tableside Player {} is listed, but this build will not install an unsigned update.",
            offer.version
        ));
    };
    let folder = std::env::temp_dir().join("tableside-player-update");
    fs::create_dir_all(&folder).map_err(|error| format!("Could not prepare the update folder: {error}"))?;
    let package_path = folder.join(&offer.asset_name);
    let signature_path = folder.join(format!("{}.sig", offer.asset_name));
    download(&offer.download_url, &package_path)?;
    download(signature_url, &signature_path)?;
    let package = fs::read(&package_path).map_err(|error| format!("Could not read the downloaded update: {error}"))?;
    let signature = fs::read_to_string(&signature_path)
        .map_err(|error| format!("Could not read the update signature: {error}"))?;
    verify_signature(&package, &signature)?;
    check_offer_channel(offer, channel())?;
    launch_installer(&package_path, offer.kind)?;
    Ok(format!(
        "Tableside Player {} is installing. Close this window if the installer asks.",
        offer.version
    ))
}

fn check_offer_channel(offer: &UpdateOffer, channel: UpdateChannel) -> Result<(), String> {
    if offer.prerelease && channel != UpdateChannel::Beta {
        return Err("This is a test (beta) update. Enable beta updates to install it.".into());
    }
    Ok(())
}

pub fn dismissed_version() -> Option<String> {
    fs::read_to_string(dismissed_path())
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub fn dismiss_version(version: &str) {
    let _ = fs::create_dir_all(player_data_dir());
    let _ = fs::write(dismissed_path(), version);
}

fn dismissed_path() -> PathBuf {
    player_data_dir().join("dismissed-update.txt")
}

fn fetch_release(channel: UpdateChannel) -> Result<Option<NativeRelease>, String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent(format!("Tableside-Player/{APP_VERSION}"))
        .build()
        .map_err(|error| format!("Could not check for updates: {error}"))?;
    fetch_release_from(&client, channel, LATEST, RELEASES)
}

fn get_json(client: &reqwest::blocking::Client, url: &str) -> Result<serde_json::Value, String> {
    let response = client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|error| format!("Could not check for updates: {error}"))?;
    if !response.status().is_success() {
        return Err("No published native Tableside release is available yet.".into());
    }
    response
        .json()
        .map_err(|error| format!("Could not read the release list: {error}"))
}

fn fetch_release_from(
    client: &reqwest::blocking::Client,
    channel: UpdateChannel,
    latest_url: &str,
    releases_url: &str,
) -> Result<Option<NativeRelease>, String> {
    if channel == UpdateChannel::Stable {
        let body = get_json(client, latest_url)?;
        return parse_release(&body)
            .map(Some)
            .ok_or_else(|| "Could not read the latest release.".into());
    }
    let kind = preferred_package_kind(cfg!(windows), linux_prefers_appimage());
    let mut releases = Vec::new();
    // Include GitHub Latest even if it is older than the first page of releases.
    let latest = client
        .get(latest_url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|error| format!("Could not check for updates: {error}"))?;
    if latest.status() != reqwest::StatusCode::NOT_FOUND {
        if !latest.status().is_success() {
            return Err(format!(
                "Could not check for updates: GitHub returned {}.",
                latest.status()
            ));
        }
        let body: serde_json::Value = latest
            .json()
            .map_err(|error| format!("Could not read the release list: {error}"))?;
        releases.push(parse_release(&body).ok_or("Could not read the latest release.")?);
    }
    for page in 1.. {
        let separator = if releases_url.contains('?') { '&' } else { '?' };
        let body = get_json(
            client,
            &format!("{releases_url}{separator}per_page=100&page={page}"),
        )?;
        let rows = body.as_array().ok_or("Could not read the release list.")?;
        let current: Vec<_> = rows.iter().filter_map(parse_release).collect();
        let found = select_beta_release(&current, NativeApp::Player, kind).is_some();
        releases.extend(current);
        // GitHub lists the newest releases first.
        if rows.len() < 100 || found {
            break;
        }
    }
    Ok(select_beta_release(&releases, NativeApp::Player, kind).cloned())
}

pub fn parse_release(body: &serde_json::Value) -> Option<NativeRelease> {
    let tag_name = body.get("tag_name")?.as_str()?.to_string();
    let assets = body
        .get("assets")
        .and_then(|value| value.as_array())
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    Some(ReleaseAsset {
                        name: row.get("name")?.as_str()?.to_string(),
                        download_url: row.get("browser_download_url")?.as_str()?.to_string(),
                        size: row.get("size").and_then(|value| value.as_u64()).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(NativeRelease {
        tag_name,
        draft: body.get("draft").and_then(|value| value.as_bool()).unwrap_or(false),
        prerelease: body
            .get("prerelease")
            .and_then(|value| value.as_bool())
            .unwrap_or(false),
        assets,
    })
}

fn download(url: &str, dest: &Path) -> Result<(), String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent(format!("Tableside-Player/{APP_VERSION}"))
        .build()
        .map_err(|error| format!("Could not download the update: {error}"))?;
    let bytes = client
        .get(url)
        .send()
        .and_then(|response| response.error_for_status())
        .and_then(|response| response.bytes())
        .map_err(|error| format!("Could not download the update: {error}"))?;
    fs::write(dest, bytes).map_err(|error| format!("Could not save the update: {error}"))
}

fn verify_signature(package: &[u8], signature_text: &str) -> Result<(), String> {
    let public_key = decode_minisign_text(include_str!("../../../updater.pub"))?;
    let signature_text = decode_minisign_text(signature_text)?;
    let public_key = minisign_verify::PublicKey::decode(&public_key)
        .map_err(|error| format!("Could not read the updater public key: {error}"))?;
    let signature = minisign_verify::Signature::decode(&signature_text)
        .map_err(|error| format!("Could not read the update signature: {error}"))?;
    public_key.verify(package, &signature, true).map_err(|_| {
        "The update signature did not match. This player client will not install it.".into()
    })
}

fn decode_minisign_text(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.contains("untrusted comment:") {
        return Ok(trimmed.to_string());
    }
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .map_err(|error| format!("Could not read the updater key or signature: {error}"))?;
    String::from_utf8(decoded).map_err(|error| format!("Could not read the updater key or signature: {error}"))
}

fn launch_installer(path: &Path, kind: PackageKind) -> Result<(), String> {
    match kind {
        PackageKind::AppImage => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mut permissions = fs::metadata(path)
                    .map_err(|error| format!("Could not open the update: {error}"))?
                    .permissions();
                permissions.set_mode(0o755);
                fs::set_permissions(path, permissions)
                    .map_err(|error| format!("Could not open the update: {error}"))?;
            }
            Command::new(path)
                .spawn()
                .map_err(|error| format!("Could not start the update: {error}"))?;
        }
        PackageKind::Nsis | PackageKind::Deb => {
            open_path(path)?;
        }
    }
    Ok(())
}

fn open_path(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("cmd")
            .args(["/C", "start", "", &path.to_string_lossy()])
            .spawn()
            .map_err(|error| format!("Could not start the installer: {error}"))?;
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|error| format!("Could not open the installer: {error}"))?;
        Ok(())
    }
}

pub fn check_message(check: &UpdateCheck) -> String {
    match check {
        UpdateCheck::Development => {
            "This development build does not install updates.".into()
        }
        UpdateCheck::Current => format!("Tableside Player {APP_VERSION} is the current release."),
        UpdateCheck::Available(offer) => format!(
            "Tableside Player {} is available. Install the player client from the same release as the DM.",
            offer.version
        ),
        UpdateCheck::Unsigned { version } => format!(
            "GitHub lists Tableside Player {version}, but this build will not install an unsigned update."
        ),
        UpdateCheck::NoNativeRelease => {
            "No published native Tableside Player release is available yet.".into()
        }
        UpdateCheck::Failed(error) => error.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tableside_core::update::NativeRelease;

    fn release(tag: &str, names: &[&str]) -> NativeRelease {
        NativeRelease {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets: names
                .iter()
                .map(|name| ReleaseAsset {
                    name: (*name).into(),
                    download_url: format!("https://example.test/{name}"),
                    size: 10,
                })
                .collect(),
        }
    }

    #[test]
    fn asks_only_when_the_player_package_is_newer_and_signed() {
        let signed = release(
            "v9.9.9",
            &[
                "Tableside_9.9.9_x64-setup.exe",
                "Tableside-Player_9.9.9_x64-setup.exe",
                "Tableside-Player_9.9.9_x64-setup.exe.sig",
                "Tableside-Player_9.9.9_amd64.deb",
                "Tableside-Player_9.9.9_amd64.deb.sig",
                "Tableside-Player_9.9.9_x86_64.AppImage",
                "Tableside-Player_9.9.9_x86_64.AppImage.sig",
            ],
        );
        match decide(&signed) {
            UpdateCheck::Available(offer) => {
                assert_eq!(offer.version, "9.9.9");
                assert!(offer.asset_name.starts_with("Tableside-Player_9.9.9_"));
            }
            other => panic!("expected an available player update, got {other:?}"),
        }
        let unsigned = release("v9.9.9", &["Tableside-Player_9.9.9_x64-setup.exe", "Tableside-Player_9.9.9_amd64.deb", "Tableside-Player_9.9.9_x86_64.AppImage"]);
        assert!(matches!(decide(&unsigned), UpdateCheck::Unsigned { version } if version == "9.9.9"));
        let electron = release("v1.8.44", &["Tableside-Setup-1.8.44.exe"]);
        assert!(matches!(decide(&electron), UpdateCheck::NoNativeRelease));
    }

    #[test]
    fn compatibility_manifests_do_not_cause_repeated_updates_or_downgrades() {
        fn with_manifests(version: &str) -> NativeRelease {
            let mut names = vec!["latest.yml".to_string(), "latest-linux.yml".to_string()];
            for prefix in ["Tableside", "Tableside-Player"] {
                for suffix in ["x64-setup.exe", "amd64.deb", "x86_64.AppImage"] {
                    let name = format!("{prefix}_{version}_{suffix}");
                    names.push(format!("{name}.sig"));
                    names.push(name);
                }
            }
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            release(&format!("v{version}"), &refs)
        }

        let current = with_manifests(APP_VERSION);
        assert!(matches!(decide(&current), UpdateCheck::Current));

        let mut older = with_manifests("1.8.44");
        assert!(matches!(decide(&older), UpdateCheck::Current));
        older.prerelease = true;
        assert!(matches!(decide(&older), UpdateCheck::Current));

        let mut newer = with_manifests("9.9.9");
        match decide(&newer) {
            UpdateCheck::Available(offer) => {
                assert!(offer.asset_name.starts_with("Tableside-Player_9.9.9_"));
                assert!(offer.signature_url.is_some());
            }
            other => panic!("expected a newer native update, got {other:?}"),
        }
        newer.prerelease = true;
        assert!(matches!(decide(&newer), UpdateCheck::Current));
    }

    #[test]
    fn fetches_releases_according_to_the_selected_channel() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let suffix = if cfg!(windows) {
            "x64-setup.exe"
        } else {
            "amd64.deb"
        };
        let make = |version: &str, prerelease: bool, signed: bool| {
            let name = format!("Tableside-Player_{version}_{suffix}");
            let mut assets = vec![serde_json::json!({
                "name": name, "browser_download_url": "https://example.test/package", "size": 10
            })];
            if signed {
                assets.push(serde_json::json!({
                    "name": format!("{name}.sig"),
                    "browser_download_url": "https://example.test/package.sig", "size": 10
                }));
            }
            serde_json::json!({
                "tag_name": format!("v{version}"),
                "draft": false,
                "prerelease": prerelease,
                "assets": assets
            })
        };
        let stable = make("9.9.8", false, true);
        let beta = make("9.9.9", true, true);
        let unsigned = make("9.9.10", true, false);
        let responses = vec![
            ("/latest", 200, stable.clone()),
            ("/latest", 200, stable.clone()),
            (
                "/releases?per_page=100&page=1",
                200,
                serde_json::json!([beta, stable.clone()]),
            ),
            ("/latest", 404, serde_json::json!({})),
            (
                "/releases?per_page=100&page=1",
                200,
                serde_json::json!([unsigned]),
            ),
            ("/latest", 200, stable.clone()),
            ("/releases?per_page=100&page=1", 500, serde_json::json!({})),
        ];
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for (expected, status, body) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                let mut buf = [0u8; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = stream.read(&mut buf).unwrap();
                    if n == 0 {
                        break;
                    }
                    request.extend_from_slice(&buf[..n]);
                }
                let request = String::from_utf8_lossy(&request);
                assert_eq!(request.split_whitespace().nth(1), Some(expected));
                let body = body.to_string();
                write!(
                    stream,
                    "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                ).unwrap();
            }
        });
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .build()
            .unwrap();
        let fetch = |channel| {
            fetch_release_from(
                &client,
                channel,
                &format!("{base}/latest"),
                &format!("{base}/releases"),
            )
        };

        let result = fetch(UpdateChannel::Stable).unwrap().unwrap();
        match decide_for_channel(&result, UpdateChannel::Stable) {
            UpdateCheck::Available(offer) => {
                assert_eq!(offer.version, "9.9.8");
                assert!(!offer.prerelease);
            }
            other => panic!("expected stable update, got {other:?}"),
        }
        let result = fetch(UpdateChannel::Beta).unwrap().unwrap();
        match decide_for_channel(&result, UpdateChannel::Beta) {
            UpdateCheck::Available(offer) => {
                assert_eq!(offer.version, "9.9.9");
                assert!(offer.prerelease);
                assert!(check_offer_channel(&offer, UpdateChannel::Beta).is_ok());
                assert!(check_offer_channel(&offer, UpdateChannel::Stable).is_err());
            }
            other => panic!("expected beta update, got {other:?}"),
        }
        let result = fetch(UpdateChannel::Beta).unwrap().unwrap();
        assert!(matches!(
            decide_for_channel(&result, UpdateChannel::Beta),
            UpdateCheck::Unsigned { version } if version == "9.9.10"
        ));
        assert!(fetch(UpdateChannel::Beta).is_err());
        assert!(verify_signature(b"unsigned package", "invalid signature").is_err());
        server.join().unwrap();
    }
}
