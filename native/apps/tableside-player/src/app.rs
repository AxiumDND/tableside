use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Vec2};
use tableside_core::fog::decode_fog;
use tableside_core::paths::player_data_dir;
use tableside_core::update::UpdateOffer;
use tableside_core::version::{APP_VERSION, PLAYER_APP_NAME};
use tableside_core::vtt::VttTableSnapshot;

use crate::audio::PlayerAudio;
use crate::beyond::BeyondPane;
use crate::crawl::draw_crawl;
use crate::net::TableClient;
use crate::update::{self, UpdateCheck};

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
    last_poll: Instant,
    pan: Vec2,
    zoom: f32,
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
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, Color32::from_rgb(0x34, 0x3C, 0x4A));
        cc.egui_ctx.set_visuals(visuals);
        #[cfg(target_os = "linux")]
        {
            let _ = gtk::init();
        }
        let _ = std::fs::create_dir_all(player_data_dir());
        let mut app = Self {
            client: TableClient::new(),
            link: std::env::var("TABLESIDE_TABLE_LINK").unwrap_or_default(),
            username: String::new(),
            password: String::new(),
            confirm: String::new(),
            character: String::new(),
            session_name: None,
            snapshot: None,
            error: None,
            textures: HashMap::new(),
            last_poll: Instant::now() - Duration::from_secs(1),
            pan: Vec2::ZERO,
            zoom: 1.0,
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
        };
        if std::env::var("TABLESIDE_DEMO_LOGIN").ok().as_deref() == Some("1") {
            match app.client.connect(&app.link) {
                Ok(fingerprint) => {
                    app.fingerprint = Some(fingerprint);
                    match app.client.login("mira", "longenough") {
                        Ok(session) => app.session_name = Some(session.character_name),
                        Err(error) => app.error = Some(error),
                    }
                }
                Err(error) => app.error = Some(error),
            }
        }
        app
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
                    self.error = Some("Install the player client from the same release as the DM.".into());
                }
                self.audio.follow(&self.client, &snapshot.mixer);
                self.snapshot = Some(snapshot);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn texture(&mut self, ctx: &egui::Context, url: &str) -> Option<egui::TextureHandle> {
        if let Some(tex) = self.textures.get(url) {
            return Some(tex.clone());
        }
        let bytes = self.client.picture(url).ok()?;
        let image = image::load_from_memory(&bytes).ok()?.to_rgba8();
        let size = [image.width() as usize, image.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
        let tex = ctx.load_texture(url, color, Default::default());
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
        self.poll();
        self.poll_updates(false);
        ctx.request_repaint_after(Duration::from_millis(200));
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::Panel::top("player-header").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading(format!("{PLAYER_APP_NAME}  {APP_VERSION}"));
                if self.session_name.is_some() {
                    ui.text_edit_singleline(&mut self.character);
                    if ui.button("Set name").clicked() {
                        match self.client.rename(&self.character) {
                            Ok(session) => {
                                self.session_name = Some(session.character_name);
                                self.error = None;
                            }
                            Err(error) => self.error = Some(error),
                        }
                    }
                }
                if ui.button(if self.show_beyond { "Hide Beyond" } else { "D&D Beyond" }).clicked() {
                    self.show_beyond = !self.show_beyond;
                }
                if ui.button("Check for updates").clicked() {
                    self.start_update_check(true);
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
                    ui.label("Sign in on Beyond’s own page. Tableside never asks for that password.");
                    if let Some(error) = &self.beyond.error {
                        ui.colored_label(Color32::LIGHT_RED, error);
                    }
                    self.beyond.ensure(frame);
                    let rect = ui.available_rect_before_wrap();
                    ui.add(egui::EmbeddedView::new(egui::Id::new("player-beyond")).above().size(rect.size()));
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
            self.draw_table(ui, &ctx);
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
                self.update_status = Some(update::check_message(&UpdateCheck::Available(offer.clone())));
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
                ui.label(format!("Tableside Player {} is available.", offer.version));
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
        ui.heading("Join the table");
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
            ui.label(format!("House certificate {}", &fingerprint[..fingerprint.len().min(16)]));
        }
        ui.separator();
        ui.label("Username");
        ui.text_edit_singleline(&mut self.username);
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
                        self.error = None;
                    }
                    Err(error) => self.error = Some(error),
                }
            }
            if ui.button("Create seat").clicked() {
                match self.client.register(&self.username, &self.password, &self.confirm, &self.character)
                {
                    Ok(session) => {
                        self.character = session.character_name.clone();
                        self.session_name = Some(session.character_name);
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
        if snapshot.view == "crawl" {
            if let Some(crawl) = &snapshot.crawl {
                draw_crawl(
                    ui,
                    &crawl.title,
                    &crawl.body,
                    crawl.preface.as_deref(),
                    crawl.started_at,
                );
            }
            return;
        }
        if snapshot.view == "gallery" {
            if let Some(url) = snapshot.image_url.clone() {
                if let Some(tex) = self.texture(ctx, &url) {
                    let fitted = fit(ui.available_rect_before_wrap().shrink(12.0), tex.size_vec2());
                    ui.painter().image(
                        tex.id(),
                        fitted,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
            }
            ui.label(&snapshot.title);
            return;
        }
        if snapshot.show_initiative {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Round {}", snapshot.initiative_round.max(1)));
                for entry in &snapshot.initiative {
                    let text = if entry.active {
                        egui::RichText::new(&entry.name).strong().color(Color32::from_rgb(0xE0, 0xC3, 0x6A))
                    } else {
                        egui::RichText::new(&entry.name)
                    };
                    ui.label(text);
                }
            });
        }
        if snapshot.view == "idle" && snapshot.crawl.is_none() {
            ui.centered_and_justified(|ui| {
                ui.label("The DM has not shown a picture yet.");
            });
            return;
        }
        let Some(url) = snapshot.image_url.clone() else { return };
        let Some(tex) = self.texture(ctx, &url) else {
            ui.label("Loading the table picture…");
            return;
        };
        let available = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(available, Sense::click_and_drag());
        if snapshot.view == "map" && !snapshot.art_fixed {
            if response.dragged() && snapshot.assigned_token_id.is_none() {
                self.pan += response.drag_delta();
            }
            if response.hovered() {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll != 0.0 {
                    self.zoom = (self.zoom * (1.0 + scroll * 0.001)).clamp(0.4, 4.0);
                }
            }
        }
        let mut fitted = fit(rect, tex.size_vec2() * self.zoom);
        fitted = fitted.translate(self.pan);
        ui.painter().image(
            tex.id(),
            fitted,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        if snapshot.view == "map" {
            let cells = decode_fog(&snapshot.fog, snapshot.fog_size);
            let size = snapshot.fog_size.max(1) as f32;
            let cw = fitted.width() / size;
            let ch = fitted.height() / size;
            for y in 0..snapshot.fog_size {
                for x in 0..snapshot.fog_size {
                    if cells.get((y * snapshot.fog_size + x) as usize).copied().unwrap_or(0) != 0 {
                        let cell = Rect::from_min_size(
                            Pos2::new(fitted.min.x + x as f32 * cw, fitted.min.y + y as f32 * ch),
                            Vec2::new(cw + 0.4, ch + 0.4),
                        );
                        ui.painter()
                            .rect_filled(cell, 0.0, Color32::from_black_alpha(200));
                    }
                }
            }
            for pin in &snapshot.pins {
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
                let center = Pos2::new(
                    fitted.min.x + token.x * fitted.width(),
                    fitted.min.y + token.y * fitted.height(),
                );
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
                        let token_rect = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
                        ui.painter().image(
                            portrait.id(),
                            token_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else {
                        ui.painter().circle_filled(center, radius, color);
                    }
                } else {
                    ui.painter().circle_filled(center, radius, color);
                }
                ui.painter()
                    .circle_stroke(center, radius, egui::Stroke::new(2.0, Color32::WHITE));
                ui.painter().text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    token.label.chars().next().unwrap_or('?'),
                    egui::FontId::proportional(14.0),
                    Color32::WHITE,
                );
                ui.painter().text(
                    Pos2::new(center.x, center.y + radius + 2.0),
                    egui::Align2::CENTER_TOP,
                    &token.label,
                    egui::FontId::proportional(13.0),
                    Color32::WHITE,
                );
                if assigned && response.drag_stopped() {
                    if let Some(pos) = response.interact_pointer_pos() {
                        if fitted.contains(pos) {
                            let x = (pos.x - fitted.min.x) / fitted.width();
                            let y = (pos.y - fitted.min.y) / fitted.height();
                            match self.client.move_token(&token.id, x, y) {
                                Ok(next) => self.snapshot = Some(next),
                                Err(error) => self.error = Some(error),
                            }
                        }
                    }
                }
            }
        }
        if let Some(track) = &snapshot.mixer.music {
            ui.label(format!("Music: {}", track.name));
        }
        if !snapshot.mixer.sfx.is_empty() {
            ui.label(format!(
                "Sound: {}",
                snapshot
                    .mixer
                    .sfx
                    .iter()
                    .map(|track| track.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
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
