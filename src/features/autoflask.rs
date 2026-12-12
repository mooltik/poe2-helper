use crate::config::{AutoFlaskConfig, TriggerType};
use crate::game::{GameSnapshot, GameStateKind};
use crate::input::WindowTracker;
use std::collections::HashMap;
use std::time::Instant;

pub struct AutoFlaskRunner {
    last_fired: HashMap<usize, Instant>,
    pub log_lines: Vec<String>,
}

impl AutoFlaskRunner {
    pub fn new() -> Self {
        Self {
            last_fired: HashMap::new(),
            log_lines: Vec::new(),
        }
    }

    pub fn tick(
        &mut self,
        snap: &GameSnapshot,
        cfg: &AutoFlaskConfig,
        win_tracker: &mut WindowTracker,
    ) {
        if !cfg.enabled || !snap.connected || snap.state != GameStateKind::InGame {
            return;
        }
        if snap.any_large_panel_open {
            return;
        }
        if cfg.pause_in_town_hideout && (snap.is_town || snap.is_hideout) {
            return;
        }
        if !snap.player_life.is_alive() {
            return;
        }
        if !win_tracker.update_and_is_poe_focused() {
            return;
        }

        let now = Instant::now();
        let hp_pct = snap.player_life.health.pct();
        let mana_pct = snap.player_life.mana.pct();
        let es_pct = snap.player_life.es.pct();

        for (idx, rule) in cfg.rules.iter().enumerate() {
            if !rule.enabled || rule.key.is_empty() {
                continue;
            }
            if let Some(prev) = self.last_fired.get(&idx) {
                if now.duration_since(*prev).as_millis() < rule.cooldown_ms as u128 {
                    continue;
                }
            }
            if rule.slot_index < 5 {
                if rule.check_flask_buff && snap.flask_active[rule.slot_index] {
                    continue;
                }
                if rule.min_charges > 0 && snap.flask_charges[rule.slot_index] < rule.min_charges {
                    continue;
                }
            }

            let triggered = match rule.trigger_type {
                TriggerType::HpBelowPct => {
                    snap.player_life.health.unreserved() > 0 && hp_pct < rule.threshold_pct
                }
                TriggerType::ManaBelowPct => {
                    snap.player_life.mana.unreserved() > 0 && mana_pct < rule.threshold_pct
                }
                TriggerType::EsBelowPct => {
                    snap.player_life.es.total > 0 && es_pct < rule.threshold_pct
                }
                TriggerType::MissingBuff => {
                    let needle = rule.buff_substring.to_lowercase();
                    !needle.is_empty()
                        && !snap
                            .player_buffs
                            .iter()
                            .any(|b| b.name.to_lowercase().contains(&needle))
                }
                TriggerType::HasDebuff => {
                    let needle = rule.buff_substring.to_lowercase();
                    !needle.is_empty()
                        && snap
                            .player_buffs
                            .iter()
                            .any(|b| b.name.to_lowercase().contains(&needle))
                }
            };

            if triggered {
                self.last_fired.insert(idx, now);
                win_tracker.send_key_to_poe(&rule.key);
                self.log_lines.push(format!("Triggered [{}] -> key '{}'", rule.name, rule.key));
                if self.log_lines.len() > 30 {
                    self.log_lines.remove(0);
                }
            }
        }
    }
}
