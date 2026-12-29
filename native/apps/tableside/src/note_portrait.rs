//! Portrait art picker used from read-mode sheet frames.

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::app) enum PortraitAction {
    Existing(String),
    Import,
    Stock(String),
}

fn queue_id() -> egui::Id {
    egui::Id::unique("note-portrait-actions")
}

fn open_id(path: &str) -> egui::Id {
    egui::Id::unique(("note-portrait-picker", path))
}

pub(super) fn queue(ctx: &egui::Context, action: PortraitAction) {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<PortraitAction>>(queue_id())
            .push(action)
    });
    ctx.request_repaint();
}

pub(in crate::app) fn take_actions(ctx: &egui::Context) -> Vec<PortraitAction> {
    ctx.data_mut(|d| d.remove_temp::<Vec<PortraitAction>>(queue_id()))
        .unwrap_or_default()
}

pub(super) fn toggle(ctx: &egui::Context, path: &str) {
    let id = open_id(path);
    let open = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    ctx.data_mut(|d| d.insert_temp(id, !open));
    ctx.request_repaint();
}

pub(super) fn is_open(ctx: &egui::Context, path: &str) -> bool {
    ctx.data(|d| d.get_temp::<bool>(open_id(path)))
        .unwrap_or(false)
}

pub(super) fn close(ctx: &egui::Context, path: &str) {
    ctx.data_mut(|d| d.insert_temp(open_id(path), false));
}

pub(super) fn draw_picker(
    ui: &mut egui::Ui,
    campaign: &Campaign,
    path: &str,
    markdown: &str,
    textures: &mut TextureCache,
) {
    if !is_open(ui.ctx(), path) {
        return;
    }
    let mut open = true;
    egui::Window::new("Portrait art")
        .id(open_id(path).with("window"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(360.0)
        .show(ui.ctx(), |ui| {
            if let Some(group) = tableside_core::files::sheet_stock_group(path, markdown) {
                ui.label(match group {
                    "shop" => "Shop type",
                    "faction" => "Emblem",
                    _ => "Place type",
                });
                egui::ScrollArea::vertical()
                    .id_salt("portrait-stock")
                    .max_height(180.0)
                    .show(ui, |ui| {
                        let items = tableside_core::files::stock_art(group);
                        for row in items.chunks(3) {
                            ui.horizontal(|ui| {
                                for item in row {
                                    ui.vertical(|ui| {
                                        ui.set_width(108.0);
                                        let texture = tableside_core::files::find_resource_art(
                                            "stock-art",
                                            &item.id,
                                        )
                                        .and_then(|p| textures.get(ui.ctx(), &p));
                                        let clicked = if let Some(tex) = texture {
                                            ui.add(
                                                egui::Image::new((
                                                    tex.id(),
                                                    Vec2::new(104.0, 58.0),
                                                ))
                                                .sense(Sense::click()),
                                            )
                                            .on_hover_text(&item.title)
                                            .clicked()
                                        } else {
                                            ui.button(&item.title).clicked()
                                        };
                                        if clicked {
                                            queue(ui.ctx(), PortraitAction::Stock(item.id.clone()));
                                        }
                                    });
                                }
                            });
                        }
                    });
                ui.separator();
            }
            if ui.button("Load art…").clicked() {
                queue(ui.ctx(), PortraitAction::Import);
            }
            ui.label(
                egui::RichText::new("Campaign art")
                    .small()
                    .color(theme::muted()),
            );
            let search_id = ui.make_persistent_id("portrait-picker-search");
            let mut search = ui
                .data(|d| d.get_temp::<String>(search_id))
                .unwrap_or_default();
            ui.add(
                egui::TextEdit::singleline(&mut search)
                    .hint_text("Search images")
                    .desired_width(f32::INFINITY),
            );
            ui.data_mut(|d| d.insert_temp(search_id, search.clone()));
            let query = search.to_lowercase();
            egui::ScrollArea::vertical()
                .id_salt("portrait-campaign-art")
                .max_height(240.0)
                .show(ui, |ui| {
                    let mut any = false;
                    for image in campaign.files.iter().filter(|file| {
                        let ext = Path::new(file)
                            .extension()
                            .map(|e| format!(".{}", e.to_string_lossy()))
                            .unwrap_or_default();
                        is_image_ext(&ext) && file.to_lowercase().contains(&query)
                    }) {
                        any = true;
                        let name = image.rsplit('/').next().unwrap_or(image);
                        if ui.button(name).on_hover_text(image).clicked() {
                            queue(ui.ctx(), PortraitAction::Existing(image.clone()));
                        }
                    }
                    if !any {
                        ui.label("No images in this campaign.");
                    }
                });
        });
    if !open {
        close(ui.ctx(), path);
    }
}

impl DmApp {
    pub(super) fn apply_note_portrait_actions(&mut self, ctx: &egui::Context) {
        let Some(path) = self.open_path.clone() else {
            let _ = take_actions(ctx);
            return;
        };
        for action in take_actions(ctx) {
            if self.editing || self.note_dirty {
                self.status = "Save or cancel edits before changing the portrait.".into();
                continue;
            }
            if self.detect_note_conflict() {
                continue;
            }
            let Some(campaign) = self.campaign.as_ref() else {
                continue;
            };
            let folder = campaign.folder.clone();
            let system = campaign.system;
            let next = match action {
                PortraitAction::Existing(image) => {
                    Ok(tableside_core::files::set_portrait(&self.note_text, &image))
                }
                PortraitAction::Import => {
                    let Some(source) = rfd::FileDialog::new()
                        .add_filter(
                            "Images",
                            &["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg"],
                        )
                        .pick_file()
                    else {
                        continue;
                    };
                    match super::note_editor::import_portrait(&folder, &path, &source) {
                        Ok(image) => {
                            Ok(tableside_core::files::set_portrait(&self.note_text, &image))
                        }
                        Err(error) => Err(format!("Could not load the portrait: {error}")),
                    }
                }
                PortraitAction::Stock(id) => tableside_core::files::apply_stock_art(
                    &folder,
                    system,
                    &path,
                    &self.note_text,
                    &id,
                )
                .map_err(|error| format!("Could not change artwork: {error}")),
            };
            match next {
                Ok(markdown) => match write_note(&folder, &path, &markdown) {
                    Ok(()) => {
                        self.note_text = markdown;
                        self.record_note_disk();
                        self.reload_campaign();
                        self.status = "Changed artwork.".into();
                        close(ctx, &path);
                    }
                    Err(error) => self.status = format!("Could not save the note: {error}"),
                },
                Err(error) => self.status = error,
            }
        }
    }
}
