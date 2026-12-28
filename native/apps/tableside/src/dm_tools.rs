//! Improvise, NPC generator, and curated Links panels.

use std::time::{Duration, Instant};

use rand::Rng;
use tableside_core::dice::DiceMode;
use tableside_core::dm_tools::{self as tools, NameStyle, Portrait, SavedNpc};

use super::dm_tools;
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum DmTool {
    Improvise,
    Npc,
    Links,
}

impl DmTool {
    pub(super) const ALL: [DmTool; 3] = [Self::Npc, Self::Improvise, Self::Links];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Improvise => "Improvise",
            Self::Npc => "NPC",
            Self::Links => "Links",
        }
    }

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Improvise => "improvise",
            Self::Npc => "npc",
            Self::Links => "links",
        }
    }

    pub(super) fn from_id(id: &str) -> Option<Self> {
        match id {
            "improvise" => Some(Self::Improvise),
            "npc" | "names" => Some(Self::Npc),
            "links" => Some(Self::Links),
            _ => None,
        }
    }
}

fn random(len: usize) -> usize {
    rand::rng().random_range(0..len)
}

#[derive(Clone, PartialEq, Eq)]
struct NameKey {
    list: String,
    flavor: String,
    style: NameStyle,
}

#[derive(Clone, PartialEq, Eq)]
struct PortraitKey {
    list: String,
    style: NameStyle,
    hidden: bool,
}

pub(super) struct NpcState {
    system: Option<SystemId>,
    list_id: String,
    flavor: String,
    style: NameStyle,
    names: Vec<String>,
    selected_name: Option<String>,
    portraits: Vec<Portrait>,
    selected_portrait: Option<Portrait>,
    stat: String,
    copied: Option<String>,
    name_key: Option<NameKey>,
    portrait_key: Option<PortraitKey>,
    textures: HashMap<Portrait, Option<egui::TextureHandle>>,
    saved: Vec<SavedNpc>,
    saved_key: Option<(PathBuf, bool)>,
    saved_at: Option<Instant>,
    saved_query: String,
}

impl Default for NpcState {
    fn default() -> Self {
        Self {
            system: None,
            list_id: String::new(),
            flavor: "classic".into(),
            style: NameStyle::Any,
            names: Vec::new(),
            selected_name: None,
            portraits: Vec::new(),
            selected_portrait: None,
            stat: tools::data()
                .npc
                .stats
                .first()
                .map(|s| s.id.clone())
                .unwrap_or_default(),
            copied: None,
            name_key: None,
            portrait_key: None,
            textures: HashMap::new(),
            saved: Vec::new(),
            saved_key: None,
            saved_at: None,
            saved_query: String::new(),
        }
    }
}

impl NpcState {
    fn system(&self) -> SystemId {
        self.system.unwrap_or(SystemId::Dnd5e)
    }

