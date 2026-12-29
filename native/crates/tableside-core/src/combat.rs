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
    #[serde(default, deserialize_with = "null_conditions")]
    pub conditions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stat_block: Option<serde_json::Value>,
    /// Preserve fields written by other versions of Tableside.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

fn null_conditions<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(Option::<Vec<String>>::deserialize(d)?.unwrap_or_default())
}

fn default_ac() -> i32 {
    10
}

impl Default for Combatant {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            kind: CombatantKind::Monster,
            initiative: 0,
            hp: 10,
            max_hp: 10,
            ac: 10,
            willpower: None,
            max_willpower: None,
            hunger: None,
            notes: None,
            source_id: None,
            conditions: Vec::new(),
            stat_block: None,
            extra: Default::default(),
        }
    }
}

impl Combatant {
    pub fn initiative_bonus(&self) -> i32 {
        let Some(block) = &self.stat_block else {
            return 0;
        };
        let int = |v: Option<&serde_json::Value>| v.and_then(|v| v.as_f64()).map(|n| n as i32);
        if let Some(n) = int(block.get("initiativeBonus")) {
            return n;
        }
        if let Some(n) = int(block.get("modifiers").and_then(|m| m.get("dexterity"))) {
            return n;
        }
        if let Some(n) = int(block.get("scores").and_then(|m| m.get("dexterity"))) {
            return crate::combat_sheet::ability_mod(n);
        }
        0
    }

    pub fn set_initiative_bonus(&mut self, bonus: i32) {
        let block = self
            .stat_block
            .get_or_insert_with(|| serde_json::json!({"name": self.name}));
        if !block.is_object() {
            *block = serde_json::json!({"name": self.name});
        }
        block["initiativeBonus"] = serde_json::json!(bonus);
    }

    pub fn damage(&mut self, amount: i32) {
        if amount > 0 {
            self.hp = self.hp.saturating_sub(amount).max(0);
        }
    }

    pub fn heal(&mut self, amount: i32) {
        if amount > 0 {
            self.hp = self.hp.saturating_add(amount).min(self.max_hp);
        }
    }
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
        self.combatants.sort_by(|a, b| {
            b.initiative
                .cmp(&a.initiative)
                .then(b.initiative_bonus().cmp(&a.initiative_bonus()))
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
    }

    pub fn start(&mut self) {
        self.sort();
        if self.combatants.is_empty() {
            return;
        }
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
            .and_then(|id| self.combatants.iter().position(|c| &c.id == id));
        let Some(idx) = idx.filter(|_| self.round > 0) else {
            self.round = self.round.max(1);
            self.active_id = Some(self.combatants[0].id.clone());
            return;
        };
        let next = (idx + 1) % self.combatants.len();
        if next == 0 {
            self.round = self.round.saturating_add(1).max(1);
        }
        self.active_id = Some(self.combatants[next].id.clone());
    }

    pub fn can_previous_turn(&self) -> bool {
        if self.round == 0 {
            return false;
        }
        let mut ordered: Vec<&Combatant> = self.combatants.iter().collect();
        ordered.sort_by(|a, b| {
            b.initiative
                .cmp(&a.initiative)
                .then(b.initiative_bonus().cmp(&a.initiative_bonus()))
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        match ordered
            .iter()
            .position(|c| Some(c.id.as_str()) == self.active_id.as_deref())
        {
            Some(0) => self.round > 1,
            Some(_) => true,
            None => false,
        }
    }

    pub fn previous_turn(&mut self) {
        if !self.can_previous_turn() {
            return;
        }
        self.sort();
        let Some(idx) = self
            .active_id
            .as_ref()
            .and_then(|id| self.combatants.iter().position(|c| &c.id == id))
        else {
            return;
        };
        let prev = if idx == 0 {
            self.round -= 1;
            self.combatants.len() - 1
        } else {
            idx - 1
        };
        self.active_id = Some(self.combatants[prev].id.clone());
    }

    pub fn remove(&mut self, id: &str) {
        self.sort();
        let Some(idx) = self.combatants.iter().position(|c| c.id == id) else {
            return;
        };
        self.combatants.remove(idx);
        if self.active_id.as_deref() != Some(id) {
            return;
        }
        if self.combatants.is_empty() || self.round == 0 {
            self.active_id = None;
        } else if idx >= self.combatants.len() {
            self.active_id = Some(self.combatants[0].id.clone());
            self.round = self.round.saturating_add(1);
        } else {
            self.active_id = Some(self.combatants[idx].id.clone());
        }
    }

    pub fn player_condition(
        &self,
        combatant: &Combatant,
        system: crate::layout::SystemId,
    ) -> Option<String> {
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
        if matches!(combatant.kind, CombatantKind::Npc | CombatantKind::Monster)
            && combatant.hp * 2 < combatant.max_hp
        {
            return match system {
                crate::layout::SystemId::Pf2e => Some("Wounded".into()),
                crate::layout::SystemId::V5 => None,
                crate::layout::SystemId::Dnd5e => Some("Bloodied".into()),
            };
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, initiative: i32) -> Combatant {
        Combatant {
            id: id.into(),
            name: id.into(),
            initiative,
            hp: 10,
            max_hp: 10,
            ..Default::default()
        }
    }

    #[test]
    fn preserves_electron_combat_data() {
        let raw = serde_json::json!({
            "combatants": [{
                "id": "a", "name": "Wolf", "kind": "monster", "initiative": 12,
                "hp": 11, "maxHp": 11, "ac": 12, "conditions": null,
                "statBlock": {"name": "Wolf", "initiativeBonus": 2, "actions": []},
                "futureField": true
            }],
            "activeId": null, "round": 0, "showOrderToPlayers": false
        });
        let state: CombatState = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(state.combatants[0].initiative_bonus(), 2);
        let saved = serde_json::to_value(&state).unwrap();
        assert_eq!(
            saved["combatants"][0]["statBlock"],
            raw["combatants"][0]["statBlock"]
        );
        assert_eq!(saved["combatants"][0]["futureField"], true);
    }

    #[test]
    fn tracks_turns_removal_and_health() {
        let mut state = CombatState::default();
        let mut a = row("A", 10);
        a.set_initiative_bonus(1);
        let mut b = row("B", 10);
        b.set_initiative_bonus(3);
        state.combatants = vec![a, b, row("C", 20)];
        state.start();
        assert_eq!(
            state
                .combatants
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            ["C", "B", "A"]
        );
        state.previous_turn();
        assert_eq!(state.active_id.as_deref(), Some("C"));
        state.remove("C");
        assert_eq!(state.active_id.as_deref(), Some("B"));
        state.next_turn();
        state.next_turn();
        assert_eq!(state.round, 2);
        assert_eq!(state.active_id.as_deref(), Some("B"));
        state.previous_turn();
        assert_eq!(state.round, 1);
        assert_eq!(state.active_id.as_deref(), Some("A"));
        let c = &mut state.combatants[0];
        c.damage(30);
        assert_eq!(c.hp, 0);
        c.heal(30);
        assert_eq!(c.hp, 10);
    }
}
