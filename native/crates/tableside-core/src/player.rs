use serde::{Deserialize, Serialize};

use crate::combat::CombatState;
use crate::layout::SystemId;
use crate::vtt::InitiativeSnapshot;
use crate::version::APP_NAME;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerMapToken {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub label: String,
    pub kind: String,
    pub image_src: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overlay_tags: Vec<crate::vtt::OverlayTag>,
    /// Internal link used to keep conditions current and to hide fogged combatants.
    #[serde(skip)]
    pub combatant_id: Option<String>,
    #[serde(skip)]
    pub source_token: Option<crate::map::MapToken>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerMapPin {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerMapView {
    pub zoom: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub fog: String,
    pub fog_size: u32,
    #[serde(default)]
    pub tokens: Vec<PlayerMapToken>,
    #[serde(default)]
    pub pins: Vec<PlayerMapPin>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerCrawl {
    pub title: String,
    pub body: String,
    pub started_at: i64,
    #[serde(default)]
    pub preface: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_src: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_src: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiceThrow {
    pub expr: String,
    pub total: i32,
    pub detail: String,
    pub faces: Vec<(u32, i32)>,
    pub started_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look_preset: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dropped: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerState {
    pub image_src: Option<String>,
    pub image_title: String,
    pub campaign_title: String,
    #[serde(default)]
    pub initiative: Vec<InitiativeSnapshot>,
    #[serde(default)]
    pub show_initiative: bool,
    #[serde(default)]
    pub initiative_round: u32,
    #[serde(default)]
    pub map_view: Option<PlayerMapView>,
    #[serde(default)]
    pub crawl: Option<PlayerCrawl>,
    #[serde(default)]
    pub dice: Option<DiceThrow>,
    #[serde(default)]
    pub legend: Option<PlayerLegend>,
    #[serde(default)]
    pub gallery: Option<PlayerGallery>,
    #[serde(default)]
    pub video: Option<PlayerVideo>,
    #[serde(default)]
    pub phone: Option<PlayerPhone>,
    #[serde(default)]
    pub hyperspace: Option<PlayerHyperspace>,
    #[serde(default)]
    pub box_of_doom: Option<PlayerBoxOfDoom>,
    #[serde(default)]
    pub hourglass: Option<PlayerHourglass>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handout: Option<crate::handout::PlayerHandout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_pad_pct: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar_mark: Option<crate::calendar::PlayerCalendarMark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_fade: Option<SceneFade>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneFade {
    pub started_at: i64,
    pub duration_ms: i64,
    /// Elapsed time reported by the host, independent of the player PC's clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<i64>,
}

impl SceneFade {
    pub fn finished(&self, now: i64) -> bool {
        now.saturating_sub(self.started_at) >= self.duration_ms
    }

    /// CSS `ease` opacity curve used by the Electron player.
    pub fn opacity(&self, now: i64) -> f32 {
        let x = (now.saturating_sub(self.started_at) as f32 / self.duration_ms.max(1) as f32)
            .clamp(0.0, 1.0);
        if x <= 0.0 {
            return 1.0;
        }
        if x >= 1.0 {
            return 0.0;
        }
        let bezier = |t: f32, a: f32, b: f32| {
            3.0 * (1.0 - t).powi(2) * t * a + 3.0 * (1.0 - t) * t * t * b + t.powi(3)
        };
        let (mut low, mut high) = (0.0_f32, 1.0_f32);
        for _ in 0..16 {
            let mid = (low + high) / 2.0;
            if bezier(mid, 0.25, 0.25) < x {
                low = mid;
            } else {
                high = mid;
            }
        }
        1.0 - bezier((low + high) / 2.0, 0.1, 1.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerLegend {
    pub title: String,
    pub body: String,
    pub look: String,
    pub started_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_src: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerGallerySlide {
    pub src: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerGallery {
    pub title: String,
    pub slides: Vec<PlayerGallerySlide>,
    pub index: usize,
    #[serde(default)]
    pub interval_sec: u32,
    #[serde(default)]
    pub no_loop: bool,
    #[serde(default)]
    pub show_title: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerVideo {
    pub title: String,
    pub src: String,
    #[serde(default)]
    pub muted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerPhone {
    pub title: String,
    pub photo_src: Option<String>,
    #[serde(default)]
    pub answered: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerHyperspace {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ship_src: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planet_src: Option<String>,
    #[serde(default)]
    pub started_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrived_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerBoxOfDoom {
    pub dc: i32,
    pub modifier: i32,
    pub d20: Option<i32>,
    pub total: Option<i32>,
    pub success: Option<bool>,
    pub label: String,
    #[serde(default)]
    pub started_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_d20: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerHourglass {
    pub duration_ms: i64,
    pub remaining_ms: i64,
    pub running: bool,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            image_src: None,
            image_title: String::new(),
            campaign_title: APP_NAME.to_string(),
            initiative: Vec::new(),
            show_initiative: false,
            initiative_round: 0,
            map_view: None,
            crawl: None,
            dice: None,
            legend: None,
            gallery: None,
            video: None,
            phone: None,
            hyperspace: None,
            box_of_doom: None,
            hourglass: None,
            handout: None,
            image_pad_pct: None,
            calendar_mark: None,
            scene_fade: None,
        }
    }
}

impl PlayerState {
    pub fn clear_picture(&mut self) {
        self.image_src = None;
        self.image_title.clear();
        self.map_view = None;
        self.crawl = None;
        self.dice = None;
        self.clear_scenes();
    }

    /// Begin fading the current scene. Returns true when a new fade started.
    pub fn begin_scene_stop(&mut self, now: i64) -> bool {
        self.dice = None;
        if self.scene_fade.is_some() {
            return false;
        }
        if self.video.is_some() {
            self.crawl = None;
            self.clear_scenes();
            return false;
        }
        let duration_ms = if self.legend.is_some() || self.crawl.is_some() || self.gallery.is_some()
        {
            5000
        } else if self.phone.is_some() {
            900
        } else if self.hyperspace.is_some() {
            1100
        } else if self.handout.is_some() {
            5000
        } else if self.box_of_doom.is_some() {
            1400
        } else {
            return false;
        };
        self.scene_fade = Some(SceneFade {
            started_at: now,
            duration_ms,
            elapsed_ms: None,
        });
        true
    }

    pub fn finish_scene_stop(&mut self, now: i64) -> bool {
        if self.scene_fade.is_some_and(|fade| fade.finished(now)) {
            if self.phone.is_some() {
                self.image_title.clear();
            }
            self.crawl = None;
            self.clear_scenes();
            return true;
        }
        false
    }

    pub fn clear_scenes(&mut self) {
        self.scene_fade = None;
        self.legend = None;
        self.gallery = None;
        self.video = None;
        self.phone = None;
        self.hyperspace = None;
        self.box_of_doom = None;
        self.handout = None;
    }

    pub fn apply_combat(&mut self, combat: &CombatState, system: SystemId) {
        self.show_initiative = combat.show_order_to_players;
        self.initiative_round = combat.round;
        self.initiative = combat
            .combatants
            .iter()
            .map(|c| {
                let condition = combat.player_condition(c, system);
                let mut conditions: Vec<String> = Vec::new();
                for id in &c.conditions {
                    let label = crate::combat_sheet::condition_label(system, id);
                    if label.is_empty()
                        || condition
                            .as_ref()
                            .is_some_and(|health| health.eq_ignore_ascii_case(&label))
                        || conditions
                            .iter()
                            .any(|existing| existing.eq_ignore_ascii_case(&label))
                    {
                        continue;
                    }
                    conditions.push(label);
                }
                if system == SystemId::V5 {
                    let willpower = c.willpower.or(c.max_willpower).unwrap_or(0);
                    let max_willpower = c.max_willpower.unwrap_or(willpower);
                    let health = format!("Health {}/{}", c.hp, c.max_hp);
                    if condition.is_some() {
                        conditions.insert(0, health);
                    } else {
                        conditions.push(format!("WP {willpower}/{max_willpower}"));
                        conditions.push(format!("Hunger {}", c.hunger.unwrap_or(0).clamp(0, 5)));
                        conditions.push(health);
                    }
                    if condition.is_some() {
                        conditions.push(format!("WP {willpower}/{max_willpower}"));
                        conditions.push(format!("Hunger {}", c.hunger.unwrap_or(0).clamp(0, 5)));
                    }
                }
                InitiativeSnapshot {
                    id: c.id.clone(),
                    name: c.name.clone(),
                    active: combat.active_id.as_deref() == Some(c.id.as_str()),
                    condition,
                    conditions,
                }
            })
            .collect();
        if let Some(turn) = self.initiative.iter().position(|entry| entry.active) {
            self.initiative.rotate_left(turn);
        }
        self.sync_token_conditions(combat, system);
    }

    pub fn sync_token_conditions(&mut self, combat: &CombatState, system: SystemId) {
        let Some(map) = self.map_view.as_mut() else {
            return;
        };
        for token in &mut map.tokens {
            let Some(source) = token.source_token.as_ref() else {
                continue;
            };
            let combatant = crate::combat_sheet::combatant_for_token(&combat.combatants, source);
            token.combatant_id = combatant.map(|c| c.id.clone());
            token.overlay_tags.clear();
            if let Some(c) = combatant {
                if let Some(health) = combat.player_condition(c, system) {
                    token.overlay_tags.push(crate::vtt::OverlayTag {
                        label: crate::combat_sheet::condition_label(system, &health),
                        tone: Some("blood".into()),
                    });
                }
                if let Some(entry) = self.initiative.iter().find(|entry| entry.id == c.id) {
                    for label in &entry.conditions {
                        token.overlay_tags.push(crate::vtt::OverlayTag {
                            label: label.clone(),
                            tone: Some("muted".into()),
                        });
                    }
                }
            }
        }
    }

    /// Combatants whose map tokens are all covered by fog.
    pub fn hidden_combatants(&self) -> std::collections::HashSet<String> {
        let mut hidden = std::collections::HashSet::new();
        let Some(map) = self.map_view.as_ref() else {
            return hidden;
        };
        let fog = crate::fog::FogMask::new(&map.fog, map.fog_size);
        if !fog.any() {
            return hidden;
        }
        let mut visible = std::collections::HashSet::new();
        for token in &map.tokens {
            if let Some(id) = &token.combatant_id {
                if fog.hidden(token.x, token.y) {
                    hidden.insert(id.clone());
                } else {
                    visible.insert(id.clone());
                }
            }
        }
        hidden.retain(|id| !visible.contains(id));
        hidden
    }
}

#[cfg(test)]
mod fade_tests {
    use super::*;

    fn legend() -> PlayerLegend {
        PlayerLegend {
            title: "Tale".into(),
            body: "Story".into(),
            look: "mist".into(),
            started_at: 0,
            end_src: None,
        }
    }

    #[test]
    fn stopping_a_scene_fades_before_removing_it() {
        let mut player = PlayerState::default();
        player.legend = Some(legend());
        player.image_src = Some("background".into());
        assert!(player.begin_scene_stop(1000));
        let fade = player.scene_fade.unwrap();
        assert_eq!(fade.duration_ms, 5000);
        assert_eq!(fade.opacity(1000), 1.0);
        assert!(fade.opacity(3500) > 0.0 && fade.opacity(3500) < 1.0);
        assert!(!player.begin_scene_stop(2000));
        assert_eq!(player.scene_fade, Some(fade));
        assert!(!player.finish_scene_stop(5999));
        assert!(player.legend.is_some());
        assert!(player.finish_scene_stop(6000));
        assert!(player.legend.is_none());
        assert!(player.scene_fade.is_none());
        assert_eq!(player.image_src.as_deref(), Some("background"));
    }

    #[test]
    fn uses_scene_specific_durations_and_cancels_fades_when_replaced() {
        let mut player = PlayerState::default();
        player.phone = Some(PlayerPhone {
            title: "Call".into(),
            photo_src: None,
            answered: false,
        });
        assert!(player.begin_scene_stop(10));
        assert_eq!(player.scene_fade.unwrap().duration_ms, 900);
        player.clear_scenes();
        player.legend = Some(legend());
        assert!(!player.finish_scene_stop(10_000));
        assert!(player.legend.is_some());

        player.clear_scenes();
        player.hyperspace = Some(PlayerHyperspace {
            title: "Jump".into(),
            ship_src: None,
            planet_src: None,
            started_at: 0,
            arrived_at: None,
        });
        assert!(player.begin_scene_stop(10));
        assert_eq!(player.scene_fade.unwrap().duration_ms, 1100);

        player.clear_scenes();
        player.video = Some(PlayerVideo {
            title: "Video".into(),
            src: "clip.mp4".into(),
            muted: false,
        });
        assert!(!player.begin_scene_stop(10));
        assert!(player.video.is_none());
    }
}
