use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CombatantKind {
    Pc,
    Npc,
    Monster,
}

impl Default for CombatantKind {
    fn default() -> Self {
        Self::Monster
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Combatant {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: CombatantKind,
    #[serde(default)]
    pub initiative: i32,
    #[serde(default)]
    pub hp: i32,
    #[serde(default)]
    pub max_hp: i32,
    #[serde(default = "default_ac")]
    pub ac: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub willpower: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_willpower: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hunger: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(default)]
    pub conditions: Vec<String>,
}

fn default_ac() -> i32 {
    10
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CombatState {
    #[serde(default)]
    pub combatants: Vec<Combatant>,
    #[serde(default)]
    pub active_id: Option<String>,
    #[serde(default)]
    pub round: u32,
    #[serde(default)]
    pub show_order_to_players: bool,
}

impl Default for CombatState {
    fn default() -> Self {
        Self {
            combatants: Vec::new(),
            active_id: None,
            round: 0,
            show_order_to_players: false,
        }
    }
}

impl CombatState {
    pub fn sort(&mut self) {
        self.combatants
            .sort_by(|a, b| b.initiative.cmp(&a.initiative).then(a.name.cmp(&b.name)));
    }

    pub fn start(&mut self) {
        self.sort();
        self.round = 1;
        self.active_id = self.combatants.first().map(|c| c.id.clone());
    }

    pub fn next_turn(&mut self) {
        if self.combatants.is_empty() {
            return;
        }
        self.sort();
        let idx = self
            .active_id
            .as_ref()
            .and_then(|id| self.combatants.iter().position(|c| &c.id == id))
            .unwrap_or(0);
        let next = (idx + 1) % self.combatants.len();
        if next == 0 {
            self.round = self.round.saturating_add(1).max(1);
        }
        self.active_id = Some(self.combatants[next].id.clone());
    }

    pub fn previous_turn(&mut self) {
        if self.combatants.is_empty() {
            return;
        }
        self.sort();
        let idx = self
            .active_id
            .as_ref()
            .and_then(|id| self.combatants.iter().position(|c| &c.id == id))
            .unwrap_or(0);
        let prev = if idx == 0 {
            self.round = self.round.saturating_sub(1);
            self.combatants.len() - 1
        } else {
            idx - 1
        };
        self.active_id = Some(self.combatants[prev].id.clone());
    }

    pub fn player_condition(&self, combatant: &Combatant, system: crate::layout::SystemId) -> Option<String> {
        if combatant.max_hp <= 0 {
            return None;
        }
        if combatant.hp <= 0 {
            return Some(match (combatant.kind, system) {
                (CombatantKind::Pc, crate::layout::SystemId::Pf2e) => "Dying".into(),
                (CombatantKind::Pc, _) => "Unconscious".into(),
                _ => "dead".into(),
            });
        }
        if combatant.hp * 2 < combatant.max_hp {
            return Some(match system {
                crate::layout::SystemId::Pf2e => "Wounded".into(),
                _ => "Bloodied".into(),
            });
        }
        None
    }
}
