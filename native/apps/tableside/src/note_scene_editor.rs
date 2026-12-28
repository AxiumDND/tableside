use super::*;
use tableside_core::scene_edit::MediaKind;
use tableside_core::scene_edit::SceneEdit;

#[derive(Clone)]
enum Request {
    Import {
        start: usize,
        field: &'static str,
        kind: MediaKind,
    },
}

fn request_id() -> egui::Id {
    egui::Id::unique("scene-editor-request")
}

fn queue(ui: &egui::Ui, request: Request) {
    ui.data_mut(|d| d.insert_temp(request_id(), Some(request)));
}

pub(super) fn is_scene(s: &Segment) -> bool {
    matches!(s.kind, Kind::Callout | Kind::Quoted)
        && tableside_core::scene_edit::scene_kind(&s.name).is_some()
}

struct Form<'a> {
    scene: SceneEdit,
    campaign: Option<&'a Campaign>,
    path: &'a str,
    textures: &'a mut TextureCache,
    start: usize,
}

impl Form<'_> {
    fn thumbnail(&mut self, ui: &mut egui::Ui, reference: &str, size: Vec2) {
        let Some(campaign) = self.campaign else {
            return;
        };
        if let Some(rel) = tableside_core::wiki::resolve_image(campaign, self.path, reference)
            .or_else(|| resolve_map_image(campaign, self.path, reference))
        {
            image_at(ui, self.textures, &campaign.folder.join(rel), size);
        }
    }

    fn media(
        &mut self,
        ui: &mut egui::Ui,
        field: &'static str,
        label: &str,
        hint: &str,
        kind: MediaKind,
        empty: &str,
    ) {
        ui.push_id(field, |ui| {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(label).strong());
            if !hint.is_empty() {
                ui.label(egui::RichText::new(hint).small().color(theme::muted()));
            }
            let current = self.scene.get(field);
            ui.horizontal_wrapped(|ui| {
                if kind == MediaKind::Image {
                    if let Some(current) = &current {
                        self.thumbnail(ui, current, Vec2::new(96.0, 56.0));
                    } else if self.scene.kind == "hyperspace" {
                        let (name, bytes): (&str, &[u8]) = if field == "planet" {
                            (
                                "scene-default-planet",
                                include_bytes!(
                                    "../../../../src/renderer/src/assets/hyperspace-planet.webp"
                                ),
                            )
                        } else {
                            (
                                "scene-default-ship",
                                include_bytes!(
                                    "../../../../src/renderer/src/assets/hyperspace-ship.webp"
                                ),
                            )
                        };
                        embedded(ui, name, bytes, Vec2::new(96.0, 56.0));
                    } else if field == "logo" {
                        embedded(
                            ui,
                            "scene-default-emblem",
                            include_bytes!("../../../../src/renderer/src/assets/crawl-emblem.webp"),
                            Vec2::new(96.0, 56.0),
                        );
                    }
                }
                let choices = self.choices(kind);
                let selected = current.clone().unwrap_or_else(|| empty.to_string());
                if let Some(choice) = choose(ui, "Choose…", &selected, &choices, Some(empty)) {
                    self.scene
                        .set_media(field, (!choice.is_empty()).then_some(choice.as_str()));
                }
                let import_label = match kind {
                    MediaKind::Image => "Load image…",
                    MediaKind::Music => "Load audio…",
                    MediaKind::Sound if self.scene.kind == "phone" => {
                        if current.is_some() {
                            "Change ring…"
                        } else {
                            "Load ring…"
                        }
                    }
                    MediaKind::Sound => "Load audio…",
                    MediaKind::Video => "Load video…",
                };
                if ui
                    .add_enabled(self.campaign.is_some(), egui::Button::new(import_label))
                    .clicked()
                {
                    queue(
                        ui,
                        Request::Import {
                            start: self.start,
                            field,
                            kind,
                        },
                    );
                }
                if current.is_some() && ui.small_button("Clear").clicked() {
                    self.scene.set_media(field, None);
                }
            });
        });
    }

    fn choices(&self, kind: MediaKind) -> Vec<String> {
        self.campaign
            .map(|c| {
                let mut files: Vec<String> = c
                    .files
                    .iter()
                    .filter(|f| kind.accepts(f))
                    .cloned()
                    .collect();
                files.sort_by_key(|f| f.to_lowercase());
                files
            })
            .unwrap_or_default()
    }

    fn flag(&mut self, ui: &mut egui::Ui, field: &str, label: &str, enabled: bool) {
        let mut value = self.scene.flag(field);
        if ui
            .add_enabled(enabled, egui::Checkbox::new(&mut value, label))
            .changed()
        {
            self.scene.set_flag(field, value);
        }
    }

    fn caller(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Caller").strong());
        ui.label(
            egui::RichText::new("Pick an NPC. Name and portrait come from that sheet.")
                .small()
                .color(theme::muted()),
        );
        let current = self.scene.get("npc");
        let notes = self
            .campaign
            .map(tableside_core::wiki::notes)
            .unwrap_or_default();
        let resolved = current
            .as_deref()
            .and_then(|r| tableside_core::wiki::resolve_note_in(&notes, r, self.path));
        ui.horizontal(|ui| {
            let name = resolved
                .as_deref()
                .map(tableside_core::wiki::display_name)
                .or_else(|| current.clone())
                .unwrap_or_default();
            let mut shown = false;
            if let (Some(campaign), Some(note)) = (self.campaign, resolved.as_deref()) {
                if let Some(portrait) = caller_portrait(campaign, note, theme::hide_bundled()) {
                    shown = image_at(ui, self.textures, &portrait, Vec2::new(48.0, 48.0));
                }
            }
            if !shown {
                let initials: String = name
                    .split_whitespace()
                    .take(2)
                    .filter_map(|w| w.chars().next())
                    .flat_map(char::to_uppercase)
                    .collect();
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                ui.painter()
                    .circle_filled(rect.center(), 24.0, ui.visuals().extreme_bg_color);
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    if initials.is_empty() {
                        "?".to_string()
                    } else {
                        initials
                    },
                    egui::FontId::proportional(16.0),
                    theme::muted(),
                );
            }
            ui.label(if name.is_empty() {
                "No NPC selected".to_string()
            } else {
                name
            });
        });

        let open_id = ui.make_persistent_id("caller-picker");
        let mut open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
        ui.horizontal_wrapped(|ui| {
            let label = if open {
                "Close lookup"
            } else if current.is_some() {
                "Change NPC…"
            } else {
                "Choose NPC…"
            };
            if ui.button(label).clicked() {
                open = !open;
            }
            if current.is_some() && ui.button("Clear").clicked() {
                self.scene.set_media("npc", None);
            }
        });
        if open {
            let search_id = ui.make_persistent_id("caller-search");
            let mut search = ui
                .data(|d| d.get_temp::<String>(search_id))
                .unwrap_or_default();
            ui.add(
                egui::TextEdit::singleline(&mut search)
                    .hint_text("Search NPCs…")
                    .desired_width(f32::INFINITY),
            );
            ui.data_mut(|d| d.insert_temp(search_id, search.clone()));
            let query = search.trim().to_lowercase();
            let mut npcs: Vec<_> = notes
                .iter()
                .filter(|n| {
                    tableside_core::wiki::path_has_folder(
                        tableside_core::wiki::parent(&n.path),
                        "npcs",
                    ) && !matches!(
                        n.stem.to_lowercase().as_str(),
                        "npcs" | "index" | "readme" | "roster"
                    ) && tableside_core::wiki::display_name(&n.path)
                        .to_lowercase()
                        .contains(&query)
                })
                .collect();
            npcs.sort_by_key(|n| tableside_core::wiki::display_name(&n.path).to_lowercase());
            egui::ScrollArea::vertical()
                .id_salt("caller-list")
                .max_height(192.0)
                .show(ui, |ui| {
                    if npcs.is_empty() {
                        ui.label(if query.is_empty() {
                            "No NPC sheets in this campaign."
                        } else {
                            "No matching NPCs."
                        });
                    }
                    for npc in npcs {
                        let selected = resolved.as_deref() == Some(npc.path.as_str());
                        let name = tableside_core::wiki::display_name(&npc.path);
                        if ui
                            .push_id(&npc.path, |ui| ui.selectable_label(selected, name))
                            .inner
                            .on_hover_text(&npc.path)
                            .clicked()
                        {
                            let duplicate = notes
                                .iter()
                                .filter(|n| {
                                    tableside_core::wiki::fold_name(&n.stem)
                                        == tableside_core::wiki::fold_name(&npc.stem)
                                })
                                .count()
                                > 1;
                            let reference = if duplicate {
                                npc.path
                                    .rsplit_once('.')
                                    .map(|(p, _)| p)
                                    .unwrap_or(&npc.path)
                                    .to_string()
                            } else {
                                npc.stem.clone()
                            };
                            self.scene.set_media("npc", Some(&reference));
                            open = false;
                        }
                    }
                });
        }
        ui.data_mut(|d| d.insert_temp(open_id, open));
    }
}

