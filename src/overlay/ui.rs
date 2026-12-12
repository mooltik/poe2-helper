use crate::config::{AppConfig, FlaskRule, TriggerType};
use crate::features::autoflask::AutoFlaskRunner;
use crate::game::GameSnapshot;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UiTab {
    Radar,
    HealthBars,
    Alerts,
    AutoFlask,
    Inspector,
}

pub struct SettingsUiState {
    pub active_tab: UiTab,
    pub entity_filter: String,
}

impl SettingsUiState {
    pub fn new() -> Self {
        Self {
            active_tab: UiTab::Radar,
            entity_filter: String::new(),
        }
    }

    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        cfg: &mut AppConfig,
        snap: &GameSnapshot,
        autoflask: &AutoFlaskRunner,
        menu_open: &mut bool,
    ) {
        if !*menu_open {
            return;
        }

        let mut open = *menu_open;
        egui::Window::new("PoE 2 Linux Helper")
            .open(&mut open)
            .default_size([560.0, 540.0])
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.active_tab, UiTab::Radar, "Radar");
                    ui.selectable_value(&mut self.active_tab, UiTab::HealthBars, "HealthBars");
                    ui.selectable_value(&mut self.active_tab, UiTab::Alerts, "HUD & Alerts");
                    ui.selectable_value(&mut self.active_tab, UiTab::AutoFlask, "AutoFlask");
                    ui.selectable_value(&mut self.active_tab, UiTab::Inspector, "Debug");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Save").clicked() {
                            cfg.save();
                        }
                    });
                });
                ui.separator();

                egui::ScrollArea::vertical().show(ui, |ui| match self.active_tab {
                    UiTab::Radar => draw_radar_tab(ui, cfg),
                    UiTab::HealthBars => draw_healthbars_tab(ui, cfg),
                    UiTab::Alerts => draw_alerts_tab(ui, cfg),
                    UiTab::AutoFlask => draw_autoflask_tab(ui, cfg, autoflask),
                    UiTab::Inspector => draw_inspector_tab(ui, snap, &mut self.entity_filter),
                });
            });
        *menu_open = open;
    }
}

fn draw_radar_tab(ui: &mut egui::Ui, cfg: &mut AppConfig) {
    let r = &mut cfg.radar;
    ui.checkbox(&mut r.enabled, "Enable Radar");
    ui.checkbox(&mut cfg.hide_in_town_or_hideout, "Hide in Town / Hideout");
    ui.checkbox(&mut cfg.draw_only_when_focused, "Draw only when PoE 2 is focused");
    ui.separator();

    ui.horizontal(|ui| {
        ui.checkbox(&mut r.draw_large_map, "Large Map Overlay");
        ui.checkbox(&mut r.draw_minimap, "MiniMap Overlay");
        ui.checkbox(&mut r.draw_walkable_map, "Reveal Walkable Map");
    });

    ui.horizontal(|ui| {
        ui.label("Walkable Map Color:");
        ui.color_edit_button_srgba_unmultiplied(&mut r.walkable_color);
    });

    ui.add(egui::Slider::new(&mut r.large_map_scale_mult, 0.15..=2.0).text("LargeMap Scale"));
    ui.add(egui::Slider::new(&mut r.large_map_x_offset, -50.0..=50.0).text("LargeMap X Offset"));
    ui.add(egui::Slider::new(&mut r.large_map_y_offset, -50.0..=50.0).text("LargeMap Y Offset"));
    ui.add(egui::Slider::new(&mut r.minimap_zoom_mult, 0.15..=2.0).text("MiniMap Zoom"));
    ui.add(egui::Slider::new(&mut r.minimap_x_offset, -50.0..=50.0).text("MiniMap X Offset"));
    ui.separator();

    ui.heading("POIs & Icons");
    ui.checkbox(&mut r.show_poi_labels, "Show Terrain POI Labels (Boss / Exits / Stairs)");
    ui.checkbox(&mut r.show_poi_paths, "Show A* Path to POIs");
    ui.checkbox(&mut r.show_straight_line, "Show Straight Line to POIs");
    ui.add(egui::Slider::new(&mut r.poi_line_opacity, 0.05..=1.0).text("POI Line Brightness"));
    ui.checkbox(&mut r.show_monster_arrows, "Show Directional Arrows to Nearby Rare/Unique");
    ui.separator();

    ui.checkbox(&mut r.show_monsters, "Show Monsters on Map");
    ui.horizontal(|ui| {
        ui.checkbox(&mut r.show_normal_monsters, "Normal");
        ui.checkbox(&mut r.show_magic_monsters, "Magic");
        ui.checkbox(&mut r.show_rare_monsters, "Rare");
        ui.checkbox(&mut r.show_unique_monsters, "Unique");
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut r.show_chests, "Chests/Strongboxes");
        ui.checkbox(&mut r.show_shrines, "Shrines");
        ui.checkbox(&mut r.show_npcs, "NPCs");
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut r.show_quests, "Quest Items & Objects");
        ui.checkbox(&mut r.show_transitions, "Area Transitions & Waypoints");
        ui.checkbox(&mut r.show_delirium_breach_ritual, "Mechanics (Breach/Delirium/Ritual/Abyss)");
    });
}

