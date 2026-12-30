use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Vec2};
use tableside_core::fog::FogMask;
use tableside_core::paths::player_data_dir;
use tableside_core::update::UpdateOffer;
use tableside_core::version::{APP_VERSION, PLAYER_APP_NAME};
use tableside_core::vtt::VttTableSnapshot;

use crate::audio::PlayerAudio;
use crate::beyond::BeyondPane;
use crate::crawl::draw_crawl;
use crate::net::{TableClient, TableRequestError};
use crate::update::{self, UpdateCheck};

#[derive(Debug, Clone, PartialEq)]
enum MapDrag {
    Pan,
    Token(String),
}

fn map_drag_at(snapshot: &VttTableSnapshot, fitted: Rect, origin: Pos2) -> MapDrag {
    let fog = FogMask::new(&snapshot.fog, snapshot.fog_size);
    if let Some(assigned) = snapshot.assigned_token_id.as_deref() {
        if let Some(token) = snapshot
            .tokens
            .iter()
            .find(|token| token.id == assigned && !fog.hidden(token.x, token.y))
        {
            let center = Pos2::new(
                fitted.min.x + token.x * fitted.width(),
                fitted.min.y + token.y * fitted.height(),
            );
            let radius = (token.size * fitted.width() * 0.5).max(16.0);
            if center.distance(origin) <= radius {
                return MapDrag::Token(token.id.clone());
            }
        }
    }
    MapDrag::Pan
}

pub struct PlayerApp {
    client: TableClient,
    link: String,
    username: String,
    password: String,
    confirm: String,
    character: String,
    session_name: Option<String>,
    snapshot: Option<VttTableSnapshot>,
    error: Option<String>,
    textures: HashMap<String, egui::TextureHandle>,
    animations: HashMap<String, crate::animation::AnimatedTexture>,
    last_poll: Instant,
    center: Vec2,
    zoom: f32,
    map_drag: Option<MapDrag>,
    beyond: BeyondPane,
    show_beyond: bool,
    audio: PlayerAudio,
    fingerprint: Option<String>,
    update_rx: Option<Receiver<UpdateCheck>>,
    install_rx: Option<Receiver<Result<String, String>>>,
    pending_update: Option<UpdateOffer>,
    update_prompt: bool,
    update_status: Option<String>,
    launch_check_started: bool,
    update_from_button: bool,
    view_key: String,
    reset_mode: bool,
    fade_clock: Option<(i64, Instant, i64)>,
}

impl PlayerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(0x14, 0x18, 0x20);
        visuals.window_fill = Color32::from_rgb(0x14, 0x18, 0x20);
        visuals.extreme_bg_color = Color32::from_rgb(0x0B, 0x0D, 0x11);
        visuals.override_text_color = Some(Color32::from_rgb(0xE6, 0xEB, 0xF2));
        visuals.hyperlink_color = Color32::from_rgb(0xE6, 0xD3, 0x8A);
        visuals.selection.bg_fill = Color32::from_rgb(0x45, 0x40, 0x2B);
        visuals.selection.stroke = egui::Stroke::new(1.0, Color32::from_rgb(0xE6, 0xD3, 0x8A));
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x1C, 0x22, 0x2C);
        visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x1C, 0x22, 0x2C);
        visuals.widgets.inactive.bg_stroke =
            egui::Stroke::new(1.0, Color32::from_rgb(0x34, 0x3C, 0x4A));
        cc.egui_ctx.set_visuals(visuals);
        #[cfg(target_os = "linux")]
        {
            let _ = gtk::init();
        }
        let _ = std::fs::create_dir_all(player_data_dir());
        crate::windows_icon::apply_window_icons();
        let mut app = Self {
            client: TableClient::new(),
            link: std::env::var("TABLESIDE_TABLE_LINK")
                .ok()
                .filter(|value| !value.trim().is_empty())
                .or_else(TableClient::saved_link)
                .unwrap_or_default(),
            username: String::new(),
            password: String::new(),
            confirm: String::new(),
            character: String::new(),
            session_name: None,
            snapshot: None,
            error: None,
            textures: HashMap::new(),
            animations: HashMap::new(),
            last_poll: Instant::now() - Duration::from_secs(1),
            center: Vec2::splat(0.5),
            zoom: 1.0,
            map_drag: None,
            beyond: BeyondPane::new(player_data_dir().join("beyond")),
            show_beyond: true,
            audio: PlayerAudio::new(),
            fingerprint: None,
            update_rx: None,
            install_rx: None,
            pending_update: None,
            update_prompt: false,
            update_status: None,
            launch_check_started: false,
            update_from_button: false,
            view_key: String::new(),
            reset_mode: false,
            fade_clock: None,
        };
        if std::env::var("TABLESIDE_DEMO_LOGIN").ok().as_deref() == Some("1") {
            match app.client.connect(&app.link) {
                Ok(fingerprint) => {
                    app.fingerprint = Some(fingerprint);
                    match app.client.login("mira", "longenough") {
                        Ok(session) => app.session_name = Some(session.character_name),
                        Err(error) => app.apply_login_error(error),
                    }
                }
                Err(error) => app.error = Some(error),
            }
        } else {
            app.restore_session();
        }
        app
    }

    fn restore_session(&mut self) {
        if self.link.trim().is_empty() || !self.client.has_cookie() {
            return;
        }
        match self.client.connect(&self.link) {
            Ok(fingerprint) => {
                self.fingerprint = Some(fingerprint);
                match self.client.me() {
                    Ok(session) => {
                        self.character = session.character_name.clone();
                        self.session_name = Some(session.character_name);
                        self.error = None;
                    }
                    Err(_) => {}
                }
            }
            Err(_) => {}
        }
    }

    fn poll(&mut self) {
        if self.session_name.is_none() {
            return;
        }
        if self.last_poll.elapsed() < Duration::from_millis(400) {
            return;
        }
        self.last_poll = Instant::now();
        match self.client.table() {
            Ok(snapshot) => {
                if snapshot.protocol_version != 0
                    && snapshot.protocol_version != tableside_core::version::PROTOCOL_VERSION
                {
                    self.error =
                        Some("Install the player client from the same release as the DM.".into());
                }
                self.audio.follow(&self.client, &snapshot.mixer);
                let image = snapshot.image_url.as_deref().unwrap_or("");
                let key = format!(
                    "{}:{}",
                    snapshot.view,
                    image.split("&fog=").next().unwrap_or(image)
                );
                let map_key = if snapshot.view == "map" {
                    key
                } else {
                    snapshot.view.clone()
                };
                if self.view_key != map_key {
                    self.view_key = map_key;
                    self.map_drag = None;
                    self.center = Vec2::splat(0.5);
                    self.zoom = 1.0;
                    if snapshot.view == "map" {
                        if let Some(camera) = &snapshot.camera {
                            self.zoom = camera.zoom.clamp(0.4, 8.0);
                            self.center = Vec2::new(camera.center_x, camera.center_y);
                        }
                    }
                }
                if self.character.is_empty() {
                    self.character = snapshot.character_name.clone();
                }
                self.textures.retain(|url, _| {
                    if url.starts_with("/api/asset/token/") {
                        snapshot
                            .tokens
                            .iter()
                            .any(|token| token.image_url.as_deref() == Some(url.as_str()))
                    } else if url.starts_with("/api/asset/picture") {
                        snapshot.image_url.as_deref() == Some(url.as_str())
                    } else {
                        true
                    }
                });
                self.fade_clock = match snapshot.scene_fade {
                    Some(fade) => match self.fade_clock {
                        Some(clock) if clock.0 == fade.started_at => Some(clock),
                        _ => Some((
                            fade.started_at,
                            Instant::now(),
                            fade.elapsed_ms.unwrap_or_else(|| {
                                unix_ms().saturating_sub(fade.started_at).max(0)
                            }),
                        )),
                    },
                    None => None,
                };
                self.snapshot = Some(snapshot);
                self.error = None;
            }
            Err(error) => self.handle_table_error(error),
        }
    }

    fn handle_table_error(&mut self, error: TableRequestError) {
        if error.session_ended() {
            self.leave_table(Some(error.message));
        } else {
            self.error = Some(error.message);
        }
    }

    fn apply_login_error(&mut self, error: TableRequestError) {
        if error.reset_required {
            self.reset_mode = true;
            self.confirm.clear();
        }
        self.error = Some(error.message);
    }

    fn leave_table(&mut self, error: Option<String>) {
        self.client.forget_session();
        self.session_name = None;
        self.snapshot = None;
        self.textures.clear();
        self.password.clear();
        self.confirm.clear();
        self.audio.reset();
        self.view_key.clear();
        self.reset_mode = false;
        self.error = error;
    }

    fn texture(&mut self, ctx: &egui::Context, url: &str) -> Option<egui::TextureHandle> {
        if let Some(tex) = self.textures.get(url) {
            if let Some(animation) = self.animations.get_mut(url) {
                if animation.texture.id() == tex.id() {
                    animation.update(ctx);
                }
            }
            return Some(tex.clone());
        }
        let bytes = self.client.picture(url).ok()?;
        let (tex, animation) = crate::animation::AnimatedTexture::load(ctx, url, &bytes)?;
        self.animations
            .retain(|key, _| key != url && self.textures.contains_key(key));
        if let Some(animation) = animation {
            self.animations.insert(url.to_string(), animation);
        }
        self.textures.insert(url.to_string(), tex.clone());
        Some(tex)
    }
}

