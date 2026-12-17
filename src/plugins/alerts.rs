use crate::core::audio::{discover_local_sounds, play_sound_async};
use crate::core::config::{AlertsConfig, SkillBarLayout, SkillBarSkin, SoundPreset};
use crate::plugins::{FrameContext, Plugin, UiContext};
use crate::game::entity::{EntityKind, Rarity};
use crate::game::world::world_to_screen;
use crate::game::{GameSnapshot, GameStateKind};
use egui::{Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

struct DebuffSoundState {
    last_area_hash: u32,
    active_names: HashSet<String>,
    last_played: HashMap<String, Instant>,
    max_durations: HashMap<String, f32>,
}

static DEBUFF_SOUND_STATE: OnceLock<Mutex<DebuffSoundState>> = OnceLock::new();

const DEBUFF_KEYWORDS: &[&str] = &[
    "bleed",
    "corrupting",
    "poison",
    "ignite",
    "burn",
    "shock",
    "chill",
    "freeze",
    "frozen",
    "maim",
    "hinder",
    "curse",
    "vulnerability",
    "elemental_weakness",
    "enfeeble",
    "temporal_chains",
    "despair",
    "flammability",
    "frostbite",
    "conductivity",
    "impale",
    "brittle",
    "scorch",
    "sap",
    "wither",
    "exposure",
    "silence",
    "blind",
    "taunt",
    "pin",
];

fn is_debuff_buff(name: &str, buff_type: u8) -> bool {
    if name.is_empty() || buff_type == 0x04 {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    if lower.contains("reservation")
        || lower.contains("banner_buff")
        || lower.contains("recoup")
        || lower.contains("leech")
    {
        return false;
    }
    buff_type == 0x02 || DEBUFF_KEYWORDS.iter().any(|kw| lower.contains(kw))
}

fn format_debuff_label(raw_name: &str) -> String {
    let mut s = raw_name.to_ascii_lowercase();
    for strip in [
        "_ignite_chance",
        "_debuff",
        "_ailment",
        "_effect",
        "_chance",
        "_buildup",
        "_status",
        "_curse",
        "ground_",
    ] {
        if let Some(trimmed) = s.strip_suffix(strip) {
            s = trimmed.to_string();
        }
    }
    s.replace('_', " ").to_ascii_uppercase()
}

#[allow(clippy::too_many_arguments)]
pub fn draw_alerts_and_hud(
    ctx: &egui::Context,
    painter: &Painter,
    snap: &GameSnapshot,
    cfg: &mut AlertsConfig,
    menu_open: bool,
    toggle_key: &str,
    screen_rect: Rect,
    town_ok: bool,
) {
    let win_w = screen_rect.width();
    let win_h = screen_rect.height();
    let p_screen = screen_rect.center();

    // 1. World threat lines to nearby Rare / Unique monsters (WhereAreYouGoing-style)
    if town_ok && cfg.show_world_threat_lines && snap.state == GameStateKind::InGame && !snap.any_large_panel_open {
        for ent in &snap.entities {
            if ent.kind != EntityKind::Monster || ent.is_dead || ent.is_friendly {
                continue;
            }
            if !matches!(ent.rarity, Rarity::Rare | Rarity::Unique) {
                continue;
            }
            let dist = ent.grid_pos.distance(snap.player_grid);
            if dist > 95.0 {
                continue;
            }
            if let Some(sp) = world_to_screen(&snap.w2s_matrix, ent.world_pos, ent.world_pos.z, win_w, win_h) {
                let target = Pos2::new(sp.x, sp.y);
                let col = if ent.rarity == Rarity::Unique {
                    Color32::from_rgba_unmultiplied(255, 110, 20, 120)
                } else {
                    Color32::from_rgba_unmultiplied(255, 220, 40, 80)
                };
                painter.line_segment([p_screen, target], Stroke::new(1.3_f32, col));
            }
        }
    }

    // 2. Debuffs HUD slightly LEFT of screen center (movable, skinned, with alert sounds)
    if cfg.show_center_debuffs && (snap.state == GameStateKind::InGame || menu_open) && (!snap.any_large_panel_open || menu_open) {
        // Deduplicate debuffs by name, always preferring finite countdown timers over inf/0 duplicates
        let mut merged: HashMap<String, (String, f32, f32)> = HashMap::new();
        for b in &snap.player_buffs {
            if !is_debuff_buff(&b.name, b.buff_type) {
                continue;
            }
            let key = b.name.to_ascii_lowercase();
            let cur_finite = b.time_left.is_finite() && b.time_left > 0.01 && b.time_left < 999.0;
            let replace = match merged.get(&key) {
                None => true,
                Some(&(_, prev_tl, _)) => {
                    let prev_finite = prev_tl.is_finite() && prev_tl > 0.01 && prev_tl < 999.0;
                    (cur_finite && !prev_finite) || (cur_finite && prev_finite && b.time_left > prev_tl)
                }
            };
            if replace {
                merged.insert(key, (b.name.clone(), b.time_left, b.total_time));
            }
        }
        let mut debuffs: Vec<(String, f32, f32)> = merged.into_values().collect();
        // Sort timed debuffs first (draining progress bars at the top), then alphabetically
        debuffs.sort_by(|a, b| {
            let af = a.1.is_finite() && a.1 > 0.01 && a.1 < 999.0;
            let bf = b.1.is_finite() && b.1 > 0.01 && b.1 < 999.0;
            bf.cmp(&af).then_with(|| a.0.cmp(&b.0))
        });

        // Trigger alert sound when a new debuff appears & track peak durations for smooth drain bars
        if snap.state == GameStateKind::InGame {
            let state_lock = DEBUFF_SOUND_STATE.get_or_init(|| {
                Mutex::new(DebuffSoundState {
                    last_area_hash: 0,
                    active_names: HashSet::new(),
                    last_played: HashMap::new(),
                    max_durations: HashMap::new(),
                })
            });
            if let Ok(mut st) = state_lock.lock() {
                if snap.area_hash != st.last_area_hash {
                    st.last_area_hash = snap.area_hash;
                    st.active_names.clear();
                    st.max_durations.clear();
                }
                let now = Instant::now();
                let current_set: HashSet<String> = debuffs
                    .iter()
                    .map(|(n, _, _)| n.to_ascii_lowercase())
                    .collect();

                // Update effective total_time using observed peak time_left when total_time is missing/inf
                for (name, tl, tt) in &mut debuffs {
                    let k = name.to_ascii_lowercase();
                    if tl.is_finite() && *tl > 0.01 && *tl < 999.0 {
                        let valid_tt = tt.is_finite() && *tt > 0.05 && *tt < 999.0;
                        let entry = st.max_durations.entry(k).or_insert(*tl);
                        if *tl > *entry {
                            *entry = *tl;
                        }
                        if !valid_tt {
                            *tt = (*entry).max(*tl);
                        }
                    }
                }
                st.max_durations.retain(|k, _| current_set.contains(k));

                if cfg.debuffs_sound_enabled {
                    let mut should_play = false;
                    for name in &current_set {
                        if !st.active_names.contains(name) {
                            let recent = st
                                .last_played
                                .get(name)
                                .map(|t| now.duration_since(*t).as_millis() < 1500)
                                .unwrap_or(false);
                            if !recent {
                                st.last_played.insert(name.clone(), now);
                                should_play = true;
                            }
                        }
                    }
                    if should_play {
                        play_sound_async(
                            cfg.debuffs_sound,
                            &cfg.debuffs_custom_sound_path,
                            cfg.debuffs_sound_volume,
                        );
                    }
                }
                st.active_names = current_set;
            }
        }

        if menu_open && debuffs.is_empty() {
            debuffs.push(("bleed".to_string(), 3.2, 5.0));
            debuffs.push(("shock".to_string(), 1.8, 4.0));
        }

        let max_vis = cfg.debuffs_max_visible.clamp(1, 12);
        debuffs.truncate(max_vis);

        let item_w = cfg.debuffs_width.clamp(32.0, 320.0);
        let item_h = cfg.debuffs_height.clamp(14.0, 180.0);
        let gap = cfg.debuffs_spacing.clamp(2.0, 28.0);
        let thickness = cfg.debuffs_thickness.clamp(1.0, 18.0);
        let bg_alpha = (cfg.debuffs_bg_opacity.clamp(0.0, 1.0) * 255.0) as u8;

        let anchor = Pos2::new(
            (p_screen.x + cfg.debuffs_x_offset).clamp(20.0, (win_w - item_w - 10.0).max(20.0)),
            (p_screen.y + cfg.debuffs_y_offset).clamp(30.0, (win_h - item_h - 10.0).max(30.0)),
        );

        if menu_open {
            egui::Area::new(egui::Id::new("poe2_debuffs_drag_handle"))
                .fixed_pos(anchor - Vec2::new(0.0, 22.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    let (drag_rect, resp) = ui.allocate_exact_size(
                        Vec2::new(item_w.max(135.0), 18.0),
                        Sense::drag(),
                    );
                    if resp.dragged() {
                        let d = resp.drag_delta();
                        cfg.debuffs_x_offset = (cfg.debuffs_x_offset + d.x).clamp(-win_w * 0.48, win_w * 0.48);
                        cfg.debuffs_y_offset = (cfg.debuffs_y_offset + d.y).clamp(-win_h * 0.48, win_h * 0.48);
                    }
                    ui.painter().rect_filled(
                        drag_rect,
                        4.0,
                        Color32::from_rgba_unmultiplied(85, 30, 35, 220),
                    );
                    ui.painter().text(
                        drag_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        ":: Drag Debuffs ::",
                        FontId::proportional(11.0),
                        Color32::from_rgb(255, 210, 210),
                    );
                });
        }

        for (i, (name, time_left, total_time)) in debuffs.iter().enumerate() {
            let r = match cfg.debuffs_layout {
                SkillBarLayout::Vertical => Rect::from_min_size(
                    Pos2::new(anchor.x, anchor.y + i as f32 * (item_h + gap)),
                    Vec2::new(item_w, item_h),
                ),
                SkillBarLayout::Horizontal => Rect::from_min_size(
                    Pos2::new(anchor.x + i as f32 * (item_w + gap), anchor.y),
                    Vec2::new(item_w, item_h),
                ),
            };
            draw_debuff_item(
                painter,
                r,
                name,
                *time_left,
                *total_time,
                cfg.debuffs_skin,
                thickness,
                bg_alpha,
            );
        }
    }

    // 3. Compact Status / Alerts HUD (only shown once connected, when menu is open, or on a real attach error like Access Denied)
    let has_attach_warning = snap.status_msg.contains("Found ") || snap.status_msg.contains("pattern");
    if (!cfg.show_hud_panel && !menu_open) || (!snap.connected && !menu_open && !has_attach_warning) {
        return;
    }

    let mut lines: Vec<(String, Color32)> = Vec::new();
    if !snap.connected {
        let short_msg = snap.status_msg.strip_prefix("Waiting for PoE 2: ").unwrap_or(&snap.status_msg);
        lines.push((format!("PoE2 Helper | {short_msg}"), Color32::from_rgb(255, 180, 90)));
    } else if snap.state == GameStateKind::InGame {
        let hp = snap.player_life.health.current;
        let hp_u = snap.player_life.health.unreserved();
        let es = snap.player_life.es.current;
        let mp = snap.player_life.mana.current;
        let mp_u = snap.player_life.mana.unreserved();
        lines.push((
            format!("{} (Lv{}) | HP {}/{} ES {} MP {}/{}", snap.area_name, snap.area_level, hp, hp_u, es, mp, mp_u),
            Color32::from_rgb(220, 235, 255),
        ));

        if cfg.alert_rare_unique_nearby {
            let rares = snap
                .entities
                .iter()
                .filter(|e| e.kind == EntityKind::Monster && !e.is_dead && !e.is_friendly && e.rarity == Rarity::Rare)
                .count();
            let uniques = snap
                .entities
                .iter()
                .filter(|e| e.kind == EntityKind::Monster && !e.is_dead && !e.is_friendly && e.rarity == Rarity::Unique)
                .count();
            if uniques > 0 || rares > 0 {
                lines.push((
                    format!("Nearby: {uniques} Unique | {rares} Rare"),
                    if uniques > 0 {
                        Color32::from_rgb(255, 130, 50)
                    } else {
                        Color32::from_rgb(255, 225, 70)
                    },
                ));
            }
        }

        if cfg.show_zone_mechanics && town_ok {
            let mech_line = summarize_zone_mechanics(snap);
            if !mech_line.is_empty() {
                lines.push((mech_line, Color32::from_rgb(130, 235, 255)));
            }
        }

        if cfg.show_buffs_hud && !snap.player_buffs.is_empty() {
            let buff_str: Vec<String> = snap
                .player_buffs
                .iter()
                .filter(|b| !b.name.is_empty())
                .take(5)
                .map(|b| {
                    if b.time_left > 0.0 && b.time_left < 999.0 {
                        format!("{}({:.1}s)", b.name, b.time_left)
                    } else {
                        b.name.clone()
                    }
                })
                .collect();
            if !buff_str.is_empty() {
                lines.push((format!("Buffs: {}", buff_str.join(", ")), Color32::from_rgb(160, 230, 185)));
            }
        }
    } else {
        lines.push((format!("PoE2 Helper | State: {:?}", snap.state), Color32::from_rgb(190, 200, 220)));
    }

    lines.push((format!("[{toggle_key}] Settings Menu"), Color32::from_rgb(150, 165, 185)));

    let top_left = Pos2::new(14.0, 14.0);
    let max_chars = lines.iter().map(|(l, _)| l.len()).max().unwrap_or(20);
    let box_w = (max_chars as f32 * 6.8 + 18.0).max(210.0);
    let box_h = lines.len() as f32 * 17.0 + 12.0;
    let rect = Rect::from_min_size(top_left, Vec2::new(box_w, box_h));
    painter.rect_filled(rect, 5.0, Color32::from_rgba_unmultiplied(12, 15, 22, 175));
    painter.rect_stroke(
        rect,
        5.0,
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(90, 120, 170, 130)),
        egui::StrokeKind::Outside,
    );

    for (i, (text, col)) in lines.iter().enumerate() {
        painter.text(
            Pos2::new(top_left.x + 9.0, top_left.y + 7.0 + i as f32 * 17.0),
            egui::Align2::LEFT_TOP,
            text,
            FontId::proportional(12.5),
            *col,
        );
    }
}

fn summarize_zone_mechanics(snap: &GameSnapshot) -> String {
    let mut bosses = 0usize;
    let mut strongboxes = 0usize;
    let mut shrines = 0usize;
    let mut breach = 0usize;
    let mut delirium = 0usize;
    let mut ritual = 0usize;
    let mut expedition = 0usize;
    let mut abyss = 0usize;

    for e in snap.entities.iter().chain(snap.far_entities.iter()) {
        match &e.kind {
            EntityKind::BossCheckpoint => bosses += 1,
            EntityKind::Monster if e.rarity == Rarity::Unique && !e.is_dead && !e.is_friendly => {
                bosses += 1;
            }
            EntityKind::Chest { strongbox: true } if !e.is_opened_or_used => strongboxes += 1,
            EntityKind::Shrine if !e.is_opened_or_used => shrines += 1,
            EntityKind::Breach => breach += 1,
            EntityKind::Delirium => delirium += 1,
            EntityKind::Ritual => ritual += 1,
            EntityKind::Expedition => expedition += 1,
            EntityKind::Abyss => abyss += 1,
            _ => {}
        }
    }

    let mut parts = Vec::new();
    if bosses > 0 {
        parts.push(format!("Boss x{bosses}"));
    }
    if strongboxes > 0 {
        parts.push(format!("Strongbox x{strongboxes}"));
    }
    if shrines > 0 {
        parts.push(format!("Shrine x{shrines}"));
    }
    if breach > 0 {
        parts.push("Breach".to_string());
    }
    if delirium > 0 {
        parts.push("Delirium".to_string());
    }
    if ritual > 0 {
        parts.push("Ritual".to_string());
    }
    if expedition > 0 {
        parts.push("Expedition".to_string());
    }
    if abyss > 0 {
        parts.push("Abyss".to_string());
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("Zone: {}", parts.join(" | "))
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_debuff_item(
    painter: &Painter,
    r: Rect,
    raw_name: &str,
    time_left: f32,
    total_time: f32,
    skin: SkillBarSkin,
    thickness: f32,
    bg_alpha: u8,
) {
    let clean = format_debuff_label(raw_name);
    let has_timer = time_left.is_finite() && time_left > 0.01 && time_left < 999.0;
    let frac = if has_timer && total_time.is_finite() && total_time > 0.05 {
        (time_left / total_time).clamp(0.0, 1.0)
    } else if has_timer {
        (time_left / 4.0).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let timer_str = if has_timer {
        format!("{time_left:.1}s")
    } else {
        "∞".to_string()
    };

    let (accent, fill_col, bg_col) = match skin {
        SkillBarSkin::GlassPill => (
            Color32::from_rgba_unmultiplied(255, 115, 115, 225),
            Color32::from_rgba_unmultiplied(220, 55, 70, 110),
            Color32::from_rgba_unmultiplied(36, 16, 22, bg_alpha),
        ),
        SkillBarSkin::NeonGlow => (
            Color32::from_rgb(255, 45, 120),
            Color32::from_rgba_unmultiplied(255, 35, 110, 115),
            Color32::from_rgba_unmultiplied(16, 6, 14, bg_alpha),
        ),
        _ => (
            Color32::from_rgb(255, 92, 82),
            Color32::from_rgba_unmultiplied(210, 48, 48, 120),
            Color32::from_rgba_unmultiplied(38, 10, 14, bg_alpha),
        ),
    };

    match skin {
        SkillBarSkin::HorizontalBars => {
            let rounding = (r.height() * 0.28).clamp(3.0, 10.0);
            let border_w = (thickness * 0.35).clamp(1.0, 3.0);
            painter.rect_filled(r, rounding, bg_col);
            let fill_w = (r.width() * frac).clamp(0.0, r.width());
            if fill_w > 1.0 {
                painter.rect_filled(
                    Rect::from_min_size(r.min, Vec2::new(fill_w, r.height())),
                    rounding,
                    fill_col,
                );
            }
            let line_h = thickness.clamp(1.5, (r.height() * 0.35).max(2.0));
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(r.min.x, r.max.y - line_h),
                    Vec2::new(fill_w.max(2.0), line_h),
                ),
                2.0,
                accent,
            );
            painter.rect_stroke(r, rounding, Stroke::new(border_w, accent), egui::StrokeKind::Inside);

            let font_sz = (r.height() * 0.48).clamp(10.0, 16.0);
            let max_chars = (((r.width() - 52.0) / (font_sz * 0.58)).floor() as usize).max(4);
            let label = if clean.chars().count() <= max_chars {
                clean
            } else {
                let mut s: String = clean.chars().take(max_chars.saturating_sub(1)).collect();
                s.push('…');
                s
            };
            painter.text(
                Pos2::new(r.min.x + 8.0, r.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                FontId::proportional(font_sz),
                Color32::from_rgb(255, 225, 220),
            );
            painter.text(
                Pos2::new(r.max.x - 8.0, r.center().y),
                egui::Align2::RIGHT_CENTER,
                timer_str,
                FontId::proportional(font_sz),
                Color32::from_rgb(255, 195, 130),
            );
        }

        SkillBarSkin::VerticalBars => {
            let rounding = (r.width() * 0.25).clamp(3.0, 10.0);
            let border_w = (thickness * 0.35).clamp(1.0, 3.0);
            painter.rect_filled(r, rounding, bg_col);
            let fill_h = (r.height() * frac).clamp(0.0, r.height());
            if fill_h > 1.0 {
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(r.min.x, r.max.y - fill_h),
                        Vec2::new(r.width(), fill_h),
                    ),
                    rounding,
                    fill_col,
                );
            }
            let strip_w = thickness.clamp(1.5, (r.width() * 0.30).max(2.0));
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(r.min.x, r.max.y - fill_h.max(3.0)),
                    Vec2::new(strip_w, fill_h.max(3.0)),
                ),
                2.0,
                accent,
            );
            painter.rect_stroke(r, rounding, Stroke::new(border_w, accent), egui::StrokeKind::Inside);

            let short: String = clean.chars().take(6).collect();
            painter.text(
                Pos2::new(r.center().x, r.min.y + 4.0),
                egui::Align2::CENTER_TOP,
                short,
                FontId::proportional((r.width() * 0.27).clamp(9.0, 12.5)),
                Color32::from_rgb(255, 225, 220),
            );
            painter.text(
                Pos2::new(r.center().x, r.max.y - 4.0),
                egui::Align2::CENTER_BOTTOM,
                timer_str,
                FontId::proportional((r.width() * 0.30).clamp(9.5, 14.0)),
                Color32::from_rgb(255, 195, 130),
            );
        }

        SkillBarSkin::MinimalLine => {
            if bg_alpha > 20 {
                painter.rect_filled(
                    r,
                    4.0,
                    Color32::from_rgba_unmultiplied(20, 8, 12, (bg_alpha as f32 * 0.45) as u8),
                );
            }
            let line_h = thickness.clamp(2.0, (r.height() * 0.45).max(3.0));
            let track_rect = Rect::from_min_size(
                Pos2::new(r.min.x + 2.0, r.max.y - line_h - 1.0),
                Vec2::new((r.width() - 4.0).max(4.0), line_h),
            );
            painter.rect_filled(
                track_rect,
                line_h * 0.5,
                Color32::from_rgba_unmultiplied(255, 120, 120, 45),
            );
            let prog_w = (track_rect.width() * frac).clamp(0.0, track_rect.width());
            if prog_w > 0.5 {
                painter.rect_filled(
                    Rect::from_min_size(track_rect.min, Vec2::new(prog_w, line_h)),
                    line_h * 0.5,
                    accent,
                );
            }
            let font_sz = ((r.height() - line_h) * 0.62).clamp(10.0, 15.0);
            let text_y = (r.min.y + track_rect.min.y) * 0.5;
            let max_chars = (((r.width() - 46.0) / (font_sz * 0.58)).floor() as usize).max(4);
            let label = if clean.chars().count() <= max_chars {
                clean
            } else {
                let mut s: String = clean.chars().take(max_chars.saturating_sub(1)).collect();
                s.push('…');
                s
            };
            painter.text(
                Pos2::new(r.min.x + 4.0, text_y),
                egui::Align2::LEFT_CENTER,
                label,
                FontId::proportional(font_sz),
                Color32::from_rgb(255, 225, 220),
            );
            painter.text(
                Pos2::new(r.max.x - 4.0, text_y),
                egui::Align2::RIGHT_CENTER,
                timer_str,
                FontId::proportional(font_sz),
                accent,
            );
        }

        SkillBarSkin::GlassPill | SkillBarSkin::ModernTiles | SkillBarSkin::NeonGlow => {
            let min_dim = r.width().min(r.height());
            let rounding = match skin {
                SkillBarSkin::GlassPill => (min_dim * 0.24).clamp(6.0, 14.0),
                SkillBarSkin::NeonGlow => 3.0,
                _ => 5.0,
            };
            let border_w = match skin {
                SkillBarSkin::NeonGlow => (thickness * 0.65).clamp(1.8, 5.0),
                _ => (thickness * 0.45).clamp(1.2, 3.8),
            };
            painter.rect_filled(r, rounding, bg_col);
            if skin == SkillBarSkin::GlassPill {
                painter.rect_filled(
                    Rect::from_min_size(r.min, Vec2::new(r.width(), r.height() * 0.36)),
                    rounding,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 18),
                );
            }
            let fill_h = r.height() * frac;
            if fill_h > 1.0 {
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(r.min.x, r.max.y - fill_h),
                        Vec2::new(r.width(), fill_h),
                    ),
                    (rounding * 0.6).max(2.0),
                    fill_col,
                );
            }
            if skin == SkillBarSkin::NeonGlow {
                painter.rect_stroke(
                    r.expand(1.5),
                    rounding + 1.0,
                    Stroke::new(
                        border_w + 2.0,
                        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 65),
                    ),
                    egui::StrokeKind::Outside,
                );
            }
            painter.rect_stroke(r, rounding, Stroke::new(border_w, accent), egui::StrokeKind::Outside);
            let short: String = clean.chars().take(7).collect();
            painter.text(
                Pos2::new(r.center().x, r.min.y + 4.0),
                egui::Align2::CENTER_TOP,
                short,
                FontId::proportional((min_dim * 0.21).clamp(9.5, 13.5)),
                Color32::from_rgb(255, 228, 225),
            );
            painter.text(
                r.center() + Vec2::new(0.0, 4.0),
                egui::Align2::CENTER_CENTER,
                timer_str,
                FontId::proportional((min_dim * 0.28).clamp(10.5, 21.0)),
                Color32::from_rgb(255, 210, 125),
            );
        }
    }
}

