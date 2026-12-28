use serde::{Deserialize, Serialize};

pub const VTT_MAX_SEATS: usize = 6;
pub const VTT_MIN_PASSWORD_LENGTH: usize = 8;
pub const VTT_MAX_PASSWORD_LENGTH: usize = 128;
pub const VTT_USERNAME_MIN: usize = 3;
pub const VTT_USERNAME_MAX: usize = 24;
pub const VTT_CHARACTER_NAME_MAX: usize = 40;
pub const VTT_DEFAULT_PORT: u16 = 17443;
pub const VTT_INTERNET_PORT: u16 = 443;
pub const VTT_SESSION_COOKIE: &str = "tableside_seat";

pub const VTT_SETUP_NOTE: &str = "This PC is serving the house table. House port forward, a public hostname, and the 5G login-page check are setup only and are not verified.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VttSeatStatus {
    Created,
    SignedIn,
    Kicked,
    Reset,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VttPublicSeat {
    pub id: String,
    pub username: String,
    pub character_name: String,
    pub status: VttSeatStatus,
    pub token_label: String,
    pub assigned_token_id: Option<String>,
    pub last_seen_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VttMapTokenOption {
    pub id: String,
    pub label: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VttPlayerSession {
    pub username: String,
    pub character_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayTag {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VttTableToken {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub label: String,
    pub kind: String,
    pub image_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlay_tags: Option<Vec<OverlayTag>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VttCamera {
    pub zoom: f32,
    pub center_x: f32,
    pub center_y: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VttPin {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MixerTrackRef {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub generation: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub position_ms: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub started_at: u64,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MixerSnapshot {
    pub music: Option<MixerTrackRef>,
    pub ambience: Option<MixerTrackRef>,
    #[serde(default)]
    pub sfx: Vec<MixerTrackRef>,
    pub music_volume: f32,
    pub ambience_volume: f32,
    pub sfx_volume: f32,
    pub master_volume: f32,
    pub master_muted: bool,
    #[serde(default)]
    pub music_paused: bool,
    #[serde(default)]
    pub music_loop: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<MixerTrackRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_loop: Option<MixerTrackRef>,
    #[serde(default)]
    pub sfx_stop_generation: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrawlSnapshot {
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub started_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preface: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitiativeSnapshot {
    pub id: String,
    pub name: String,
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VttTableSnapshot {
    pub view: String,
    pub title: String,
    pub image_url: Option<String>,
    pub art_fixed: bool,
    pub camera: Option<VttCamera>,
    pub fog: String,
    pub fog_size: u32,
    pub tokens: Vec<VttTableToken>,
    pub pins: Vec<VttPin>,
    pub token_scale: f32,
    pub grid_x: f32,
    pub grid_y: f32,
    pub map_aspect: f32,
    pub assigned_token_id: Option<String>,
    pub username: String,
    pub character_name: String,
    #[serde(default)]
    pub initiative: Vec<InitiativeSnapshot>,
    #[serde(default)]
    pub show_initiative: bool,
    #[serde(default)]
    pub initiative_round: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crawl: Option<CrawlSnapshot>,
    #[serde(default)]
    pub mixer: MixerSnapshot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<RemoteScene>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gallery: Option<crate::player::PlayerGallery>,
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub protocol_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hourglass: Option<crate::player::PlayerHourglass>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar_mark: Option<crate::calendar::PlayerCalendarMark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_fade: Option<crate::player::SceneFade>,
}

/// Non-dice presentation shared with the downloadable player client.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteScene {
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub look: String,
    #[serde(default)]
    pub started_at: i64,
    #[serde(default)]
    pub image_url: Option<String>,
    #[serde(default)]
    pub answered: bool,
    #[serde(default)]
    pub handout: Option<crate::handout::PlayerHandout>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GallerySnapshot {
    pub title: String,
    pub image_url: Option<String>,
    pub index: usize,
    pub count: usize,
}

#[derive(Debug, Clone)]
pub enum FieldResult<T> {
    Ok(T),
    Err(String),
}

impl<T> FieldResult<T> {
    pub fn map_err<E, F: FnOnce(String) -> E>(self, f: F) -> Result<T, E> {
        match self {
            Self::Ok(value) => Ok(value),
            Self::Err(error) => Err(f(error)),
        }
    }
}

pub fn username_key(username: &str) -> String {
    username.trim().to_ascii_lowercase()
}

pub fn parse_username(raw: Option<&str>) -> FieldResult<String> {
    let Some(raw) = raw else {
        return FieldResult::Err("Choose a username.".into());
    };
    let value = raw.trim().to_string();
    if value.len() < VTT_USERNAME_MIN || value.len() > VTT_USERNAME_MAX {
        return FieldResult::Err(format!(
            "Username must be {VTT_USERNAME_MIN}–{VTT_USERNAME_MAX} characters."
        ));
    }
    if !value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return FieldResult::Err("Username can use letters, numbers, and underscore only.".into());
    }
    FieldResult::Ok(value)
}

pub fn parse_character_name(raw: Option<&str>) -> FieldResult<String> {
    let Some(raw) = raw else {
        return FieldResult::Err("Set a character name.".into());
    };
    let value = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if value.is_empty() {
        return FieldResult::Err("Set a character name.".into());
    }
    if value.len() > VTT_CHARACTER_NAME_MAX {
        return FieldResult::Err(format!(
            "Character name must be {VTT_CHARACTER_NAME_MAX} characters or fewer."
        ));
    }
    FieldResult::Ok(value)
}

pub fn parse_password(raw: Option<&str>) -> FieldResult<String> {
    let Some(raw) = raw else {
        return FieldResult::Err("Choose a password.".into());
    };
    if raw.len() < VTT_MIN_PASSWORD_LENGTH {
        return FieldResult::Err(format!(
            "Password must be at least {VTT_MIN_PASSWORD_LENGTH} characters."
        ));
    }
    if raw.len() > VTT_MAX_PASSWORD_LENGTH {
        return FieldResult::Err(format!(
            "Password must be {VTT_MAX_PASSWORD_LENGTH} characters or fewer."
        ));
    }
    FieldResult::Ok(raw.to_string())
}

pub fn parse_token_move(token_id: Option<&str>, x: Option<f32>, y: Option<f32>) -> FieldResult<(String, f32, f32)> {
    let Some(token_id) = token_id.map(str::trim).filter(|v| !v.is_empty()) else {
        return FieldResult::Err("Move your assigned token.".into());
    };
    let (Some(x), Some(y)) = (x, y) else {
        return FieldResult::Err("Token position is not valid.".into());
    };
    if !x.is_finite() || !y.is_finite() {
        return FieldResult::Err("Token position is not valid.".into());
    }
    FieldResult::Ok((token_id.to_string(), x, y))
}

pub fn parse_table_link(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim();
    let url = url::Url::parse(trimmed).ok()?;
    let host = url.host_str()?.to_string();
    let port = url.port().unwrap_or(if url.scheme() == "https" { 443 } else { 80 });
    let origin = if (url.scheme() == "https" && port == 443) || (url.scheme() == "http" && port == 80) {
        format!("{}://{host}", url.scheme())
    } else {
        format!("{}://{host}:{port}", url.scheme())
    };
    let code = url
        .path()
        .trim_start_matches('/')
        .strip_prefix("t/")
        .unwrap_or("")
        .trim_matches('/')
        .to_string();
    if code.is_empty() {
        None
    } else {
        Some((origin, code))
    }
}

pub fn format_table_link(host: &str, port: u16, code: &str) -> String {
    if port == VTT_INTERNET_PORT {
        format!("https://{host}/t/{code}")
    } else {
        format!("https://{host}:{port}/t/{code}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internet_link_omits_port_443() {
        assert_eq!(
            format_table_link("table.example", 443, "pale-well"),
            "https://table.example/t/pale-well"
        );
        let (origin, code) = parse_table_link("https://table.example/t/pale-well").unwrap();
        assert_eq!(origin, "https://table.example");
        assert_eq!(code, "pale-well");
    }

    #[test]
    fn local_link_keeps_a_nonstandard_port() {
        assert_eq!(
            format_table_link("127.0.0.1", 17443, "pale-well"),
            "https://127.0.0.1:17443/t/pale-well"
        );
    }
}