impl eframe::App for PlayerApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "linux")]
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }
        crate::windows_icon::apply_window_icons();
        self.poll();
        self.audio.tick();
        self.poll_updates(false);
        ctx.request_repaint_after(Duration::from_millis(if self.audio.fading() {
            50
        } else {
            200
        }));
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::Panel::top("player-header").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading(
                    egui::RichText::new(format!("{PLAYER_APP_NAME}  {APP_VERSION}")).color(GOLD),
                );
                if let Some(name) = &self.session_name {
                    ui.label(egui::RichText::new(name).strong());
                    ui.add(
                        egui::TextEdit::singleline(&mut self.character)
                            .desired_width(140.0)
                            .hint_text("Character name"),
                    );
                    if ui.button("Set name").clicked() {
                        match self.client.rename(&self.character) {
                            Ok(session) => {
                                self.session_name = Some(session.character_name);
                                self.error = None;
                            }
                            Err(error) => self.handle_table_error(error),
                        }
                    }
                }
                if self.session_name.is_some() && ui.button("Sign out").clicked() {
                    let result = self.client.logout();
                    self.leave_table(result.err().map(|e| format!("Signed out on this PC. {e}")));
                }
                if ui
                    .button(if self.show_beyond {
                        "Hide Beyond"
                    } else {
                        "D&D Beyond"
                    })
                    .clicked()
                {
                    self.show_beyond = !self.show_beyond;
                }
                if ui.button("Check for updates").clicked() {
                    self.start_update_check(true);
                }
                let mut beta = update::channel() == tableside_core::update::UpdateChannel::Beta;
                if ui
                    .add_enabled(
                        self.install_rx.is_none(),
                        egui::Checkbox::new(&mut beta, "Include test (beta) updates"),
                    )
                    .on_hover_text("Also offer signed GitHub Pre-releases. Turning this off does not roll you back.")
                    .changed()
                {
                    let channel = if beta {
                        tableside_core::update::UpdateChannel::Beta
                    } else {
                        tableside_core::update::UpdateChannel::Stable
                    };
                    match update::save_channel(channel) {
                        Ok(()) => {
                            // Discard any check started for the previous channel.
                            self.update_rx = None;
                            self.pending_update = None;
                            self.update_prompt = false;
                            self.update_status = Some(if beta {
                                "Test (beta) updates are enabled.".into()
                            } else {
                                "Only stable updates are enabled.".into()
                            });
                            if update::running_packaged() {
                                self.start_update_check(true);
                            }
                        }
                        Err(error) => {
                            self.update_status = Some(format!("Could not save settings: {error}"));
                        }
                    }
                }
            });
            if let Some(error) = &self.error {
                ui.colored_label(Color32::LIGHT_RED, error);
            }
            if let Some(status) = &self.update_status {
                ui.label(status);
            }
        });
        self.draw_update_prompt(ui);

        if self.session_name.is_some() {
            if let Some(snapshot) = self.snapshot.clone() {
                egui::Panel::bottom("player-audio").show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let mixer = &snapshot.mixer;
                        let music = mixer.scene.as_ref().or(mixer.music.as_ref());
                        let label = match music {
                            Some(track) => format!(
                                "Music: {}{}",
                                tableside_core::audio::track_name(&track.name),
                                if mixer.scene.is_none() && mixer.music_paused {
                                    " (paused)"
                                } else {
                                    ""
                                }
                            ),
                            None => "Music: —".into(),
                        };
                        ui.label(egui::RichText::new(label).color(GOLD));
                        if let Some(ambience) = &mixer.ambience {
                            ui.separator();
                            ui.label(format!(
                                "Ambience: {}",
                                tableside_core::audio::track_name(&ambience.name)
                            ));
                        }
                        if let Some(sfx) = mixer.sfx.last() {
                            ui.separator();
                            ui.label(format!("Sound: {}", sfx_name(&sfx.name)));
                        }
                        ui.separator();
                        let mut volume = self.audio.volume;
                        let mut muted = self.audio.muted;
                        ui.spacing_mut().slider_width = 100.0;
                        let mut changed = ui
                            .add(egui::Slider::new(&mut volume, 0.0..=1.0).show_value(false))
                            .on_hover_text("Your volume")
                            .changed();
                        if ui.button(if muted { "Unmute" } else { "Mute" }).clicked() {
                            muted = !muted;
                            changed = true;
                        }
                        if changed {
                            self.audio.set_local(volume, muted);
                        }
                    });
                });
            }
        }

        if self.show_beyond {
            egui::Panel::right("beyond")
                .resizable(true)
                .default_size(390.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("D&D Beyond · phone layout");
                        if ui.button("Home").clicked() {
                            self.beyond.go(tableside_core::beyond::BEYOND_HOME);
                        }
                        if ui.button("Characters").clicked() {
                            self.beyond.go("https://www.dndbeyond.com/characters");
                        }
                    });
                    ui.label(
                        "Sign in on Beyond’s own page. Tableside never asks for that password.",
                    );
                    if let Some(error) = &self.beyond.error {
                        ui.colored_label(Color32::LIGHT_RED, error);
                    }
                    self.beyond.ensure(frame);
                    let rect = ui.available_rect_before_wrap();
                    ui.add(
                        egui::EmbeddedView::new(egui::Id::new("player-beyond"))
                            .above()
                            .size(rect.size()),
                    );
                    self.beyond.place(Some(rect));
                });
        } else {
            self.beyond.place(None);
        }

        egui::CentralPanel::default().show(ui, |ui| {
            if self.session_name.is_none() {
                self.draw_signin(ui);
                return;
            }
            let rect = ui.max_rect();
            self.draw_table(ui, &ctx);
            if let Some(mark) = self.snapshot.as_ref().and_then(|s| s.calendar_mark) {
                crate::calendar_light::draw(&ctx, rect, mark);
            }
        });
    }
}

