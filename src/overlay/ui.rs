use crate::audio::{discover_local_sounds, play_sound_async};
use crate::config::{
    AppConfig, FlaskRule, SkillBarLayout, SkillBarSkin, SkillDisplayMode, SkillPoolEntry,
    SkillSoundOverride, SoundPreset, TriggerType,
};
use crate::features::autoflask::AutoFlaskRunner;
use crate::game::GameSnapshot;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UiTab {
    Radar,
    HealthBars,
    Alerts,
    Skills,
    AutoFlask,
    Inspector,
}

pub struct SettingsUiState {
    pub active_tab: UiTab,
    pub entity_filter: String,
    pub new_skill_name: String,
    pub local_sounds: Vec<PathBuf>,
}

impl SettingsUiState {
    pub fn new() -> Self {
        Self {
            active_tab: UiTab::Radar,
            entity_filter: String::new(),
            new_skill_name: String::new(),
            local_sounds: discover_local_sounds(),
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
        egui::Window::new("PoE 2 Helper")
            .open(&mut open)
            .default_size([620.0, 560.0])
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.active_tab, UiTab::Radar, "Radar");
                    ui.selectable_value(&mut self.active_tab, UiTab::HealthBars, "HealthBars");
                    ui.selectable_value(&mut self.active_tab, UiTab::Alerts, "HUD & Debuffs");
                    ui.selectable_value(&mut self.active_tab, UiTab::Skills, "Skills & Sounds");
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
                    UiTab::Alerts => draw_alerts_tab(ui, cfg, &mut self.local_sounds),
                    UiTab::Skills => draw_skills_tab(
                        ui,
                        cfg,
                        snap,
                        &mut self.local_sounds,
                        &mut self.new_skill_name,
                    ),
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

    ui.heading("POIs & A* Routes");
    ui.checkbox(&mut r.show_poi_labels, "Show Terrain POI Labels (Boss / Exits / Stairs)");
    ui.checkbox(&mut r.show_poi_paths, "Show A* Corridor Routes (from you to targets)");
    ui.horizontal_wrapped(|ui| {
        ui.label("Route to:");
        ui.checkbox(&mut r.route_exits, "Exits / Stairs");
        ui.checkbox(&mut r.route_bosses, "Bosses / Mini-Bosses");
        ui.checkbox(&mut r.route_quests, "Side Quests / Quest Items");
        ui.checkbox(&mut r.route_stashes, "Caches / Strongboxes / Vaults");
        ui.checkbox(&mut r.route_valuable_items, "Unique Drops");
        ui.checkbox(&mut r.route_mechanics, "Shrines / League Mechanics");
    });
    ui.checkbox(&mut r.show_straight_line, "Show Straight Line to POIs (through walls)");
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

fn draw_alerts_tab(ui: &mut egui::Ui, cfg: &mut AppConfig, local_sounds: &mut Vec<PathBuf>) {
    let a = &mut cfg.alerts;
    ui.checkbox(&mut a.show_hud_panel, "Show Top-Left Status HUD");
    ui.checkbox(&mut a.show_buffs_hud, "Show Active Buffs in HUD");
    ui.checkbox(&mut a.alert_rare_unique_nearby, "Show Nearby Rare/Unique Count");
    ui.checkbox(&mut a.show_zone_mechanics, "Show Zone Mechanics Summary (Boss/Breach/Ritual/Strongbox)");
    ui.checkbox(&mut a.show_world_threat_lines, "Draw World Threat Lines to Nearby Rare/Unique");
    ui.separator();

    ui.checkbox(&mut a.show_center_debuffs, "Show Active Debuffs Widget (drag on screen while menu open)");
    ui.label("Debuffs Appearance & Skin:");
    ui.horizontal_wrapped(|ui| {
        for skin in SkillBarSkin::ALL {
            if ui
                .selectable_label(a.debuffs_skin == skin, skin.label())
                .clicked()
            {
                a.debuffs_skin = skin;
                match skin {
                    SkillBarSkin::HorizontalBars => {
                        a.debuffs_layout = SkillBarLayout::Vertical;
                        a.debuffs_width = 175.0;
                        a.debuffs_height = 24.0;
                        a.debuffs_thickness = 3.5;
                    }
                    SkillBarSkin::VerticalBars => {
                        a.debuffs_layout = SkillBarLayout::Horizontal;
                        a.debuffs_width = 38.0;
                        a.debuffs_height = 105.0;
                        a.debuffs_thickness = 3.5;
                    }
                    SkillBarSkin::MinimalLine => {
                        a.debuffs_layout = SkillBarLayout::Vertical;
                        a.debuffs_width = 160.0;
                        a.debuffs_height = 22.0;
                        a.debuffs_thickness = 4.0;
                    }
                    SkillBarSkin::GlassPill
                    | SkillBarSkin::ModernTiles
                    | SkillBarSkin::NeonGlow => {
                        a.debuffs_layout = SkillBarLayout::Horizontal;
                        a.debuffs_width = 62.0;
                        a.debuffs_height = 52.0;
                        a.debuffs_thickness = 3.0;
                    }
                }
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("Orientation:");
        for lay in SkillBarLayout::ALL {
            ui.selectable_value(&mut a.debuffs_layout, lay, lay.label());
        }
    });
    ui.add(egui::Slider::new(&mut a.debuffs_width, 32.0..=300.0).text("Debuffs Width (px)"));
    ui.add(egui::Slider::new(&mut a.debuffs_height, 14.0..=180.0).text("Debuffs Height (px)"));
    ui.add(egui::Slider::new(&mut a.debuffs_thickness, 1.0..=18.0).text("Line / Border Thickness (px)"));
    ui.add(egui::Slider::new(&mut a.debuffs_spacing, 2.0..=28.0).text("Spacing (px)"));
    ui.add(egui::Slider::new(&mut a.debuffs_bg_opacity, 0.0..=1.0).text("Background Opacity"));
    ui.add(egui::Slider::new(&mut a.debuffs_max_visible, 1..=12).text("Max Debuffs Shown"));
    ui.add(egui::Slider::new(&mut a.debuffs_x_offset, -600.0..=600.0).text("Debuffs X Offset from Center"));
    ui.add(egui::Slider::new(&mut a.debuffs_y_offset, -450.0..=450.0).text("Debuffs Y Offset from Center"));

    ui.separator();
    ui.checkbox(&mut a.debuffs_sound_enabled, "Play Alert Sound When Debuff Hits You");
    ui.add(
        egui::Slider::new(&mut a.debuffs_sound_volume, 0.0..=1.5)
            .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
            .text("Debuff Sound Volume"),
    );
    ui.horizontal(|ui| {
        ui.label("Debuff Alert Sound:");
        egui::ComboBox::from_id_salt("debuffs_alert_sound")
            .selected_text(a.debuffs_sound.label())
            .show_ui(ui, |ui| {
                for p in SoundPreset::ALL {
                    ui.selectable_value(&mut a.debuffs_sound, p, p.label());
                }
            });
        if ui.button("Test").clicked() {
            play_sound_async(
                a.debuffs_sound,
                &a.debuffs_custom_sound_path,
                a.debuffs_sound_volume,
            );
        }
    });
    if a.debuffs_sound == SoundPreset::CustomFile {
        ui.horizontal(|ui| {
            ui.label("Custom .mp3/.wav/.oga:");
            ui.text_edit_singleline(&mut a.debuffs_custom_sound_path);
            if ui.button("Rescan").clicked() {
                *local_sounds = discover_local_sounds();
            }
        });
        if !local_sounds.is_empty() {
            egui::ComboBox::from_id_salt("pick_local_sound_debuff")
                .selected_text("Pick from PoE2 / System Sounds...")
                .show_ui(ui, |ui| {
                    for p in local_sounds.iter() {
                        let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("sound");
                        if ui.selectable_label(false, fname).clicked() {
                            a.debuffs_custom_sound_path = p.to_string_lossy().into_owned();
                            play_sound_async(
                                SoundPreset::CustomFile,
                                &a.debuffs_custom_sound_path,
                                a.debuffs_sound_volume,
                            );
                        }
                    }
                });
        }
    }

    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Toggle Menu Hotkey (restart to apply):");
        ui.text_edit_singleline(&mut cfg.toggle_menu_key);
    });
}

fn draw_skills_tab(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    snap: &GameSnapshot,
    local_sounds: &mut Vec<PathBuf>,
    new_skill_name: &mut String,
) {
    let s = &mut cfg.skills;
    ui.checkbox(
        &mut s.enabled,
        "Enable Movable Skill Cooldown Bar (drag & +/- right on screen while menu open)",
    );
    ui.checkbox(
        &mut s.auto_add_to_pool,
        "Auto-read skills from PoE 2 bar/Actor -> add to Settings Pool",
    );
    ui.horizontal(|ui| {
        ui.label("Bar Mode:");
        egui::ComboBox::from_id_salt("skill_display_mode")
            .selected_text(s.display_mode.label())
            .show_ui(ui, |ui| {
                for m in SkillDisplayMode::ALL {
                    ui.selectable_value(&mut s.display_mode, m, m.label());
                }
            });
    });

    ui.horizontal(|ui| {
        ui.label("Max Visible Slots (0 = All):");
        if ui.button("-").clicked() {
            let active_cnt = s.skill_pool.iter().filter(|e| e.show_on_bar).count().max(1);
            let cur = if s.max_visible_skills == 0 {
                active_cnt
            } else {
                s.max_visible_skills
            };
            s.max_visible_skills = cur.saturating_sub(1).max(1);
        }
        ui.add(egui::Slider::new(&mut s.max_visible_skills, 0..=16).text("slots"));
        if ui.button("+").clicked() {
            if s.max_visible_skills > 0 {
                s.max_visible_skills = (s.max_visible_skills + 1).min(16);
            }
        }
        if s.max_visible_skills > 0 && ui.button("All").clicked() {
            s.max_visible_skills = 0;
        }
    });

    ui.separator();
    ui.label("Appearance & Skin:");
    ui.horizontal_wrapped(|ui| {
        for skin in SkillBarSkin::ALL {
            if ui
                .selectable_label(s.skin == skin, skin.label())
                .clicked()
            {
                s.skin = skin;
                match skin {
                    SkillBarSkin::HorizontalBars => {
                        s.layout = SkillBarLayout::Vertical;
                        s.bar_width = 175.0;
                        s.bar_height = 26.0;
                        s.bar_thickness = 3.5;
                    }
                    SkillBarSkin::VerticalBars => {
                        s.layout = SkillBarLayout::Horizontal;
                        s.bar_width = 36.0;
                        s.bar_height = 110.0;
                        s.bar_thickness = 3.5;
                    }
                    SkillBarSkin::MinimalLine => {
                        s.layout = SkillBarLayout::Vertical;
                        s.bar_width = 155.0;
                        s.bar_height = 24.0;
                        s.bar_thickness = 4.0;
                    }
                    SkillBarSkin::GlassPill
                    | SkillBarSkin::ModernTiles
                    | SkillBarSkin::NeonGlow => {
                        s.layout = SkillBarLayout::Horizontal;
                        s.bar_width = 58.0;
                        s.bar_height = 54.0;
                        s.bar_thickness = 3.0;
                    }
                }
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("Orientation:");
        for lay in SkillBarLayout::ALL {
            ui.selectable_value(&mut s.layout, lay, lay.label());
        }
    });
    ui.add(egui::Slider::new(&mut s.bar_width, 22.0..=300.0).text("Width (px)"));
    ui.add(egui::Slider::new(&mut s.bar_height, 14.0..=180.0).text("Height (px)"));
    ui.add(egui::Slider::new(&mut s.bar_thickness, 1.0..=18.0).text("Line / Border Thickness (px)"));
    ui.add(egui::Slider::new(&mut s.item_spacing, 2.0..=28.0).text("Spacing (px)"));
    ui.add(egui::Slider::new(&mut s.bg_opacity, 0.0..=1.0).text("Background Opacity"));
    ui.add(egui::Slider::new(&mut s.pos_x_pct, 0.05..=0.95).text("Bar X (% screen)"));
    ui.add(egui::Slider::new(&mut s.pos_y_pct, 0.05..=0.95).text("Bar Y (% screen)"));
    ui.separator();

    ui.checkbox(&mut s.sound_enabled, "Play Sound When Skill Cooldown Finishes");
    ui.add(
        egui::Slider::new(&mut s.sound_volume, 0.0..=1.5)
            .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
            .text("Cooldown Sound Volume"),
    );
    ui.horizontal(|ui| {
        ui.label("Default Ready Sound:");
        egui::ComboBox::from_id_salt("default_skill_sound")
            .selected_text(s.default_sound.label())
            .show_ui(ui, |ui| {
                for p in SoundPreset::ALL {
                    ui.selectable_value(&mut s.default_sound, p, p.label());
                }
            });
        if ui.button("Test").clicked() {
            play_sound_async(s.default_sound, &s.custom_sound_path, s.sound_volume);
        }
    });

    if s.default_sound == SoundPreset::CustomFile {
        ui.horizontal(|ui| {
            ui.label("Custom .mp3/.wav:");
            ui.text_edit_singleline(&mut s.custom_sound_path);
            if ui.button("Rescan").clicked() {
                *local_sounds = discover_local_sounds();
            }
        });
        if !local_sounds.is_empty() {
            egui::ComboBox::from_id_salt("pick_local_sound_default")
                .selected_text("Pick from PoE2 / System Sounds...")
                .show_ui(ui, |ui| {
                    for p in local_sounds.iter() {
                        let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("sound");
                        if ui.selectable_label(false, fname).clicked() {
                            s.custom_sound_path = p.to_string_lossy().into_owned();
                            play_sound_async(
                                SoundPreset::CustomFile,
                                &s.custom_sound_path,
                                s.sound_volume,
                            );
                        }
                    }
                });
        }
    }

    ui.separator();
    let on_bar_cnt = s.skill_pool.iter().filter(|e| e.show_on_bar).count();
    ui.label(format!(
        "Skill Pool ({} saved, {} on bar | {} live in memory):",
        s.skill_pool.len(),
        on_bar_cnt,
        snap.player_skills.len()
    ));

    ui.horizontal_wrapped(|ui| {
        if ui.button("Sync Live Skills Now").clicked() {
            for sk in &snap.player_skills {
                if let Some(ex) = s
                    .skill_pool
                    .iter_mut()
                    .find(|e| e.name.eq_ignore_ascii_case(&sk.name))
                {
                    ex.last_cooldown_ms = sk.total_cooldown_ms;
                    ex.last_total_uses = sk.total_uses;
                } else {
                    s.skill_pool.push(SkillPoolEntry {
                        name: sk.name.clone(),
                        show_on_bar: sk.total_cooldown_ms > 0 || sk.active_cooldowns > 0,
                        last_cooldown_ms: sk.total_cooldown_ms,
                        last_total_uses: sk.total_uses,
                    });
                }
            }
        }
        if ui.button("Enable Only CD").clicked() {
            for e in &mut s.skill_pool {
                e.show_on_bar = e.last_cooldown_ms > 0;
            }
        }
        if ui.button("Enable All").clicked() {
            for e in &mut s.skill_pool {
                e.show_on_bar = true;
            }
        }
        if ui.button("Disable All").clicked() {
            for e in &mut s.skill_pool {
                e.show_on_bar = false;
            }
        }
    });

    ui.horizontal(|ui| {
        ui.label("Add Skill Manually:");
        ui.add(
            egui::TextEdit::singleline(new_skill_name)
                .desired_width(180.0)
                .hint_text("Exact skill name..."),
        );
        if ui.button("+ Add").clicked() {
            let trimmed = new_skill_name.trim().to_string();
            if !trimmed.is_empty()
                && !s
                    .skill_pool
                    .iter()
                    .any(|e| e.name.eq_ignore_ascii_case(&trimmed))
            {
                s.skill_pool.push(SkillPoolEntry {
                    name: trimmed,
                    show_on_bar: true,
                    last_cooldown_ms: 0,
                    last_total_uses: 1,
                });
                new_skill_name.clear();
            }
        }
    });

    let mut swap_action: Option<(usize, usize)> = None;
    let mut remove_idx: Option<usize> = None;
    let pool_len = s.skill_pool.len();

    for idx in 0..pool_len {
        let sk_name = s.skill_pool[idx].name.clone();
        let live = snap
            .player_skills
            .iter()
            .find(|sk| sk.name.eq_ignore_ascii_case(&sk_name));

        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.checkbox(&mut s.skill_pool[idx].show_on_bar, "Bar");

                if idx > 0 && ui.small_button("^").clicked() {
                    swap_action = Some((idx, idx - 1));
                }
                if idx + 1 < pool_len && ui.small_button("v").clicked() {
                    swap_action = Some((idx, idx + 1));
                }

                let cd_ms = live
                    .map(|l| l.total_cooldown_ms)
                    .unwrap_or(s.skill_pool[idx].last_cooldown_ms);
                let uses = live
                    .map(|l| l.total_uses)
                    .unwrap_or(s.skill_pool[idx].last_total_uses.max(1));
                let status = if live.is_some() {
                    if cd_ms > 0 {
                        format!("CD {:.1}s, uses {}", cd_ms as f32 / 1000.0, uses)
                    } else {
                        "Live, no CD".to_string()
                    }
                } else {
                    "Saved (offline)".to_string()
                };
                ui.label(format!("{sk_name} ({status})"));

                let has_override = s.per_skill_sounds.contains_key(&sk_name);
                if has_override {
                    if ui.button("Default Sound").clicked() {
                        s.per_skill_sounds.remove(&sk_name);
                    }
                } else if ui.button("Custom Sound").clicked() {
                    s.per_skill_sounds.insert(
                        sk_name.clone(),
                        SkillSoundOverride {
                            preset: SoundPreset::IosNote,
                            custom_path: s.custom_sound_path.clone(),
                        },
                    );
                }
                if ui.small_button("X").clicked() {
                    remove_idx = Some(idx);
                }
            });

            if let Some(ov) = s.per_skill_sounds.get_mut(&sk_name) {
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt(format!("sk_snd_{idx}_{sk_name}"))
                        .selected_text(ov.preset.label())
                        .show_ui(ui, |ui| {
                            for p in SoundPreset::ALL {
                                ui.selectable_value(&mut ov.preset, p, p.label());
                            }
                        });
                    if ui.button("Test").clicked() {
                        play_sound_async(ov.preset, &ov.custom_path, s.sound_volume);
                    }
                });
                if ov.preset == SoundPreset::CustomFile {
                    ui.horizontal(|ui| {
                        ui.label("File:");
                        ui.text_edit_singleline(&mut ov.custom_path);
                    });
                    if !local_sounds.is_empty() {
                        egui::ComboBox::from_id_salt(format!("sk_pick_{idx}_{sk_name}"))
                            .selected_text("Pick .mp3/.wav...")
                            .show_ui(ui, |ui| {
                                for p in local_sounds.iter() {
                                    let fname =
                                        p.file_name().and_then(|n| n.to_str()).unwrap_or("sound");
                                    if ui.selectable_label(false, fname).clicked() {
                                        ov.custom_path = p.to_string_lossy().into_owned();
                                        play_sound_async(
                                            SoundPreset::CustomFile,
                                            &ov.custom_path,
                                            s.sound_volume,
                                        );
                                    }
                                }
                            });
                    }
                }
            }
        });
    }

    if let Some((a, b)) = swap_action {
        s.skill_pool.swap(a, b);
    }
    if let Some(idx) = remove_idx {
        s.skill_pool.remove(idx);
    }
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
    ui.label(format!("Player Skills ({}):", snap.player_skills.len()));
    for sk in &snap.player_skills {
        ui.label(format!("  {} | key=0x{:X} cd={}/{} ({}ms) usable={}", sk.name, sk.skill_key, sk.active_cooldowns, sk.total_uses, sk.total_cooldown_ms, sk.is_usable));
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
