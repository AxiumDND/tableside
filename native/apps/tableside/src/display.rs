use super::music::{active_scene, clean_ref, field, flag, SceneAudio};
use super::*;
use tableside_core::audio::{is_audio_path, DICE_MANY, DICE_ONE, DICE_TWO, HOURGLASS_CHIME};
use tableside_core::crawl::{crawl_end_at, crawl_music_delay};
use tableside_core::scenes::SceneBlock;

#[derive(Default)]
pub(super) struct DisplayUi {
    gallery_changed: Option<i64>,
    pub(super) fullscreen: Option<bool>,
    pub(super) monitor: Option<usize>,
    pub(super) windows: super::window_state::WindowState,
}

pub(crate) fn legend_duration(title: &str, body: &str) -> i64 {
    let words = format!("{title} {body}").split_whitespace().count().max(1) as i64;
    (words * 340).clamp(24_000, 88_000)
}

fn image_name(rel: &str) -> String {
    Path::new(rel)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Art")
        .to_string()
}

pub(super) fn dice_sound(count: usize) -> &'static str {
    match count {
        0 | 1 => DICE_ONE,
        2 => DICE_TWO,
        _ => DICE_MANY,
    }
}

impl DmApp {
    fn publish_player(&self) {
        self.host.set_player_state(self.player.lock().clone());
    }

    pub(super) fn play_demo_audio(&mut self) {
        if let Some(playlist) = self.audio_lib.music.first().cloned() {
            self.play_playlist_track(&playlist.id, 0);
        }
        let sfx = self
            .audio_lib
            .sfx
            .iter()
            .flat_map(|p| p.tracks.iter())
            .find(|t| !t.relative_path.starts_with("builtin:"))
            .or_else(|| {
                self.audio_lib
                    .sfx
                    .iter()
                    .flat_map(|p| p.tracks.iter())
                    .next()
            })
            .cloned();
        if let Some(track) = sfx {
            self.trigger_sfx(&track.relative_path, true);
        }
        self.publish_mixer();
        self.right = RightPanel::Music;
    }

    pub(super) fn play_crawl(&mut self) {
        self.play_crawl_at(0);
    }

    pub(super) fn play_crawl_at(&mut self, index: usize) {
        let Some((block, details)) = tableside_core::crawl::extract_crawls(&self.note_text)
            .into_iter()
            .nth(index)
        else {
            return;
        };
        let resolve = |name: &Option<String>| -> Option<String> {
            let campaign = self.campaign.as_ref()?;
            let note = self.open_path.as_ref()?;
            resolve_scene_image(campaign, note, name.as_ref()?).map(|rel| tabledm_file_url(&rel))
        };
        let logo_src = resolve(&details.logo);
        let end_src = resolve(&details.end);
        let now = now_ms();
        let delay = crawl_music_delay(details.preface.as_deref());
        let mut audio = SceneAudio::new("crawl", true);
        audio.music = details
            .music
            .as_deref()
            .and_then(|m| self.resolve_audio_ref(m));
        audio.music_at = now + delay;
        audio.music_end = Some(now + delay + 92_000);
        {
            let mut player = self.player.lock();
            player.clear_scenes();
            player.crawl = Some(PlayerCrawl {
                title: block.title,
                body: block.body,
                started_at: now,
                preface: details.preface,
                logo_src,
                end_src,
            });
            self.host.set_player_state(player.clone());
        }
        self.begin_scene_audio(audio);
        self.show_tv = true;
    }

    pub(super) fn start_hourglass(&mut self, duration_ms: i64) {
        {
            let mut player = self.player.lock();
            player.hourglass = Some(PlayerHourglass {
                duration_ms,
                remaining_ms: duration_ms,
                running: true,
            });
        }
        self.hourglass_until = Some(now_ms() + duration_ms);
        self.publish_player();
        self.show_tv = true;
    }

    pub(super) fn toggle_hourglass(&mut self) {
        let now = now_ms();
        {
            let mut player = self.player.lock();
            let Some(glass) = player.hourglass.as_mut() else {
                return;
            };
            if glass.running {
                glass.remaining_ms = self
                    .hourglass_until
                    .map(|until| (until - now).max(0))
                    .unwrap_or(glass.remaining_ms);
                glass.running = false;
                self.hourglass_until = None;
            } else if glass.remaining_ms > 0 {
                glass.running = true;
                self.hourglass_until = Some(now + glass.remaining_ms);
            }
        }
        self.publish_player();
    }

