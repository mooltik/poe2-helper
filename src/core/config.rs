use serde::{Deserialize, Serialize};
use std::collections::HashMap;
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
    #[serde(default)]
    pub skills: SkillsConfig,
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
    #[serde(default = "default_true")]
    pub show_poi_paths: bool,
    #[serde(default = "default_true")]
    pub hide_reached_paths: bool,
    pub show_straight_line: bool,
    #[serde(default = "default_true")]
    pub route_exits: bool,
    #[serde(default = "default_true")]
    pub route_bosses: bool,
    #[serde(default = "default_true")]
    pub route_quests: bool,
    #[serde(default = "default_true")]
    pub route_stashes: bool,
    #[serde(default = "default_true")]
    pub route_valuable_items: bool,
    #[serde(default)]
    pub route_mechanics: bool,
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
#[serde(default)]
pub struct AlertsConfig {
    pub show_hud_panel: bool,
    pub show_buffs_hud: bool,
    pub alert_rare_unique_nearby: bool,
    pub show_world_threat_lines: bool,
    pub show_center_debuffs: bool,
    pub debuffs_x_offset: f32,
    pub debuffs_y_offset: f32,
    pub debuffs_skin: SkillBarSkin,
    pub debuffs_layout: SkillBarLayout,
    pub debuffs_width: f32,
    pub debuffs_height: f32,
    pub debuffs_thickness: f32,
    pub debuffs_spacing: f32,
    pub debuffs_bg_opacity: f32,
    pub debuffs_max_visible: usize,
    pub debuffs_sound_enabled: bool,
    pub debuffs_sound: SoundPreset,
    pub debuffs_custom_sound_path: String,
    pub debuffs_sound_volume: f32,
    pub show_zone_mechanics: bool,
}

impl Default for AlertsConfig {
    fn default() -> Self {
        Self {
            show_hud_panel: true,
            show_buffs_hud: true,
            alert_rare_unique_nearby: true,
            show_world_threat_lines: true,
            show_center_debuffs: true,
            debuffs_x_offset: -260.0,
            debuffs_y_offset: -60.0,
            debuffs_skin: SkillBarSkin::HorizontalBars,
            debuffs_layout: SkillBarLayout::Vertical,
            debuffs_width: 175.0,
            debuffs_height: 24.0,
            debuffs_thickness: 3.5,
            debuffs_spacing: 5.0,
            debuffs_bg_opacity: 0.85,
            debuffs_max_visible: 6,
            debuffs_sound_enabled: true,
            debuffs_sound: SoundPreset::AlarmDoubleBeep,
            debuffs_custom_sound_path: String::new(),
            debuffs_sound_volume: 0.70,
            show_zone_mechanics: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SoundPreset {
    None,
    SoftGlass,
    IosNote,
    IosTriTone,
    SoftDroplet,
    WarmMarimba,
    SoftPop,
    VelvetChime,
    SilkBell,
    AlertBuzzer,
    DangerSiren,
    AlarmDoubleBeep,
    AcidHiss,
    LowDread,
    StaticZap,
    NeonDing,
    ArcadeUp,
    CyberBlip,
    AnimeSparkle,
    BassThump,
    CustomFile,
}

impl SoundPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Muted",
            Self::SoftGlass => "macOS Glass (Soft)",
            Self::IosNote => "iOS Note (Soft)",
            Self::IosTriTone => "iOS Tri-Tone (Soft)",
            Self::SoftDroplet => "Linux Ocean Drop (Soft)",
            Self::WarmMarimba => "Warm Marimba (Soft)",
            Self::SoftPop => "macOS Pop (Subtle)",
            Self::VelvetChime => "Velvet Chime (Soft)",
            Self::SilkBell => "Silk Bell (Soft)",
            Self::AlertBuzzer => "Warning Buzzer (Harsh)",
            Self::DangerSiren => "Danger Siren (Urgent)",
            Self::AlarmDoubleBeep => "Medical Alarm (Sharp)",
            Self::AcidHiss => "Toxic Glitch (Harsh)",
            Self::LowDread => "Dread Horn (Dark)",
            Self::StaticZap => "Shock Zap (Sharp)",
            Self::NeonDing => "Neon Ding",
            Self::ArcadeUp => "Arcade LevelUp",
            Self::CyberBlip => "Cyber Blip",
            Self::AnimeSparkle => "Anime Sparkle",
            Self::BassThump => "Bass Thump",
            Self::CustomFile => "Custom File (.mp3/.wav/.oga)",
        }
    }