/// Caller portrait, following the same file-name matching used for automatic artwork.
fn caller_portrait(campaign: &Campaign, note: &str, hide: bool) -> Option<PathBuf> {
    use tableside_core::{files, wiki};
    let markdown = read_note(&campaign.folder, note).unwrap_or_default();
    if hide && files::has_bundled_portrait(&markdown) {
        return None;
    }
    let images: Vec<String> = campaign
        .files
        .iter()
        .filter(|f| MediaKind::Image.accepts(f))
        .cloned()
        .collect();
    if let Some(found) = tableside_core::quick_links::portrait_for_note(note, &images) {
        return Some(campaign.folder.join(found));
    }
    if hide {
        return None;
    }
    let folder = if wiki::path_has_folder(note, "bestiary") {
        "srd-portraits"
    } else if wiki::path_has_folder(note, "gear") {
        "srd-items"
    } else {
        return None;
    };
    files::find_resource_art(folder, wiki::stem(note))
}

fn image_at(ui: &mut egui::Ui, textures: &mut TextureCache, path: &Path, bounds: Vec2) -> bool {
    if let Some(tex) = textures.get(ui.ctx(), path) {
        let size = tex.resolution_vec2();
        let scale = (bounds.x / size.x.max(1.0)).min(bounds.y / size.y.max(1.0));
        ui.image((tex.id(), size * scale));
        true
    } else {
        false
    }
}