    pub(super) fn roll_box_of_doom(&mut self) {
        let d20 = (rand::random::<u8>() % 20 + 1) as i32;
        {
            let mut player = self.player.lock();
            player.box_of_doom = Some(PlayerBoxOfDoom {
                dc: 15,
                modifier: 0,
                d20: Some(d20),
                total: Some(d20),
                success: Some(d20 >= 15),
                label: "Box of Doom".into(),
                started_at: now_ms(),
                second_d20: None,
            });
        }
        self.publish_player();
        if super::combat_panel::dice_sound_enabled(&self.console.prefs) {
            self.trigger_sfx(DICE_ONE, false);
        }
        self.show_tv = true;
    }

    pub(super) fn show_demo_phone(&mut self) {
        let photo = self.campaign.as_ref().and_then(|campaign| {
            campaign
                .files
                .iter()
                .find(|file| file.ends_with("Bren Oak.webp"))
                .cloned()
                .map(|rel| tabledm_file_url(&rel))
        });
        {
            let mut player = self.player.lock();
            player.crawl = None;
            player.clear_scenes();
            player.phone = Some(PlayerPhone {
                title: "Bren Oak".into(),
                photo_src: photo,
                answered: false,
            });
        }
        self.publish_player();
        let mut audio = SceneAudio::new("phone", true);
        audio.loop_path = Some(tableside_core::audio::PHONE_RING.into());
        self.begin_scene_audio(audio);
        self.show_tv = true;
    }

    pub(super) fn play_scene(&mut self, kind: &str) {
        let Some(campaign) = self.campaign.clone() else {
            return;
        };
        let Some(path) = self.open_path.clone() else {
            return;
        };
        let Some(scene) = extract_scenes(&self.note_text)
            .into_iter()
            .find(|scene| scene.kind == kind)
        else {
            if kind == "phone" {
                self.show_demo_phone();
            }
            return;
        };
        self.play_scene_block(&campaign, &path, scene);
    }

