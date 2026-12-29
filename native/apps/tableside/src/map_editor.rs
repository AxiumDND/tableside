use super::*;
use tableside_core::combat_sheet::{
    combatant_for_token, condition_label, conditions_for, toggle_condition,
};
use tableside_core::map::{
    cell_from_span, clamp01, clamp_token_scale, creature_space_from_markdown, map_headings,
    map_overview, map_room, measure_polygon, next_pin_label, snap_token_point, span_width_fraction,
    token_diameter, token_portrait, unique_map_id, CreatureSpace, MapKind, MapPin, MapToken,
    MeasureKind, TokenKind,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum PinAction {
    View,
    Add,
    Edit,
    Delete,
}

#[derive(Clone)]
enum Drag {
    Pan,
    Token {
        id: String,
        start: Pos2,
        moved: bool,
    },
    Pin {
        id: String,
        start: Pos2,
        moved: bool,
    },
    Fog {
        last: (f32, f32),
        value: u8,
    },
    Measure,
}

#[derive(Clone)]
struct Snapshot {
    map: MapNoteData,
    fog: Vec<u8>,
}

pub(super) struct NewMap {
    pub name: String,
    pub image: String,
    pub kind: MapKind,
    pub error: String,
}

pub(super) struct MapEditor {
    zoom: f32,
    center: (f32, f32),
    selected: Vec<String>,
    pending: Option<MapToken>,
    picker: TokenKind,
    query: String,
    custom_token: String,
    label_edit: Option<(String, String)>,
    brush: i32,
    scale_armed: bool,
    scale_feet: i32,
    scale_first: Option<(f32, f32)>,
    measure: Option<MeasureKind>,
    measure_feet: i32,
    measure_origin: Option<(f32, f32)>,
    measure_aim: Option<(f32, f32)>,
    selected_pin: Option<String>,
    pin_action: PinAction,
    pin_draft: Option<MapPin>,
    drag: Option<Drag>,
    pub(super) dirty: bool,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    gesture_before: Option<Snapshot>,
    fog_texture: Option<(Vec<u8>, egui::TextureHandle)>,
    portraits: HashMap<String, Option<PathBuf>>,
    show_grid: bool,
    show_notes: bool,
    confirm_kind: Option<MapKind>,
    pub(super) new_map: Option<NewMap>,
}

impl Default for MapEditor {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            center: (0.5, 0.5),
            selected: Vec::new(),
            pending: None,
            picker: TokenKind::Pc,
            query: String::new(),
            custom_token: String::new(),
            label_edit: None,
            brush: 3,
            scale_armed: false,
            scale_feet: 5,
            scale_first: None,
            measure: None,
            measure_feet: 30,
            measure_origin: None,
            measure_aim: None,
            selected_pin: None,
            pin_action: PinAction::View,
            pin_draft: None,
            drag: None,
            dirty: false,
            undo: Vec::new(),
            redo: Vec::new(),
            gesture_before: None,
            fog_texture: None,
            portraits: HashMap::new(),
            show_grid: true,
            show_notes: true,
            confirm_kind: None,
            new_map: None,
        }
    }
}

impl MapEditor {
    pub(super) fn reset(&mut self) {
        let brush = self.brush;
        let show_grid = self.show_grid;
        let show_notes = self.show_notes;
        *self = Self::default();
        self.brush = brush;
        self.show_grid = show_grid;
        self.show_notes = show_notes;
    }

    pub(super) fn clear_portraits(&mut self) {
        self.portraits.clear();
    }

    pub(super) fn clear_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.gesture_before = None;
    }

    pub(super) fn camera(&self) -> (f32, f32, f32) {
        (self.zoom, self.center.0, self.center.1)
    }

    fn clear_temporary(&mut self) {
        self.scale_armed = false;
        self.scale_first = None;
        self.measure = None;
        self.measure_origin = None;
        self.measure_aim = None;
    }

    pub(super) fn cancel(&mut self) {
        self.clear_temporary();
        self.pending = None;
        self.pin_draft = None;
    }
}

fn token_kind(kind: CombatantKind) -> TokenKind {
    match kind {
        CombatantKind::Pc => TokenKind::Pc,
        CombatantKind::Npc => TokenKind::Npc,
        CombatantKind::Monster => TokenKind::Monster,
    }
}

fn kind_label(kind: MapKind) -> &'static str {
    match kind {
        MapKind::Battle => "Battle",
        MapKind::Region => "Region",
        MapKind::World => "World",
    }
}

fn initials(label: &str) -> String {
    tableside_core::map::token_initials(label)
}

fn screen(map: Rect, p: (f32, f32)) -> Pos2 {
    Pos2::new(
        map.min.x + p.0 * map.width(),
        map.min.y + p.1 * map.height(),
    )
}

fn normalized(map: Rect, p: Pos2) -> (f32, f32) {
    (
        clamp01((p.x - map.min.x) / map.width().max(1.0)),
        clamp01((p.y - map.min.y) / map.height().max(1.0)),
    )
}

fn clamp_axis(center: f32, view: f32, content: f32) -> f32 {
    let visible = view / content.max(1.0);
    if visible >= 1.0 {
        0.5
    } else {
        center.clamp(visible / 2.0, 1.0 - visible / 2.0)
    }
}

fn draw_label(painter: &egui::Painter, top: Pos2, text: &str, color: Color32) -> f32 {
    let galley = painter.layout_no_wrap(text.to_string(), egui::FontId::proportional(11.0), color);
    let size = galley.size();
    let rect = Rect::from_min_size(
        Pos2::new(top.x - size.x / 2.0 - 3.0, top.y),
        size + Vec2::new(6.0, 2.0),
    );
    painter.rect_filled(rect, 2.0, Color32::from_black_alpha(210));
    painter.galley(rect.min + Vec2::new(3.0, 1.0), galley, color);
    rect.height()
}

fn draw_token(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    token: &MapToken,
    texture: Option<&egui::TextureHandle>,
    selected: bool,
    active: bool,
    ghost: bool,
) {
    let ring = match token.kind {
        TokenKind::Pc => theme::gold(),
        TokenKind::Monster => theme::blood(),
        TokenKind::Npc => theme::moss(),
    };
    let alpha = if ghost { 0.6 } else { 1.0 };
    painter.circle_filled(center, radius, theme::bg().gamma_multiply(alpha));
    if let Some(tex) = texture {
        let size = tex.resolution_vec2();
        let side = size.x.min(size.y).max(1.0);
        let half = Vec2::new(side / size.x.max(1.0), side / size.y.max(1.0)) * 0.5;
        let mut mesh = egui::Mesh::with_texture(tex.id());
        let tint = Color32::WHITE.gamma_multiply(alpha);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center,
            uv: Pos2::new(0.5, 0.5),
            color: tint,
        });
        const N: u32 = 40;
        for i in 0..N {
            let a = i as f32 / N as f32 * std::f32::consts::TAU;
            let d = Vec2::new(a.cos(), a.sin());
            mesh.vertices.push(egui::epaint::Vertex {
                pos: center + d * radius,
                uv: Pos2::new(0.5 + d.x * half.x, 0.5 + d.y * half.y),
                color: tint,
            });
            mesh.add_triangle(0, i + 1, (i + 1) % N + 1);
        }
        painter.add(egui::Shape::mesh(mesh));
    } else {
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            initials(&token.label),
            egui::FontId::proportional((radius * 0.8).clamp(9.0, 24.0)),
            theme::ink().gamma_multiply(alpha),
        );
    }
    painter.circle_stroke(
        center,
        radius,
        egui::Stroke::new(2.0, ring.gamma_multiply(alpha)),
    );
    if selected {
        painter.circle_stroke(center, radius + 3.0, egui::Stroke::new(2.5, Color32::WHITE));
    }
    if active {
        painter.circle_stroke(
            center,
            radius + if selected { 6.0 } else { 3.0 },
            egui::Stroke::new(2.5, theme::gold()),
        );
    }
}

fn pin_rect(map: Rect, pin: &MapPin) -> Rect {
    let width = (pin.label.chars().count() as f32 * 7.0 + 12.0).clamp(26.0, 112.0);
    Rect::from_center_size(screen(map, (pin.x, pin.y)), Vec2::new(width, 24.0))
}

impl DmApp {
    fn map_snapshot(&self) -> Option<Snapshot> {
        Some(Snapshot {
            map: self.map_data.clone()?,
            fog: self.fog_cells.clone(),
        })
    }

    fn record_map_undo(&mut self, before: Snapshot) {
        if self.map_data.as_ref() == Some(&before.map) && self.fog_cells == before.fog {
            return;
        }
        self.map_editor.undo.push(before);
        if self.map_editor.undo.len() > 50 {
            self.map_editor.undo.remove(0);
        }
        self.map_editor.redo.clear();
    }

    /// Update placed tokens to the sizes currently written in their character sheets.
    pub(super) fn sync_token_spaces(&mut self) {
        let (Some(campaign), Some(data)) = (self.campaign.as_ref(), self.map_data.as_mut()) else {
            return;
        };
        let mut sizes = std::collections::HashMap::new();
        let mut changed = false;
        for token in &mut data.tokens {
            if token.source.is_empty() {
                continue;
            }
            let space = *sizes.entry(token.source.clone()).or_insert_with(|| {
                read_note(&campaign.folder, &token.source)
                    .ok()
                    .map(|text| creature_space_from_markdown(&text))
            });
            if let Some(space) = space {
                if token.space != space {
                    token.space = space;
                    changed = true;
                }
            }
        }
        if changed {
            self.commit_map();
        }
    }