fn draw_healthbars_tab(ui: &mut egui::Ui, cfg: &mut AppConfig) {
    let h = &mut cfg.healthbars;
    ui.checkbox(&mut h.enabled, "Enable HealthBars");
    ui.horizontal(|ui| {
        ui.checkbox(&mut h.show_normal, "Normal");
        ui.checkbox(&mut h.show_magic, "Magic");
        ui.checkbox(&mut h.show_rare, "Rare");
        ui.checkbox(&mut h.show_unique, "Unique");
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut h.show_self, "Self Player");
        ui.checkbox(&mut h.show_friendly, "Friendly/Minions/Party");
        ui.checkbox(&mut h.show_hp_text, "Show HP Text");
        ui.checkbox(&mut h.show_es_overlay, "Show ES Bar");
    });
    ui.add(egui::Slider::new(&mut h.bar_width, 40.0..=160.0).text("Bar Width"));
    ui.add(egui::Slider::new(&mut h.bar_height, 4.0..=20.0).text("Bar Height"));
    ui.separator();
    ui.label("Culling Strike Highlight (% HP):");
    ui.add(egui::Slider::new(&mut h.cull_normal_pct, 0..=30).text("Normal %"));
    ui.add(egui::Slider::new(&mut h.cull_magic_pct, 0..=30).text("Magic %"));
    ui.add(egui::Slider::new(&mut h.cull_rare_pct, 0..=30).text("Rare %"));
    ui.add(egui::Slider::new(&mut h.cull_unique_pct, 0..=30).text("Unique %"));
}

fn draw_alerts_tab(ui: &mut egui::Ui, cfg: &mut AppConfig) {
    let a = &mut cfg.alerts;
    ui.checkbox(&mut a.show_hud_panel, "Show Top-Left Status HUD");
    ui.checkbox(&mut a.show_buffs_hud, "Show Active Buffs in HUD");
    ui.checkbox(&mut a.alert_rare_unique_nearby, "Show Nearby Rare/Unique Count");
    ui.checkbox(&mut a.show_world_threat_lines, "Draw World Threat Lines to Nearby Rare/Unique");
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Toggle Menu Hotkey (restart to apply):");
        ui.text_edit_singleline(&mut cfg.toggle_menu_key);
    });
}

fn draw_autoflask_tab(ui: &mut egui::Ui, cfg: &mut AppConfig, runner: &AutoFlaskRunner) {
    let af = &mut cfg.autoflask;
    ui.checkbox(&mut af.enabled, "Enable AutoFlask / Macro Triggers (only when PoE 2 focused)");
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
                        ui.selectable_value(&mut rule.trigger_type, TriggerType::HpBelowPct, "HpBelowPct");
                        ui.selectable_value(&mut rule.trigger_type, TriggerType::ManaBelowPct, "ManaBelowPct");
                        ui.selectable_value(&mut rule.trigger_type, TriggerType::EsBelowPct, "EsBelowPct");
                        ui.selectable_value(&mut rule.trigger_type, TriggerType::MissingBuff, "MissingBuff");
                        ui.selectable_value(&mut rule.trigger_type, TriggerType::HasDebuff, "HasDebuff");
                    });
                match rule.trigger_type {
                    TriggerType::HpBelowPct | TriggerType::ManaBelowPct | TriggerType::EsBelowPct => {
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
    if !runner.log_lines.is_empty() {
        ui.separator();
        ui.label("Recent triggers:");
        for line in runner.log_lines.iter().rev().take(6) {
            ui.label(line);
        }
    }
}

fn draw_inspector_tab(ui: &mut egui::Ui, snap: &GameSnapshot, filter: &mut String) {
    ui.label(format!("Status: {}", snap.status_msg));
    ui.label(format!("State: {:?} | Area: {} ({}) Lv{} Hash: 0x{:X}", snap.state, snap.area_name, snap.area_id, snap.area_level, snap.area_hash));
    ui.label(format!("Player Grid: ({:.1}, {:.1}) Z={:.1}", snap.player_grid.x, snap.player_grid.y, snap.player_terrain_height));
    ui.label(format!("Flask Charges: {:?} | Active: {:?}", snap.flask_charges, snap.flask_active));
    ui.label(format!(
        "LargeMap vis={} pos=({:.0},{:.0}) size=({:.0},{:.0}) zoom={:.2}",
        snap.large_map.is_visible, snap.large_map.pos.x, snap.large_map.pos.y, snap.large_map.size.x, snap.large_map.size.y, snap.large_map.zoom
    ));
    ui.label(format!(
        "MiniMap vis={} pos=({:.0},{:.0}) size=({:.0},{:.0}) zoom={:.2}",
        snap.mini_map.is_visible, snap.mini_map.pos.x, snap.mini_map.pos.y, snap.mini_map.size.x, snap.mini_map.size.y, snap.mini_map.zoom
    ));
    if let Some(ref t) = snap.terrain {
        ui.label(format!("Terrain: {}x{} (bpr={}), TGTs={}", t.grid_width, t.grid_height, t.bytes_per_row, t.tgt_locations.len()));
    }
    ui.separator();
    ui.label(format!("Player Buffs ({}):", snap.player_buffs.len()));
    for b in &snap.player_buffs {
        ui.label(format!("  {} | type={} slot={} charges={} time={:.1}/{:.1}", b.name, b.buff_type, b.flask_slot, b.charges, b.time_left, b.total_time));
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Entities filter:");
        ui.text_edit_singleline(filter);
    });
    let f_low = filter.to_lowercase();
    for ent in snap.entities.iter().chain(snap.far_entities.iter()).filter(|e| f_low.is_empty() || e.path.to_lowercase().contains(&f_low)).take(60) {
        ui.label(format!("[{:?} {:?}] id={} ({:.0},{:.0}) {} ({})", ent.kind, ent.rarity, ent.id, ent.grid_pos.x, ent.grid_pos.y, ent.label, ent.path));
    }
}