fn embedded(ui: &mut egui::Ui, name: &str, bytes: &[u8], bounds: Vec2) {
    let id = egui::Id::unique(name);
    let texture = ui
        .data(|d| d.get_temp::<egui::TextureHandle>(id))
        .or_else(|| {
            let image = image::load_from_memory(bytes).ok()?.to_rgba8();
            let size = [image.width() as usize, image.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
            let tex = ui.ctx().load_texture(name, color, Default::default());
            ui.data_mut(|d| d.insert_temp(id, tex.clone()));
            Some(tex)
        });
    if let Some(tex) = texture {
        let size = tex.resolution_vec2();
        let scale = (bounds.x / size.x.max(1.0)).min(bounds.y / size.y.max(1.0));
        ui.image((tex.id(), size * scale));
    }
}

/// Show the current value and a searchable list of campaign files.
fn choose(
    ui: &mut egui::Ui,
    button: &str,
    selected: &str,
    choices: &[String],
    empty: Option<&str>,
) -> Option<String> {
    let mut result = None;
    if !selected.is_empty() {
        ui.add(egui::Label::new(selected).truncate())
            .on_hover_text(selected);
    }
    let config = egui::containers::menu::MenuConfig::new()
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    egui::containers::menu::MenuButton::from_button(egui::Button::new(button))
        .config(config)
        .ui(ui, |ui| {
            ui.set_min_width(260.0);
            let id = ui.make_persistent_id("media-search");
            let mut search = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
            ui.add(
                egui::TextEdit::singleline(&mut search)
                    .hint_text("Search files…")
                    .desired_width(260.0),
            );
            ui.data_mut(|d| d.insert_temp(id, search.clone()));
            let query = search.trim().to_lowercase();
            if let Some(empty) = empty {
                if ui.selectable_label(selected == empty, empty).clicked() {
                    result = Some(String::new());
                    ui.close();
                }
            }
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    let mut any = false;
                    for choice in choices.iter().filter(|c| c.to_lowercase().contains(&query)) {
                        any = true;
                        if ui.selectable_label(selected == choice, choice).clicked() {
                            result = Some(choice.clone());
                            ui.close();
                        }
                    }
                    if !any {
                        ui.label("No matching files.");
                    }
                });
        });
    result
}

#[derive(Clone)]
struct Draft {
    text: String,
    saved: String,
}

/// Keep trailing spaces and new lines while the user is typing.
fn multiline(ui: &mut egui::Ui, salt: &str, value: &str, rows: usize) -> Option<String> {
    let id = ui.make_persistent_id(salt);
    let mut text = value.to_string();
    if ui.memory(|m| m.has_focus(id)) {
        if let Some(draft) = ui.data(|d| d.get_temp::<Draft>(id)) {
            if draft.saved == value {
                text = draft.text;
            }
        }
    }
    let response = ui.add(
        egui::TextEdit::multiline(&mut text)
            .id(id)
            .desired_width(f32::INFINITY)
            .desired_rows(rows),
    );
    response.changed().then_some(text)
}