    pub(super) fn commit_map(&mut self) {
        self.map_editor.dirty = true;
        self.save_map_changes();
        self.publish_shown_map();
    }

    pub(super) fn save_map_changes(&mut self) {
        if !self.map_editor.dirty {
            return;
        }
        if self.detect_note_conflict() {
            self.note_dirty = true;
            return;
        }
        let (Some(campaign), Some(path)) = (&self.campaign, &self.open_path) else {
            return;
        };
        let Some(mut data) = self.map_data.clone() else {
            return;
        };
        if !self.fog_cells.is_empty() {
            data.fog_size = fog_size_of(&self.fog_cells);
            data.fog = if self.fog_cells.iter().any(|c| *c != 0) {
                encode_fog(&self.fog_cells)
            } else {
                String::new()
            };
        }
        let text = replace_map_fence(&self.note_text, &data);
        match write_note(&campaign.folder, path, &text) {
            Ok(()) => {
                self.note_text = text;
                self.map_data = Some(data);
                self.map_editor.dirty = false;
                self.note_dirty = false;
                self.record_note_disk();
            }
            Err(error) => {
                self.note_dirty = true;
                self.status = format!("Could not save the map: {error}");
            }
        }
    }

    fn undo_map(&mut self, redo: bool) {
        let Some(current) = self.map_snapshot() else {
            return;
        };
        let target = if redo {
            self.map_editor.redo.pop()
        } else {
            self.map_editor.undo.pop()
        };
        if let Some(target) = target {
            if redo {
                self.map_editor.undo.push(current);
            } else {
                self.map_editor.redo.push(current);
            }
            self.map_data = Some(target.map);
            self.fog_cells = target.fog;
            let map = self.map_data.as_ref().unwrap();
            self.map_editor
                .selected
                .retain(|id| map.tokens.iter().any(|t| &t.id == id));
            if !self
                .map_editor
                .selected_pin
                .as_ref()
                .map(|id| map.pins.iter().any(|p| &p.id == id))
                .unwrap_or(false)
            {
                self.map_editor.selected_pin = None;
            }
            self.map_editor.pin_draft = None;
            if !map.kind.is_battle()
                && matches!(
                    self.map_tool,
                    MapTool::Token | MapTool::FogCover | MapTool::FogClear
                )
            {
                self.map_tool = MapTool::Pan;
            }
            self.commit_map();
        }
    }

    fn delete_selected_tokens(&mut self) {
        let Some(before) = self.map_snapshot() else {
            return;
        };
        if let Some(map) = self.map_data.as_mut() {
            map.tokens
                .retain(|t| !self.map_editor.selected.contains(&t.id));
        }
        self.map_editor.selected.clear();
        self.record_map_undo(before);
        self.commit_map();
    }

    fn set_map_tool(&mut self, tool: MapTool) {
        self.map_editor.clear_temporary();
        self.map_editor.pending = None;
        self.map_editor.pin_draft = None;
        self.map_tool = tool;
        if tool == MapTool::Pin {
            let map = self.map_data.as_ref();
            self.map_editor.pin_action = match map {
                Some(m) if m.pins.is_empty() => PinAction::Add,
                Some(m) if !m.pins_locked => PinAction::Edit,
                _ => PinAction::View,
            };
        }
    }

    fn apply_map_kind(&mut self, kind: MapKind) {
        let Some(before) = self.map_snapshot() else {
            return;
        };
        if let Some(map) = self.map_data.as_mut() {
            map.kind = kind;
        }
        if !kind.is_battle() {
            self.set_map_tool(MapTool::Pan);
            self.map_editor.selected.clear();
        }
        self.map_editor.confirm_kind = None;
        self.record_map_undo(before);
        self.commit_map();
    }

    fn portrait_texture(
        &mut self,
        ctx: &egui::Context,
        token: &MapToken,
    ) -> Option<egui::TextureHandle> {
        let campaign = self.campaign.as_ref()?;
        let path = self.open_path.as_deref().unwrap_or("");
        let hide = theme::hide_bundled();
        let key = format!("{}\n{}\n{}\n{}", token.image, token.source, token.label, hide);
        let resolved = self
            .map_editor
            .portraits
            .entry(key)
            .or_insert_with(|| {
                token_portrait(campaign, path, token)
                    .map(|rel| campaign.folder.join(rel))
                    .or_else(|| {
                        (!hide && token.kind == TokenKind::Monster)
                            .then(|| bundled_portrait(&token.label))
                            .flatten()
                    })
            })
            .clone()?;
        self.textures.get(ctx, &resolved)
    }

    fn begin_pin(&mut self, point: (f32, f32)) {
        let Some(map) = &self.map_data else { return };
        let label = next_pin_label(&map.pins);
        let headings = map_headings(&self.note_text);
        let heading = if map.kind.is_battle() {
            headings
                .iter()
                .find(|h| !map.pins.iter().any(|p| &p.heading == *h))
                .or_else(|| headings.first())
                .cloned()
                .unwrap_or_else(|| format!("Room {label}"))
        } else {
            String::new()
        };
        self.map_editor.pin_draft = Some(MapPin {
            id: String::new(),
            x: point.0,
            y: point.1,
            label,
            heading,
            note: None,
        });
    }

    pub(super) fn draw_map_editor(&mut self, ui: &mut egui::Ui) {
        let Some(initial) = self.map_data.clone() else {
            return;
        };
        let Some(path) = self.open_path.clone() else {
            return;
        };
        let before = self.map_snapshot().unwrap();
        let initial_camera = self.map_editor.camera();
        let mut changed = false;
        let mut delete_selected = false;
        let mut combat_tokens: Option<Vec<String>> = None;
        let mut undo = None;

        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
            ui.spacing_mut().button_padding = Vec2::new(7.0, 3.0);
            ui.spacing_mut().interact_size.y = 23.0;
            ui.horizontal_wrapped(|ui| {
                let battle = initial.kind.is_battle();
                for (tool, label) in [
                    (MapTool::Pan, "Pan"),
                    (MapTool::Pin, "Pin"),
                    (MapTool::Token, "Token"),
                    (MapTool::FogCover, "Fog"),
                ] {
                    if !battle && matches!(tool, MapTool::Token | MapTool::FogCover) {
                        continue;
                    }
                    let selected = self.map_tool == tool
                        || (tool == MapTool::FogCover && self.map_tool == MapTool::FogClear);
                    if ui.selectable_label(selected, label).clicked() && !selected {
                        self.set_map_tool(tool);
                    }
                }
                if battle {
                    let measuring = self.map_editor.measure.is_some();
                    if ui.selectable_label(measuring, "Measure").clicked() {
                        if measuring {
                            self.map_editor.measure = None;
                        } else {
                            self.map_editor.clear_temporary();
                            self.map_editor.measure = Some(MeasureKind::Line);
                            self.set_map_tool(MapTool::Pan);
                        }
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                let battle = initial.kind.is_battle();
                let mut kind = initial.kind;
                ui.label("Map");
                egui::ComboBox::from_id_salt("map-kind")
                    .width(82.0)
                    .selected_text(kind_label(kind))
                    .show_ui(ui, |ui| {
                        for k in [MapKind::Battle, MapKind::Region, MapKind::World] {
                            ui.selectable_value(&mut kind, k, kind_label(k));
                        }
                    });
                if kind != initial.kind {
                    if initial.kind.is_battle()
                        && (!initial.tokens.is_empty() || self.fog_cells.iter().any(|c| *c != 0))
                    {
                        self.map_editor.confirm_kind = Some(kind);
                    } else {
                        self.apply_map_kind(kind);
                    }
                }
                let shown = initial.show_pins.unwrap_or(!battle);
                if ui
                    .selectable_label(shown, if shown { "Pins on TV" } else { "Pins DM-only" })
                    .on_hover_text("Show labeled pins on the player TV")
                    .clicked()
                {
                    if let Some(map) = self.map_data.as_mut() {
                        map.show_pins = Some(!shown);
                    }
                    changed = true;
                }
                ui.separator();
                if ui
                    .add_enabled(!self.map_editor.undo.is_empty(), egui::Button::new("Undo"))
                    .on_hover_text("Ctrl+Z")
                    .clicked()
                {
                    undo = Some(false);
                }
                if ui
                    .add_enabled(!self.map_editor.redo.is_empty(), egui::Button::new("Redo"))
                    .on_hover_text("Ctrl+Y")
                    .clicked()
                {
                    undo = Some(true);
                }
                if self.map_editor.dirty && ui.button("Save map").clicked() {
                    self.save_map_changes();
                }
                ui.separator();
                if ui.small_button("−").on_hover_text("Zoom out").clicked() {
                    self.map_editor.zoom = (self.map_editor.zoom / 1.25).max(1.0);
                }
                let mut zoom = self.map_editor.zoom;
                ui.spacing_mut().slider_width = 90.0;
                if ui
                    .add(
                        egui::Slider::new(&mut zoom, 1.0..=8.0)
                            .show_value(false)
                            .logarithmic(true),
                    )
                    .on_hover_text("Scroll over the map to zoom")
                    .changed()
                {
                    self.map_editor.zoom = zoom;
                }
                if ui.small_button("+").on_hover_text("Zoom in").clicked() {
                    self.map_editor.zoom = (self.map_editor.zoom * 1.25).min(8.0);
                }
                ui.label(format!(
                    "{}%",
                    (self.map_editor.zoom * 100.0).round() as i32
                ));
                if ui.button("Fit").clicked() {
                    self.map_editor.zoom = 1.0;
                    self.map_editor.center = (0.5, 0.5);
                }
                if battle {
                    ui.checkbox(&mut self.map_editor.show_grid, "Grid");
                    ui.menu_button("Grid settings", |ui| {
                        if let Some(data) = self.map_data.as_mut() {
                            let mut percent = data.token_scale * 100.0;
                            ui.label("Square size (% of map width)");
                            if ui
                                .add(
                                    egui::Slider::new(&mut percent, 0.8..=50.0)
                                        .fixed_decimals(1),
                                )
                                .changed()
                            {
                                data.token_scale = clamp_token_scale(percent / 100.0);
                                self.map_editor.dirty = true;
                            }
                            ui.label("Grid offset");
                            let mut x = data.grid_x * 100.0;
                            let mut y = data.grid_y * 100.0;
                            if ui
                                .add(egui::Slider::new(&mut x, 0.0..=100.0).text("X %"))
                                .changed()
                            {
                                data.grid_x = x / 100.0;
                                self.map_editor.dirty = true;
                            }
                            if ui
                                .add(egui::Slider::new(&mut y, 0.0..=100.0).text("Y %"))
                                .changed()
                            {
                                data.grid_y = y / 100.0;
                                self.map_editor.dirty = true;
                            }
                        }
                        ui.separator();
                        if ui
                            .selectable_label(self.map_editor.scale_armed, "Scale map")
                            .on_hover_text(
                                "Click two printed grid corners this many feet apart",
                            )
                            .clicked()
                        {
                            let armed = !self.map_editor.scale_armed;
                            self.map_editor.clear_temporary();
                            self.map_editor.scale_armed = armed;
                        }
                        ui.add(
                            egui::DragValue::new(&mut self.map_editor.scale_feet)
                                .range(5..=200)
                                .speed(1)
                                .suffix(" ft"),
                        );
                    });
                }
            });
            if !self.map_editor.selected.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    let count = self.map_editor.selected.len();
                    ui.label(format!("{count} selected"));
                    if ui.button("Add to combat").clicked() {
                        combat_tokens = Some(self.map_editor.selected.clone());
                    }
                    let selected_ids = self.map_editor.selected.clone();
                    let combatant_id = self.map_data.as_ref().and_then(|map| {
                        map.tokens.iter().find(|t| selected_ids.contains(&t.id)).and_then(|token| {
                            self.campaign.as_ref().and_then(|campaign| {
                                combatant_for_token(&campaign.combat.combatants, token)
                                    .map(|c| c.id.clone())
                            })
                        })
                    });
                    if let Some(id) = combatant_id {
                        ui.menu_button("Cnd", |ui| {
                            let system = self
                                .campaign
                                .as_ref()
                                .map(|c| c.system)
                                .unwrap_or(SystemId::Dnd5e);
                            if let Some(campaign) = self.campaign.as_mut() {
                                if let Some(row) =
                                    campaign.combat.combatants.iter_mut().find(|c| c.id == id)
                                {
                                    for (cid, name) in conditions_for(system) {
                                        let mut on = row.conditions.iter().any(|c| c == cid);
                                        if ui.checkbox(&mut on, *name).changed() {
                                            toggle_condition(&mut row.conditions, cid);
                                            changed = true;
                                        }
                                    }
                                }
                            }
                        });
                    }
                });
            }