    pub(super) fn play_scene_block(&mut self, campaign: &Campaign, path: &str, scene: SceneBlock) {
        if scene.kind == "legend"
            && !tableside_core::settings::legend_play_enabled(&self.console_theme())
        {
            self.status = "Classic, Light, or Vampire look required".into();
            return;
        }
        if !tableside_core::scenes::scene_can_play(&scene) {
            self.status = match scene.kind.as_str() {
                "gallery" => "Add at least one image".into(),
                "video" => "Pick a video file".into(),
                "phone" => "Pick an NPC".into(),
                _ => self.status.clone(),
            };
            return;
        }
        let kind = scene.kind.as_str();
        let now = now_ms();
        let image = |name: &str| -> Option<String> {
            resolve_map_image(campaign, path, name).map(|rel| tabledm_file_url(&rel))
        };
        let embeds = scene_images(&scene);
        let mut audio = SceneAudio::new(kind, matches!(kind, "legend" | "phone" | "hyperspace"));
        let mut player = self.player.lock().clone();
        player.crawl = None;
        player.clear_scenes();
        match kind {
            "legend" => {
                let body = tableside_core::scenes::legend_plain_text(&scene.lines.join("\n"));
                let delay = 1500;
                audio.music = field(&scene, &["music", "legend music", "theme"])
                    .and_then(|m| self.resolve_audio_ref(&m));
                audio.music_at = now + delay;
                audio.music_end = Some(now + 2000 + legend_duration(&scene.title, &body));
                player.legend = Some(PlayerLegend {
                    title: scene.title.clone(),
                    body,
                    look: tableside_core::scenes::legend_look(&scene).into(),
                    started_at: now,
                    end_src: field(&scene, &["end", "end image", "finale"])
                        .and_then(|name| resolve_scene_image(campaign, path, &name))
                        .map(|rel| tabledm_file_url(&rel)),
                });
            }
            "gallery" => {
                let mut refs = embeds.clone();
                for line in &scene.lines {
                    let mut rest = line.as_str();
                    while let Some(start) = rest.find("![") {
                        rest = &rest[start + 2..];
                        if let Some(mid) = rest.find("](") {
                            let after = &rest[mid + 2..];
                            if let Some(end) = after.find(')') {
                                refs.push(after[..end].trim_matches(['<', '>']).to_string());
                                rest = &after[end + 1..];
                            }
                        } else {
                            break;
                        }
                    }
                }
                let slides: Vec<_> = refs
                    .into_iter()
                    .filter_map(|name| {
                        resolve_scene_image(campaign, path, &name).map(|rel| PlayerGallerySlide {
                            label: tableside_core::remote_images::url_for_path(Path::new(&rel))
                                .map(|url| {
                                    let parsed = url.split(['?', '#']).next().unwrap_or(&url);
                                    image_name(parsed)
                                })
                                .unwrap_or_else(|| image_name(&rel)),
                            src: tabledm_file_url(&rel),
                        })
                    })
                    .collect();
                if let Some(first) = slides.first() {
                    player.image_src = Some(first.src.clone());
                    player.image_title = first.label.clone();
                    player.map_view = None;
                    self.shown_map = None;
                }
                let interval = field(&scene, &["interval", "auto", "delay", "seconds"])
                    .and_then(|v| {
                        let v = v.to_lowercase();
                        let v = v
                            .trim_end_matches("seconds")
                            .trim_end_matches("sec")
                            .trim_end_matches('s')
                            .trim()
                            .to_string();
                        v.parse::<f32>().ok()
                    })
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .map(|v| (v.round() as u32).clamp(1, 120))
                    .unwrap_or(0);
                let raw_loop = raw_field(&scene, &["loop", "repeat", "cycle"]);
                player.gallery = Some(PlayerGallery {
                    title: scene.title.clone(),
                    slides,
                    index: 0,
                    interval_sec: interval,
                    no_loop: !flag(raw_loop, true),
                    show_title: flag(
                        raw_field(
                            &scene,
                            &[
                                "showtitle",
                                "show-title",
                                "show_title",
                                "title-on-player",
                                "title_on_player",
                                "player-title",
                            ],
                        ),
                        false,
                    ),
                });
                self.display_ui.gallery_changed = Some(now);
            }
            "video" => {
                let reference =
                    field(&scene, &["video", "clip", "file"]).or_else(|| embeds.first().cloned());
                let src = reference
                    .and_then(|name| resolve_campaign_media(campaign, &name))
                    .unwrap_or_default();
                let muted = flag(raw_field(&scene, &["mute", "muted", "silent"]), false);
                if !muted && !src.is_empty() {
                    audio = SceneAudio::new("video", true);
                    audio.video = Some(campaign.folder.join(&src));
                }
                self.video.stop();
                player.video = Some(PlayerVideo {
                    title: if scene.title.is_empty() {
                        "Video".into()
                    } else {
                        scene.title.clone()
                    },
                    src,
                    muted,
                });
            }
            "phone" => {
                let npc = field(&scene, &["npc", "caller", "from"]).or_else(|| {
                    scene.lines.iter().find_map(|line| {
                        let start = line.find("[[")?;
                        if start > 0 && line.as_bytes()[start - 1] == b'!' {
                            return None;
                        }
                        let end = line[start + 2..].find("]]")? + start + 2;
                        Some(line[start + 2..end].split('|').next()?.to_string())
                    })
                });
                let npc_note = npc
                    .as_deref()
                    .or_else(|| (!scene.title.is_empty()).then_some(scene.title.as_str()))
                    .and_then(|name| resolve_note_link(campaign, name));
                let mut photo_refs = embeds.clone();
                for line in &scene.lines {
                    let mut rest = line.as_str();
                    while let Some(start) = rest.find("![") {
                        rest = &rest[start + 2..];
                        if let Some(mid) = rest.find("](") {
                            let after = &rest[mid + 2..];
                            if let Some(end) = after.find(')') {
                                photo_refs
                                    .push(after[..end].trim_matches(['<', '>']).trim().to_string());
                                rest = &after[end + 1..];
                            } else {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                }
                let direct = photo_refs.iter().find(|name| !is_audio_path(name));
                let photo_src = direct
                    .and_then(|name| {
                        resolve_scene_image(campaign, path, name).map(|rel| tabledm_file_url(&rel))
                    })
                    .or_else(|| {
                        let note = npc_note.as_ref()?;
                        let text = read_note(&campaign.folder, note).ok()?;
                        let hide = theme::hide_bundled();
                        if hide && tableside_core::files::has_bundled_portrait(&text) {
                            return None;
                        }
                        tableside_core::artwork::portrait_for_note(campaign, note, &text, hide)
                            .or_else(|| {
                                tableside_core::artwork::explicit_image(campaign, note, &text)
                            })
                            .map(|rel| tabledm_file_url(&rel))
                    });
                let title = if !scene.title.is_empty() {
                    scene.title.clone()
                } else if let Some(npc) = npc {
                    npc.rsplit('/').next().unwrap_or(&npc).to_string()
                } else {
                    scene_body(&scene)
                };
                let ring_setting = raw_field(&scene, &["ring", "ringtone", "tone", "sound"]);
                audio.loop_path = match ring_setting {
                    Some(value) => clean_ref(&value).and_then(|v| self.resolve_audio_ref(&v)),
                    None => Some(
                        embeds
                            .iter()
                            .find(|name| is_audio_path(name))
                            .and_then(|name| self.resolve_audio_ref(name))
                            .unwrap_or_else(|| tableside_core::audio::PHONE_RING.into()),
                    ),
                };
                player.phone = Some(PlayerPhone {
                    title,
                    photo_src,
                    answered: false,
                });
            }
            "hyperspace" => {
                let images: Vec<String> = embeds
                    .iter()
                    .filter(|name| !is_audio_path(name))
                    .cloned()
                    .collect();
                let ship_field = raw_field(&scene, &["ship", "vessel", "craft"]);
                let planet_field = raw_field(
                    &scene,
                    &["planet", "world", "arrival", "dest", "destination"],
                );
                let ship = match &ship_field {
                    Some(v) => clean_ref(v),
                    None => images.first().cloned(),
                };
                let planet = match &planet_field {
                    Some(v) => clean_ref(v),
                    None if ship_field.as_deref().and_then(clean_ref).is_some() => {
                        images.first().cloned()
                    }
                    None => images.get(1).cloned(),
                };
                let sound =
                    |keys: &[&str]| field(&scene, keys).and_then(|v| self.resolve_audio_ref(&v));
                audio.enter = sound(&["enter", "entersound", "jumpsound", "whoosh"]);
                audio.enter_at = now + 1600;
                audio.loop_path =
                    sound(&["loop", "ambient", "ambience", "cruise", "insound", "in"]);
                audio.loop_at = now + 4400;
                audio.exit = sound(&["exit", "exitsound", "arrivesound"]);
                player.hyperspace = Some(PlayerHyperspace {
                    title: if scene.title.is_empty() {
                        "Hyperspace".into()
                    } else {
                        scene.title.clone()
                    },
                    ship_src: ship.as_deref().and_then(image).or_else(|| {
                        tableside_core::artwork::default_hyperspace(false)
                            .map(|p| tabledm_file_url(&p))
                    }),
                    planet_src: planet.as_deref().and_then(image).or_else(|| {
                        tableside_core::artwork::default_hyperspace(true)
                            .map(|p| tabledm_file_url(&p))
                    }),
                    started_at: now,
                    arrived_at: None,
                });
            }
            _ => return,
        }
        *self.player.lock() = player;
        self.publish_player();
        self.begin_scene_audio(audio);
        self.show_tv = true;
    }

    pub(super) fn advance_gallery(&mut self, delta: isize) {
        {
            let mut player = self.player.lock();
            if player.scene_fade.is_some() {
                return;
            }
            let Some(gallery) = player.gallery.as_mut() else {
                return;
            };
            if gallery.slides.is_empty() {
                return;
            }
            let len = gallery.slides.len() as isize;
            let next = gallery.index as isize + delta;
            if gallery.no_loop && (next < 0 || next >= len) {
                return;
            }
            gallery.index = next.rem_euclid(len) as usize;
            let slide = gallery.slides.get(gallery.index).cloned();
            if let Some(slide) = slide {
                player.image_src = Some(slide.src);
                player.image_title = slide.label;
            }
        }
        self.display_ui.gallery_changed = Some(now_ms());
        self.publish_player();
    }

    pub(super) fn stop_scene(&mut self) {
        let started = {
            let mut player = self.player.lock();
            player.begin_scene_stop(now_ms())
        };
        if started {
            self.end_scene_audio();
        }
        self.publish_player();
    }

    pub(in crate::app) fn clear_display(&mut self) {
        {
            let mut player = self.player.lock();
            player.clear_picture();
            player.hourglass = None;
        }
        self.shown_map = None;
        self.hourglass_until = None;
        self.publish_player();
    }

    pub(super) fn show_handout(&mut self, include_secrets: bool) {
        let (Some(campaign), Some(path)) = (self.campaign.clone(), self.open_path.clone()) else {
            return;
        };
        let Some(handout) = tableside_core::handout::build_handout_with_secrets(
            &path,
            &self.note_text,
            include_secrets,
        ) else {
            self.status =
                "Open a gear, spell, place, or faction note to show its details to players.".into();
            return;
        };
        let image = self.selected_image.clone().or_else(|| {
            tableside_core::artwork::note_artwork(
                &campaign,
                &path,
                &self.note_text,
                theme::hide_bundled(),
            )
        });
        {
            let mut player = self.player.lock();
            player.crawl = None;
            player.clear_scenes();
            player.image_src = image.as_deref().map(tabledm_file_url);
            player.image_title = image.as_deref().map(image_name).unwrap_or_default();
            player.map_view = None;
            player.handout = Some(handout);
        }
        self.shown_map = None;
        self.publish_player();
        self.show_tv = true;
        self.status = "Handout shown to players.".into();
    }

    pub(super) fn tick_display(&mut self) {
        let now = now_ms();
        let mut changed = false;
        let mut advance = false;
        let mut chime = false;
        {
            let mut player = self.player.lock();
            changed |= player.finish_scene_stop(now);
            let stopping = player.scene_fade.is_some();
            if let Some(crawl) = player.crawl.clone().filter(|_| !stopping) {
                let end = crawl.started_at + crawl_end_at(crawl.preface.as_deref());
                if now >= end {
                    if let Some(src) = crawl.end_src {
                        player.crawl = None;
                        player.image_src = Some(src.clone());
                        player.image_title = tableside_core::paths::parse_tabledm_file(&src)
                            .or_else(|| tableside_core::remote_images::parse(&src))
                            .map(|p| image_name(p.split(['?', '#']).next().unwrap_or(&p)))
                            .unwrap_or_default();
                        player.map_view = None;
                        self.shown_map = None;
                        changed = true;
                    } else if now >= end + 5000 {
                        player.clear_picture();
                        self.shown_map = None;
                        changed = true;
                    }
                }
            }
            if let Some(legend) = player.legend.clone().filter(|_| !stopping) {
                let end = legend.started_at + 2000 + legend_duration(&legend.title, &legend.body);
                if now >= end {
                    if let Some(src) = legend.end_src {
                        player.legend = None;
                        player.image_src = Some(src.clone());
                        player.image_title = tableside_core::paths::parse_tabledm_file(&src)
                            .or_else(|| tableside_core::remote_images::parse(&src))
                            .map(|p| image_name(p.split(['?', '#']).next().unwrap_or(&p)))
                            .unwrap_or_default();
                        player.map_view = None;
                        self.shown_map = None;
                        changed = true;
                    } else if now >= end + 5000 {
                        player.legend = None;
                        changed = true;
                    }
                }
            }
            if let Some(gallery) = player.gallery.as_ref().filter(|_| !stopping) {
                if gallery.interval_sec > 0 && gallery.slides.len() > 1 {
                    let since = *self.display_ui.gallery_changed.get_or_insert(now);
                    if now - since >= gallery.interval_sec as i64 * 1000 {
                        advance = true;
                    }
                }
            }
            if player.video.is_some() && self.video.finished() {
                player.video = None;
                changed = true;
            }
            if let Some(jump) = player.hyperspace.as_ref().filter(|_| !stopping) {
                if jump.arrived_at.map(|at| now - at >= 3400).unwrap_or(false) {
                    player.hyperspace = None;
                    changed = true;
                }
            }
            if let Some(dice) = &player.dice {
                if now - dice.started_at >= 16_200 {
                    player.dice = None;
                    changed = true;
                }
            }
            if let Some(doom) = player.box_of_doom.as_ref().filter(|_| !stopping) {
                let hold = self.console.prefs["boxOfDoomHoldSec"]
                    .as_f64()
                    .map(|sec| (sec.clamp(3.0, 120.0) * 1000.0) as i64 + 2450)
                    .unwrap_or(15_000);
                if doom.d20.is_some() && doom.started_at > 0 && now - doom.started_at >= hold {
                    player.box_of_doom = None;
                    changed = true;
                }
            }
            if let Some(until) = self.hourglass_until {
                let remaining = (until - now).max(0);
                if let Some(glass) = player.hourglass.as_mut() {
                    glass.remaining_ms = remaining;
                    glass.running = remaining > 0;
                }
                if remaining == 0 {
                    self.hourglass_until = None;
                    chime = player.hourglass.is_some();
                }
                changed = true;
            }
        }
        if advance {
            self.advance_gallery(1);
        }
        if chime
            && self.console.prefs["hourglassSound"]
                .as_bool()
                .unwrap_or(true)
        {
            self.trigger_sfx(HOURGLASS_CHIME, true);
        }
        if changed {
            self.publish_player();
        }
    }

    pub(super) fn draw_display_controls(&mut self, ui: &mut egui::Ui) {
        let state = self.player.lock().clone();
        let active = active_scene(&state);
        if active.is_some() || state.dice.is_some() {
            let stopping = state.scene_fade.is_some() && state.dice.is_none();
            if ui
                .add_enabled(
                    !stopping,
                    egui::Button::new(if stopping {
                        "Stopping…"
                    } else {
                        "Stop scene"
                    }),
                )
                .clicked()
            {
                self.stop_scene();
            }
        }
        if let Some(phone) = &state.phone {
            if !phone.answered && state.scene_fade.is_none() && ui.button("Answer call").clicked() {
                self.answer_phone();
            }
        }
        if let Some(jump) = &state.hyperspace {
            if jump.arrived_at.is_none()
                && state.scene_fade.is_none()
                && ui.button("Arrive").clicked()
            {
                self.arrive_hyperspace();
            }
        }
        if let Some(path) = &self.open_path {
            if self.map_data.is_none() && tableside_core::handout::is_handout_sheet(path) {
                let response = ui.button("Show handout").on_hover_text(
                    "Show art and item details. Shift+click includes GM-only notes (Alt+I).",
                );
                if response.clicked() {
                    let shift = ui.input(|i| i.modifiers.shift);
                    self.show_handout(shift);
                }
            }
        }
        if state
            .hourglass
            .as_ref()
            .map(|g| g.remaining_ms > 0)
            .unwrap_or(false)
        {
            let running = state.hourglass.as_ref().unwrap().running;
            if ui
                .button(if running {
                    "Pause hourglass"
                } else {
                    "Resume hourglass"
                })
                .clicked()
            {
                self.toggle_hourglass();
            }
            if let Some(glass) = &state.hourglass {
                if ui.button("Reset hourglass").clicked() {
                    self.show_waiting_hourglass(glass.duration_ms);
                }
            }
        }
    }
}

fn resolve_scene_image(campaign: &Campaign, path: &str, name: &str) -> Option<String> {
    if let Some(key) = tableside_core::remote_images::register(name) {
        if let Some(url) = tableside_core::remote_images::parse(name) {
            // Start downloading immediately so connected players can receive the image.
            let _ = tableside_core::remote_images::cached_or_fetch(&url, || {});
        }
        return Some(key);
    }
    resolve_map_image(campaign, path, name)
}

fn raw_field(scene: &SceneBlock, keys: &[&str]) -> Option<String> {
    scene.lines.iter().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        keys.contains(&key.trim().to_ascii_lowercase().as_str())
            .then(|| value.trim().to_string())
    })
}