    fn race(&self) -> &'static tools::NameList {
        tools::name_list(self.system(), &self.list_id)
    }

    fn roll_list(&self) -> &'static tools::NameList {
        if tools::supports_flavors(self.system()) {
            tools::flavored_list(self.race(), &self.flavor)
        } else {
            self.race()
        }
    }

    fn effective_style(&self) -> NameStyle {
        if self.roll_list().has_style_splits() {
            self.style
        } else {
            NameStyle::Any
        }
    }

    fn sync(&mut self, system: SystemId, hidden: bool) {
        if self.system != Some(system) {
            self.system = Some(system);
            self.list_id = tools::catalog(system).lists[0].id.clone();
            self.flavor = "classic".into();
            self.style = NameStyle::Any;
            self.name_key = None;
            self.portrait_key = None;
        }
        let style = self.effective_style();
        let name_key = NameKey {
            list: self.list_id.clone(),
            flavor: self.flavor.clone(),
            style,
        };
        if self.name_key.as_ref() != Some(&name_key) {
            self.roll_names();
            self.name_key = Some(name_key);
        }
        let portrait_key = PortraitKey {
            list: self.list_id.clone(),
            style,
            hidden,
        };
        if self.portrait_key.as_ref() != Some(&portrait_key) {
            self.portraits = if hidden {
                Vec::new()
            } else {
                tools::pick_portraits(&self.list_id, style, 4, &[], random)
            };
            self.selected_portrait = self.portraits.first().cloned();
            self.portrait_key = Some(portrait_key);
        }
    }

    fn roll_names(&mut self) {
        self.names = tools::pick_names(self.roll_list(), 5, self.effective_style(), random);
        self.selected_name = None;
        self.copied = None;
    }

    fn roll_portraits(&mut self) {
        self.portraits = tools::pick_portraits(
            &self.list_id,
            self.effective_style(),
            4,
            &self.portraits,
            random,
        );
        self.selected_portrait = self.portraits.first().cloned();
    }

    fn texture(&mut self, ctx: &egui::Context, portrait: &Portrait) -> Option<egui::TextureHandle> {
        if let Some(texture) = self.textures.get(portrait) {
            return texture.clone();
        }
        if self.textures.len() >= 64 {
            self.textures.clear();
        }
        let texture = portrait
            .path()
            .and_then(|path| image::open(path).ok())
            .map(|img| {
                let img = img.thumbnail(240, 320).to_rgba8();
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                );
                ctx.load_texture(
                    format!("npc-portrait/{}", portrait.relative_path()),
                    color,
                    Default::default(),
                )
            });
        self.textures.insert(portrait.clone(), texture.clone());
        texture
    }
}

pub(super) struct ToolsState {
    feet: String,
    last_roll: Option<String>,
    npc: NpcState,
}

impl Default for ToolsState {
    fn default() -> Self {
        Self {
            feet: "30".into(),
            last_roll: None,
            npc: NpcState::default(),
        }
    }
}

fn muted(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.add(egui::Label::new(egui::RichText::new(text).small().color(theme::muted())).wrap());
}

fn section(ui: &mut egui::Ui, title: &str, description: &str) {
    ui.add_space(10.0);
    theme::heading(ui, title, 16.0);
    if !description.is_empty() {
        muted(ui, description);
    }
    ui.add_space(4.0);
}

fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::raised())
        .stroke(egui::Stroke::new(1.0, theme::line()))
        .corner_radius(4)
        .inner_margin(egui::Margin::same(8))
}

fn dice_button(
    ui: &mut egui::Ui,
    expr: &str,
    label: &str,
    roll: &mut Option<(String, String, Option<String>)>,
    damage: Option<&str>,
) {
    if ui
        .add(
            egui::Button::new(egui::RichText::new(expr).small().color(theme::gold()))
                .fill(theme::bg())
                .stroke(egui::Stroke::new(1.0, theme::line())),
        )
        .on_hover_text(format!("Roll {expr}"))
        .clicked()
    {
        *roll = Some((
            expr.to_string(),
            label.to_string(),
            damage.map(str::to_string),
        ));
    }
}

fn table_headers(ui: &mut egui::Ui, headers: &[&str]) {
    for header in headers {
        ui.label(
            egui::RichText::new(header.to_uppercase())
                .size(10.0)
                .color(theme::muted()),
        );
    }
    ui.end_row();
}

fn grid(ui: &mut egui::Ui, id: &str, headers: &[&str], add: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::horizontal()
        .id_salt((id, "horizontal"))
        .show(ui, |ui| {
            egui::Grid::new(id)
                .num_columns(headers.len())
                .striped(true)
                .spacing([6.0, 6.0])
                .show(ui, |ui| {
                    table_headers(ui, headers);
                    add(ui);
                });
        });
}

fn combo(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    value: &mut String,
    options: &[(String, String)],
) {
    ui.label(
        egui::RichText::new(label.to_uppercase())
            .size(11.0)
            .color(theme::muted()),
    );
    let selected = options
        .iter()
        .find(|(key, _)| key == value)
        .map(|(_, text)| text.as_str())
        .unwrap_or("");
    egui::ComboBox::from_id_salt(id)
        .width(ui.available_width())
        .selected_text(selected)
        .show_ui(ui, |ui| {
            for (key, text) in options {
                ui.selectable_value(value, key.clone(), text);
            }
        });
    ui.add_space(3.0);
}

