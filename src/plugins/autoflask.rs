use crate::core::config::{AppConfig, AutoFlaskConfig, FlaskRule, TriggerType};
use crate::core::input::WindowTracker;
use crate::game::{GameSnapshot, GameStateKind};
use crate::plugins::{Plugin, UiContext};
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

impl Plugin for AutoFlaskRunner {
    fn id(&self) -> &'static str {
        "autoflask"
    }

    fn name(&self) -> &'static str {
        "AutoFlask"
    }

    fn on_tick(
        &mut self,
        snap: &GameSnapshot,
        cfg: &AppConfig,
        win_tracker: &mut WindowTracker,
    ) {
        self.tick(snap, &cfg.autoflask, win_tracker);
    }

    fn on_settings_ui(&mut self, ui: &mut egui::Ui, ctx: &mut UiContext<'_>) {
        let af = &mut ctx.cfg.autoflask;
        ui.checkbox(
            &mut af.enabled,
            "Enable AutoFlask / Macro Triggers (only when PoE 2 focused)",
        );
        ui.checkbox(&mut af.pause_in_town_hideout, "Pause in Town / Hideout");
        ui.separator();

        let mut remove_idx: Option<usize> = None;
        for (idx, rule) in af.rules.iter_mut().enumerate() {
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut rule.enabled, "");
                    ui.text_edit_singleline(&mut rule.name);
                    if ui.button("Delete").clicked() {
                        remove_idx = Some(idx);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Key:");
                    ui.add(egui::TextEdit::singleline(&mut rule.key).desired_width(40.0));
                    ui.label("Slot (0-4):");
                    ui.add(egui::DragValue::new(&mut rule.slot_index).range(0..=4));
                    ui.checkbox(&mut rule.check_flask_buff, "Check Flask Buff");
                    ui.label("Min Charges:");
                    ui.add(egui::DragValue::new(&mut rule.min_charges).range(0..=100));
                });
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt(format!("trig_{idx}"))
                        .selected_text(format!("{:?}", rule.trigger_type))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut rule.trigger_type,
                                TriggerType::HpBelowPct,
                                "HpBelowPct",
                            );
                            ui.selectable_value(
                                &mut rule.trigger_type,
                                TriggerType::ManaBelowPct,
                                "ManaBelowPct",
                            );
                            ui.selectable_value(
                                &mut rule.trigger_type,
                                TriggerType::EsBelowPct,
                                "EsBelowPct",
                            );
                            ui.selectable_value(
                                &mut rule.trigger_type,
                                TriggerType::MissingBuff,
                                "MissingBuff",
                            );
                            ui.selectable_value(
                                &mut rule.trigger_type,
                                TriggerType::HasDebuff,
                                "HasDebuff",
                            );
                        });
                    match rule.trigger_type {
                        TriggerType::HpBelowPct
                        | TriggerType::ManaBelowPct
                        | TriggerType::EsBelowPct => {
                            ui.add(egui::Slider::new(&mut rule.threshold_pct, 5..=95).text("%"));
                        }
                        TriggerType::MissingBuff | TriggerType::HasDebuff => {
                            ui.label("Buff/Debuff substr:");
                            ui.text_edit_singleline(&mut rule.buff_substring);
                        }
                    }
                    ui.label("CD ms:");
                    ui.add(egui::DragValue::new(&mut rule.cooldown_ms).range(100..=10000));
                });
            });
        }
        if let Some(idx) = remove_idx {
            af.rules.remove(idx);
        }
        if ui.button("+ Add Rule").clicked() {
            af.rules.push(FlaskRule {
                enabled: true,
                name: "New Rule".to_string(),
                key: "3".to_string(),
                slot_index: 2,
                trigger_type: TriggerType::MissingBuff,
                threshold_pct: 50,
                cooldown_ms: 1000,
                check_flask_buff: false,
                min_charges: 0,
                buff_substring: String::new(),
            });
        }
        if !self.log_lines.is_empty() {
            ui.separator();
            ui.label("Recent triggers:");
            for line in self.log_lines.iter().rev().take(6) {
                ui.label(line);
            }
        }
    }
}