pub struct AlertsPlugin;

impl AlertsPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for AlertsPlugin {
    fn id(&self) -> &'static str {
        "alerts"
    }

    fn name(&self) -> &'static str {
        "HUD & Debuffs"
    }

    fn on_frame(&mut self, frame: &mut FrameContext<'_>) {
        draw_alerts_and_hud(
            frame.ctx,
            frame.painter,
            frame.snap,
            &mut frame.cfg.alerts,
            frame.menu_open,
            &frame.cfg.toggle_menu_key,
            frame.screen_rect,
            frame.town_ok,
        );
    }

    fn on_settings_ui(&mut self, ui: &mut egui::Ui, ctx: &mut UiContext<'_>) {
        let cfg = &mut *ctx.cfg;
        let local_sounds = &mut *ctx.local_sounds;
        let a = &mut cfg.alerts;
        ui.checkbox(&mut a.show_hud_panel, "Show Top-Left Status HUD");
        ui.checkbox(&mut a.show_buffs_hud, "Show Active Buffs in HUD");
        ui.checkbox(&mut a.alert_rare_unique_nearby, "Show Nearby Rare/Unique Count");
        ui.checkbox(
            &mut a.show_zone_mechanics,
            "Show Zone Mechanics Summary (Boss/Breach/Ritual/Strongbox)",
        );
        ui.checkbox(
            &mut a.show_world_threat_lines,
            "Draw World Threat Lines to Nearby Rare/Unique",
        );
        ui.separator();

        ui.checkbox(
            &mut a.show_center_debuffs,
            "Show Active Debuffs Widget (drag on screen while menu open)",
        );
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
        ui.add(
            egui::Slider::new(&mut a.debuffs_thickness, 1.0..=18.0)
                .text("Line / Border Thickness (px)"),
        );
        ui.add(egui::Slider::new(&mut a.debuffs_spacing, 2.0..=28.0).text("Spacing (px)"));
        ui.add(egui::Slider::new(&mut a.debuffs_bg_opacity, 0.0..=1.0).text("Background Opacity"));
        ui.add(egui::Slider::new(&mut a.debuffs_max_visible, 1..=12).text("Max Debuffs Shown"));
        ui.add(
            egui::Slider::new(&mut a.debuffs_x_offset, -600.0..=600.0)
                .text("Debuffs X Offset from Center"),
        );
        ui.add(
            egui::Slider::new(&mut a.debuffs_y_offset, -450.0..=450.0)
                .text("Debuffs Y Offset from Center"),
        );

        ui.separator();
        ui.checkbox(
            &mut a.debuffs_sound_enabled,
            "Play Alert Sound When Debuff Hits You",
        );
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
                            let fname = p
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("sound");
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
}