fn save_draft(ui: &egui::Ui, salt: &str, text: &str, saved: String) {
    let id = ui.make_persistent_id(salt);
    ui.data_mut(|d| {
        d.insert_temp(
            id,
            Draft {
                text: text.to_string(),
                saved,
            },
        )
    });
}

pub(super) fn draw(
    ui: &mut egui::Ui,
    text: &str,
    s: &Segment,
    campaign: Option<&Campaign>,
    path: &str,
    textures: &mut TextureCache,
) -> Option<String> {
    let scene = SceneEdit::new(text, s.start, s.body_end)?;
    let mut form = Form {
        scene,
        campaign,
        path,
        textures,
        start: s.start,
    };
    match form.scene.kind {
        "crawl" => {
            let preface = form.scene.preface();
            let mut on = preface.is_some();
            if ui.checkbox(&mut on, "Far-off line").changed() {
                if on {
                    let previous = ui
                        .data(|d| d.get_temp::<String>(ui.make_persistent_id("previous-preface")))
                        .unwrap_or_else(|| tableside_core::crawl::DEFAULT_PREFACE.to_string());
                    form.scene.set_preface(Some(&previous));
                } else {
                    if let Some(p) = &preface {
                        let id = ui.make_persistent_id("previous-preface");
                        ui.data_mut(|d| d.insert_temp(id, p.clone()));
                    }
                    form.scene.set_preface(None);
                }
            }
            if let Some(preface) = form.scene.preface() {
                if let Some(next) = multiline(ui, "scene-preface", &preface, 2) {
                    form.scene.set_preface(Some(&next));
                    let saved = form.scene.preface().unwrap_or_default();
                    save_draft(ui, "scene-preface", &next, saved);
                }
            }
            form.media(ui, "logo", "Emblem", "", MediaKind::Image, "Generic emblem");
            form.media(
                ui,
                "end",
                "End image",
                "Fades in when the crawl finishes (planet, ship, etc.).",
                MediaKind::Image,
                "None (fade to black)",
            );
            form.media(
                ui,
                "music",
                "Crawl music",
                "Mood fades out on Play. The crawl track runs for 1:32, then mood resumes.",
                MediaKind::Music,
                "Silent (no crawl track)",
            );
            narrative(ui, &mut form, "Crawl");
        }
        "legend" => {
            ui.label(
                egui::RichText::new(
                    "The title is a DM label only. Players see the scrolling text.",
                )
                .small()
                .color(theme::muted()),
            );
            let looks = [
                ("mist", "Mist", "Cold fog — gothic / Curse of Strahd"),
                ("embers", "Embers", "Warm campfire sparks"),
                ("crimson", "Crimson", "Blood mist — vampire chronicles"),
                ("neon", "Neon", "Holo fog — cyber / sci-fi"),
            ];
            let current = form.scene.look();
            let selected = looks
                .iter()
                .find(|l| l.0 == current)
                .copied()
                .unwrap_or(looks[0]);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Look").strong());
                egui::ComboBox::from_id_salt("legend-look")
                    .selected_text(selected.1)
                    .show_ui(ui, |ui| {
                        for (id, label, _) in looks {
                            if ui.selectable_label(current == id, label).clicked() {
                                form.scene.set_look(id);
                            }
                        }
                    });
            });
            ui.label(
                egui::RichText::new(selected.2)
                    .small()
                    .color(theme::muted()),
            );
            form.media(
                ui,
                "end",
                "End image",
                "Fades in when the scroll finishes (landscape, keep, etc.).",
                MediaKind::Image,
                "None (fade to black)",
            );
            form.media(
                ui,
                "music",
                "Legend music",
                "Mood fades out on Play. The legend track runs while the scroll rises, then mood resumes.",
                MediaKind::Music,
                "Silent (no legend track)",
            );
            narrative(ui, &mut form, "Legend");
        }
        "gallery" => {
            let interval = form.scene.interval();
            let interval_label = |v: Option<u32>| match v {
                Some(s) => format!("Every {s} seconds"),
                None => "Manual (DM advances)".to_string(),
            };
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Advance").strong());
                egui::ComboBox::from_id_salt("gallery-interval")
                    .selected_text(interval_label(interval))
                    .show_ui(ui, |ui| {
                        for option in [None, Some(5), Some(8), Some(12)] {
                            if ui
                                .selectable_label(interval == option, interval_label(option))
                                .clicked()
                            {
                                form.scene.set_interval(option);
                            }
                        }
                        if let Some(custom) = interval.filter(|v| ![5, 8, 12].contains(v)) {
                            let _ = ui.selectable_label(true, interval_label(Some(custom)));
                        }
                    });
            });
            ui.horizontal_wrapped(|ui| {
                form.flag(ui, "loop", "Loop slides", true);
                let has_title = !form.scene.title().is_empty();
                form.flag(ui, "showTitle", "Show title on player", has_title);
            });
            ui.add_space(4.0);
            let slides = form.scene.slides();
            ui.label(egui::RichText::new(format!("Slides ({})", slides.len())).strong());
            let mut movement = None;
            let mut removal = None;
            for (i, slide) in slides.iter().enumerate() {
                ui.push_id(("slide", i), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("{}.", i + 1));
                        form.thumbnail(ui, slide, Vec2::new(56.0, 40.0));
                        if ui
                            .add_enabled(i > 0, egui::Button::new("Up").small())
                            .on_hover_text("Move slide up")
                            .clicked()
                        {
                            movement = Some((i, -1));
                        }
                        if ui
                            .add_enabled(i + 1 < slides.len(), egui::Button::new("Down").small())
                            .on_hover_text("Move slide down")
                            .clicked()
                        {
                            movement = Some((i, 1));
                        }
                        if ui.small_button("Remove").clicked() {
                            removal = Some(i);
                        }
                        ui.add(egui::Label::new(slide).truncate())
                            .on_hover_text(slide);
                    });
                });
            }
            if let Some((i, direction)) = movement {
                form.scene.move_slide(i, direction);
            }
            if let Some(i) = removal {
                form.scene.remove_slide(i);
            }
            ui.horizontal_wrapped(|ui| {
                let choices: Vec<String> = form
                    .choices(MediaKind::Image)
                    .into_iter()
                    .filter(|f| !slides.contains(f))
                    .collect();
                if let Some(choice) = choose(ui, "Add image…", "", &choices, None) {
                    form.scene.add_slide(&choice);
                }
                if ui
                    .add_enabled(campaign.is_some(), egui::Button::new("Load image…"))
                    .clicked()
                {
                    queue(
                        ui,
                        Request::Import {
                            start: s.start,
                            field: "slide",
                            kind: MediaKind::Image,
                        },
                    );
                }
            });
            if slides.is_empty() {
                ui.label(
                    egui::RichText::new("Add at least one image.")
                        .small()
                        .color(theme::muted()),
                );
            }
        }
        "video" => {
            form.media(
                ui,
                "video",
                "Clip",
                "Local campaign file (.mp4, .webm, .mov, .m4v).",
                MediaKind::Video,
                "Choose video…",
            );
            form.flag(ui, "mute", "Mute clip audio (keep mood music)", true);
        }
        "phone" => {
            form.caller(ui);
            form.media(
                ui,
                "ring",
                "Ringtone",
                "Optional. Empty uses the built-in ring.",
                MediaKind::Sound,
                "Built-in ring",
            );
        }
        "hyperspace" => {
            form.media(
                ui,
                "ship",
                "Ship in hyperspace",
                "Fullscreen still after you enter hyperspace. Generic ship until you pick one.",
                MediaKind::Image,
                "Default",
            );
            form.media(
                ui,
                "planet",
                "Arrival planet",
                "Fades in after Exit hyperspace. Generic world until you pick one.",
                MediaKind::Image,
                "Default",
            );
            for (field, label, hint) in [
                ("enter", "Enter sound", "Plays once when the tunnel starts."),
                ("loop", "In hyperspace", "Loops while the ship still is up."),
                ("exit", "Exit sound", "Plays once when you exit."),
            ] {
                form.media(ui, field, label, hint, MediaKind::Sound, "None");
            }
        }
        _ => {}
    }
    let next = form.scene.render();
    (next != text).then_some(next)
}