            if let Some(kind) = self.map_editor.confirm_kind {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        theme::blood(),
                        format!(
                            "Change to {} map? Region and world maps do not keep tokens or fog.",
                            kind_label(kind)
                        ),
                    );
                    if ui.button("Change map type").clicked() {
                        self.apply_map_kind(kind);
                        if let Some(map) = self.map_data.as_mut() {
                            map.tokens.clear();
                            map.fog.clear();
                        }
                        self.fog_cells.clear();
                        self.commit_map();
                    }
                    if ui.button("Cancel").clicked() {
                        self.map_editor.confirm_kind = None;
                    }
                });
            }
        });

        let map = self.map_data.clone().unwrap_or(initial);
        let battle = map.kind.is_battle();
        if !battle
            && matches!(
                self.map_tool,
                MapTool::Token | MapTool::FogCover | MapTool::FogClear
            )
        {
            self.map_tool = MapTool::Pan;
        }

        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
            ui.spacing_mut().button_padding = Vec2::new(7.0, 3.0);
            ui.spacing_mut().interact_size.y = 23.0;
            match self.map_tool {
                MapTool::Pan => {
                    if battle && self.map_editor.measure.is_some() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("Measure").color(theme::muted()));
                            for kind in [
                                MeasureKind::Line,
                                MeasureKind::Cone,
                                MeasureKind::Round,
                                MeasureKind::Square,
                            ] {
                                if ui
                                    .selectable_label(
                                        self.map_editor.measure == Some(kind),
                                        kind.label(),
                                    )
                                    .clicked()
                                {
                                    let active = self.map_editor.measure == Some(kind);
                                    self.map_editor.clear_temporary();
                                    if !active {
                                        self.map_editor.measure = Some(kind);
                                    }
                                }
                            }
                            let r = ui.add(
                                egui::DragValue::new(&mut self.map_editor.measure_feet)
                                    .range(5..=120)
                                    .speed(1)
                                    .suffix(" ft"),
                            );
                            if r.changed() {
                                self.map_editor.measure_feet =
                                    (((self.map_editor.measure_feet + 2) / 5) * 5).clamp(5, 120);
                            }
                            let hint = if self.map_editor.scale_armed {
                                if self.map_editor.scale_first.is_some() {
                                    format!(
                                        "Click the opposite corner of that {} ft span",
                                        self.map_editor.scale_feet
                                    )
                                } else {
                                    format!(
                                        "Click a grid corner, then another {} ft away",
                                        self.map_editor.scale_feet
                                    )
                                }
                            } else if self.map_editor.measure.is_some() {
                                "Click or drag on the map · Esc to cancel".into()
                            } else {
                                "Drag to pan".into()
                            };
                            ui.label(egui::RichText::new(hint).small().color(theme::muted()));
                        });
                    }
                }
                MapTool::Pin => {
                    ui.horizontal_wrapped(|ui| {
                        let can_add = !map.pins_locked || map.pins.is_empty();
                        let can_edit = !map.pins_locked && !map.pins.is_empty();
                        for (action, label, enabled) in [
                            (PinAction::Add, "Add pin", can_add),
                            (PinAction::Edit, "Edit pin", can_edit),
                            (PinAction::Delete, "Delete pin", can_edit),
                        ] {
                            if ui
                                .add_enabled(
                                    enabled,
                                    egui::Button::selectable(
                                        self.map_editor.pin_action == action,
                                        label,
                                    ),
                                )
                                .clicked()
                            {
                                self.map_editor.pin_action = action;
                                self.map_editor.pin_draft = None;
                                if action == PinAction::Edit {
                                    let pin = map
                                        .pins
                                        .iter()
                                        .find(|p| {
                                            Some(&p.id) == self.map_editor.selected_pin.as_ref()
                                        })
                                        .or_else(|| map.pins.first());
                                    if let Some(pin) = pin {
                                        self.map_editor.selected_pin = Some(pin.id.clone());
                                        self.map_editor.pin_draft = Some(pin.clone());
                                    }
                                }
                            }
                        }
                        if ui
                            .button(if map.pins_locked {
                                "Unlock pins"
                            } else {
                                "Lock pins"
                            })
                            .clicked()
                        {
                            if let Some(data) = self.map_data.as_mut() {
                                data.pins_locked = !data.pins_locked;
                                self.map_editor.pin_action = if data.pins_locked {
                                    PinAction::View
                                } else {
                                    PinAction::Edit
                                };
                            }
                            self.map_editor.pin_draft = None;
                            changed = true;
                        }
                        let hint = if map.pins_locked && !map.pins.is_empty() {
                            "Unlock pins to add, edit, or delete"
                        } else {
                            match self.map_editor.pin_action {
                                PinAction::Add => "Click the map to place a pin",
                                PinAction::Delete => "Click a pin to delete it",
                                PinAction::Edit => "Click a pin to edit it, or drag to move it",
                                PinAction::View => "Click a pin to read its notes",
                            }
                        };
                        ui.label(egui::RichText::new(hint).small().color(theme::muted()));
                    });
                }
                MapTool::Token => {
                    let combatants = self
                        .campaign
                        .as_ref()
                        .map(|c| c.combat.combatants.as_slice())
                        .unwrap_or(&[]);
                    let selected_in_combat = map
                        .tokens
                        .iter()
                        .filter(|t| self.map_editor.selected.contains(&t.id))
                        .filter(|t| combatant_for_token(combatants, t).is_some())
                        .count();
                    ui.horizontal_wrapped(|ui| {
                        let count = self.map_editor.selected.len();
                        if map.tokens.len() >= 2
                            && count < map.tokens.len()
                            && ui.button("Select all").clicked()
                        {
                            self.map_editor.selected =
                                map.tokens.iter().map(|t| t.id.clone()).collect();
                            self.map_editor.pending = None;
                        }
                        if !map.tokens.is_empty() && ui.button("Add all to combat").clicked() {
                            combat_tokens = Some(map.tokens.iter().map(|t| t.id.clone()).collect());
                        }
                        if count > 0 {
                            let label = if selected_in_combat == count {
                                "Open combat".to_string()
                            } else if count > 1 {
                                format!("Add selected ({count})")
                            } else {
                                "Add to combat".to_string()
                            };
                            if ui.button(label).clicked() {
                                combat_tokens = Some(self.map_editor.selected.clone());
                            }
                            if ui
                                .button(if count > 1 {
                                    format!("Delete {count} tokens")
                                } else {
                                    "Delete token".into()
                                })
                                .clicked()
                            {
                                delete_selected = true;
                            }
                        }
                        let hint = match &self.map_editor.pending {
                            Some(t) => format!("Click the map to place {}", t.label),
                            None => "Pick a creature, then click the map".into(),
                        };
                        ui.label(egui::RichText::new(hint).small().color(theme::muted()));
                    });
                    self.draw_token_picker(ui);
                }
                MapTool::FogCover | MapTool::FogClear => {
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut self.map_tool, MapTool::FogCover, "Hide");
                        ui.selectable_value(&mut self.map_tool, MapTool::FogClear, "Reveal");
                        ui.spacing_mut().slider_width = 90.0;
                        ui.add(egui::Slider::new(&mut self.map_editor.brush, 1..=8).text("Brush"))
                            .on_hover_text("[ smaller · ] bigger · Shift+scroll");
                        for (label, value) in [("Cover all", 1u8), ("Clear fog", 0u8)] {
                            if ui.button(label).clicked() {
                                let size = self
                                    .map_data
                                    .as_ref()
                                    .map(|m| m.fog_size)
                                    .unwrap_or(DEFAULT_FOG_SIZE);
                                self.fog_cells = tableside_core::fog::create_fog(size, value);
                                changed = true;
                            }
                        }
                    });
                }
            }
        });

        if changed {
            self.record_map_undo(before.clone());
            self.commit_map();
        }
        if delete_selected {
            self.delete_selected_tokens();
        }
        if let Some(ids) = combat_tokens {
            self.add_tokens_to_combat(&ids);
        }
        if let Some(redo) = undo {
            self.undo_map(redo);
        }

        // Grid settings are saved when the pointer is released.
        if self.map_editor.dirty
            && self.map_editor.drag.is_none()
            && !ui.input(|i| i.pointer.any_down())
        {
            self.save_map_changes();
            self.publish_shown_map();
        }

        ui.separator();
        let image = self
            .campaign
            .as_ref()
            .and_then(|c| resolve_map_image(c, &path, &self.map_data.as_ref()?.image));

        let mut open_note = None;
        egui::Panel::bottom("map-details")
            .resizable(true)
            .default_size(150.0)
            .size_range(70.0..=360.0)
            .frame(theme::panel(theme::bg(), 6))
            .show(ui, |ui| {
                open_note = self.draw_map_details(ui);
            });

        let Some(image) = image else {
            ui.label("Map image is missing. Put it in Maps/Art/ or next to this note.");
            return;
        };
        let Some(folder) = self.campaign.as_ref().map(|c| c.folder.clone()) else {
            return;
        };
        let Some(tex) = self.textures.get(ui.ctx(), &folder.join(&image)) else {
            ui.label("Could not load the map image.");
            return;
        };

        let camera_before = initial_camera;
        self.draw_map_canvas(ui, &tex);
        if camera_before != self.map_editor.camera() {
            self.publish_shown_map();
        }

        if let Some(target) = open_note {
            self.open_file(&target);
        }
    }

    fn draw_token_picker(&mut self, ui: &mut egui::Ui) {
        let Some(campaign) = self.campaign.as_ref() else {
            return;
        };
        let counts = [
            campaign.party.len(),
            campaign.npcs.len(),
            campaign.bestiary.len(),
        ];
        ui.horizontal_wrapped(|ui| {
            for (i, (kind, label)) in [
                (TokenKind::Pc, "Party"),
                (TokenKind::Npc, "NPCs"),
                (TokenKind::Monster, "Monsters"),
            ]
            .into_iter()
            .enumerate()
            {
                ui.selectable_value(
                    &mut self.map_editor.picker,
                    kind,
                    format!("{label} {}", counts[i]),
                );
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.map_editor.query)
                    .hint_text("Filter…")
                    .desired_width(120.0),
            );
            ui.menu_button("Custom token", |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.map_editor.custom_token)
                        .hint_text("Token name"),
                );
                if ui
                    .add_enabled(
                        !self.map_editor.custom_token.trim().is_empty(),
                        egui::Button::new("Place custom token"),
                    )
                    .clicked()
                {
                    self.map_editor.pending = Some(MapToken {
                        id: String::new(),
                        kind: self.map_editor.picker,
                        source: String::new(),
                        x: 0.5,
                        y: 0.5,
                        space: CreatureSpace::Medium,
                        label: self.map_editor.custom_token.trim().to_string(),
                        image: String::new(),
                        combatant_id: None,
                    });
                    self.map_editor.custom_token.clear();
                    ui.close();
                }
            });
        });
        let Some(campaign) = self.campaign.as_ref() else {
            return;
        };
        let list = match self.map_editor.picker {
            TokenKind::Pc => &campaign.party,
            TokenKind::Npc => &campaign.npcs,
            TokenKind::Monster => &campaign.bestiary,
        };
        let query = self.map_editor.query.trim().to_lowercase();
        let picks: Vec<_> = list
            .iter()
            .filter(|c| query.is_empty() || c.name.to_lowercase().contains(&query))
            .cloned()
            .collect();
        let mut chosen = None;
        egui::ScrollArea::vertical()
            .id_salt("token-picker")
            .max_height(62.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if picks.is_empty() {
                        ui.label(egui::RichText::new("No matching creatures.").color(theme::muted()));
                    }
                    for c in picks {
                        let selected = self
                            .map_editor
                            .pending
                            .as_ref()
                            .map(|p| p.source == c.relative_path)
                            .unwrap_or(false);
                        if ui.selectable_label(selected, &c.name).clicked() {
                            chosen = Some(c);
                        }
                    }
                });
            });
        if let Some(c) = chosen {
            if self
                .map_editor
                .pending
                .as_ref()
                .map(|p| p.source == c.relative_path)
                .unwrap_or(false)
            {
                self.map_editor.pending = None;
            } else {
                let space = self
                    .campaign
                    .as_ref()
                    .and_then(|campaign| read_note(&campaign.folder, &c.relative_path).ok())
                    .map(|text| creature_space_from_markdown(&text))
                    .unwrap_or_default();
                self.map_editor.pending = Some(MapToken {
                    id: String::new(),
                    kind: token_kind(c.kind),
                    source: c.relative_path,
                    x: 0.5,
                    y: 0.5,
                    space,
                    label: c.name,
                    image: String::new(),
                    combatant_id: None,
                });
            }
        }
    }

    fn draw_map_canvas(&mut self, ui: &mut egui::Ui, tex: &egui::TextureHandle) {
        let available = ui.available_size().max(Vec2::new(50.0, 50.0));
        let (rect, response) = ui.allocate_exact_size(available, Sense::click_and_drag());
        let natural = tex.resolution_vec2();
        let aspect = natural.y / natural.x.max(1.0);
        let base = fit(rect, natural).size();
        let ctx = ui.ctx().clone();

        let (pointer, pressed, middle_pressed, released, down, delta, modifiers, secondary) = ctx
            .input(|i| {
                (
                    i.pointer.interact_pos().or(i.pointer.hover_pos()),
                    i.pointer.primary_pressed(),
                    i.pointer.button_pressed(egui::PointerButton::Middle),
                    i.pointer.primary_released()
                        || i.pointer.button_released(egui::PointerButton::Middle),
                    i.pointer.any_down(),
                    i.pointer.delta(),
                    i.modifiers,
                    i.pointer.secondary_pressed(),
                )
            });

        // Wheel input: zoom toward the cursor, or adjust the active tool with Shift.
        if response.hovered() {
            let mut scroll = 0.0;
            ctx.input(|i| {
                for event in &i.events {
                    if let egui::Event::MouseWheel { unit, delta, .. } = event {
                        let v = if delta.y.abs() > 0.0 {
                            delta.y
                        } else {
                            delta.x
                        };
                        scroll += match unit {
                            egui::MouseWheelUnit::Line => v,
                            egui::MouseWheelUnit::Point => v / 50.0,
                            egui::MouseWheelUnit::Page => v * 3.0,
                        };
                    }
                }
            });
            if scroll != 0.0 {
                let direction = if scroll > 0.0 { 1 } else { -1 };
                if modifiers.shift && matches!(self.map_tool, MapTool::FogCover | MapTool::FogClear)
                {
                    self.map_editor.brush = (self.map_editor.brush + direction).clamp(1, 8);
                } else if modifiers.shift && self.map_editor.scale_armed {
                    if let Some(before) = self.map_snapshot() {
                        if let Some(map) = self.map_data.as_mut() {
                            map.token_scale =
                                clamp_token_scale(map.token_scale + direction as f32 * 0.002);
                        }
                        self.record_map_undo(before);
                        self.commit_map();
                    }
                } else if modifiers.shift && self.map_editor.measure.is_some() {
                    self.map_editor.measure_feet =
                        (self.map_editor.measure_feet + direction * 5).clamp(5, 120);
                } else {
                    let old = self.map_editor.zoom;
                    let new = (old * 1.15f32.powf(scroll)).clamp(1.0, 8.0);
                    if let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) {
                        let old_size = base * old;
                        let origin = rect.center()
                            - Vec2::new(
                                self.map_editor.center.0 * old_size.x,
                                self.map_editor.center.1 * old_size.y,
                            );
                        let image = (pos - origin) / old_size;
                        let new_size = base * new;
                        self.map_editor.center = (
                            image.x - (pos.x - rect.center().x) / new_size.x,
                            image.y - (pos.y - rect.center().y) / new_size.y,
                        );
                    }
                    self.map_editor.zoom = new;
                }
            }
        }

        let size = base * self.map_editor.zoom;
        self.map_editor.center = (
            clamp_axis(self.map_editor.center.0, rect.width(), size.x),
            clamp_axis(self.map_editor.center.1, rect.height(), size.y),
        );
        let fitted = Rect::from_min_size(
            rect.center()
                - Vec2::new(
                    self.map_editor.center.0 * size.x,
                    self.map_editor.center.1 * size.y,
                ),
            size,
        );

        let Some(mut map) = self.map_data.clone() else {
            return;
        };
        let battle = map.kind.is_battle();
        let hit_token = |map: &MapNoteData, pos: Pos2| -> Option<String> {
            if !battle {
                return None;
            }
            map.tokens.iter().rev().find_map(|t| {
                let radius =
                    (token_diameter(map.token_scale, t.space) * fitted.width() / 2.0).max(7.0);
                ((screen(fitted, (t.x, t.y)) - pos).length() <= radius).then(|| t.id.clone())
            })
        };
        let hit_pin = |map: &MapNoteData, pos: Pos2| -> Option<String> {
            map.pins
                .iter()
                .rev()
                .find(|p| pin_rect(fitted, p).contains(pos))
                .map(|p| p.id.clone())
        };
        let snap = |map: &MapNoteData, p: (f32, f32), space: CreatureSpace| {
            snap_token_point(
                p.0,
                p.1,
                map.token_scale,
                space,
                aspect,
                map.grid_x,
                map.grid_y,
            )
        };
        let brush_radius = |e: &MapEditor| (0.004 + e.brush as f32 * 0.009) / e.zoom.max(1.0);

        let mut changed = false;
        let mut finished = false;
        let over = response.contains_pointer()
            && (response.hovered() || response.is_pointer_button_down_on());

        if (pressed || middle_pressed) && over {
            if let Some(pos) = pointer {
                let point = normalized(fitted, pos);
                let inside = fitted.contains(pos);
                self.map_editor.gesture_before = self.map_snapshot();
                let additive = modifiers.shift || modifiers.command || modifiers.ctrl;
                if middle_pressed || modifiers.alt {
                    self.map_editor.drag = Some(Drag::Pan);
                } else if self.map_editor.scale_armed {
                    if inside {
                        if let Some(first) = self.map_editor.scale_first.take() {
                            if span_width_fraction(first, point, aspect) > 0.001 {
                                map.token_scale = cell_from_span(
                                    first,
                                    point,
                                    self.map_editor.scale_feet,
                                    aspect,
                                );
                                map.grid_x = first.0;
                                map.grid_y = first.1;
                                changed = true;
                                finished = true;
                            }
                            self.map_editor.scale_armed = false;
                        } else {
                            self.map_editor.scale_first = Some(point);
                        }
                    }
                } else if self.map_editor.measure.is_some() {
                    if inside {
                        self.map_editor.measure_origin = Some(point);
                        self.map_editor.measure_aim = Some(point);
                        self.map_editor.drag = Some(Drag::Measure);
                    }
                } else {
                    match self.map_tool {
                        MapTool::FogCover | MapTool::FogClear => {
                            if inside {
                                if self.fog_cells.is_empty() {
                                    self.fog_cells = decode_fog(&map.fog, map.fog_size);
                                }
                                let value = if self.map_tool == MapTool::FogCover {
                                    1
                                } else {
                                    0
                                };
                                changed |= paint_fog_disk(
                                    &mut self.fog_cells,
                                    point.0,
                                    point.1,
                                    brush_radius(&self.map_editor),
                                    value,
                                );
                                self.map_editor.drag = Some(Drag::Fog { last: point, value });
                            }
                        }
                        MapTool::Pin if self.map_editor.pin_action == PinAction::Add => {
                            if inside && (!map.pins_locked || map.pins.is_empty()) {
                                self.begin_pin(point);
                            }
                        }
                        MapTool::Token if self.map_editor.pending.is_some() => {
                            if inside {
                                if let Some(mut token) = self.map_editor.pending.clone() {
                                    let p = snap(&map, point, token.space);
                                    token.x = p.0;
                                    token.y = p.1;
                                    token.id = unique_map_id(
                                        map.tokens
                                            .iter()
                                            .map(|t| t.id.as_str())
                                            .chain(map.pins.iter().map(|p| p.id.as_str())),
                                        &token.label,
                                    );
                                    self.map_editor.selected = vec![token.id.clone()];
                                    self.map_editor.selected_pin = None;
                                    map.tokens.push(token);
                                    changed = true;
                                    finished = true;
                                }
                            }
                        }
                        tool => {
                            let pin = if tool != MapTool::Token {
                                hit_pin(&map, pos)
                            } else {
                                None
                            };
                            if let Some(id) = pin {
                                self.map_editor.selected.clear();
                                if tool == MapTool::Pin
                                    && self.map_editor.pin_action == PinAction::Delete
                                {
                                    if !map.pins_locked {
                                        map.pins.retain(|p| p.id != id);
                                        self.map_editor.selected_pin = None;
                                        changed = true;
                                        finished = true;
                                    }
                                } else {
                                    self.map_editor.selected_pin = Some(id.clone());
                                    if tool == MapTool::Pin
                                        && self.map_editor.pin_action == PinAction::Edit
                                        && !map.pins_locked
                                    {
                                        self.map_editor.pin_draft =
                                            map.pins.iter().find(|p| p.id == id).cloned();
                                    }
                                    if !map.pins_locked {
                                        self.map_editor.drag = Some(Drag::Pin {
                                            id,
                                            start: pos,
                                            moved: false,
                                        });
                                    }
                                }
                            } else if let Some(id) = (tool != MapTool::Pin)
                                .then(|| hit_token(&map, pos))
                                .flatten()
                            {
                                self.map_editor.selected_pin = None;
                                if additive {
                                    if self.map_editor.selected.contains(&id) {
                                        self.map_editor.selected.retain(|s| s != &id);
                                    } else {
                                        self.map_editor.selected.push(id);
                                    }
                                } else {
                                    if !self.map_editor.selected.contains(&id) {
                                        self.map_editor.selected = vec![id.clone()];
                                    }
                                    self.map_editor.drag = Some(Drag::Token {
                                        id,
                                        start: pos,
                                        moved: false,
                                    });
                                }
                            } else {
                                self.map_editor.selected.clear();
                                if tool == MapTool::Pan {
                                    self.map_editor.selected_pin = None;
                                    self.map_editor.drag = Some(Drag::Pan);
                                }
                            }
                        }
                    }
                }
            }
        }

        if secondary && over {
            if let Some(pos) = pointer {
                if let Some(id) = hit_token(&map, pos) {
                    self.map_editor.selected = vec![id];
                    self.map_editor.selected_pin = None;
                }
            }
        }

        if let (Some(drag), Some(pos)) = (self.map_editor.drag.clone(), pointer) {
            if !pressed && !middle_pressed {
                let point = normalized(fitted, pos);
                match drag {
                    Drag::Pan => {
                        if delta != Vec2::ZERO {
                            self.map_editor.center = (
                                clamp_axis(
                                    self.map_editor.center.0 - delta.x / size.x,
                                    rect.width(),
                                    size.x,
                                ),
                                clamp_axis(
                                    self.map_editor.center.1 - delta.y / size.y,
                                    rect.height(),
                                    size.y,
                                ),
                            );
                        }
                    }
                    Drag::Token { id, start, moved } => {
                        if moved || (pos - start).length() > 3.0 {
                            let space = map
                                .tokens
                                .iter()
                                .find(|t| t.id == id)
                                .map(|t| t.space)
                                .unwrap_or_default();
                            let p = snap(&map, point, space);
                            if let Some(t) = map.tokens.iter_mut().find(|t| t.id == id) {
                                if (t.x, t.y) != p {
                                    t.x = p.0;
                                    t.y = p.1;
                                    changed = true;
                                }
                            }
                            self.map_editor.drag = Some(Drag::Token {
                                id,
                                start,
                                moved: true,
                            });
                        }
                    }
                    Drag::Pin { id, start, moved } => {
                        if moved || (pos - start).length() > 3.0 {
                            if let Some(p) = map.pins.iter_mut().find(|p| p.id == id) {
                                if (p.x, p.y) != point {
                                    p.x = point.0;
                                    p.y = point.1;
                                    changed = true;
                                }
                            }
                            if let Some(draft) = self.map_editor.pin_draft.as_mut() {
                                if draft.id == id {
                                    draft.x = point.0;
                                    draft.y = point.1;
                                }
                            }
                            self.map_editor.drag = Some(Drag::Pin {
                                id,
                                start,
                                moved: true,
                            });
                        }
                    }
                    Drag::Fog { last, value } => {
                        let radius = brush_radius(&self.map_editor);
                        let distance = (point.0 - last.0).hypot(point.1 - last.1);
                        let steps = (distance / (radius * 0.5).max(0.002))
                            .ceil()
                            .clamp(1.0, 500.0) as usize;
                        for i in 1..=steps {
                            let t = i as f32 / steps as f32;
                            let x = last.0 + (point.0 - last.0) * t;
                            let y = last.1 + (point.1 - last.1) * t;
                            changed |= paint_fog_disk(&mut self.fog_cells, x, y, radius, value);
                        }
                        self.map_editor.drag = Some(Drag::Fog { last: point, value });
                    }
                    Drag::Measure => {
                        self.map_editor.measure_aim = Some(point);
                    }
                }
            }
        }

        self.map_data = Some(map.clone());
        if changed {
            self.map_editor.dirty = true;
            self.publish_shown_map();
        }
        if self.map_editor.drag.is_some() && (released || !down) {
            self.map_editor.drag = None;
            finished = true;
        }
        if finished {
            if let Some(before) = self.map_editor.gesture_before.take() {
                self.record_map_undo(before);
            }
            if self.map_editor.dirty {
                self.commit_map();
            }
        }

        // Keyboard shortcuts apply only while the map is open and no text field has focus.
        if !ctx.egui_wants_keyboard_input() && !self.editing {
            let (delete, smaller, bigger, do_undo, do_redo, select_all) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
                    i.key_pressed(egui::Key::OpenBracket),
                    i.key_pressed(egui::Key::CloseBracket),
                    i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
                    i.modifiers.command
                        && (i.key_pressed(egui::Key::Y)
                            || (i.modifiers.shift && i.key_pressed(egui::Key::Z))),
                    i.modifiers.command && i.key_pressed(egui::Key::A),
                )
            });
            if delete && !self.map_editor.selected.is_empty() {
                self.delete_selected_tokens();
            }
            if smaller {
                self.map_editor.brush = (self.map_editor.brush - 1).max(1);
            }
            if bigger {
                self.map_editor.brush = (self.map_editor.brush + 1).min(8);
            }
            if do_undo {
                self.undo_map(false);
            }
            if do_redo {
                self.undo_map(true);
            }
            if select_all && self.map_tool == MapTool::Token {
                self.map_editor.selected = map.tokens.iter().map(|t| t.id.clone()).collect();
            }
        }

        let Some(map) = self.map_data.clone() else {
            return;
        };
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        painter.rect_filled(rect, 0.0, Color32::from_rgb(8, 9, 12));
        painter.image(
            tex.id(),
            fitted,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        let image_painter = painter.with_clip_rect(fitted.intersect(painter.clip_rect()));

        if battle && self.map_editor.show_grid {
            let hover = pointer
                .filter(|p| fitted.contains(*p))
                .map(|p| normalized(fitted, p));
            let (mut cell, mut ox, mut oy) = (map.token_scale, map.grid_x, map.grid_y);
            if let (true, Some(first)) = (self.map_editor.scale_armed, self.map_editor.scale_first)
            {
                ox = first.0;
                oy = first.1;
                if let Some(h) = hover {
                    if span_width_fraction(first, h, aspect) > 0.004 {
                        cell = cell_from_span(first, h, self.map_editor.scale_feet, aspect);
                    }
                }
            }
            let stroke = egui::Stroke::new(1.0, Color32::from_rgba_unmultiplied(232, 201, 140, 70));
            let cell = clamp_token_scale(cell);
            let step_y = cell / aspect.max(0.001);
            if cell * fitted.width() >= 4.0 {
                let mut x = ox.rem_euclid(cell);
                while x <= 1.0 {
                    image_painter
                        .line_segment([screen(fitted, (x, 0.0)), screen(fitted, (x, 1.0))], stroke);
                    x += cell;
                }
                let mut y = oy.rem_euclid(step_y);
                let mut count = 0;
                while y <= 1.0 && count < 1000 {
                    image_painter
                        .line_segment([screen(fitted, (0.0, y)), screen(fitted, (1.0, y))], stroke);
                    y += step_y;
                    count += 1;
                }
            }
        }

        if battle {
            if self.fog_cells.is_empty() {
                self.fog_cells = decode_fog(&map.fog, map.fog_size);
            }
            if self.fog_cells.iter().any(|c| *c != 0) {
                let stale = self
                    .map_editor
                    .fog_texture
                    .as_ref()
                    .map(|(cells, _)| cells != &self.fog_cells)
                    .unwrap_or(true);
                if stale {
                    let n = fog_size_of(&self.fog_cells) as usize;
                    let pixels = self
                        .fog_cells
                        .iter()
                        .map(|c| {
                            if *c != 0 {
                                Color32::from_black_alpha(184)
                            } else {
                                Color32::TRANSPARENT
                            }
                        })
                        .collect();
                    let image = egui::ColorImage::new([n, n], pixels);
                    match self.map_editor.fog_texture.as_mut() {
                        Some((cells, texture)) => {
                            texture.set(image, egui::TextureOptions::NEAREST);
                            *cells = self.fog_cells.clone();
                        }
                        None => {
                            let texture = ctx.load_texture(
                                "dm-map-fog",
                                image,
                                egui::TextureOptions::NEAREST,
                            );
                            self.map_editor.fog_texture = Some((self.fog_cells.clone(), texture));
                        }
                    }
                }
                if let Some((_, texture)) = &self.map_editor.fog_texture {
                    image_painter.image(
                        texture.id(),
                        fitted,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
            }

            for token in &map.tokens {
                let texture = self.portrait_texture(&ctx, token);
                let center = screen(fitted, (token.x, token.y));
                let radius =
                    (token_diameter(map.token_scale, token.space) * fitted.width() / 2.0).max(7.0);
                let (tags, active) = match self.campaign.as_ref() {
                    Some(c) => match combatant_for_token(&c.combat.combatants, token) {
                        Some(row) => {
                            let mut tags = Vec::new();
                            if let Some(condition) = c.combat.player_condition(row, c.system) {
                                tags.push(condition_label(c.system, &condition));
                            }
                            for id in &row.conditions {
                                let label = condition_label(c.system, id);
                                if !tags.iter().any(|t: &String| t.eq_ignore_ascii_case(&label)) {
                                    tags.push(label);
                                }
                            }
                            (
                                tags,
                                c.combat.round > 0
                                    && c.combat.active_id.as_deref() == Some(row.id.as_str()),
                            )
                        }
                        None => (Vec::new(), false),
                    },
                    None => (Vec::new(), false),
                };
                draw_token(
                    &painter,
                    center,
                    radius,
                    token,
                    texture.as_ref(),
                    self.map_editor.selected.contains(&token.id),
                    active,
                    false,
                );
                let mut y = center.y + radius + 2.0;
                y += draw_label(&painter, Pos2::new(center.x, y), &token.label, theme::ink());
                if !tags.is_empty() {
                    draw_label(&painter, Pos2::new(center.x, y), &tags.join(", "), theme::gold());
                }
            }
        }

        let hover = response
            .hovered()
            .then(|| ctx.input(|i| i.pointer.hover_pos()))
            .flatten();

        if let (Some(kind), Some(origin)) =
            (self.map_editor.measure, self.map_editor.measure_origin)
        {
            let points: Vec<Pos2> = measure_polygon(
                kind,
                origin,
                self.map_editor.measure_aim,
                self.map_editor.measure_feet,
                map.token_scale,
                aspect,
            )
            .into_iter()
            .map(|p| screen(fitted, p))
            .collect();
            image_painter.add(egui::Shape::convex_polygon(
                points,
                Color32::from_rgba_unmultiplied(230, 211, 138, 65),
                egui::Stroke::new(1.5, theme::gold()),
            ));
            let suffix = match kind {
                MeasureKind::Round => "radius",
                MeasureKind::Square => "square",
                MeasureKind::Cone => "cone",
                MeasureKind::Line => "line",
            };
            draw_label(
                &painter,
                screen(fitted, origin) + Vec2::new(0.0, 8.0),
                &format!("{} ft {suffix}", self.map_editor.measure_feet),
                theme::gold(),
            );
        }

        if let (true, Some(first)) = (self.map_editor.scale_armed, self.map_editor.scale_first) {
            let a = screen(fitted, first);
            painter.circle_filled(a, 4.0, theme::gold());
            if let Some(h) = hover {
                painter.line_segment([a, h], egui::Stroke::new(2.0, theme::gold()));
            }
        }

        if let (Some(pending), Some(h)) = (self.map_editor.pending.clone(), hover) {
            if fitted.contains(h) {
                let p = snap(&map, normalized(fitted, h), pending.space);
                let texture = self.portrait_texture(&ctx, &pending);
                let radius = (token_diameter(map.token_scale, pending.space) * fitted.width()
                    / 2.0)
                    .max(7.0);
                draw_token(
                    &painter,
                    screen(fitted, p),
                    radius,
                    &pending,
                    texture.as_ref(),
                    false,
                    false,
                    true,
                );
            }
        }

        for pin in &map.pins {
            let selected = self.map_editor.selected_pin.as_deref() == Some(pin.id.as_str());
            let center = screen(fitted, (pin.x, pin.y));
            let r = pin_rect(fitted, pin);
            if battle {
                painter.rect_filled(r, 12.0, if selected { theme::gold() } else { theme::bg() });
                painter.rect_stroke(
                    r,
                    12.0,
                    egui::Stroke::new(1.5, theme::gold()),
                    egui::StrokeKind::Inside,
                );
                painter
                    .with_clip_rect(r.intersect(painter.clip_rect()))
                    .text(
                        center,
                        egui::Align2::CENTER_CENTER,
                        &pin.label,
                        egui::FontId::proportional(12.0),
                        if selected { theme::bg() } else { theme::gold() },
                    );
            } else {
                let d = 7.0;
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        center + Vec2::new(0.0, -d),
                        center + Vec2::new(d, 0.0),
                        center + Vec2::new(0.0, d),
                        center + Vec2::new(-d, 0.0),
                    ],
                    if selected { Color32::WHITE } else { theme::gold() },
                    egui::Stroke::new(1.0, theme::bg()),
                ));
                draw_label(&painter, center + Vec2::new(0.0, 9.0), &pin.label, theme::gold());
            }
        }
        if let Some(draft) = &self.map_editor.pin_draft {
            if draft.id.is_empty() {
                let center = screen(fitted, (draft.x, draft.y));
                painter.circle_stroke(center, 12.0, egui::Stroke::new(2.0, Color32::WHITE));
            }
        }

        if let Some(h) = hover {
            if matches!(self.map_tool, MapTool::FogCover | MapTool::FogClear) && fitted.contains(h)
            {
                let r = brush_radius(&self.map_editor);
                painter.add(egui::Shape::ellipse_stroke(
                    h,
                    Vec2::new(r * fitted.width(), r * fitted.height()),
                    egui::Stroke::new(1.5, theme::gold()),
                ));
            }
            let cursor = if self.map_editor.scale_armed
                || self.map_editor.measure.is_some()
                || matches!(self.map_tool, MapTool::FogCover | MapTool::FogClear)
                || self.map_editor.pending.is_some()
                || (self.map_tool == MapTool::Pin && self.map_editor.pin_action == PinAction::Add)
            {
                egui::CursorIcon::Crosshair
            } else if hit_token(&map, h).is_some() && self.map_tool != MapTool::Pin {
                egui::CursorIcon::Grab
            } else if hit_pin(&map, h).is_some() {
                egui::CursorIcon::PointingHand
            } else if self.map_tool == MapTool::Pan {
                egui::CursorIcon::Grab
            } else {
                egui::CursorIcon::Default
            };
            ctx.set_cursor_icon(cursor);
            if let Some(id) = hit_pin(&map, h) {
                if let Some(pin) = map.pins.iter().find(|p| p.id == id) {
                    let title = pin
                        .note
                        .clone()
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| {
                            if pin.heading.is_empty() {
                                pin.label.clone()
                            } else {
                                pin.heading.clone()
                            }
                        });
                    response.clone().on_hover_text_at_pointer(title);
                }
            }
        }
    }

    fn draw_map_details(&mut self, ui: &mut egui::Ui) -> Option<String> {
        let mut open = None;
        let path = self.open_path.clone()?;
        let before = self.map_snapshot()?;
        let mut changed = false;

        if let Some(mut draft) = self.map_editor.pin_draft.clone() {
            let battle = before.map.kind.is_battle();
            let headings = map_headings(&self.note_text);
            let mut submit = false;
            let mut cancel = false;
            ui.horizontal_wrapped(|ui| {
                ui.label("Label");
                ui.add(egui::TextEdit::singleline(&mut draft.label).desired_width(60.0));
                if battle {
                    ui.label("Room heading");
                    egui::ComboBox::from_id_salt("pin-heading")
                        .width(170.0)
                        .selected_text(if draft.heading.is_empty() {
                            "Choose a heading"
                        } else {
                            &draft.heading
                        })
                        .show_ui(ui, |ui| {
                            for h in &headings {
                                ui.selectable_value(&mut draft.heading, h.clone(), h);
                            }
                        });
                    ui.add(
                        egui::TextEdit::singleline(&mut draft.heading)
                            .hint_text("New heading")
                            .desired_width(130.0),
                    );
                } else {
                    ui.label("Link to place");
                    let mut note = draft.note.clone().unwrap_or_default();
                    ui.add(
                        egui::TextEdit::singleline(&mut note)
                            .hint_text("Greystead")
                            .desired_width(130.0),
                    );
                    let places: Vec<String> = self
                        .campaign
                        .as_ref()
                        .map(|c| {
                            let mut places: Vec<String> = c
                                .files
                                .iter()
                                .filter(|f| {
                                    f.ends_with(".md")
                                        && tableside_core::layout::canonical_folder(
                                            f.split('/').next().unwrap_or(""),
                                        ) == "places"
                                })
                                .map(|f| display_file_name(f))
                                .collect();
                            places.sort();
                            places
                        })
                        .unwrap_or_default();
                    egui::ComboBox::from_id_salt("pin-place")
                        .width(100.0)
                        .selected_text("Choose…")
                        .show_ui(ui, |ui| {
                            for place in places {
                                if ui.selectable_label(note == place, &place).clicked() {
                                    if draft.label.trim().is_empty()
                                        || draft.label == note
                                        || Some(draft.label.clone())
                                            == self
                                                .map_data
                                                .as_ref()
                                                .filter(|_| draft.id.is_empty())
                                                .map(|m| next_pin_label(&m.pins))
                                    {
                                        draft.label = place.clone();
                                    }
                                    note = place;
                                }
                            }
                        });
                    draft.note = (!note.trim().is_empty()).then_some(note);
                }
                submit = ui
                    .button(if draft.id.is_empty() {
                        "Place"
                    } else {
                        "Save pin"
                    })
                    .clicked();
                cancel = ui.button("Cancel").clicked();
            });
            if submit {
                let note = draft
                    .note
                    .as_ref()
                    .map(|n| {
                        n.trim()
                            .trim_start_matches("[[")
                            .trim_end_matches("]]")
                            .to_string()
                    })
                    .filter(|n| !n.is_empty());
                draft.note = note;
                if battle {
                    draft.heading = draft.heading.trim().to_string();
                    if draft.heading.is_empty() {
                        draft.heading = format!("Room {}", draft.label.trim());
                    }
                    if map_room(&self.note_text, &draft.heading).is_none() {
                        self.note_text = format!(
                            "{}\n\n## {}\n\nRoom notes.\n",
                            self.note_text.trim_end(),
                            draft.heading
                        );
                    }
                }
                if draft.label.trim().is_empty() {
                    draft.label = draft
                        .note
                        .clone()
                        .unwrap_or_else(|| next_pin_label(&before.map.pins));
                }
                draft.label = draft.label.trim().to_string();
                if let Some(map) = self.map_data.as_mut() {
                    if draft.id.is_empty() {
                        draft.id = unique_map_id(
                            map.pins
                                .iter()
                                .map(|p| p.id.as_str())
                                .chain(map.tokens.iter().map(|t| t.id.as_str())),
                            &draft.label,
                        );
                        map.pins.push(draft.clone());
                        if map.pins_locked {
                            self.map_editor.pin_action = PinAction::View;
                        }
                    } else if let Some(pin) = map.pins.iter_mut().find(|p| p.id == draft.id) {
                        *pin = draft.clone();
                    }
                }
                self.map_editor.selected_pin = Some(draft.id.clone());
                self.map_editor.selected.clear();
                self.map_editor.pin_draft = None;
                changed = true;
            } else if cancel {
                self.map_editor.pin_draft = None;
            } else {
                self.map_editor.pin_draft = Some(draft);
            }
        }

        let map = self.map_data.clone()?;
        let selected: Vec<MapToken> = map
            .tokens
            .iter()
            .filter(|t| self.map_editor.selected.contains(&t.id))
            .cloned()
            .collect();
        let mut text = map_overview(&self.note_text);
        let mut combat_changed = false;

        if selected.len() > 1 {
            ui.label(format!("{} tokens selected", selected.len()));
        } else if let Some(token) = selected.first() {
            let mut label = match &self.map_editor.label_edit {
                Some((id, value)) if id == &token.id => value.clone(),
                _ => token.label.clone(),
            };
            let mut space = token.space;
            let mut image = token.image.clone();
            let mut label_done = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("Token").color(theme::muted()));
                let r = ui.add(egui::TextEdit::singleline(&mut label).desired_width(130.0));
                label_done = r.lost_focus();
                egui::ComboBox::from_id_salt("selected-token-size")
                    .width(100.0)
                    .selected_text(space.as_str())
                    .show_ui(ui, |ui| {
                        for s in [
                            CreatureSpace::Tiny,
                            CreatureSpace::Small,
                            CreatureSpace::Medium,
                            CreatureSpace::Large,
                            CreatureSpace::Huge,
                            CreatureSpace::Gargantuan,
                        ] {
                            ui.selectable_value(&mut space, s, s.as_str());
                        }
                    });
                ui.menu_button("Portrait", |ui| {
                    if ui.button("Use sheet portrait").clicked() {
                        image.clear();
                        ui.close();
                    }
                    if let Some(c) = &self.campaign {
                        let mut images: Vec<&String> = c
                            .files
                            .iter()
                            .filter(|f| {
                                Path::new(f)
                                    .extension()
                                    .map(|e| is_image_ext(&format!(".{}", e.to_string_lossy())))
                                    .unwrap_or(false)
                            })
                            .collect();
                        images.sort();
                        egui::ScrollArea::vertical()
                            .max_height(300.0)
                            .show(ui, |ui| {
                                for f in images {
                                    if ui.selectable_label(image == *f, f).clicked() {
                                        image = f.clone();
                                        ui.close();
                                    }
                                }
                            });
                    }
                });
                if !token.source.is_empty() && ui.button("Open sheet").clicked() {
                    open = Some(token.source.clone());
                }
                if let Some(c) = self.campaign.as_mut() {
                    let system = c.system;
                    let id = combatant_for_token(&c.combat.combatants, token).map(|r| r.id.clone());
                    if let Some(row) =
                        id.and_then(|id| c.combat.combatants.iter_mut().find(|r| r.id == id))
                    {
                        ui.label(format!("HP {}/{} · AC {}", row.hp, row.max_hp, row.ac));
                        ui.menu_button("Conditions", |ui| {
                            for (id, name) in conditions_for(system) {
                                let mut on = row.conditions.iter().any(|c| c == id);
                                if ui.checkbox(&mut on, *name).changed() {
                                    toggle_condition(&mut row.conditions, id);
                                    combat_changed = true;
                                }
                            }
                        });
                    }
                }
            });
            let mut final_label = token.label.clone();
            if label_done {
                if !label.trim().is_empty() {
                    final_label = label.trim().to_string();
                }
                self.map_editor.label_edit = None;
            } else if label != token.label {
                self.map_editor.label_edit = Some((token.id.clone(), label));
            } else {
                self.map_editor.label_edit = None;
            }
            if final_label != token.label || space != token.space || image != token.image {
                if let Some(t) = self
                    .map_data
                    .as_mut()
                    .and_then(|m| m.tokens.iter_mut().find(|t| t.id == token.id))
                {
                    t.label = final_label;
                    t.space = space;
                    t.image = image;
                }
                changed = true;
            }
            if !token.source.is_empty() {
                if let Some(c) = &self.campaign {
                    if let Ok(sheet) = read_note(&c.folder, &token.source) {
                        text = sheet;
                    }
                }
            }
        } else if let Some(pin) = map
            .pins
            .iter()
            .find(|p| Some(&p.id) == self.map_editor.selected_pin.as_ref())
        {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "Pin {}{}",
                        pin.label,
                        pin.note
                            .as_ref()
                            .map(|n| format!(" · {n}"))
                            .unwrap_or_default()
                    ))
                    .color(theme::gold()),
                );
                if let Some(note) = &pin.note {
                    if let Some(target) = self
                        .campaign
                        .as_ref()
                        .and_then(|c| resolve_note_link(c, note))
                    {
                        if ui.button("Open place").clicked() {
                            open = Some(target);
                        }
                    }
                }
                if ui.small_button("Map overview").clicked() {
                    self.map_editor.selected_pin = None;
                }
            });
            text = if map.kind.is_battle() {
                map_room(&self.note_text, &pin.heading).unwrap_or_else(|| {
                    format!(
                        "No heading yet for **{}**.",
                        if pin.heading.is_empty() {
                            &pin.label
                        } else {
                            &pin.heading
                        }
                    )
                })
            } else if let Some(note) = &pin.note {
                self.campaign
                    .as_ref()
                    .and_then(|c| {
                        let target = resolve_note_link(c, note)?;
                        read_note(&c.folder, &target).ok()
                    })
                    .unwrap_or_else(|| format!("Linked place **{note}** was not found."))
            } else {
                map_overview(&self.note_text)
            };
        } else {
            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut self.map_editor.show_notes,
                    match map.kind {
                        MapKind::Battle => "Map notes",
                        MapKind::Region => "Region map",
                        MapKind::World => "World map",
                    },
                );
            });
        }

        if changed {
            self.record_map_undo(before);
            self.commit_map();
        }
        if combat_changed {
            self.persist_combat();
        }

        if self.map_editor.show_notes
            || !selected.is_empty()
            || self.map_editor.selected_pin.is_some()
        {
            let render_path = selected
                .first()
                .filter(|t| !t.source.is_empty())
                .map(|t| t.source.clone())
                .unwrap_or(path);
            egui::ScrollArea::vertical()
                .id_salt("map-detail-notes")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if text.trim().is_empty() {
                        ui.label(egui::RichText::new("No room text yet.").color(theme::muted()));
                    } else if let Some(target) = draw_markdown(
                        ui,
                        &text,
                        self.campaign.as_ref(),
                        &render_path,
                        &mut self.textures,
                        &mut self.selected_image,
                    ) {
                        open = Some(target);
                    }
                });
        }
        open
    }

    pub(in crate::app) fn open_new_map(&mut self, image: Option<String>) {
        let Some(campaign) = &self.campaign else {
            return;
        };
        let image = image.unwrap_or_else(|| {
            campaign
                .files
                .iter()
                .filter(|f| {
                    Path::new(f)
                        .extension()
                        .map(|e| is_image_ext(&format!(".{}", e.to_string_lossy())))
                        .unwrap_or(false)
                })
                .min()
                .cloned()
                .unwrap_or_default()
        });
        let name = Path::new(&image)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        self.map_editor.new_map = Some(NewMap {
            name,
            image,
            kind: MapKind::Battle,
            error: String::new(),
        });
    }

    pub(in crate::app) fn draw_new_map(&mut self, ctx: &egui::Context) {
        if self.map_editor.new_map.is_none() {
            return;
        }
        let Some(campaign) = self.campaign.as_ref() else {
            return;
        };
        let mut images: Vec<String> = campaign
            .files
            .iter()
            .filter(|f| {
                Path::new(f)
                    .extension()
                    .map(|e| is_image_ext(&format!(".{}", e.to_string_lossy())))
                    .unwrap_or(false)
            })
            .cloned()
            .collect();
        images.sort();
        let mut close = false;
        let mut create = false;
        let mut import = false;
        let draft = self.map_editor.new_map.as_mut().unwrap();
        egui::Window::new("New map")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut draft.name);
                });
                ui.horizontal(|ui| {
                    ui.label("Image");
                    egui::ComboBox::from_id_salt("new-map-image")
                        .width(280.0)
                        .selected_text(if draft.image.is_empty() {
                            "Choose an image"
                        } else {
                            &draft.image
                        })
                        .show_ui(ui, |ui| {
                            for image in &images {
                                ui.selectable_value(&mut draft.image, image.clone(), image);
                            }
                        });
                    if ui.button("Import image…").clicked() {
                        import = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Map");
                    for k in [MapKind::Battle, MapKind::Region, MapKind::World] {
                        ui.selectable_value(&mut draft.kind, k, kind_label(k));
                    }
                });
                if !draft.error.is_empty() {
                    ui.colored_label(theme::blood(), &draft.error);
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !draft.name.trim().is_empty() && !draft.image.is_empty(),
                            egui::Button::new("Create map"),
                        )
                        .clicked()
                    {
                        create = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });

        if import {
            if let Some(file) = rfd::FileDialog::new()
                .add_filter(
                    "Images",
                    &["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg"],
                )
                .pick_file()
            {
                let folder = self.campaign.as_ref().unwrap().folder.clone();
                let maps = maps_folder(&folder);
                let art = folder.join(&maps).join("Art");
                let result = (|| -> std::io::Result<String> {
                    fs::create_dir_all(&art)?;
                    let stem = file
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    let ext = file
                        .extension()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    let mut name = format!("{stem}.{ext}");
                    let mut n = 2;
                    while art.join(&name).exists() {
                        name = format!("{stem} {n}.{ext}");
                        n += 1;
                    }
                    fs::copy(&file, art.join(&name))?;
                    Ok(format!("{maps}/Art/{name}"))
                })();
                match result {
                    Ok(rel) => {
                        self.save_map_changes();
                        self.reload_campaign();
                        let draft = self.map_editor.new_map.as_mut().unwrap();
                        draft.image = rel;
                        if draft.name.trim().is_empty() {
                            draft.name = file
                                .file_stem()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string();
                        }
                    }
                    Err(e) => {
                        self.map_editor.new_map.as_mut().unwrap().error =
                            format!("Could not import the image: {e}");
                    }
                }
            }
        }

        if create {
            let campaign = self.campaign.as_ref().unwrap();
            let draft = self.map_editor.new_map.as_mut().unwrap();
            let name: String = draft
                .name
                .trim()
                .chars()
                .map(|c| {
                    if c.is_control() || "/\\:*?\"<>|".contains(c) {
                        '-'
                    } else {
                        c
                    }
                })
                .collect();
            let name = name
                .trim_matches(|c: char| c == '.' || c.is_whitespace())
                .to_string();
            let maps = maps_folder(&campaign.folder);
            let relative = format!("{maps}/{name}.md");
            let full = campaign.folder.join(&relative);
            if name.is_empty() {
                draft.error = "Enter a name for the map.".into();
            } else if full.exists() {
                draft.error = format!("{relative} already exists.");
            } else {
                let data = MapNoteData {
                    image: draft.image.clone(),
                    kind: draft.kind,
                    ..Default::default()
                };
                let text = replace_map_fence("", &data);
                let text = format!("# {name}\n\n{text}");
                let result = fs::create_dir_all(campaign.folder.join(&maps))
                    .and_then(|_| write_note(&campaign.folder, &relative, &text));
                match result {
                    Ok(()) => {
                        self.save_map_changes();
                        self.reload_campaign();
                        self.open_file(&relative);
                        close = true;
                    }
                    Err(e) => draft.error = format!("Could not create the map: {e}"),
                }
            }
        }
        if close {
            self.map_editor.new_map = None;
        }
    }
}

fn maps_folder(folder: &Path) -> String {
    fs::read_dir(folder)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .find(|name| tableside_core::layout::canonical_folder(name) == "maps")
        .unwrap_or_else(|| "Maps".into())
}

fn bundled_portrait(label: &str) -> Option<PathBuf> {
    if label.is_empty() || label.contains('/') || label.contains('\\') || label.contains("..") {
        return None;
    }
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            roots.push(dir.join("resources"));
            roots.push(dir.join("../lib/Tableside/resources"));
        }
    }
    roots.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../resources"));
    for root in roots {
        for folder in ["srd-portraits", "npc-portraits"] {
            let path = root.join(folder).join(format!("{label}.webp"));
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}
