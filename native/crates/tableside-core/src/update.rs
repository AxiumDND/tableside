//! GitHub release offers for the native DM and player client.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeApp {
    Dm,
    Player,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageKind {
    Nsis,
    AppImage,
    Deb,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeRelease {
    pub tag_name: String,
    pub draft: bool,
    pub prerelease: bool,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateOffer {
    pub version: String,
    pub tag: String,
    pub asset_name: String,
    pub download_url: String,
    pub signature_url: Option<String>,
    pub size: u64,
    pub kind: PackageKind,
}

pub fn release_version(tag: &str) -> String {
    tag.trim().trim_start_matches(['v', 'V']).to_string()
}

pub fn compare_versions(left: &str, right: &str) -> i32 {
    let parse = |value: &str| {
        value
            .split('.')
            .map(|part| part.parse::<u64>().unwrap_or(0))
            .collect::<Vec<_>>()
    };
    let a = parse(left);
    let b = parse(right);
    let len = a.len().max(b.len());
    for index in 0..len {
        let delta = a.get(index).copied().unwrap_or(0) as i64 - b.get(index).copied().unwrap_or(0) as i64;
        if delta != 0 {
            return if delta > 0 { 1 } else { -1 };
        }
    }
    0
}

pub fn is_native_asset(name: &str, app: NativeApp) -> bool {
    let Some((prefix, rest)) = name.split_once('_') else {
        return false;
    };
    let expected = match app {
        NativeApp::Dm => "Tableside",
        NativeApp::Player => "Tableside-Player",
    };
    if prefix != expected {
        return false;
    }
    let Some((version, suffix)) = rest.split_once('_') else {
        return false;
    };
    if version.split('.').count() != 3 || version.split('.').any(|part| part.parse::<u64>().is_err()) {
        return false;
    }
    matches!(suffix, "x64-setup.exe" | "amd64.deb" | "x86_64.AppImage")
}

pub fn package_kind(name: &str) -> Option<PackageKind> {
    if name.ends_with("_x64-setup.exe") {
        Some(PackageKind::Nsis)
    } else if name.ends_with("_x86_64.AppImage") {
        Some(PackageKind::AppImage)
    } else if name.ends_with("_amd64.deb") {
        Some(PackageKind::Deb)
    } else {
        None
    }
}

pub fn preferred_package_kind(windows: bool, linux_appimage: bool) -> PackageKind {
    if windows {
        PackageKind::Nsis
    } else if linux_appimage {
        PackageKind::AppImage
    } else {
        PackageKind::Deb
    }
}

pub fn linux_prefers_appimage() -> bool {
    std::env::var_os("APPIMAGE").is_some()
}

pub fn pick_asset<'a>(
    assets: &'a [ReleaseAsset],
    app: NativeApp,
    kind: PackageKind,
) -> Option<&'a ReleaseAsset> {
    let matched = assets.iter().find(|asset| {
        is_native_asset(&asset.name, app) && package_kind(&asset.name) == Some(kind)
    });
    if matched.is_some() {
        return matched;
    }
    if kind == PackageKind::Deb {
        return assets.iter().find(|asset| {
            is_native_asset(&asset.name, app) && package_kind(&asset.name) == Some(PackageKind::AppImage)
        });
    }
    None
}

pub fn signature_asset<'a>(assets: &'a [ReleaseAsset], asset_name: &str) -> Option<&'a ReleaseAsset> {
    let expected = format!("{asset_name}.sig");
    assets.iter().find(|asset| asset.name == expected)
}

pub fn update_offer(
    release: &NativeRelease,
    app: NativeApp,
    kind: PackageKind,
    current_version: &str,
) -> Option<UpdateOffer> {
    if release.draft || release.prerelease {
        return None;
    }
    let version = release_version(&release.tag_name);
    if version.is_empty() || compare_versions(&version, current_version) <= 0 {
        return None;
    }
    let asset = pick_asset(&release.assets, app, kind)?;
    let kind = package_kind(&asset.name)?;
    Some(UpdateOffer {
        version,
        tag: release.tag_name.clone(),
        asset_name: asset.name.clone(),
        download_url: asset.download_url.clone(),
        signature_url: signature_asset(&release.assets, &asset.name).map(|asset| asset.download_url.clone()),
        size: asset.size,
        kind,
    })
}