fn narrative(ui: &mut egui::Ui, form: &mut Form<'_>, label: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(label).strong());
    let value = form.scene.narrative();
    if let Some(next) = multiline(ui, "scene-narrative", &value, 6) {
        form.scene.set_narrative(&next);
        let saved = form.scene.narrative();
        save_draft(ui, "scene-narrative", &next, saved);
    }
}

fn pick(kind: MediaKind) -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new();
    match kind {
        MediaKind::Image => dialog.add_filter(
            "Images",
            &["png", "jpg", "jpeg", "webp", "gif", "svg", "bmp"],
        ),
        MediaKind::Music | MediaKind::Sound => dialog.add_filter(
            "Audio",
            &["mp3", "ogg", "wav", "m4a", "flac", "webm", "aac"],
        ),
        MediaKind::Video => dialog.add_filter("Videos", &["mp4", "webm", "mov", "m4v"]),
    }
    .pick_file()
}

fn apply_import(
    campaign: &Campaign,
    path: &str,
    text: &str,
    s: &Segment,
    field: &str,
    kind: MediaKind,
    source: &Path,
) -> std::io::Result<String> {
    let mut scene = SceneEdit::new(text, s.start, s.body_end)
        .ok_or_else(|| std::io::Error::other("This block is not a scene"))?;
    if kind == MediaKind::Image {
        let bytes = fs::read(source)?;
        let svg = source
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
        if svg {
            let content = String::from_utf8_lossy(&bytes);
            if !content.contains("<svg") {
                return Err(std::io::Error::other(
                    "The selected file is not an SVG image",
                ));
            }
        } else {
            image::load_from_memory(&bytes).map_err(std::io::Error::other)?;
        }
    }
    let imported = tableside_core::scene_edit::import_media(&campaign.folder, path, source, kind)?;
    if field == "slide" {
        scene.add_slide(&imported);
    } else {
        scene.set_media(field, Some(&imported));
    }
    Ok(scene.render())
}

