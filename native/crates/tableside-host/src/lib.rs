//! HTTPS house host for the native player client.

mod tls;

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{json, Value};
use tableside_core::accounts::{
    self, find_account_by_id, find_account_by_id_mut, public_seat, AccountFile, AccountStore,
    StoredAccount,
};
use tableside_core::campaign::{
    find_map_note_for_image, load_campaign, read_note, resolve_campaign_file, resolve_map_image,
    write_note, Campaign,
};
use tableside_core::map::{
    image_aspect, replace_map_fence, snap_token_point, token_diameter, MapNoteData,
};
use tableside_core::paths::{parse_tabledm_file, tabledm_file_url};
use tableside_core::player::PlayerState;
use tableside_core::version::{APP_VERSION, PROTOCOL_VERSION};
use tableside_core::vtt::{
    format_table_link, parse_token_move, CrawlSnapshot, FieldResult, MixerSnapshot, MixerTrackRef,
    VttCamera, VttPin, VttPlayerSession, VttPublicSeat, VttTableSnapshot, VttTableToken,
    VTT_INTERNET_PORT, VTT_SESSION_COOKIE, VTT_SETUP_NOTE,
};
use tokio::sync::oneshot;

pub use tls::HouseCert;

#[derive(Clone)]
pub struct HostHandle {
    inner: Arc<Mutex<HostInner>>,
}

struct HostInner {
    data_dir: PathBuf,
    store: AccountStore,
    file: AccountFile,
    sharing: bool,
    listening: bool,
    port: u16,
    table_link: Option<String>,
    campaign_folder: Option<PathBuf>,
    campaign: Option<Campaign>,
    player: PlayerState,
    mixer: MixerSnapshot,
    mixer_files: HashMap<String, PathBuf>,
    mixer_updated: std::time::Instant,
    sessions: HashMap<String, Session>,
    shutdown: Option<oneshot::Sender<()>>,
    live_map: Option<LiveMap>,
    live_override: Option<LiveMap>,
    remote_moves: Vec<(String, String, f32, f32)>,
    map_aspect: f32,
}

struct Session {
    account_id: String,
    last_seen_at: u64,
}

#[derive(Clone)]
struct LiveMap {
    path: String,
    data: MapNoteData,
    image_path: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct HostStatus {
    pub listening: bool,
    pub sharing: bool,
    pub table_link: Option<String>,
    pub host_detail: String,
    pub seats: Vec<VttPublicSeat>,
    pub setup_note: String,
    pub cert_fingerprint: Option<String>,
}

impl HostHandle {
    pub fn new(data_dir: PathBuf) -> Self {
        let store = AccountStore::new(&data_dir);
        let file = store.load();
        Self {
            inner: Arc::new(Mutex::new(HostInner {
                data_dir,
                store,
                file,
                sharing: false,
                listening: false,
                port: VTT_INTERNET_PORT,
                table_link: None,
                campaign_folder: None,
                campaign: None,
                player: PlayerState::default(),
                mixer: MixerSnapshot::default(),
                mixer_files: HashMap::new(),
                mixer_updated: std::time::Instant::now(),
                sessions: HashMap::new(),
                shutdown: None,
                live_map: None,
                live_override: None,
                remote_moves: Vec::new(),
                map_aspect: 1.0,
            })),
        }
    }

    pub fn set_campaign(&self, folder: Option<PathBuf>) {
        let mut inner = self.inner.lock();
        inner.campaign_folder = folder.clone();
        inner.campaign = folder.as_ref().and_then(|path| load_campaign(path).ok());
        refresh_live_map(&mut inner);
    }

    pub fn set_player_state(&self, state: PlayerState) {
        let mut inner = self.inner.lock();
        inner.player = state;
        refresh_live_map(&mut inner);
    }

    pub fn set_live_map(&self, path: String, data: MapNoteData) {
        let mut inner = self.inner.lock();
        let image_path = inner
            .campaign
            .as_ref()
            .and_then(|campaign| resolve_map_image(campaign, &path, &data.image));
        inner.live_override = Some(LiveMap {
            path,
            data,
            image_path,
        });
        refresh_live_map(&mut inner);
    }

    /// Token moves made by remote players since the DM console last checked.
    pub fn take_remote_moves(&self) -> Vec<(String, String, f32, f32)> {
        std::mem::take(&mut self.inner.lock().remote_moves)
    }

    pub fn set_mixer(&self, mixer: MixerSnapshot, files: HashMap<String, PathBuf>) {
        let mut inner = self.inner.lock();
        inner.mixer = mixer;
        inner.mixer_files = files;
        inner.mixer_updated = std::time::Instant::now();
    }

    pub fn player_state(&self) -> PlayerState {
        self.inner.lock().player.clone()
    }

    pub fn status(&self) -> HostStatus {
        let inner = self.inner.lock();
        let signed: HashSet<String> = inner
            .sessions
            .values()
            .map(|session| session.account_id.clone())
            .collect();
        HostStatus {
            listening: inner.listening,
            sharing: inner.sharing,
            table_link: inner.table_link.clone(),
            host_detail: if inner.sharing {
                "The house host is sharing this table.".into()
            } else if inner.listening {
                "The host is listening. Share table opens the table link.".into()
            } else {
                "Table mode does not listen. Share table starts the house host.".into()
            },
            seats: inner
                .file
                .accounts
                .iter()
                .map(|account| public_seat(account, signed.contains(&account.id)))
                .collect(),
            setup_note: VTT_SETUP_NOTE.into(),
            cert_fingerprint: tls::fingerprint(&inner.data_dir),
        }
    }

