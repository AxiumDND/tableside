use cargo_packager_updater::{check_update, Config};
use tableside_core::version::APP_VERSION;

const RELEASES: &str = "https://api.github.com/repos/AxiumDND/tableside/releases/latest";
const ENDPOINT: &str =
    "https://github.com/AxiumDND/tableside/releases/latest/download/tableside-{{target}}-{{arch}}.json";

pub fn check_for_update() -> String {
    match signed_update() {
        Ok(message) => message,
        Err(_) => github_fallback(),
    }
}

fn signed_update() -> Result<String, String> {
    let current = APP_VERSION
        .parse()
        .map_err(|error| format!("Could not read this Tableside version: {error}"))?;
    let config = Config {
        endpoints: vec![ENDPOINT
            .parse()
            .map_err(|error| format!("Could not read the update address: {error}"))?],
        pubkey: public_key(),
        windows: None,
    };
    match check_update(current, config) {
        Ok(Some(update)) => Ok(format!(
            "Tableside {} is available and the signature will be checked before install.",
            update.version
        )),
        Ok(None) => Ok(format!("Tableside {APP_VERSION} is the current release.")),
        Err(error) => Err(error.to_string()),
    }
}

fn github_fallback() -> String {
    let client = match reqwest::blocking::Client::builder()
        .user_agent(format!("Tableside/{APP_VERSION}"))
        .build()
    {
        Ok(client) => client,
        Err(error) => return format!("Could not check for updates: {error}"),
    };
    let response = match client.get(RELEASES).send() {
        Ok(response) => response,
        Err(error) => return format!("Could not check for updates: {error}"),
    };
    if !response.status().is_success() {
        return "No published native Tableside release is available yet.".into();
    }
    let body: serde_json::Value = match response.json() {
        Ok(body) => body,
        Err(error) => return format!("Could not read the release list: {error}"),
    };
    let tag = body.get("tag_name").and_then(|v| v.as_str()).unwrap_or("");
    let latest = tag.trim_start_matches('v');
    if latest.is_empty() {
        return "No published native Tableside release is available yet.".into();
    }
    let signed = body
        .get("assets")
        .and_then(|assets| assets.as_array())
        .map(|assets| {
            assets.iter().any(|asset| {
                asset
                    .get("name")
                    .and_then(|name| name.as_str())
                    .map(|name| name.ends_with(".sig"))
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false);
    if !signed {
        return format!(
            "GitHub lists {latest}, but this build will not install an unsigned update."
        );
    }
    if latest == APP_VERSION {
        return format!("Tableside {APP_VERSION} is the current release.");
    }
    format!("Tableside {latest} is listed with a signature. Install it only after that signature checks out.")
}

fn public_key() -> String {
    include_str!("../../../updater.pub")
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_string()
}