    pub const ALL: [Self; 21] = [
        Self::None,
        Self::SoftGlass,
        Self::IosNote,
        Self::IosTriTone,
        Self::SoftDroplet,
        Self::WarmMarimba,
        Self::SoftPop,
        Self::VelvetChime,
        Self::SilkBell,
        Self::AlarmDoubleBeep,
        Self::AlertBuzzer,
        Self::DangerSiren,
        Self::AcidHiss,
        Self::LowDread,
        Self::StaticZap,
        Self::NeonDing,
        Self::ArcadeUp,
        Self::CyberBlip,
        Self::AnimeSparkle,
        Self::BassThump,
        Self::CustomFile,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkillBarSkin {
    ModernTiles,
    GlassPill,
    HorizontalBars,
    VerticalBars,
    MinimalLine,
    NeonGlow,
}

impl SkillBarSkin {
    pub fn label(self) -> &'static str {
        match self {
            Self::ModernTiles => "Modern Tiles",
            Self::GlassPill => "iOS Glass Cards",
            Self::HorizontalBars => "Horizontal Bars",
            Self::VerticalBars => "Vertical Bars",
            Self::MinimalLine => "Minimal Thin Line",
            Self::NeonGlow => "Neon Cyber",
        }
    }

    pub const ALL: [Self; 6] = [
        Self::GlassPill,
        Self::ModernTiles,
        Self::HorizontalBars,
        Self::VerticalBars,
        Self::MinimalLine,
        Self::NeonGlow,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkillBarLayout {
    Horizontal,
    Vertical,
}

impl SkillBarLayout {
    pub fn label(self) -> &'static str {
        match self {
            Self::Horizontal => "Horizontal Row",
            Self::Vertical => "Vertical Column",
        }
    }

    pub const ALL: [Self; 2] = [Self::Horizontal, Self::Vertical];
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillSoundOverride {
    pub preset: SoundPreset,
    pub custom_path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkillDisplayMode {
    AutoCooldowns,
    ManualOnly,
    AllDetected,
}

impl SkillDisplayMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::AutoCooldowns => "Auto (CD skills + Manual)",
            Self::ManualOnly => "Manual Only (Checked in Pool)",
            Self::AllDetected => "All Detected Skills",
        }
    }

    pub const ALL: [Self; 3] = [Self::AutoCooldowns, Self::ManualOnly, Self::AllDetected];
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillPoolEntry {
    pub name: String,
    pub show_on_bar: bool,
    pub last_cooldown_ms: i32,
    pub last_total_uses: i32,
}

impl Default for SkillPoolEntry {
    fn default() -> Self {
        Self {
            name: String::new(),
            show_on_bar: true,
            last_cooldown_ms: 0,
            last_total_uses: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillsConfig {
    pub enabled: bool,
    pub pos_x_pct: f32,
    pub pos_y_pct: f32,
    pub tile_size: f32,
    pub skin: SkillBarSkin,
    pub layout: SkillBarLayout,
    pub bar_width: f32,
    pub bar_height: f32,
    pub bar_thickness: f32,
    pub item_spacing: f32,
    pub bg_opacity: f32,
    pub only_cooldown_skills: bool,
    pub auto_add_to_pool: bool,
    pub display_mode: SkillDisplayMode,
    pub max_visible_skills: usize,
    pub skill_pool: Vec<SkillPoolEntry>,
    pub sound_enabled: bool,
    pub sound_volume: f32,
    pub default_sound: SoundPreset,
    pub custom_sound_path: String,
    pub per_skill_sounds: HashMap<String, SkillSoundOverride>,
}

impl Default for SkillsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            pos_x_pct: 0.50,
            pos_y_pct: 0.77,
            tile_size: 54.0,
            skin: SkillBarSkin::GlassPill,
            layout: SkillBarLayout::Horizontal,
            bar_width: 58.0,
            bar_height: 54.0,
            bar_thickness: 3.0,
            item_spacing: 6.0,
            bg_opacity: 0.82,
            only_cooldown_skills: true,
            auto_add_to_pool: true,
            display_mode: SkillDisplayMode::AutoCooldowns,
            max_visible_skills: 0,
            skill_pool: Vec::new(),
            sound_enabled: true,
            sound_volume: 0.75,
            default_sound: SoundPreset::SoftGlass,
            custom_sound_path: String::new(),
            per_skill_sounds: HashMap::new(),
        }
    }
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
                hide_reached_paths: true,
                show_straight_line: false,
                route_exits: true,
                route_bosses: true,
                route_quests: true,
                route_stashes: true,
                route_valuable_items: true,
                route_mechanics: false,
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
            alerts: AlertsConfig::default(),
            skills: SkillsConfig::default(),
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