    pub async fn share(&self, port: u16) -> anyhow::Result<HostStatus> {
        {
            let mut inner = self.inner.lock();
            inner.file = inner.store.load();
            inner.sharing = true;
            let _ = inner.store.save(&inner.file);
        }
        if !self.inner.lock().listening {
            self.listen(port).await?;
        }
        Ok(self.status())
    }

    pub fn end_share(&self) -> HostStatus {
        let mut inner = self.inner.lock();
        inner.sharing = false;
        inner.sessions.clear();
        inner.table_link = None;
        drop(inner);
        self.status()
    }

    pub async fn stop(&self) {
        let tx = {
            let mut inner = self.inner.lock();
            inner.sharing = false;
            inner.listening = false;
            inner.sessions.clear();
            inner.table_link = None;
            inner.shutdown.take()
        };
        if let Some(tx) = tx {
            let _ = tx.send(());
        }
    }

    pub fn kick(&self, id: &str) {
        let mut inner = self.inner.lock();
        if let Some(account) = find_account_by_id_mut(&mut inner.file, id) {
            accounts::kick_account(account);
        }
        inner.sessions.retain(|_, session| session.account_id != id);
        let _ = inner.store.save(&inner.file);
    }

    pub fn remove_seat(&self, id: &str) {
        let mut inner = self.inner.lock();
        inner.file.accounts.retain(|account| account.id != id);
        inner.sessions.retain(|_, session| session.account_id != id);
        let _ = inner.store.save(&inner.file);
    }

    pub fn reset_password(&self, id: &str) {
        let mut inner = self.inner.lock();
        if let Some(account) = find_account_by_id_mut(&mut inner.file, id) {
            accounts::reset_account_password(account);
        }
        inner.sessions.retain(|_, session| session.account_id != id);
        let _ = inner.store.save(&inner.file);
    }

    pub fn assign_token(&self, id: &str, token_id: Option<String>) {
        let mut inner = self.inner.lock();
        let label = token_id.as_ref().and_then(|token_id| {
            inner.live_map.as_ref().and_then(|map| {
                map.data
                    .tokens
                    .iter()
                    .find(|token| &token.id == token_id)
                    .map(|token| token.label.clone())
            })
        });
        let map_path = inner.live_map.as_ref().map(|map| map.path.clone());
        if let Some(account) = find_account_by_id_mut(&mut inner.file, id) {
            accounts::assign_account_token(account, token_id, label, map_path);
        }
        let _ = inner.store.save(&inner.file);
    }

    pub fn rotate_link(&self) -> HostStatus {
        let mut inner = self.inner.lock();
        inner.file.table_code = accounts::new_table_code();
        inner.sessions.clear();
        let _ = inner.store.save(&inner.file);
        if inner.sharing {
            inner.table_link = Some(table_link(inner.port, &inner.file.table_code));
        }
        drop(inner);
        self.status()
    }