impl PlayerApp {
    fn start_update_check(&mut self, from_button: bool) {
        if self.update_rx.is_some() {
            return;
        }
        if from_button {
            self.update_status = Some("Checking for updates…".into());
        }
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(update::check_for_update());
        });
        self.update_rx = Some(rx);
        self.update_from_button = from_button;
    }

    fn poll_updates(&mut self, from_button_wait: bool) {
        let _ = from_button_wait;
        if !self.launch_check_started {
            self.launch_check_started = true;
            if update::running_packaged() {
                self.start_update_check(false);
            }
        }
        if let Some(rx) = &self.update_rx {
            if let Ok(check) = rx.try_recv() {
                self.update_rx = None;
                self.apply_update_check(check, self.update_from_button);
            }
        }
        if let Some(rx) = &self.install_rx {
            if let Ok(result) = rx.try_recv() {
                self.install_rx = None;
                match result {
                    Ok(message) => self.update_status = Some(message),
                    Err(error) => self.error = Some(error),
                }
            }
        }
    }

    fn apply_update_check(&mut self, check: UpdateCheck, from_button: bool) {
        match check {
            UpdateCheck::Available(offer) => {
                let dismissed = update::dismissed_version();
                self.update_status = Some(update::check_message(&UpdateCheck::Available(
                    offer.clone(),
                )));
                if from_button || dismissed.as_deref() != Some(offer.version.as_str()) {
                    self.pending_update = Some(offer);
                    self.update_prompt = true;
                }
            }
            other => {
                self.pending_update = None;
                self.update_prompt = false;
                self.update_status = Some(update::check_message(&other));
            }
        }
    }

    fn draw_update_prompt(&mut self, ui: &mut egui::Ui) {
        if !self.update_prompt {
            return;
        }
        let Some(offer) = self.pending_update.clone() else {
            self.update_prompt = false;
            return;
        };
        egui::Window::new("Tableside Player update")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ui.ctx(), |ui| {
                if offer.prerelease {
                    ui.label(format!("Tableside Player {} is available as a test (beta) update.", offer.version));
                } else {
                    ui.label(format!("Tableside Player {} is available.", offer.version));
                }
                ui.label("Install the player client from the same release as the DM. Nothing downloads until you press Install.");
                ui.horizontal(|ui| {
                    if ui.button("Install").clicked() {
                        let offer = offer.clone();
                        self.update_prompt = false;
                        self.update_status = Some(format!("Downloading Tableside Player {}…", offer.version));
                        let (tx, rx) = mpsc::channel();
                        thread::spawn(move || {
                            let _ = tx.send(update::install_offer(&offer));
                        });
                        self.install_rx = Some(rx);
                    }
                    if ui.button("Not now").clicked() {
                        update::dismiss_version(&offer.version);
                        self.update_prompt = false;
                        self.pending_update = None;
                    }
                });
            });
    }

    fn draw_signin(&mut self, ui: &mut egui::Ui) {
        ui.heading(egui::RichText::new("Join the table").color(GOLD));
        ui.label("Paste the table link, then sign in with your Tableside username and password.");
        ui.text_edit_singleline(&mut self.link);
        if ui.button("Connect").clicked() {
            match self.client.connect(&self.link) {
                Ok(fingerprint) => {
                    self.fingerprint = Some(fingerprint);
                    self.error = None;
                }
                Err(error) => self.error = Some(error),
            }
        }
        if let Some(fingerprint) = &self.fingerprint {
            ui.label(format!(
                "House certificate {}",
                &fingerprint[..fingerprint.len().min(16)]
            ));
        }
        ui.separator();
        ui.label("Username");
        ui.text_edit_singleline(&mut self.username);
        if self.reset_mode {
            ui.label("New password");
            ui.add(egui::TextEdit::singleline(&mut self.password).password(true));
            ui.label("Confirm password");
            ui.add(egui::TextEdit::singleline(&mut self.confirm).password(true));
            ui.horizontal(|ui| {
                if ui.button("Set new password").clicked() {
                    match self
                        .client
                        .reset_password(&self.username, &self.password, &self.confirm)
                    {
                        Ok(session) => {
                            self.character = session.character_name.clone();
                            self.session_name = Some(session.character_name);
                            self.reset_mode = false;
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                if ui.button("Sign in").clicked() {
                    self.reset_mode = false;
                    self.password.clear();
                    self.confirm.clear();
                    self.error = None;
                }
            });
            return;
        }
        ui.label("Password");
        ui.add(egui::TextEdit::singleline(&mut self.password).password(true));
        ui.label("Confirm password (new seat)");
        ui.add(egui::TextEdit::singleline(&mut self.confirm).password(true));
        ui.label("Character name");
        ui.text_edit_singleline(&mut self.character);
        ui.horizontal(|ui| {
            if ui.button("Sign in").clicked() {
                match self.client.login(&self.username, &self.password) {
                    Ok(session) => {
                        self.character = session.character_name.clone();
                        self.session_name = Some(session.character_name);
                        self.reset_mode = false;
                        self.error = None;
                    }
                    Err(error) => self.apply_login_error(error),
                }
            }
            if ui.button("Create seat").clicked() {
                match self.client.register(
                    &self.username,
                    &self.password,
                    &self.confirm,
                    &self.character,
                ) {
                    Ok(session) => {
                        self.character = session.character_name.clone();
                        self.session_name = Some(session.character_name);
                        self.reset_mode = false;
                        self.error = None;
                    }
                    Err(error) => self.error = Some(error),
                }
            }
        });
    }

    fn draw_table(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(snapshot) = self.snapshot.clone() else {
            ui.label("Waiting for the table…");
            return;
        };
        if let Some(fade) = snapshot.scene_fade {
            let rect = ui.max_rect();
            let opacity = match self.fade_clock {
                Some((started, received, elapsed)) if started == fade.started_at => {
                    let local = fade.started_at + elapsed + received.elapsed().as_millis() as i64;
                    fade.opacity(local)
                }
                _ => fade.opacity(unix_ms()),
            };

            let mut base = snapshot.clone();
            base.scene_fade = None;
            base.crawl = None;
            base.scene = None;
            base.gallery = None;
            if base.view == "gallery" || base.view == "crawl" {
                base.view = if base.image_url.is_some() {
                    "art".into()
                } else {
                    "idle".into()
                };
            }
            // Preserve the underlying map camera while the scene fades above it.
            let center = self.center;
            let zoom = self.zoom;
            self.snapshot = Some(base);
            let mut background = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            background.disable();
            // Disabling a Ui also dims it; restore full opacity for the background.
            background.set_opacity(ui.opacity());
            self.draw_table(&mut background, ctx);
            self.center = center;
            self.zoom = zoom;

            let mut layer = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            layer.set_clip_rect(rect.intersect(ui.clip_rect()));
            layer.disable();
            layer.set_opacity(ui.opacity() * opacity);

            let mut scene = snapshot.clone();
            scene.scene_fade = None;
            scene.show_initiative = false;
            scene.hourglass = None;
            let handout = scene.scene.as_ref().is_some_and(|s| s.kind == "handout");
            self.snapshot = Some(scene);
            if !handout {
                layer.painter().rect_filled(rect, 0.0, Color32::BLACK);
            }
            self.draw_table(&mut layer, ctx);
            self.snapshot = Some(snapshot);
            ctx.request_repaint();
            return;
        }
        if snapshot.view == "crawl" {
            if let Some(crawl) = &snapshot.crawl {
                let logo = crawl
                    .logo_url
                    .as_deref()
                    .and_then(|url| self.texture(ctx, url));
                draw_crawl(
                    ui,
                    &crawl.title,
                    &crawl.body,
                    crawl.preface.as_deref(),
                    crawl.started_at,
                    logo,
                );
            }
            return;
        }
        if let Some(scene) = snapshot.scene.clone() {
            if scene.kind != "handout" {
                self.draw_scene(ui, ctx, &scene);
                return;
            }
        }
        if snapshot.show_initiative && !snapshot.initiative.is_empty() && snapshot.view != "gallery"
        {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(format!("Round {}", snapshot.initiative_round.max(1)))
                        .color(GOLD)
                        .strong(),
                );
                for entry in &snapshot.initiative {
                    let condition = entry.condition.as_deref().unwrap_or("");
                    let lower = condition.to_lowercase();
                    let down = matches!(lower.as_str(), "dead" | "unconscious" | "dying");
                    let color = if entry.active {
                        GOLD
                    } else if down || matches!(lower.as_str(), "bloodied" | "wounded") {
                        Color32::from_rgb(0xE0, 0x8A, 0x80)
                    } else {
                        Color32::from_rgb(0xE6, 0xEB, 0xF2)
                    };
                    egui::Frame::new()
                        .fill(if entry.active {
                            Color32::from_rgb(0x45, 0x40, 0x2B)
                        } else {
                            Color32::from_rgb(0x1C, 0x22, 0x2C)
                        })
                        .stroke(egui::Stroke::new(
                            1.0,
                            if entry.active {
                                GOLD
                            } else {
                                Color32::from_rgb(0x34, 0x3C, 0x4A)
                            },
                        ))
                        .corner_radius(4)
                        .inner_margin(egui::Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let mut name = egui::RichText::new(&entry.name).color(color);
                                if entry.active {
                                    name = name.strong();
                                }
                                if down {
                                    name = name.strikethrough();
                                }
                                ui.label(name);
                                if entry.active {
                                    ui.label(egui::RichText::new("Turn").small().color(GOLD));
                                }
                                if !condition.is_empty() {
                                    let mut chars = condition.chars();
                                    let label = chars
                                        .next()
                                        .map(|c| {
                                            c.to_uppercase().collect::<String>() + chars.as_str()
                                        })
                                        .unwrap_or_default();
                                    ui.label(egui::RichText::new(label).small().color(color));
                                }
                                for condition in &entry.conditions {
                                    egui::Frame::new()
                                        .fill(Color32::from_rgb(0x34, 0x3C, 0x4A))
                                        .corner_radius(3)
                                        .inner_margin(egui::Margin::symmetric(5, 1))
                                        .show(ui, |ui| {
                                            ui.label(
                                                egui::RichText::new(condition)
                                                    .small()
                                                    .color(Color32::from_rgb(0xE6, 0xEB, 0xF2)),
                                            );
                                        });
                                }
                            });
                        });
                }
            });
            ui.add_space(4.0);
        }
        if let Some(glass) = &snapshot.hourglass {
            let secs = (glass.remaining_ms.max(0) + 999) / 1000;
            ui.label(
                egui::RichText::new(format!(
                    "Time: {}:{:02}{}",
                    secs / 60,
                    secs % 60,
                    if !glass.running && secs > 0 {
                        " (paused)"
                    } else {
                        ""
                    }
                ))
                .color(GOLD),
            );
        }
        if let Some(handout) = snapshot.scene.as_ref().and_then(|s| s.handout.as_ref()) {
            let has_image = snapshot.image_url.is_some();
            let available = ui.available_rect_before_wrap();
            let panel = if has_image {
                Rect::from_min_max(
                    Pos2::new(
                        available.right() - available.width() * 0.42,
                        available.top(),
                    ),
                    available.max,
                )
            } else {
                available
            };
            let mut side = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(panel.shrink(12.0))
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            egui::ScrollArea::vertical()
                .id_salt("player-handout")
                .show(&mut side, |ui| {
                    ui.label(egui::RichText::new(&handout.title).size(28.0).color(GOLD));
                    if !handout.subtitle.is_empty() {
                        ui.label(egui::RichText::new(&handout.subtitle).italics().weak());
                    }
                    ui.add_space(8.0);
                    for (label, value) in &handout.facts {
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(format!("{label}:"));
                            ui.label(value);
                        });
                    }
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(&handout.body).size(17.0));
                });
            if has_image {
                if let Some(url) = &snapshot.image_url {
                    if let Some(tex) = self.texture(ctx, url) {
                        let left = Rect::from_min_max(
                            available.min,
                            Pos2::new(panel.left(), available.bottom()),
                        );
                        paint(ui, &tex, left.shrink(12.0));
                    }
                }
            }
            return;
        }
        if snapshot.view == "gallery" {
            if let Some(url) = snapshot.image_url.clone() {
                let rect = ui.available_rect_before_wrap();
                ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
                if let Some(tex) = self.texture(ctx, &url) {
                    paint(ui, &tex, rect.shrink(12.0));
                }
                let gallery = snapshot.gallery.as_ref();
                let caption = match gallery {
                    Some(g) if g.show_title && !g.title.is_empty() => Some(g.title.clone()),
                    Some(_) => (!snapshot.title.is_empty()).then(|| snapshot.title.clone()),
                    None => Some(snapshot.title.clone()),
                };
                if let Some(caption) = caption {
                    ui.painter().text(
                        Pos2::new(rect.center().x, rect.bottom() - 24.0),
                        egui::Align2::CENTER_CENTER,
                        caption,
                        egui::FontId::proportional(20.0),
                        GOLD,
                    );
                }
            }
            return;
        }
        if snapshot.view == "idle" && snapshot.crawl.is_none() {
            ui.centered_and_justified(|ui| {
                ui.label("The DM has not shown a picture yet.");
            });
            return;
        }
        let Some(url) = snapshot.image_url.clone() else {
            return;
        };
        let Some(tex) = self.texture(ctx, &url) else {
            ui.label("Loading the table picture…");
            return;
        };
        let available = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(available, Sense::click_and_drag());
        if snapshot.view == "map" && !snapshot.art_fixed {
            if response.drag_started() {
                let initial = centered_map(rect, tex.resolution_vec2(), self.zoom, self.center);
                let origin = ui.input(|i| i.pointer.press_origin());
                let primary = ui.input(|i| {
                    i.pointer.button_down(egui::PointerButton::Primary)
                        || i.pointer.button_released(egui::PointerButton::Primary)
                });
                self.map_drag = Some(match origin {
                    Some(origin) if primary => map_drag_at(&snapshot, initial, origin),
                    _ => MapDrag::Pan,
                });
            }
            if response.dragged() && self.map_drag == Some(MapDrag::Pan) {
                let size = fit(rect, tex.resolution_vec2()).size() * self.zoom;
                self.center -= response.drag_delta() / size;
                self.center = clamp_map_center(rect, tex.resolution_vec2(), self.zoom, self.center);
            }
            if response.hovered() {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll != 0.0 {
                    let next_zoom = (self.zoom * (1.0 + scroll * 0.001)).clamp(0.4, 8.0);
                    if let Some(pointer) = response.hover_pos() {
                        self.center = zoom_center(
                            rect,
                            tex.resolution_vec2(),
                            self.zoom,
                            self.center,
                            next_zoom,
                            pointer,
                        );
                    }
                    self.zoom = next_zoom;
                    self.center =
                        clamp_map_center(rect, tex.resolution_vec2(), self.zoom, self.center);
                }
            }
        }
        if snapshot.view == "map" {
            if response.double_clicked() {
                self.center = Vec2::splat(0.5);
                self.zoom = 1.0;
            }
        }
        let bounds = if snapshot.view == "art" {
            rect.shrink2(rect.size() * 0.04)
        } else {
            rect
        };
        let fitted = centered_map(bounds, tex.resolution_vec2(), self.zoom, self.center);
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        ui.painter().image(
            tex.id(),
            fitted,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        if snapshot.view == "map" {
            let fog = FogMask::new(&snapshot.fog, snapshot.fog_size);
            for pin in &snapshot.pins {
                if fog.hidden(pin.x, pin.y) {
                    continue;
                }
                let center = Pos2::new(
                    fitted.min.x + pin.x * fitted.width(),
                    fitted.min.y + pin.y * fitted.height(),
                );
                ui.painter()
                    .circle_filled(center, 7.0, Color32::from_rgb(0xE0, 0xC3, 0x6A));
                ui.painter().text(
                    center + Vec2::new(10.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    &pin.label,
                    egui::FontId::proportional(14.0),
                    Color32::from_rgb(0xE0, 0xC3, 0x6A),
                );
            }
            for token in &snapshot.tokens {
                if fog.hidden(token.x, token.y) {
                    continue;
                }
                let mut center = Pos2::new(
                    fitted.min.x + token.x * fitted.width(),
                    fitted.min.y + token.y * fitted.height(),
                );
                if self.map_drag.as_ref() == Some(&MapDrag::Token(token.id.clone()))
                    && response.dragged()
                {
                    if let Some(pos) = response.interact_pointer_pos() {
                        center = fitted.clamp(pos);
                    }
                }
                let assigned = snapshot.assigned_token_id.as_deref() == Some(token.id.as_str());
                let radius = (token.size * fitted.width() * 0.5).max(16.0);
                let color = if assigned {
                    Color32::from_rgb(0xE0, 0xC3, 0x6A)
                } else if token.kind == "monster" {
                    Color32::from_rgb(0xC4, 0x4B, 0x3A)
                } else {
                    Color32::from_rgb(0x4C, 0x8B, 0xF5)
                };
                if let Some(url) = &token.image_url {
                    if let Some(portrait) = self.texture(ctx, url) {
                        paint_circle_image(ui.painter(), &portrait, center, radius);
                    } else {
                        ui.painter().circle_filled(center, radius, color);
                    }
                } else {
                    ui.painter().circle_filled(center, radius, color);
                }
                ui.painter()
                    .circle_stroke(center, radius, egui::Stroke::new(2.0, Color32::WHITE));
                let has_portrait = token
                    .image_url
                    .as_ref()
                    .map(|url| self.textures.contains_key(url))
                    .unwrap_or(false);
                if !has_portrait {
                    ui.painter().text(
                        center,
                        egui::Align2::CENTER_CENTER,
                        tableside_core::map::token_initials(&token.label),
                        egui::FontId::proportional(14.0),
                        Color32::WHITE,
                    );
                }
                let label = ui.painter().text(
                    Pos2::new(center.x, center.y + radius + 2.0),
                    egui::Align2::CENTER_TOP,
                    &token.label,
                    egui::FontId::proportional(13.0),
                    Color32::WHITE,
                );
                if let Some(tags) = &token.overlay_tags {
                    let mut x_offset = 0.0;
                    let galleys: Vec<_> = tags
                        .iter()
                        .map(|tag| {
                            let color = if tag.tone.as_deref() == Some("blood") {
                                Color32::from_rgb(0xE8, 0xA0, 0x90)
                            } else {
                                GOLD
                            };
                            (
                                ui.painter().layout_no_wrap(
                                    tag.label.clone(),
                                    egui::FontId::proportional(12.0),
                                    color,
                                ),
                                color,
                            )
                        })
                        .collect();
                    let total: f32 = galleys.iter().map(|(g, _)| g.size().x + 10.0).sum();
                    x_offset -= total / 2.0;
                    for (galley, color) in galleys {
                        let badge = Rect::from_min_size(
                            Pos2::new(center.x + x_offset, label.bottom() + 2.0),
                            Vec2::new(galley.size().x + 8.0, galley.size().y + 2.0),
                        );
                        ui.painter()
                            .rect_filled(badge, 3.0, Color32::from_rgb(0x1C, 0x22, 0x2C));
                        ui.painter()
                            .galley(badge.min + Vec2::new(4.0, 1.0), galley, color);
                        x_offset += badge.width() + 2.0;
                    }
                }
            }
            draw_fog(ui, fitted, &fog);
            if response.drag_stopped() {
                let drag = self.map_drag.take();
                if let Some(MapDrag::Token(id)) = drag {
                    let still_assigned = snapshot.assigned_token_id.as_deref() == Some(id.as_str())
                        && snapshot
                            .tokens
                            .iter()
                            .any(|token| token.id == id && !fog.hidden(token.x, token.y));
                    if still_assigned {
                        if let Some(pos) = response.interact_pointer_pos() {
                            if fitted.contains(pos) {
                                let x = (pos.x - fitted.min.x) / fitted.width();
                                let y = (pos.y - fitted.min.y) / fitted.height();
                                match self.client.move_token(&id, x, y) {
                                    Ok(next) => self.snapshot = Some(next),
                                    Err(error) => self.handle_table_error(error),
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn draw_fog(ui: &egui::Ui, fitted: Rect, fog: &FogMask) {
    if !fog.any() {
        return;
    }
    let size = fog.size();
    let cw = fitted.width() / size as f32;
    let ch = fitted.height() / size as f32;
    for y in 0..size {
        let mut x = 0;
        while x < size {
            if !fog.cell(x, y) {
                x += 1;
                continue;
            }
            let start = x;
            while x < size && fog.cell(x, y) {
                x += 1;
            }
            let cell = Rect::from_min_max(
                Pos2::new(
                    fitted.min.x + start as f32 * cw,
                    fitted.min.y + y as f32 * ch,
                ),
                Pos2::new(
                    (fitted.min.x + x as f32 * cw + 0.5).min(fitted.max.x),
                    (fitted.min.y + (y + 1) as f32 * ch + 0.5).min(fitted.max.y),
                ),
            );
            ui.painter().rect_filled(cell, 0.0, Color32::BLACK);
        }
    }
}

fn fit(bounds: Rect, size: Vec2) -> Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return bounds;
    }
    let scale = (bounds.width() / size.x).min(bounds.height() / size.y);
    Rect::from_center_size(bounds.center(), size * scale)
}

fn clamp_axis(center: f32, visible: f32) -> f32 {
    let value = if center.is_finite() { center } else { 0.5 };
    if visible >= 1.0 {
        0.5
    } else {
        let half = visible / 2.0;
        value.clamp(half, 1.0 - half)
    }
}

fn clamp_map_center(bounds: Rect, image: Vec2, zoom: f32, center: Vec2) -> Vec2 {
    let size = fit(bounds, image).size() * zoom;
    let vis_w = if size.x > 0.0 {
        bounds.width() / size.x
    } else {
        1.0
    };
    let vis_h = if size.y > 0.0 {
        bounds.height() / size.y
    } else {
        1.0
    };
    Vec2::new(clamp_axis(center.x, vis_w), clamp_axis(center.y, vis_h))
}

fn centered_map(bounds: Rect, image: Vec2, zoom: f32, center: Vec2) -> Rect {
    let center = clamp_map_center(bounds, image, zoom, center);
    let size = fit(bounds, image).size() * zoom;
    Rect::from_min_size(bounds.center() - center * size, size)
}

fn paint_circle_image(
    painter: &egui::Painter,
    tex: &egui::TextureHandle,
    center: Pos2,
    radius: f32,
) {
    let size = tex.resolution_vec2();
    let side = size.x.min(size.y).max(1.0);
    let half = Vec2::new(side / size.x.max(1.0), side / size.y.max(1.0)) * 0.5;
    let mut mesh = egui::Mesh::with_texture(tex.id());
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: Pos2::new(0.5, 0.5),
        color: Color32::WHITE,
    });
    const N: u32 = 40;
    for i in 0..N {
        let a = i as f32 / N as f32 * std::f32::consts::TAU;
        let d = Vec2::new(a.cos(), a.sin());
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center + d * radius,
            uv: Pos2::new(0.5 + d.x * half.x, 0.5 + d.y * half.y),
            color: Color32::WHITE,
        });
        mesh.add_triangle(0, i + 1, (i + 1) % N + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn zoom_center(
    bounds: Rect,
    image: Vec2,
    zoom: f32,
    center: Vec2,
    next_zoom: f32,
    pointer: Pos2,
) -> Vec2 {
    let before = centered_map(bounds, image, zoom, center);
    let after = fit(bounds, image).size() * next_zoom;
    let point = (pointer - before.min) / before.size();
    point - (pointer - bounds.center()) / after
}

const GOLD: Color32 = Color32::from_rgb(0xE6, 0xD3, 0x8A);

fn unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn sfx_name(path: &str) -> String {
    match path {
        tableside_core::audio::DICE_ONE => "Dice (one)".into(),
        tableside_core::audio::DICE_TWO => "Dice (two)".into(),
        tableside_core::audio::DICE_MANY => "Dice (handful)".into(),
        tableside_core::audio::HOURGLASS_CHIME => "Hourglass".into(),
        _ => tableside_core::audio::track_name(path),
    }
}

fn paint(ui: &egui::Ui, tex: &egui::TextureHandle, bounds: Rect) {
    ui.painter().image(
        tex.id(),
        fit(bounds, tex.resolution_vec2()),
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
}

impl PlayerApp {
    fn draw_scene(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        scene: &tableside_core::vtt::RemoteScene,
    ) {
        let rect = ui.available_rect_before_wrap();
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        painter.rect_filled(rect, 0.0, Color32::from_rgb(0x08, 0x08, 0x0C));
        let texture = scene
            .image_url
            .as_deref()
            .and_then(|url| self.texture(ctx, url));
        match scene.kind.as_str() {
            "legend" => {
                let (night, _) = match tableside_core::scenes::parse_legend_look(&scene.look) {
                    "embers" => (
                        Color32::from_rgb(0x2A, 0x14, 0x08),
                        Color32::from_rgb(0xF0, 0xD9, 0xA0),
                    ),
                    "crimson" => (
                        Color32::from_rgb(0x2C, 0x0C, 0x12),
                        Color32::from_rgb(0xE8, 0xB4, 0xB4),
                    ),
                    "neon" => (
                        Color32::from_rgb(0x0C, 0x16, 0x28),
                        Color32::from_rgb(0x7E, 0xE0, 0xFF),
                    ),
                    _ => (Color32::from_rgb(0x2A, 0x1C, 0x12), GOLD),
                };
                painter.rect_filled(rect, 0.0, night);
                let mut content = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect.shrink(28.0))
                        .layout(egui::Layout::top_down(egui::Align::Center)),
                );
                content.set_clip_rect(rect.intersect(ui.clip_rect()));
                egui::ScrollArea::vertical()
                    .id_salt(("legend", scene.started_at))
                    .show(&mut content, |ui| {
                        // The legend title is a label for the DM only.
                        let body = tableside_core::scenes::legend_plain_text(&scene.body);
                        for paragraph in body.split("\n\n") {
                            ui.label(
                                egui::RichText::new(paragraph.trim())
                                    .size(20.0)
                                    .color(Color32::from_rgb(0xF4, 0xE4, 0xB3)),
                            );
                            ui.add_space(10.0);
                        }
                    });
            }
            "phone" => {
                let size = Vec2::new(
                    (rect.width() * 0.4).clamp(180.0, 340.0).min(rect.width()),
                    (rect.height() * 0.85).max(100.0),
                );
                let body = Rect::from_center_size(rect.center(), size);
                painter.rect_filled(body, 30.0, Color32::from_rgb(0x16, 0x16, 0x1C));
                painter.text(
                    Pos2::new(body.center().x, body.top() + 48.0),
                    egui::Align2::CENTER_CENTER,
                    if scene.answered {
                        "Connected"
                    } else {
                        "Incoming Call"
                    },
                    egui::FontId::proportional(16.0),
                    Color32::from_rgb(0xB8, 0xC4, 0xD8),
                );
                let avatar = body.center() - Vec2::new(0.0, 24.0);
                if let Some(tex) = &texture {
                    paint(ui, tex, Rect::from_center_size(avatar, Vec2::splat(120.0)));
                } else {
                    painter.circle_filled(avatar, 60.0, Color32::from_rgb(0x2A, 0x34, 0x48));
                    painter.text(
                        avatar,
                        egui::Align2::CENTER_CENTER,
                        scene
                            .title
                            .chars()
                            .next()
                            .unwrap_or('?')
                            .to_uppercase()
                            .to_string(),
                        egui::FontId::proportional(40.0),
                        GOLD,
                    );
                }
                painter.text(
                    avatar + Vec2::new(0.0, 90.0),
                    egui::Align2::CENTER_CENTER,
                    if scene.title.is_empty() {
                        "Unknown"
                    } else {
                        &scene.title
                    },
                    egui::FontId::proportional(24.0),
                    Color32::WHITE,
                );
            }
            "hyperspace" => {
                let elapsed = (unix_ms() - scene.started_at).max(0);
                let phase = tableside_core::scenes::hyperspace_phase_at(
                    elapsed,
                    scene
                        .answered
                        .then_some(tableside_core::scenes::HYPERSPACE_EXIT_STREAK_MS),
                );
                let warp = tableside_core::scenes::hyperspace_warp(phase, elapsed);
                let t = elapsed as f32;
                let center = rect.center();
                let reach = rect.width().max(rect.height()).max(1.0);
                for i in 0..140 {
                    let angle = i as f32 / 140.0 * std::f32::consts::TAU + (i % 5) as f32 * 0.11;
                    let dir = Vec2::new(angle.cos(), angle.sin());
                    if warp < 0.04 {
                        let radius = 10.0 + ((i * 17) % 97) as f32 / 97.0 * reach * 0.48;
                        painter.circle_filled(
                            center + dir * radius,
                            if i % 7 == 0 { 1.6 } else { 0.8 },
                            Color32::from_rgb(0xE6, 0xEE, 0xFF),
                        );
                        continue;
                    }
                    let speed = 0.22 + (i % 9) as f32 * 0.03;
                    let dist = 8.0 + (t * speed + i as f32 * 37.0) % reach;
                    painter.line_segment(
                        [
                            center + dir * dist,
                            center + dir * (dist + (22.0 + (i % 6) as f32 * 8.0) * (0.35 + warp * 0.65)),
                        ],
                        egui::Stroke::new(1.2 + warp * 0.8, Color32::from_rgb(0xC8, 0xDC, 0xFF)),
                    );
                }
                let show_ship = matches!(
                    phase,
                    tableside_core::scenes::HyperspacePhase::Cruise
                        | tableside_core::scenes::HyperspacePhase::ExitStreaks
                );
                if let Some(tex) = &texture {
                    if scene.answered || show_ship {
                        let bounds = if scene.answered {
                            rect
                        } else {
                            rect.shrink(rect.height() * 0.12)
                        };
                        paint(ui, tex, bounds);
                    }
                }
                painter.text(
                    Pos2::new(center.x, rect.bottom() - 36.0),
                    egui::Align2::CENTER_CENTER,
                    &scene.title,
                    egui::FontId::proportional(26.0),
                    GOLD,
                );
                ctx.request_repaint();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod camera_tests {
    use super::*;

    #[test]
    fn opens_map_at_the_dm_camera_center() {
        let bounds = Rect::from_min_size(Pos2::new(20.0, 40.0), Vec2::new(800.0, 600.0));
        let center = Vec2::new(0.3, 0.7);
        let map = centered_map(bounds, Vec2::new(1600.0, 1200.0), 2.0, center);
        assert_eq!(map.size(), Vec2::new(1600.0, 1200.0));
        let point = map.min + center * map.size();
        assert!(point.distance(bounds.center()) < 0.001);
    }

    #[test]
    fn wheel_zoom_keeps_the_point_under_the_pointer() {
        let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let image = Vec2::new(1600.0, 900.0);
        let center = Vec2::new(0.3, 0.7);
        let pointer = Pos2::new(250.0, 180.0);
        let before = centered_map(bounds, image, 2.0, center);
        let next = zoom_center(bounds, image, 2.0, center, 8.0, pointer);
        let after = centered_map(bounds, image, 8.0, next);
        let a = (pointer - before.min) / before.size();
        let b = (pointer - after.min) / after.size();
        assert!((a - b).length() < 0.001);
    }

    #[test]
    fn kick_reset_and_closed_share_return_to_sign_in() {
        let kicked = TableRequestError {
            message: "Sign in with your username and password.".into(),
            status: Some(401),
            reset_required: false,
        };
        let closed = TableRequestError {
            message: "The DM has not opened the table.".into(),
            status: Some(403),
            reset_required: false,
        };
        let offline = TableRequestError {
            message: "connection refused".into(),
            status: None,
            reset_required: false,
        };
        assert!(kicked.session_ended());
        assert!(closed.session_ended());
        assert!(!offline.session_ended());
    }

    #[test]
    fn password_reset_opens_the_new_password_form() {
        let reset = TableRequestError {
            message: "The DM reset this password. Choose a new password.".into(),
            status: Some(409),
            reset_required: true,
        };
        assert!(reset.reset_required);
        assert!(!reset.session_ended());
    }

    #[test]
    fn pan_keeps_the_map_inside_the_pane() {
        let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let image = Vec2::new(1600.0, 1200.0);
        let fitted = centered_map(bounds, image, 1.0, Vec2::new(-2.0, 3.0));
        assert!((fitted.min.x - bounds.min.x).abs() < 0.01);
        assert!((fitted.min.y - bounds.min.y).abs() < 0.01);
        assert!((fitted.max.x - bounds.max.x).abs() < 0.01);
        assert!((fitted.max.y - bounds.max.y).abs() < 0.01);

        let zoomed = centered_map(bounds, image, 2.0, Vec2::new(-1.0, 4.0));
        assert!(zoomed.min.x <= bounds.min.x + 0.01);
        assert!(zoomed.min.y <= bounds.min.y + 0.01);
        assert!(zoomed.max.x >= bounds.max.x - 0.01);
        assert!(zoomed.max.y >= bounds.max.y - 0.01);
        assert!(zoomed.min.x >= bounds.min.x - zoomed.width());
    }
}