pub fn release_has_native_app(release: &NativeRelease, app: NativeApp) -> bool {
    release.assets.iter().any(|asset| is_native_asset(&asset.name, app))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.into(),
            download_url: format!("https://example.test/{name}"),
            size: 10,
        }
    }

    fn release(tag: &str, names: &[&str], prerelease: bool) -> NativeRelease {
        NativeRelease {
            tag_name: tag.into(),
            draft: false,
            prerelease,
            assets: names.iter().map(|name| asset(name)).collect(),
        }
    }

    #[test]
    fn recognises_player_packages_and_ignores_the_dm_and_electron_installers() {
        assert!(is_native_asset("Tableside-Player_1.9.0_x64-setup.exe", NativeApp::Player));
        assert!(is_native_asset("Tableside-Player_1.9.0_amd64.deb", NativeApp::Player));
        assert!(is_native_asset("Tableside-Player_1.9.0_x86_64.AppImage", NativeApp::Player));
        assert!(!is_native_asset("Tableside_1.9.0_x64-setup.exe", NativeApp::Player));
        assert!(!is_native_asset("Tableside-Setup-1.8.44.exe", NativeApp::Player));
        assert!(!is_native_asset("Tableside-Player_1.9.0_x64-setup.exe", NativeApp::Dm));
        assert!(is_native_asset("Tableside_1.9.0_x64-setup.exe", NativeApp::Dm));
    }

    #[test]
    fn offers_the_player_package_from_the_same_release_as_the_dm() {
        let latest = release(
            "v1.9.1",
            &[
                "Tableside_1.9.1_x64-setup.exe",
                "Tableside-Player_1.9.1_x64-setup.exe",
                "Tableside-Player_1.9.1_x64-setup.exe.sig",
                "Tableside-Player_1.9.1_amd64.deb",
                "Tableside-Player_1.9.1_x86_64.AppImage",
            ],
            false,
        );
        let windows = update_offer(&latest, NativeApp::Player, PackageKind::Nsis, "1.9.0").unwrap();
        assert_eq!(windows.version, "1.9.1");
        assert_eq!(windows.asset_name, "Tableside-Player_1.9.1_x64-setup.exe");
        assert_eq!(
            windows.signature_url.as_deref(),
            Some("https://example.test/Tableside-Player_1.9.1_x64-setup.exe.sig")
        );
        let linux = update_offer(&latest, NativeApp::Player, PackageKind::Deb, "1.9.0").unwrap();
        assert_eq!(linux.asset_name, "Tableside-Player_1.9.1_amd64.deb");
        assert!(update_offer(&latest, NativeApp::Player, PackageKind::Nsis, "1.9.1").is_none());
    }

    #[test]
    fn ignores_an_electron_latest_release_and_a_prerelease() {
        let electron = release(
            "v1.8.44",
            &["Tableside-Setup-1.8.44.exe", "latest.yml"],
            false,
        );
        assert!(update_offer(&electron, NativeApp::Player, PackageKind::Nsis, "1.9.0").is_none());
        let beta = release(
            "v1.9.1",
            &["Tableside-Player_1.9.1_x64-setup.exe"],
            true,
        );
        assert!(update_offer(&beta, NativeApp::Player, PackageKind::Nsis, "1.9.0").is_none());
    }

    #[test]
    fn compatibility_manifests_preserve_updates_on_every_platform() {
        for (tag, current, expected) in [
            ("v1.8.44", "1.9.0", false),
            ("v1.9.0", "1.9.0", false),
            ("v1.9.1", "1.9.0", true),
        ] {
            let version = release_version(tag);
            let mut names = vec!["latest.yml".to_string(), "latest-linux.yml".to_string()];
            for prefix in ["Tableside", "Tableside-Player"] {
                for suffix in ["x64-setup.exe", "amd64.deb", "x86_64.AppImage"] {
                    let name = format!("{prefix}_{version}_{suffix}");
                    names.push(format!("{name}.sig"));
                    names.push(name);
                }
            }
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            for prerelease in [false, true] {
                let r = release(tag, &refs, prerelease);
                for (app, prefix) in [
                    (NativeApp::Dm, "Tableside"),
                    (NativeApp::Player, "Tableside-Player"),
                ] {
                    for (kind, suffix) in [
                        (PackageKind::Nsis, "x64-setup.exe"),
                        (PackageKind::Deb, "amd64.deb"),
                        (PackageKind::AppImage, "x86_64.AppImage"),
                    ] {
                        let offer = update_offer(&r, app, kind, current);
                        assert_eq!(offer.is_some(), expected && !prerelease);
                        if let Some(offer) = offer {
                            assert_eq!(offer.asset_name, format!("{prefix}_{version}_{suffix}"));
                        }
                    }
                }
            }
        }
    }
}