    async fn listen(&self, wanted: u16) -> anyhow::Result<()> {
        tls::install_crypto();
        let data_dir = self.inner.lock().data_dir.clone();
        let cert = tls::load_or_create(&data_dir)?;
        let (tx, rx) = oneshot::channel();
        let handle = self.clone();
        let rustls = cert.rustls_config().await?;
        let addr = SocketAddr::from(([0, 0, 0, 0], wanted));
        match std::net::TcpListener::bind(addr) {
            Ok(listener) => {
                listener.set_nonblocking(true)?;
                let bound = listener.local_addr()?.port();
                let server = axum_server::from_tcp_rustls(listener, rustls);
                {
                    let mut inner = handle.inner.lock();
                    inner.listening = true;
                    inner.port = bound;
                    inner.table_link = Some(table_link(bound, &inner.file.table_code));
                    inner.shutdown = Some(tx);
                }
                let app = router(handle.clone());
                tokio::spawn(async move {
                    let _ = server.serve(app.into_make_service()).await;
                });
                let _ = rx;
                Ok(())
            }
            Err(error) if wanted == VTT_INTERNET_PORT => Err(anyhow::anyhow!(
                "Could not listen on port 443. Internet play needs this port. {error}"
            )),
            Err(error) => Err(anyhow::anyhow!(
                "Could not bind the house host on port {wanted}: {error}"
            )),
        }
    }
}

fn table_link(port: u16, code: &str) -> String {
    format_table_link(&advertise_host(), port, code)
}

fn advertise_host() -> String {
    std::env::var("TABLESIDE_ADVERTISE_HOST").unwrap_or_else(|_| "127.0.0.1".into())
}

fn router(handle: HostHandle) -> Router {
    Router::new()
        .route("/api/gate", get(gate))
        .route("/api/register", post(register))
        .route("/api/login", post(login))
        .route("/api/reset-password", post(reset_password))
        .route("/api/logout", post(logout))
        .route("/api/me", get(me).patch(rename))
        .route("/api/seats", get(seats))
        .route("/api/table", get(table))
        .route("/api/asset/picture", get(picture))
        .route("/api/asset/scene", get(scene_asset))
        .route("/api/asset/token/{id}", get(token_asset))
        .route("/api/asset/audio/{id}", get(audio_asset))
        .route("/api/token-move", post(token_move))
        .route("/api/fog", post(forbidden_player_action))
        .route("/api/token-claim", post(forbidden_player_action))
        .route("/api/version", get(version))
        .route("/", get(download_page))
        .route("/t/{code}", get(download_page_code))
        .with_state(handle)
}

fn json_error(status: StatusCode, error: &str) -> Response {
    (status, Json(json!({ "error": error }))).into_response()
}

fn cookie_header(token: Option<&str>) -> HeaderValue {
    let value = match token {
        Some(token) => {
            format!("{VTT_SESSION_COOKIE}={token}; HttpOnly; Secure; SameSite=Lax; Path=/")
        }
        None => format!("{VTT_SESSION_COOKIE}=; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=0"),
    };
    HeaderValue::from_str(&value).unwrap_or_else(|_| HeaderValue::from_static(""))
}

fn read_cookie(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix(&format!("{VTT_SESSION_COOKIE}=")) {
            return Some(value.to_string());
        }
    }
    None
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn session_account(inner: &mut HostInner, headers: &HeaderMap) -> Option<StoredAccount> {
    let token = read_cookie(headers)?;
    let account_id = inner.sessions.get(&token)?.account_id.clone();
    let account = find_account_by_id(&inner.file, &account_id)?.clone();
    if account.kicked {
        inner.sessions.remove(&token);
        return None;
    }
    if let Some(session) = inner.sessions.get_mut(&token) {
        session.last_seen_at = now_ms();
    }
    Some(account)
}

async fn version() -> impl IntoResponse {
    Json(json!({
        "appVersion": APP_VERSION,
        "protocolVersion": PROTOCOL_VERSION,
        "client": "tableside-player"
    }))
}

#[derive(Deserialize)]
struct GateQuery {
    code: Option<String>,
}

async fn gate(State(handle): State<HostHandle>, Query(query): Query<GateQuery>) -> Response {
    let inner = handle.inner.lock();
    if query.code.as_deref() != Some(inner.file.table_code.as_str()) {
        return json_error(StatusCode::FORBIDDEN, "This table link is no longer valid.");
    }
    if !inner.sharing {
        return json_error(StatusCode::FORBIDDEN, "The DM has not opened the table.");
    }
    Json(json!({ "ok": true, "appVersion": APP_VERSION, "protocolVersion": PROTOCOL_VERSION }))
        .into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegisterBody {
    code: Option<String>,
    username: Option<String>,
    password: Option<String>,
    confirm_password: Option<String>,
    character_name: Option<String>,
}

async fn register(State(handle): State<HostHandle>, Json(body): Json<RegisterBody>) -> Response {
    let mut inner = handle.inner.lock();
    if !inner.sharing {
        return json_error(StatusCode::FORBIDDEN, "The DM has not opened the table.");
    }
    if body.code.as_deref() != Some(inner.file.table_code.as_str()) {
        return json_error(StatusCode::FORBIDDEN, "This table link is no longer valid.");
    }
    match accounts::register_account(
        &mut inner.file,
        body.username.as_deref().unwrap_or(""),
        body.password.as_deref().unwrap_or(""),
        body.confirm_password.as_deref().unwrap_or(""),
        body.character_name.as_deref().unwrap_or(""),
    ) {
        Ok(account) => {
            let _ = inner.store.save(&inner.file);
            let token = issue_session(&mut inner, &account);
            let mut response = Json(VttPlayerSession {
                username: account.username,
                character_name: account.character_name,
            })
            .into_response();
            response
                .headers_mut()
                .insert(header::SET_COOKIE, cookie_header(Some(&token)));
            response
        }
        Err(error) => json_error(
            StatusCode::from_u16(error.status).unwrap_or(StatusCode::BAD_REQUEST),
            &error.error,
        ),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoginBody {
    code: Option<String>,
    username: Option<String>,
    password: Option<String>,
}

async fn login(State(handle): State<HostHandle>, Json(body): Json<LoginBody>) -> Response {
    let mut inner = handle.inner.lock();
    if !inner.sharing {
        return json_error(StatusCode::FORBIDDEN, "The DM has not opened the table.");
    }
    if body.code.as_deref() != Some(inner.file.table_code.as_str()) {
        return json_error(StatusCode::FORBIDDEN, "This table link is no longer valid.");
    }
    match accounts::login_account(
        &mut inner.file,
        body.username.as_deref().unwrap_or(""),
        body.password.as_deref().unwrap_or(""),
    ) {
        Ok(account) => {
            let _ = inner.store.save(&inner.file);
            let token = issue_session(&mut inner, &account);
            let mut response = Json(VttPlayerSession {
                username: account.username,
                character_name: account.character_name,
            })
            .into_response();
            response
                .headers_mut()
                .insert(header::SET_COOKIE, cookie_header(Some(&token)));
            response
        }
        Err(error) => {
            let status = StatusCode::from_u16(error.status).unwrap_or(StatusCode::UNAUTHORIZED);
            (
                status,
                Json(json!({ "error": error.error, "resetRequired": error.reset_required })),
            )
                .into_response()
        }
    }
}

async fn reset_password(
    State(handle): State<HostHandle>,
    Json(body): Json<RegisterBody>,
) -> Response {
    let mut inner = handle.inner.lock();
    if !inner.sharing {
        return json_error(StatusCode::FORBIDDEN, "The DM has not opened the table.");
    }
    if body.code.as_deref() != Some(inner.file.table_code.as_str()) {
        return json_error(StatusCode::FORBIDDEN, "This table link is no longer valid.");
    }
    match accounts::set_account_password(
        &mut inner.file,
        body.username.as_deref().unwrap_or(""),
        body.password.as_deref().unwrap_or(""),
        body.confirm_password.as_deref().unwrap_or(""),
    ) {
        Ok(account) => {
            let _ = inner.store.save(&inner.file);
            let token = issue_session(&mut inner, &account);
            let mut response = Json(VttPlayerSession {
                username: account.username,
                character_name: account.character_name,
            })
            .into_response();
            response
                .headers_mut()
                .insert(header::SET_COOKIE, cookie_header(Some(&token)));
            response
        }
        Err(error) => json_error(
            StatusCode::from_u16(error.status).unwrap_or(StatusCode::BAD_REQUEST),
            &error.error,
        ),
    }
}

async fn logout(State(handle): State<HostHandle>, headers: HeaderMap) -> Response {
    let mut inner = handle.inner.lock();
    if let Some(token) = read_cookie(&headers) {
        inner.sessions.remove(&token);
    }
    let mut response = Json(json!({ "ok": true })).into_response();
    response
        .headers_mut()
        .insert(header::SET_COOKIE, cookie_header(None));
    response
}

async fn me(State(handle): State<HostHandle>, headers: HeaderMap) -> Response {
    let mut inner = handle.inner.lock();
    if !inner.sharing {
        return json_error(StatusCode::FORBIDDEN, "The DM has not opened the table.");
    }
    let Some(account) = session_account(&mut inner, &headers) else {
        return json_error(
            StatusCode::UNAUTHORIZED,
            "Sign in with your username and password.",
        );
    };
    Json(VttPlayerSession {
        username: account.username,
        character_name: account.character_name,
    })
    .into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RenameBody {
    character_name: Option<String>,
}

async fn rename(
    State(handle): State<HostHandle>,
    headers: HeaderMap,
    Json(body): Json<RenameBody>,
) -> Response {
    let mut inner = handle.inner.lock();
    if !inner.sharing {
        return json_error(StatusCode::FORBIDDEN, "The DM has not opened the table.");
    }
    let Some(account) = session_account(&mut inner, &headers) else {
        return json_error(
            StatusCode::UNAUTHORIZED,
            "Sign in with your username and password.",
        );
    };
    if let Some(account) = find_account_by_id_mut(&mut inner.file, &account.id) {
        if let Err(error) =
            accounts::set_character_name(account, body.character_name.as_deref().unwrap_or(""))
        {
            return json_error(StatusCode::BAD_REQUEST, &error);
        }
        let session = VttPlayerSession {
            username: account.username.clone(),
            character_name: account.character_name.clone(),
        };
        let _ = inner.store.save(&inner.file);
        return Json(session).into_response();
    }
    json_error(
        StatusCode::UNAUTHORIZED,
        "Sign in with your username and password.",
    )
}

async fn seats(State(handle): State<HostHandle>, headers: HeaderMap) -> Response {
    let mut inner = handle.inner.lock();
    if !inner.sharing {
        return json_error(StatusCode::FORBIDDEN, "The DM has not opened the table.");
    }
    if session_account(&mut inner, &headers).is_none() {
        return json_error(
            StatusCode::UNAUTHORIZED,
            "Sign in with your username and password.",
        );
    }
    let seats: Vec<Value> = inner
        .file
        .accounts
        .iter()
        .filter(|seat| !seat.kicked)
        .map(|seat| json!({ "characterName": seat.character_name }))
        .collect();
    Json(json!({ "seats": seats })).into_response()
}

async fn table(State(handle): State<HostHandle>, headers: HeaderMap) -> Response {
    let mut inner = handle.inner.lock();
    if !inner.sharing {
        return json_error(StatusCode::FORBIDDEN, "The DM has not opened the table.");
    }
    let Some(account) = session_account(&mut inner, &headers) else {
        return json_error(
            StatusCode::UNAUTHORIZED,
            "Sign in with your username and password.",
        );
    };
    refresh_live_map(&mut inner);
    Json(snapshot_for(&inner, &account)).into_response()
}

async fn picture(State(handle): State<HostHandle>, headers: HeaderMap) -> Response {
    serve_allowed(&handle, &headers, Allowed::Picture).await
}

async fn scene_asset(State(handle): State<HostHandle>, headers: HeaderMap) -> Response {
    serve_allowed(&handle, &headers, Allowed::Scene).await
}

fn scene_image(player: &PlayerState) -> Option<&str> {
    if let Some(crawl) = &player.crawl {
        return crawl.logo_src.as_deref();
    }
    if player.legend.is_some() {
        return None;
    }
    if let Some(phone) = &player.phone {
        return phone.photo_src.as_deref();
    }
    if let Some(jump) = &player.hyperspace {
        return if jump.arrived_at.is_some() {
            jump.planet_src.as_deref()
        } else {
            jump.ship_src.as_deref()
        };
    }
    None
}

fn scene_url(src: &str) -> String {
    picture_url(src).replace("/api/asset/picture", "/api/asset/scene")
}

async fn token_asset(
    State(handle): State<HostHandle>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Response {
    serve_allowed(&handle, &headers, Allowed::Token(id)).await
}

async fn audio_asset(
    State(handle): State<HostHandle>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Response {
    serve_allowed(&handle, &headers, Allowed::Audio(id)).await
}

enum Allowed {
    Picture,
    Scene,
    Token(String),
    Audio(String),
}

async fn serve_allowed(handle: &HostHandle, headers: &HeaderMap, kind: Allowed) -> Response {
    let path = {
        let mut inner = handle.inner.lock();
        if !inner.sharing {
            return json_error(StatusCode::FORBIDDEN, "The DM has not opened the table.");
        }
        if session_account(&mut inner, headers).is_none() {
            return json_error(
                StatusCode::UNAUTHORIZED,
                "Sign in with your username and password.",
            );
        }
        match kind {
            Allowed::Picture => picture_path(&inner),
            Allowed::Scene => {
                let folder = inner.campaign_folder.as_ref();
                folder.and_then(|folder| {
                    let src = scene_image(&inner.player)?;
                    let rel = parse_tabledm_file(src)?;
                    resolve_campaign_file(folder, &rel)
                })
            }
            Allowed::Token(id) => token_path(&inner, &id),
            Allowed::Audio(id) => inner.mixer_files.get(&id).cloned(),
        }
    };
    let Some(path) = path else {
        return json_error(StatusCode::NOT_FOUND, "Not found.");
    };
    match tokio::fs::read(&path).await {
        Ok(bytes) => {
            let mime = mime_for(&path);
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .body(Body::from(bytes))
                .unwrap_or_else(|_| {
                    json_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Could not send that file.",
                    )
                })
        }
        Err(_) => json_error(StatusCode::NOT_FOUND, "Not found."),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MoveBody {
    token_id: Option<String>,
    x: Option<f32>,
    y: Option<f32>,
}

async fn token_move(
    State(handle): State<HostHandle>,
    headers: HeaderMap,
    Json(body): Json<MoveBody>,
) -> Response {
    let parsed = match parse_token_move(body.token_id.as_deref(), body.x, body.y) {
        FieldResult::Ok(value) => value,
        FieldResult::Err(error) => return json_error(StatusCode::BAD_REQUEST, &error),
    };
    let mut inner = handle.inner.lock();
    if !inner.sharing {
        return json_error(StatusCode::FORBIDDEN, "The DM has not opened the table.");
    }
    let Some(account) = session_account(&mut inner, &headers) else {
        return json_error(
            StatusCode::UNAUTHORIZED,
            "Sign in with your username and password.",
        );
    };
    match apply_token_move(&mut inner, &account, &parsed.0, parsed.1, parsed.2) {
        Ok(snapshot) => Json(snapshot).into_response(),
        Err((status, error)) => json_error(status, &error),
    }
}

async fn forbidden_player_action(State(handle): State<HostHandle>, headers: HeaderMap) -> Response {
    let mut inner = handle.inner.lock();
    if !inner.sharing {
        return json_error(StatusCode::FORBIDDEN, "The DM has not opened the table.");
    }
    if session_account(&mut inner, &headers).is_none() {
        return json_error(
            StatusCode::UNAUTHORIZED,
            "Sign in with your username and password.",
        );
    }
    json_error(
        StatusCode::FORBIDDEN,
        "Players cannot paint fog or claim a token.",
    )
}

async fn download_page() -> Html<String> {
    Html(download_html(None))
}

async fn download_page_code(AxumPath(code): AxumPath<String>) -> Html<String> {
    Html(download_html(Some(&code)))
}

fn download_html(code: Option<&str>) -> String {
    let link = code
        .map(|code| format!("Paste this table link into Tableside Player: <code>/t/{code}</code>"))
        .unwrap_or_else(|| {
            "Ask the DM for the table link, then paste it into Tableside Player.".into()
        });
    format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Tableside Player</title>
<style>
body {{ font-family: Georgia, serif; background:#140f0c; color:#f3e6c8; max-width:40rem; margin:3rem auto; padding:0 1.5rem; }}
h1 {{ color:#e0c36a; }}
code {{ color:#fff; }}
</style></head>
<body>
<h1>Tableside Player {APP_VERSION}</h1>
<p>The remote table runs in the Tableside Player app for Windows and Linux. This page only explains how to download the client from the same release as the DM app.</p>
<p>{link}</p>
<p>Install the player client from the GitHub release that matches the DM version, then sign in with your Tableside username and password. Character sheets stay on D&amp;D Beyond.</p>
</body></html>"#
    )
}

fn issue_session(inner: &mut HostInner, account: &StoredAccount) -> String {
    inner
        .sessions
        .retain(|_, session| session.account_id != account.id);
    let mut bytes = [0u8; 24];
    rand::RngCore::fill_bytes(&mut rand::rng(), &mut bytes);
    let token = Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, bytes);
    inner.sessions.insert(
        token.clone(),
        Session {
            account_id: account.id.clone(),
            last_seen_at: now_ms(),
        },
    );
    token
}

fn refresh_live_map(inner: &mut HostInner) {
    inner.live_map = None;
    inner.map_aspect = 1.0;
    let Some(folder) = inner.campaign_folder.clone() else {
        return;
    };
    if let Some(live) = inner.live_override.clone() {
        let shown = inner
            .player
            .image_src
            .as_deref()
            .and_then(parse_tabledm_file);
        if shown.as_deref() == live.image_path.as_deref() || inner.player.map_view.is_some() {
            if let Some(full) = live
                .image_path
                .as_ref()
                .and_then(|rel| resolve_campaign_file(&folder, rel))
            {
                if let Ok(bytes) = std::fs::read(&full) {
                    if let Ok(size) = imagesize_lite(&bytes) {
                        inner.map_aspect = image_aspect(size.0, size.1);
                    }
                }
            }
            inner.live_map = Some(live);
            return;
        }
    }
    if inner.campaign.is_none() {
        inner.campaign = load_campaign(&folder).ok();
    }
    let Some(campaign) = inner.campaign.clone() else {
        return;
    };
    let Some(src) = inner.player.image_src.clone() else {
        return;
    };
    let Some(rel) = parse_tabledm_file(&src) else {
        return;
    };
    if let Some((path, data)) = find_map_note_for_image(&campaign, &rel) {
        let image_path = resolve_map_image(&campaign, &path, &data.image);
        if let (Some(image_rel), Some(full)) = (
            image_path.clone(),
            image_path
                .as_ref()
                .and_then(|rel| resolve_campaign_file(&folder, rel)),
        ) {
            if let Ok(bytes) = std::fs::read(&full) {
                if let Ok(size) = imagesize_lite(&bytes) {
                    inner.map_aspect = image_aspect(size.0, size.1);
                }
            }
            inner.live_map = Some(LiveMap {
                path,
                data,
                image_path: Some(image_rel),
            });
            return;
        }
        inner.live_map = Some(LiveMap {
            path,
            data,
            image_path,
        });
    }
}

fn imagesize_lite(bytes: &[u8]) -> Result<(u32, u32), ()> {
    if bytes.len() > 24 && bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        let w = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
        return Ok((w, h));
    }
    Ok((1, 1))
}

fn assigned_on_live_map(inner: &HostInner, account: &StoredAccount) -> Option<String> {
    let token_id = account.assigned_token_id.clone()?;
    if let (Some(map), Some(assigned_map)) = (&inner.live_map, &account.assigned_map_path) {
        if assigned_map != &map.path {
            return None;
        }
    }
    let tokens = inner
        .player
        .map_view
        .as_ref()
        .map(|view| view.tokens.iter().map(|t| t.id.clone()).collect::<Vec<_>>())
        .or_else(|| {
            inner
                .live_map
                .as_ref()
                .map(|map| map.data.tokens.iter().map(|t| t.id.clone()).collect())
        })
        .unwrap_or_default();
    tokens.into_iter().find(|id| id == &token_id)
}

fn snapshot_for(inner: &HostInner, account: &StoredAccount) -> VttTableSnapshot {
    let mut snapshot = base_snapshot_for(inner, account);
    let player = &inner.player;
    let image_url = scene_image(player).map(scene_url);
    let mut scene = tableside_core::vtt::RemoteScene::default();
    if let Some(legend) = &player.legend {
        scene.kind = "legend".into();
        scene.title = legend.title.clone();
        scene.body = legend.body.clone();
        scene.look = legend.look.clone();
        scene.started_at = legend.started_at;
    } else if player.crawl.is_some() {
        // The crawl is carried in its own field.
    } else if let Some(phone) = &player.phone {
        scene.kind = "phone".into();
        scene.title = phone.title.clone();
        scene.answered = phone.answered;
        scene.image_url = image_url;
    } else if let Some(jump) = &player.hyperspace {
        scene.kind = "hyperspace".into();
        scene.title = jump.title.clone();
        scene.started_at = jump.started_at;
        scene.answered = jump.arrived_at.is_some();
        scene.image_url = image_url;
    } else if let Some(handout) = &player.handout {
        scene.kind = "handout".into();
        scene.title = handout.title.clone();
        scene.handout = Some(handout.clone());
    }
    if !scene.kind.is_empty() {
        snapshot.scene = Some(scene);
    }
    snapshot.hourglass = player.hourglass.clone();
    snapshot.calendar_mark = player.calendar_mark;
    let elapsed = inner.mixer_updated.elapsed().as_millis() as u64;
    if !snapshot.mixer.music_paused {
        if let Some(music) = snapshot.mixer.music.as_mut() {
            music.position_ms = music.position_ms.saturating_add(elapsed);
        }
    }
    if let Some(scene) = snapshot.mixer.scene.as_mut() {
        scene.position_ms = scene.position_ms.saturating_add(elapsed);
    }
    snapshot
}

fn base_snapshot_for(inner: &HostInner, account: &StoredAccount) -> VttTableSnapshot {
    let assigned = assigned_on_live_map(inner, account);
    let mut snapshot = VttTableSnapshot {
        view: "idle".into(),
        title: String::new(),
        image_url: None,
        art_fixed: true,
        camera: None,
        fog: String::new(),
        fog_size: 96,
        tokens: Vec::new(),
        pins: Vec::new(),
        token_scale: 0.05,
        grid_x: 0.0,
        grid_y: 0.0,
        map_aspect: inner.map_aspect,
        assigned_token_id: assigned.clone(),
        username: account.username.clone(),
        character_name: account.character_name.clone(),
        initiative: inner.player.initiative.clone(),
        show_initiative: inner.player.show_initiative,
        initiative_round: inner.player.initiative_round,
        crawl: inner.player.crawl.as_ref().map(|crawl| CrawlSnapshot {
            title: crawl.title.clone(),
            body: crawl.body.clone(),
            started_at: crawl.started_at,
            preface: crawl.preface.clone(),
            logo_url: crawl.logo_src.as_deref().map(scene_url),
        }),
        mixer: inner.mixer.clone(),
        gallery: inner.player.gallery.clone(),
        scene: None,
        hourglass: None,
        calendar_mark: None,
        app_version: APP_VERSION.into(),
        protocol_version: PROTOCOL_VERSION,
    };
    if let Some(gallery) = &inner.player.gallery {
        snapshot.view = "gallery".into();
        snapshot.title = gallery.title.clone();
        if let Some(slide) = gallery.slides.get(gallery.index) {
            snapshot.image_url = Some(picture_url(&slide.src));
            snapshot.title = if slide.label.is_empty() {
                gallery.title.clone()
            } else {
                slide.label.clone()
            };
        }
        return snapshot;
    }
    if inner.player.crawl.is_some() {
        snapshot.view = "crawl".into();
        snapshot.title = inner
            .player
            .crawl
            .as_ref()
            .map(|c| c.title.clone())
            .unwrap_or_default();
        return snapshot;
    }
    if let (Some(src), Some(view)) = (&inner.player.image_src, &inner.player.map_view) {
        snapshot.view = "map".into();
        snapshot.title = if inner.player.image_title.is_empty() {
            "Map".into()
        } else {
            inner.player.image_title.clone()
        };
        snapshot.image_url = Some(picture_url(src));
        snapshot.art_fixed = false;
        snapshot.camera = Some(VttCamera {
            zoom: view.zoom,
            center_x: view.center_x,
            center_y: view.center_y,
        });
        snapshot.fog = view.fog.clone();
        snapshot.fog_size = view.fog_size;
        snapshot.token_scale = inner
            .live_map
            .as_ref()
            .map(|map| map.data.token_scale)
            .unwrap_or(0.05);
        snapshot.grid_x = inner
            .live_map
            .as_ref()
            .map(|map| map.data.grid_x)
            .unwrap_or(0.0);
        snapshot.grid_y = inner
            .live_map
            .as_ref()
            .map(|map| map.data.grid_y)
            .unwrap_or(0.0);
        snapshot.tokens = view
            .tokens
            .iter()
            .map(|token| VttTableToken {
                id: token.id.clone(),
                x: token.x,
                y: token.y,
                size: token.size,
                label: if assigned.as_deref() == Some(token.id.as_str()) {
                    account.character_name.clone()
                } else {
                    token.label.clone()
                },
                kind: token.kind.clone(),
                image_url: token
                    .image_src
                    .as_ref()
                    .map(|_| format!("/api/asset/token/{}", token.id)),
                overlay_tags: None,
                space: inner.live_map.as_ref().and_then(|map| {
                    map.data
                        .tokens
                        .iter()
                        .find(|item| item.id == token.id)
                        .map(|item| item.space.as_str().to_string())
                }),
            })
            .collect();
        snapshot.pins = view
            .pins
            .iter()
            .map(|pin| VttPin {
                id: pin.id.clone(),
                x: pin.x,
                y: pin.y,
                label: pin.label.clone(),
            })
            .collect();
        return snapshot;
    }
    if let Some(src) = &inner.player.image_src {
        snapshot.view = "art".into();
        snapshot.title = if inner.player.image_title.is_empty() {
            "Art".into()
        } else {
            inner.player.image_title.clone()
        };
        snapshot.image_url = Some(picture_url(src));
    }
    snapshot
}

fn picture_url(src: &str) -> String {
    use sha1::{Digest, Sha1};
    let mut hasher = Sha1::new();
    hasher.update(src.as_bytes());
    let rev = hex::encode(hasher.finalize());
    format!("/api/asset/picture?v={}", &rev[..16])
}

fn picture_path(inner: &HostInner) -> Option<PathBuf> {
    let folder = inner.campaign_folder.as_ref()?;
    let src = inner.player.image_src.as_deref()?;
    let rel = parse_tabledm_file(src)?;
    resolve_campaign_file(folder, &rel)
}

fn token_path(inner: &HostInner, token_id: &str) -> Option<PathBuf> {
    let folder = inner.campaign_folder.as_ref()?;
    let token = inner
        .player
        .map_view
        .as_ref()?
        .tokens
        .iter()
        .find(|token| token.id == token_id)?;
    let src = token.image_src.as_deref()?;
    let rel = parse_tabledm_file(src)?;
    resolve_campaign_file(folder, &rel)
}

fn apply_token_move(
    inner: &mut HostInner,
    account: &StoredAccount,
    token_id: &str,
    x: f32,
    y: f32,
) -> Result<VttTableSnapshot, (StatusCode, String)> {
    if account.assigned_token_id.as_deref() != Some(token_id) {
        return Err((
            StatusCode::FORBIDDEN,
            "You can move only the token the DM assigned to you.".into(),
        ));
    }
    let folder = inner
        .campaign_folder
        .clone()
        .ok_or((StatusCode::CONFLICT, "No campaign is open.".into()))?;
    refresh_live_map(inner);
    let live = inner
        .live_map
        .clone()
        .ok_or((StatusCode::CONFLICT, "The DM has not shared a map.".into()))?;
    if let Some(map_path) = &account.assigned_map_path {
        if map_path != &live.path {
            return Err((
                StatusCode::FORBIDDEN,
                "You can move only the token the DM assigned to you.".into(),
            ));
        }
    }
    let token = live
        .data
        .tokens
        .iter()
        .find(|token| token.id == token_id)
        .cloned()
        .ok_or((
            StatusCode::NOT_FOUND,
            "That token is not on this map.".into(),
        ))?;
    let markdown = read_note(&folder, &live.path).map_err(|_| {
        (
            StatusCode::NOT_FOUND,
            "That token is not on this map.".into(),
        )
    })?;
    let (sx, sy) = snap_token_point(
        x,
        y,
        live.data.token_scale,
        token.space,
        inner.map_aspect,
        live.data.grid_x,
        live.data.grid_y,
    );
    let mut next = live.data.clone();
    for item in &mut next.tokens {
        if item.id == token.id {
            item.x = sx;
            item.y = sy;
        }
    }
    let next_markdown = replace_map_fence(&markdown, &next);
    write_note(&folder, &live.path, &next_markdown).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not save that move.".into(),
        )
    })?;
    if let Some(view) = inner.player.map_view.as_mut() {
        for item in &mut view.tokens {
            if item.id == token.id {
                item.x = sx;
                item.y = sy;
            }
        }
    }
    inner
        .remote_moves
        .push((live.path.clone(), token.id.clone(), sx, sy));
    inner.live_map = Some(LiveMap {
        path: live.path.clone(),
        data: next.clone(),
        image_path: live.image_path.clone(),
    });
    inner.live_override = inner.live_map.clone();
    if let Some(campaign) = inner.campaign_folder.clone() {
        inner.campaign = load_campaign(&campaign).ok();
    }
    Ok(snapshot_for(inner, account))
}

fn mime_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "m4a" => "audio/mp4",
        _ => "application/octet-stream",
    }
}

pub fn mixer_track(id: &str, name: &str) -> MixerTrackRef {
    MixerTrackRef {
        id: id.to_string(),
        name: name.to_string(),
        url: format!("/api/asset/audio/{}", urlencoding_id(id)),
        generation: 0,
        position_ms: 0,
        started_at: 0,
    }
}

fn urlencoding_id(id: &str) -> String {
    id.chars()
        .map(|ch| match ch {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => ch.to_string(),
            _ => format!("%{:02X}", ch as u8),
        })
        .collect()
}

pub fn show_map_state(
    campaign: &Campaign,
    note_path: &str,
    markdown: &str,
    camera: (f32, f32, f32),
) -> Option<PlayerState> {
    let data = tableside_core::map::extract_map_note(markdown)?;
    show_map_data(campaign, note_path, &data, camera)
}

pub fn show_map_data(
    campaign: &Campaign,
    note_path: &str,
    data: &MapNoteData,
    camera: (f32, f32, f32),
) -> Option<PlayerState> {
    let image = resolve_map_image(campaign, note_path, &data.image)?;
    let tokens = data
        .tokens
        .iter()
        .map(|token| tableside_core::player::PlayerMapToken {
            id: token.id.clone(),
            x: token.x,
            y: token.y,
            size: token_diameter(data.token_scale, token.space),
            label: token.label.clone(),
            kind: token.kind.as_str().to_string(),
            image_src: tableside_core::map::token_portrait(campaign, note_path, token)
                .map(|rel| tabledm_file_url(&rel)),
        })
        .collect();
    let pins = if tableside_core::map::MapKind::is_battle(data.kind) && data.show_pins != Some(true)
    {
        Vec::new()
    } else {
        data.pins
            .iter()
            .map(|pin| tableside_core::player::PlayerMapPin {
                id: pin.id.clone(),
                x: pin.x,
                y: pin.y,
                label: pin.label.clone(),
            })
            .collect()
    };
    Some(PlayerState {
        image_src: Some(tabledm_file_url(&image)),
        image_title: Path::new(note_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Map")
            .to_string(),
        campaign_title: campaign.name.clone(),
        map_view: Some(tableside_core::player::PlayerMapView {
            zoom: camera.0,
            center_x: camera.1,
            center_y: camera.2,
            fog: data.fog.clone(),
            fog_size: data.fog_size,
            tokens,
            pins,
        }),
        ..PlayerState::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tableside_core::campaign::{load_campaign, read_note};

    #[test]
    fn greystead_map_can_be_shown() {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../examples/greystead");
        let campaign = load_campaign(&folder).unwrap();
        let markdown = read_note(&folder, "Maps/Pale Well Caves.md").unwrap();
        let state = show_map_state(
            &campaign,
            "Maps/Pale Well Caves.md",
            &markdown,
            (1.0, 0.5, 0.5),
        )
        .expect("map should resolve");
        assert!(state.image_src.unwrap().contains("Pale"));
        assert!(state.map_view.is_some());
    }

    #[test]
    fn live_tokens_are_shown_without_rewriting_the_note() {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../examples/greystead");
        let campaign = load_campaign(&folder).unwrap();
        let markdown = read_note(&folder, "Maps/Pale Well Caves.md").unwrap();
        let mut data = tableside_core::map::extract_map_note(&markdown).unwrap();
        data.tokens.push(tableside_core::map::MapToken {
            id: "tok-bren".into(),
            kind: tableside_core::map::TokenKind::Pc,
            source: "Party/PC — Bren Oak.md".into(),
            x: 0.48,
            y: 0.82,
            space: tableside_core::map::CreatureSpace::Medium,
            label: "Bren Oak".into(),
            image: String::new(),
            combatant_id: None,
        });
        let state =
            show_map_data(&campaign, "Maps/Pale Well Caves.md", &data, (1.0, 0.5, 0.5)).unwrap();
        let tokens = state.map_view.unwrap().tokens;
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].label, "Bren Oak");
    }

    #[tokio::test]
    async fn share_publishes_current_audio_to_a_signed_in_seat() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("sting.wav");
        std::fs::write(&wav, b"RIFF").unwrap();
        let host = HostHandle::new(dir.path().to_path_buf());
        let status = host.share(0).await.unwrap();
        let link = status.table_link.expect("table link");
        assert!(link.starts_with("https://"));
        let port = host.inner.lock().port;
        assert_ne!(port, 0);

        let mut files = HashMap::new();
        files.insert("music_sting".into(), wav.clone());
        files.insert("sfx-1".into(), wav);
        host.set_mixer(
            MixerSnapshot {
                music: Some(mixer_track("music_sting", "Audio/Music/General/sting.wav")),
                sfx: vec![mixer_track("sfx-1", "Audio/Sfx/sting.wav")],
                music_volume: 0.7,
                sfx_volume: 0.8,
                master_volume: 0.8,
                ..Default::default()
            },
            files,
        );

        let cert = tls::load_or_create(dir.path()).unwrap();
        let client = reqwest::Client::builder()
            .danger_accept_invalid_certs(true)
            .cookie_store(true)
            .build()
            .unwrap();
        let origin = format!("https://127.0.0.1:{port}");
        let code = host.inner.lock().file.table_code.clone();
        let register = client
            .post(format!("{origin}/api/register"))
            .json(&serde_json::json!({
                "code": code,
                "username": "mira",
                "password": "longenough",
                "confirmPassword": "longenough",
                "characterName": "Mira"
            }))
            .send()
            .await
            .unwrap();
        assert!(
            register.status().is_success(),
            "{}",
            register.text().await.unwrap()
        );
        let table: VttTableSnapshot = client
            .get(format!("{origin}/api/table"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(table.mixer.music.as_ref().unwrap().id, "music_sting");
        assert_eq!(table.mixer.sfx[0].id, "sfx-1");
        let audio = client
            .get(format!("{origin}/api/asset/audio/music_sting"))
            .send()
            .await
            .unwrap();
        assert!(audio.status().is_success());
        assert_eq!(audio.bytes().await.unwrap().as_ref(), b"RIFF");
        let _ = cert;
        host.stop().await;
    }
}