enum NpcAction {
    Create(String),
    Open(String),
    Show { portrait: String, name: String },
}

impl DmApp {
    pub(super) fn toggle_dm_tool(&mut self, tool: dm_tools::DmTool) {
        if self.show_right && self.right == RightPanel::Tool(tool) {
            self.show_right = false;
        } else {
            self.right = RightPanel::Tool(tool);
            self.show_right = true;
            self.dm_tools.npc.saved_at = None;
        }
    }

    pub(super) fn draw_dm_tool_header(&mut self, ui: &mut egui::Ui) {
        for tool in DmTool::ALL {
            let selected = self.show_right && self.right == RightPanel::Tool(tool);
            if ui.selectable_label(selected, tool.label()).clicked() {
                self.toggle_dm_tool(tool);
            }
        }
    }

    pub(super) fn draw_dm_tool(&mut self, ui: &mut egui::Ui, tool: DmTool) {
        ui.horizontal(|ui| {
            theme::heading(ui, tool.label(), 18.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Close").clicked() {
                    self.show_right = false;
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            if ui.selectable_label(false, "Lookup").clicked() {
                self.right = RightPanel::Lookup;
            }
            for tab in DmTool::ALL {
                if ui.selectable_label(tab == tool, tab.label()).clicked() {
                    self.right = RightPanel::Tool(tab);
                }
            }
        });
        ui.separator();
        match tool {
            DmTool::Improvise => self.draw_improvise(ui),
            DmTool::Npc => self.draw_npc_generator(ui),
            DmTool::Links => self.draw_curated_links(ui),
        }
    }

    fn improvise_roll(&mut self, expr: &str, label: &str, damage: Option<&str>) {
        let mut source = format!("Improvise · {label}");
        if let Some(damage) = damage {
            source.push_str(&format!(" · {damage}"));
        }
        self.roll_with(expr, DiceMode::Normal, &source, true);
        self.dm_tools.last_roll = self.dice_log.first().cloned();
    }

    fn draw_improvise(&mut self, ui: &mut egui::Ui) {
        let data = &tools::data().improvise;
        let mut roll = None;
        if let Some(last) = &self.dm_tools.last_roll {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(egui::RichText::new(last).color(theme::gold())).wrap());
            });
        }
        egui::ScrollArea::vertical()
            .id_salt("improvise-panel")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                muted(
                    ui,
                    "D&D 5e (2024) — quick numbers at the table. Click dice to roll.",
                );
                section(
                    ui,
                    "Healing potions",
                    "Drink as a Bonus Action. Average is the typical roll.",
                );
                grid(
                    ui,
                    "improvise-potions",
                    &["Potion", "Rarity", "Heal", "Avg"],
                    |ui| {
                        for potion in &data.potions {
                            let name = potion.short_name();
                            ui.label(&name);
                            ui.label(&potion.rarity);
                            dice_button(
                                ui,
                                &potion.dice,
                                &format!("{name} potion"),
                                &mut roll,
                                None,
                            );
                            ui.label(potion.average.to_string());
                            ui.end_row();
                        }
                    },
                );

                section(
                    ui,
                    "Improvised damage",
                    "When a hazard has no printed damage, pick a d10 step.",
                );
                let width = (ui.available_width() - 125.0).max(120.0);
                grid(
                    ui,
                    "improvise-damage",
                    &["Dice", "Avg", "When"],
                    |ui| {
                        for row in &data.damage {
                            dice_button(ui, &row.dice, "Improvised damage", &mut roll, None);
                            ui.label(row.average.to_string());
                            ui.scope(|ui| {
                                ui.set_width(width);
                                ui.add(egui::Label::new(&row.cue).wrap());
                            });
                            ui.end_row();
                        }
                    },
                );

                section(
                    ui,
                    "How hard is that?",
                    "Setback stings. Dangerous can drop someone already hurt. Deadly can drop a full-HP character of that level.",
                );
                grid(
                    ui,
                    "improvise-severity",
                    &["Level", "Setback", "Dangerous", "Deadly"],
                    |ui| {
                        for row in &data.severity {
                            ui.label(&row.levels);
                            for (expr, kind) in [
                                (&row.setback, "Setback"),
                                (&row.dangerous, "Dangerous"),
                                (&row.deadly, "Deadly"),
                            ] {
                                dice_button(
                                    ui,
                                    expr,
                                    &format!("{kind} L{}", row.levels),
                                    &mut roll,
                                    None,
                                );
                            }
                            ui.end_row();
                        }
                    },
                );

                section(
                    ui,
                    "Falling",
                    &format!(
                        "1d6 bludgeoning per 10 feet, maximum {}d6.",
                        data.falling_max
                    ),
                );
                let label = ui.label("Fall distance (ft)");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.dm_tools.feet)
                            .desired_width((ui.available_width() - 64.0).max(60.0)),
                    )
                    .labelled_by(label.id);
                    for (text, delta) in [("−", -5.0), ("+", 5.0)] {
                        if ui.small_button(text).clicked() {
                            let current = self.dm_tools.feet.trim().parse::<f64>().unwrap_or(0.0);
                            let current = if current.is_finite() { current } else { 0.0 };
                            self.dm_tools.feet = (current + delta).max(0.0).to_string();
                        }
                    }
                });
                let calc = tools::falling_damage(&self.dm_tools.feet);
                if calc.feet > 0.0 && calc.dice_count == 0 {
                    muted(ui, "Less than 10 feet — no falling damage by the book.");
                }
                if !calc.expr.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        let cap = if calc.capped {
                            format!(" (capped at {}d6)", data.falling_max)
                        } else {
                            String::new()
                        };
                        ui.label(format!(
                            "{} ft → {} bludgeoning{cap}",
                            calc.feet, calc.expr
                        ));
                        if ui.button(format!("Roll {}", calc.expr)).clicked() {
                            roll = Some((
                                calc.expr.clone(),
                                format!("Falling {} ft", calc.feet),
                                Some("Bludgeoning".into()),
                            ));
                        }
                    });
                }
            });
        if let Some((expr, label, damage)) = roll {
            self.improvise_roll(&expr, &label, damage.as_deref());
        }
    }

    fn preserve_before_npc_navigation(&mut self) -> bool {
        if !self.preserve_unsaved() {
            return false;
        }
        if self.map_editor.dirty {
            self.save_map_changes();
            if self.map_editor.dirty {
                return false;
            }
        }
        true
    }

    fn create_generated_npc(&mut self, name: &str) {
        if self.campaign.is_none() {
            self.status = "Open a campaign first.".into();
            return;
        }
        let hidden = self.console.prefs["hideNpcPortraits"]
            .as_bool()
            .unwrap_or(false);
        let portrait = if hidden {
            None
        } else {
            self.dm_tools.npc.selected_portrait.clone()
        };
        if !hidden && portrait.is_none() {
            return;
        }
        if !self.preserve_before_npc_navigation() {
            return;
        }
        let Some(campaign) = &self.campaign else {
            return;
        };
        let npc = &self.dm_tools.npc;
        let stat = (campaign.system == SystemId::Dnd5e).then_some(npc.stat.as_str());
        match tools::create_npc(campaign, name, &npc.race().label, stat, portrait.as_ref()) {
            Ok(path) => {
                self.reload_campaign();
                self.open_file(&path);
                self.show_web = false;
                self.dm_tools.npc.saved_at = None;
                self.status = format!("Created {path}.");
            }
            Err(error) => self.status = format!("Could not create the NPC: {error}"),
        }
    }

    fn show_npc_portrait(&mut self, portrait: &str, name: &str) {
        let Some(campaign) = &self.campaign else {
            return;
        };
        match tableside_core::files::checked_path(&campaign.folder, portrait) {
            Ok(path) if path.is_file() => {}
            _ => {
                self.status = format!("Could not find the portrait for {name}.");
                return;
            }
        }
        {
            let mut player = self.player.lock();
            player.image_src = Some(tabledm_file_url(portrait));
            player.image_title = name.to_string();
            player.map_view = None;
            player.crawl = None;
            player.dice = None;
            player.clear_scenes();
            self.host.set_player_state(player.clone());
        }
        self.shown_map = None;
        self.show_tv = true;
        self.status = format!("Showing {name} to players.");
    }

    fn draw_npc_generator(&mut self, ui: &mut egui::Ui) {
        let system = self
            .campaign
            .as_ref()
            .map(|c| c.system)
            .unwrap_or(SystemId::Dnd5e);
        let mut hidden = self.console.prefs["hideNpcPortraits"]
            .as_bool()
            .unwrap_or(false);
        self.dm_tools.npc.sync(system, hidden);

        if let Some(campaign) = &self.campaign {
            let key = (campaign.folder.clone(), hidden);
            let npc = &mut self.dm_tools.npc;
            if npc.saved_key.as_ref() != Some(&key)
                || npc
                    .saved_at
                    .is_none_or(|at| at.elapsed() >= Duration::from_secs(2))
            {
                npc.saved = tools::saved_npcs(campaign, hidden);
                npc.saved_key = Some(key);
                npc.saved_at = Some(Instant::now());
            }
        } else {
            self.dm_tools.npc.saved.clear();
            self.dm_tools.npc.saved_key = None;
        }

        let can_create = self.campaign.is_some();
        let mut action = None;
        let mut hide_changed = false;
        let data = &tools::data().npc;
        let npc = &mut self.dm_tools.npc;

        egui::ScrollArea::vertical()
            .id_salt("npc-generator-panel")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let catalog = tools::catalog(system);
                let lists: Vec<_> = catalog
                    .lists
                    .iter()
                    .map(|l| (l.id.clone(), l.label.clone()))
                    .collect();
                combo(
                    ui,
                    "npc-list",
                    &catalog.picker_label,
                    &mut npc.list_id,
                    &lists,
                );
                if tools::supports_flavors(system) {
                    let flavors: Vec<_> = data
                        .flavor_options
                        .iter()
                        .map(|f| (f.id.clone(), f.label.clone()))
                        .collect();
                    combo(
                        ui,
                        "npc-flavor",
                        "Name flavor",
                        &mut npc.flavor,
                        &flavors,
                    );
                }
                if npc.roll_list().has_style_splits() {
                    ui.label(
                        egui::RichText::new("STYLE")
                            .size(11.0)
                            .color(theme::muted()),
                    );
                    egui::ComboBox::from_id_salt("npc-style")
                        .width(ui.available_width())
                        .selected_text(npc.style.label())
                        .show_ui(ui, |ui| {
                            for style in NameStyle::ALL {
                                ui.selectable_value(&mut npc.style, style, style.label());
                            }
                        });
                    ui.add_space(3.0);
                }
                if system == SystemId::Dnd5e {
                    let stats: Vec<_> = data
                        .stats
                        .iter()
                        .map(|s| (s.id.clone(), format!("{} ({})", s.label, s.hint)))
                        .collect();
                    combo(ui, "npc-stat", "Stat block", &mut npc.stat, &stats);
                }
                if ui.checkbox(&mut hidden, "Hide bundled artwork here").changed() {
                    hide_changed = true;
                }
                muted(
                    ui,
                    "Same as Help & settings → Settings → Artwork. Hides AI picks, Lookup SRD art, and bundled sheet portraits.",
                );
                npc.sync(system, hidden);
                ui.add_space(4.0);
                if ui.button("Roll names").clicked() {
                    npc.roll_names();
                }
                ui.separator();

                for (index, name) in npc.names.clone().iter().enumerate() {
                    ui.push_id(("generated-npc", index), |ui| {
                        let selected = npc.selected_name.as_ref() == Some(name);
                        let mut frame = card();
                        if selected {
                            frame = frame.stroke(egui::Stroke::new(1.0, theme::gold()));
                        }
                        frame.show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            if ui
                                .add(
                                    egui::Label::new(
                                        egui::RichText::new(name)
                                            .family(theme::display())
                                            .size(16.0)
                                            .color(theme::gold()),
                                    )
                                    .sense(Sense::click()),
                                )
                                .clicked()
                            {
                                npc.selected_name = Some(name.clone());
                            }
                            ui.horizontal_wrapped(|ui| {
                                let copied = npc.copied.as_ref() == Some(name);
                                if ui
                                    .small_button(if copied { "Copied" } else { "Copy" })
                                    .clicked()
                                {
                                    ui.ctx().copy_text(name.clone());
                                    npc.copied = Some(name.clone());
                                }
                                let enabled =
                                    can_create && (hidden || npc.selected_portrait.is_some());
                                let response = ui
                                    .add_enabled(enabled, egui::Button::new("New NPC…").small())
                                    .on_hover_text("Create an NPCs/ sheet with this name")
                                    .on_disabled_hover_text(if can_create {
                                        "Select a portrait first"
                                    } else {
                                        "Open a campaign first"
                                    });
                                if response.clicked() {
                                    action = Some(NpcAction::Create(name.clone()));
                                }
                            });
                        });
                    });
                    ui.add_space(3.0);
                }

                if !hidden {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new("AI PORTRAIT PICKS")
                                .size(11.0)
                                .color(theme::muted()),
                        );
                        if ui.small_button("Reroll portraits").clicked() {
                            npc.roll_portraits();
                        }
                    });
                    muted(
                        ui,
                        "Bundled AI-generated art — swap later on the sheet if you prefer.",
                    );
                    let portraits = npc.portraits.clone();
                    let gap = 6.0;
                    let width = ((ui.available_width() - gap * 3.0 - 16.0) / 4.0).max(30.0);
                    let size = Vec2::new(width, width * 4.0 / 3.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for portrait in portraits {
                            let selected = npc.selected_portrait.as_ref() == Some(&portrait);
                            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                            ui.painter().rect_filled(rect, 3.0, theme::raised());
                            if let Some(texture) = npc.texture(ui.ctx(), &portrait) {
                                let tex = texture.resolution_vec2();
                                let target = size.x / size.y;
                                let source = tex.x / tex.y;
                                let uv = if source > target {
                                    let fraction = target / source;
                                    Rect::from_min_max(
                                        Pos2::new((1.0 - fraction) / 2.0, 0.0),
                                        Pos2::new((1.0 + fraction) / 2.0, 1.0),
                                    )
                                } else {
                                    let fraction = source / target;
                                    Rect::from_min_max(
                                        Pos2::new(0.0, (1.0 - fraction) / 2.0),
                                        Pos2::new(1.0, (1.0 + fraction) / 2.0),
                                    )
                                };
                                ui.painter().image(texture.id(), rect, uv, Color32::WHITE);
                            } else {
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "Missing",
                                    egui::FontId::proportional(10.0),
                                    theme::muted(),
                                );
                            }
                            ui.painter().rect_stroke(
                                rect,
                                3.0,
                                egui::Stroke::new(
                                    if selected { 2.0 } else { 1.0 },
                                    if selected {
                                        theme::gold()
                                    } else {
                                        theme::line()
                                    },
                                ),
                                egui::StrokeKind::Inside,
                            );
                            let response = response.on_hover_text(format!(
                                "{} {} {}",
                                portrait.race, portrait.gender, portrait.id
                            ));
                            if response.clicked() {
                                npc.selected_portrait = Some(portrait);
                            }
                        }
                    });
                }

                if can_create && !npc.saved.is_empty() {
                    ui.add_space(8.0);
                    ui.separator();
                    egui::CollapsingHeader::new(format!("Saved NPCs ({})", npc.saved.len()))
                        .id_salt("saved-npcs")
                        .default_open(true)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut npc.saved_query)
                                    .hint_text("Search NPCs")
                                    .desired_width(f32::INFINITY),
                            );
                            let query = npc.saved_query.trim().to_lowercase();
                            for saved in &npc.saved {
                                if !query.is_empty()
                                    && !saved.name.to_lowercase().contains(&query)
                                {
                                    continue;
                                }
                                ui.push_id(&saved.note, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        if ui
                                            .link(&saved.name)
                                            .on_hover_text(&saved.note)
                                            .clicked()
                                        {
                                            action = Some(NpcAction::Open(saved.note.clone()));
                                        }
                                        if let Some(portrait) = &saved.portrait {
                                            if ui
                                                .small_button("Show to players")
                                                .on_hover_text(format!(
                                                    "Show {} on the player TV",
                                                    saved.name
                                                ))
                                                .clicked()
                                            {
                                                action = Some(NpcAction::Show {
                                                    portrait: portrait.clone(),
                                                    name: saved.name.clone(),
                                                });
                                            }
                                        }
                                    });
                                });
                            }
                        });
                }
            });

        if hide_changed {
            self.set_pref("hideNpcPortraits", serde_json::json!(hidden));
            ui.ctx().request_repaint();
        }
        match action {
            Some(NpcAction::Create(name)) => self.create_generated_npc(&name),
            Some(NpcAction::Open(path)) => {
                if self.preserve_before_npc_navigation() {
                    self.open_file(&path);
                    self.show_web = false;
                }
            }
            Some(NpcAction::Show { portrait, name }) => self.show_npc_portrait(&portrait, &name),
            None => {}
        }
    }

    fn draw_curated_links(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("curated-links-panel")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                muted(
                    ui,
                    "Curated sites for prep and running D&D at the table — rules, maps, art, advice, generators, music, and tables. Links open in your browser; Tableside does not embed or track them.",
                );
                for category in &tools::data().links {
                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new(category.title.to_uppercase())
                            .size(11.0)
                            .family(theme::bold())
                            .color(theme::gold()),
                    );
                    ui.add_space(3.0);
                    for link in &category.links {
                        card().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let url = tools::external_url(&link.url);
                            let response = ui
                                .add(
                                    egui::Label::new(
                                        egui::RichText::new(&link.title)
                                            .family(theme::bold())
                                            .color(theme::gold()),
                                    )
                                    .wrap()
                                    .sense(Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(&link.url);
                            if response.clicked() {
                                if let Some(url) = url {
                                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                                } else {
                                    self.status = "This link cannot be opened.".into();
                                }
                            }
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&link.blurb)
                                        .size(12.0)
                                        .color(theme::ink()),
                                )
                                .wrap(),
                            );
                        });
                        ui.add_space(3.0);
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn npc_state_follows_system_flavor_and_artwork_settings() {
        let mut npc = NpcState::default();
        npc.sync(SystemId::Dnd5e, false);
        assert_eq!(npc.names.len(), 5);
        assert_eq!(npc.portraits.len(), 4);

        let portraits = npc.portraits.clone();
        npc.flavor = "norse".into();
        npc.sync(SystemId::Dnd5e, false);
        let norse = tools::name_combinations(npc.roll_list(), NameStyle::Any);
        assert!(npc.names.iter().all(|n| norse.contains(n)));
        assert_eq!(npc.race().label, "Human");
        assert_eq!(npc.portraits, portraits);

        npc.list_id = "elf".into();
        npc.style = NameStyle::Feminine;
        npc.sync(SystemId::Dnd5e, false);
        assert!(npc
            .portraits
            .iter()
            .all(|p| p.race == "elf" && p.gender == "feminine"));

        npc.sync(SystemId::Dnd5e, true);
        assert!(npc.portraits.is_empty());
        assert!(npc.selected_portrait.is_none());
        npc.sync(SystemId::Dnd5e, false);
        assert_eq!(npc.portraits.len(), 4);

        npc.sync(SystemId::V5, false);
        assert_eq!(npc.flavor, "classic");
        assert_eq!(npc.style, NameStyle::Any);
        assert_eq!(npc.list_id, "english");
        assert!(npc.portraits.iter().all(|p| p.race == "other"));

        npc.sync(SystemId::Pf2e, false);
        assert!(npc.names.len() == 5);
        assert_eq!(tools::catalog(npc.system()).picker_label, "Ancestry");
    }

    #[test]
    fn tool_ids_match_saved_electron_settings() {
        for tool in DmTool::ALL {
            assert_eq!(DmTool::from_id(tool.id()), Some(tool));
        }
        assert_eq!(DmTool::from_id("names"), Some(DmTool::Npc));
        assert_eq!(DmTool::from_id("lookup"), None);
    }
}
