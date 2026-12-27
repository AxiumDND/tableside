use serde::{Deserialize, Serialize};

use crate::combat::{CombatState, CombatantKind};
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiceThrow {
    pub expr: String,
    pub total: i32,
    pub detail: String,
    pub faces: Vec<(u32, i32)>,
    pub started_at: i64,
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
    }

    pub fn apply_combat(&mut self, combat: &CombatState, system: SystemId) {
        self.show_initiative = combat.show_order_to_players;
        self.initiative_round = combat.round;
        self.initiative = combat
            .combatants
            .iter()
            .map(|c| InitiativeSnapshot {
                id: c.id.clone(),
                name: c.name.clone(),
                active: combat.active_id.as_deref() == Some(c.id.as_str()),
                condition: combat.player_condition(c, system).or_else(|| {
                    if c.kind != CombatantKind::Pc {
                        None
                    } else {
                        None
                    }
                }),
            })
            .collect();
    }
}
