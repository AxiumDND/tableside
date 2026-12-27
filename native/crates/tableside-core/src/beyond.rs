use url::Url;

const BEYOND_HOSTS: &[&str] = &[
    "dndbeyond.com",
    "ddb.ac",
    "wizards.com",
    "google.com",
    "gstatic.com",
    "facebook.com",
    "twitch.tv",
    "apple.com",
];

pub const PHONE_USER_AGENT: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1";

pub fn beyond_host_allowed(hostname: &str) -> bool {
    let host = hostname.trim_start_matches("www.").to_ascii_lowercase();
    BEYOND_HOSTS
        .iter()
        .any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")))
}

pub fn beyond_url_allowed(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    matches!(url.scheme(), "https" | "http") && url.host_str().map(beyond_host_allowed).unwrap_or(false)
}

pub const BEYOND_HOME: &str = "https://www.dndbeyond.com/";
