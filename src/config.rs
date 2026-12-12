use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub toggle_menu_key: String,
    pub draw_only_when_focused: bool,
    pub hide_in_town_or_hideout: bool,
    pub radar: RadarConfig,
    pub healthbars: HealthBarsConfig,
    pub alerts: AlertsConfig,
    pub autoflask: AutoFlaskConfig,
}

fn default_true() -> bool {
    true
}

fn default_poi_line_opacity() -> f32 {
    0.38
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadarConfig {
    pub enabled: bool,
    pub draw_large_map: bool,
    pub draw_minimap: bool,
    pub draw_walkable_map: bool,
    pub walkable_color: [u8; 4],
    pub large_map_scale_mult: f32,
    pub large_map_x_offset: f32,
    pub large_map_y_offset: f32,
    pub minimap_zoom_mult: f32,
    pub minimap_x_offset: f32,
    pub show_poi_labels: bool,
    pub show_poi_paths: bool,
    pub show_straight_line: bool,
    #[serde(default = "default_poi_line_opacity")]
    pub poi_line_opacity: f32,
    pub show_monsters: bool,
    pub show_normal_monsters: bool,
    pub show_magic_monsters: bool,
    pub show_rare_monsters: bool,
    pub show_unique_monsters: bool,
    pub show_chests: bool,
    pub show_shrines: bool,
    pub show_npcs: bool,
    #[serde(default = "default_true")]
    pub show_quests: bool,
    #[serde(default = "default_true")]
    pub show_transitions: bool,
    pub show_delirium_breach_ritual: bool,
    pub show_monster_arrows: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthBarsConfig {
    pub enabled: bool,
    pub show_normal: bool,
    pub show_magic: bool,
    pub show_rare: bool,
    pub show_unique: bool,
    pub show_self: bool,
    pub show_friendly: bool,
    pub show_hp_text: bool,
    pub show_es_overlay: bool,
    pub cull_normal_pct: i32,
    pub cull_magic_pct: i32,
    pub cull_rare_pct: i32,
    pub cull_unique_pct: i32,
    pub bar_width: f32,
    pub bar_height: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertsConfig {
    pub show_hud_panel: bool,
    pub show_buffs_hud: bool,
    pub alert_rare_unique_nearby: bool,
    pub show_world_threat_lines: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlaskRule {
    pub enabled: bool,
    pub name: String,
    pub key: String,
    pub slot_index: usize, // 0..4
    pub trigger_type: TriggerType,
    pub threshold_pct: i32,
    pub cooldown_ms: u64,
    pub check_flask_buff: bool,
    pub min_charges: i32,
    pub buff_substring: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriggerType {
    HpBelowPct,
    ManaBelowPct,
    EsBelowPct,
    MissingBuff,
    HasDebuff,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoFlaskConfig {
    pub enabled: bool,
    pub pause_in_town_hideout: bool,
    pub rules: Vec<FlaskRule>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            toggle_menu_key: "Insert".to_string(),
            draw_only_when_focused: false,
            hide_in_town_or_hideout: true,
            radar: RadarConfig {
                enabled: true,
                draw_large_map: true,
                draw_minimap: true,
                draw_walkable_map: true,
                walkable_color: [170, 210, 255, 115],
                large_map_scale_mult: 1.0,
                large_map_x_offset: 0.0,
                large_map_y_offset: 0.0,
                minimap_zoom_mult: 1.0,
                minimap_x_offset: 0.0,
                show_poi_labels: true,
                show_poi_paths: true,
                show_straight_line: true,
                poi_line_opacity: 0.38,
                show_monsters: true,
                show_normal_monsters: true,
                show_magic_monsters: true,
                show_rare_monsters: true,
                show_unique_monsters: true,
                show_chests: true,
                show_shrines: true,
                show_npcs: true,
                show_quests: true,
                show_transitions: true,
                show_delirium_breach_ritual: true,
                show_monster_arrows: true,
            },
            healthbars: HealthBarsConfig {
                enabled: true,
                show_normal: false,
                show_magic: true,
                show_rare: true,
                show_unique: true,
                show_self: false,
                show_friendly: false,
                show_hp_text: true,
                show_es_overlay: true,
                cull_normal_pct: 0,
                cull_magic_pct: 0,
                cull_rare_pct: 10,
                cull_unique_pct: 10,
                bar_width: 82.0,
                bar_height: 6.3,
            },
            alerts: AlertsConfig {
                show_hud_panel: true,
                show_buffs_hud: true,
                alert_rare_unique_nearby: true,
                show_world_threat_lines: true,
            },
            autoflask: AutoFlaskConfig {
                enabled: true,
                pause_in_town_hideout: true,
                rules: vec![
                    FlaskRule {
                        enabled: true,
                        name: "Life Flask (HP < 60%)".to_string(),
                        key: "1".to_string(),
                        slot_index: 0,
                        trigger_type: TriggerType::HpBelowPct,
                        threshold_pct: 60,
                        cooldown_ms: 900,
                        check_flask_buff: true,
                        min_charges: 10,
                        buff_substring: String::new(),
                    },
                    FlaskRule {
                        enabled: true,
                        name: "Mana Flask (Mana < 35%)".to_string(),
                        key: "2".to_string(),
                        slot_index: 1,
                        trigger_type: TriggerType::ManaBelowPct,
                        threshold_pct: 35,
                        cooldown_ms: 1100,
                        check_flask_buff: true,
                        min_charges: 10,
                        buff_substring: String::new(),
                    },
                    FlaskRule {
                        enabled: false,
                        name: "Anti-Bleed / Poison".to_string(),
                        key: "1".to_string(),
                        slot_index: 0,
                        trigger_type: TriggerType::HasDebuff,
                        threshold_pct: 0,
                        cooldown_ms: 1500,
                        check_flask_buff: false,
                        min_charges: 10,
                        buff_substring: "bleed".to_string(),
                    },
                ],
            },
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        base.join("poe2-linux-helper").join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<Self>(&raw) {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}