impl DmApp {
    /// Complete file imports and artwork choices after the block editor has drawn.
    pub(super) fn finish_scene_editor(&mut self, ui: &egui::Ui, all: &[Segment]) {
        let Some(request) =
            ui.data_mut(|d| d.remove_temp::<Option<Request>>(request_id()).flatten())
        else {
            return;
        };
        let (Some(campaign), Some(path)) = (self.campaign.as_ref(), self.open_path.as_deref())
        else {
            return;
        };
        let start = match &request {
            Request::Import { start, .. } => *start,
        };
        let Some(s) = all.iter().find(|s| s.start == start) else {
            return;
        };
        let result = match request {
            Request::Import { field, kind, .. } => {
                let Some(source) = pick(kind) else {
                    return;
                };
                apply_import(campaign, path, &self.note_text, s, field, kind, &source)
                    .map_err(|e| format!("Could not load the media: {e}"))
            }
        };
        match result {
            Ok(next) => {
                if next != self.note_text {
                    self.editor.record(&self.note_text, false);
                    self.note_text = next;
                    self.note_dirty = true;
                }
                self.reload_campaign();
            }
            Err(error) => self.status = error,
        }
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_scene_media_is_copied_and_linked() {
        let dir = std::env::temp_dir().join(format!(
            "tableside-scene-import-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("Sessions")).unwrap();
        let campaign = tableside_core::campaign::load_campaign(&dir).unwrap();
        let source = dir.join("clip.mp4");
        fs::write(&source, b"video").unwrap();
        let text = "> [!video] Clip\r\n> custom: keep\r\n\r\nAfter";
        let all = segments(text);
        let next = apply_import(
            &campaign,
            "Sessions/One.md",
            text,
            &all[0],
            "video",
            MediaKind::Video,
            &source,
        )
        .unwrap();
        assert_eq!(
            next,
            "> [!video] Clip\r\n> custom: keep\r\n> ![[Handouts/clip.mp4]]\r\n\r\nAfter"
        );
        assert!(dir.join("Handouts/clip.mp4").is_file());

        let bad = dir.join("bad.png");
        fs::write(&bad, b"not an image").unwrap();
        assert!(apply_import(
            &campaign,
            "Sessions/One.md",
            text,
            &all[0],
            "video",
            MediaKind::Image,
            &bad
        )
        .is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn all_scene_forms_render_without_changing_notes() {
        let ctx = egui::Context::default();
        let mut textures = TextureCache::new();
        let text = concat!(
            "[!crawl] One\nStory\n[!/crawl]\n",
            "[!legend] Two\nStory\n[!/legend]\n",
            "[!gallery] Three\n![[a.png]]\n[!/gallery]\n",
            "[!video]\n[!/video]\n",
            "> [!phone]\n> [[Mara]]\n\n",
            "[!hyperspace]\n[!/hyperspace]\n"
        );
        let all = segments(text);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            for s in all.iter().filter(|s| is_scene(s)) {
                ui.push_id(s.start, |ui| {
                    assert_eq!(draw(ui, text, s, None, "", &mut textures), None);
                });
            }
        });
        output.textures_delta.clear();
    }
}
