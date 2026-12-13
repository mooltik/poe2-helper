use crate::core::audio::{discover_local_sounds, play_sound_async};
use crate::core::config::{
    SkillBarLayout, SkillBarSkin, SkillDisplayMode, SkillPoolEntry, SkillSoundOverride,
    SkillsConfig, SoundPreset,
};
use crate::plugins::{FrameContext, Plugin, UiContext};
use crate::game::entity::PlayerSkillInfo;
use crate::game::{GameSnapshot, GameStateKind};
use egui::{Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

struct TrackedSkillCd {
    last_active_count: i32,
    last_usable: bool,
    cd_started_at: Option<Instant>,
    total_cd_sec: f32,
    ready_flash_until: Option<Instant>,
}

struct RenderSkillTile {
    name: String,
    active_cooldowns: i32,
    total_uses: i32,
    is_usable: bool,
    rem_sec: f32,
    total_sec: f32,
    flashing: bool,
    is_live: bool,
}

pub struct SkillBarTracker {
    tracked: HashMap<u32, TrackedSkillCd>,
    last_sound_at: HashMap<String, Instant>,
    last_area_hash: u32,
    new_skill_name: String,
}

impl SkillBarTracker {
    pub fn new() -> Self {
        Self {
            tracked: HashMap::new(),
            last_sound_at: HashMap::new(),
            last_area_hash: 0,
            new_skill_name: String::new(),
        }
    }

    pub fn update_and_draw(
        &mut self,
        ctx: &egui::Context,
        painter: &Painter,
        snap: &GameSnapshot,
        cfg: &mut SkillsConfig,
        menu_open: bool,
        screen_rect: Rect,
    ) {
        if !cfg.enabled {
            return;
        }
        let in_game = snap.connected && snap.state == GameStateKind::InGame;
        if !in_game && !menu_open {
            return;
        }
        if snap.area_hash != self.last_area_hash {
            self.last_area_hash = snap.area_hash;
            self.tracked.clear();
        }

        let now = Instant::now();

        // 1. Auto-discover live skills into persistent settings pool
        if in_game && cfg.auto_add_to_pool {
            for sk in &snap.player_skills {
                if let Some(existing) = cfg
                    .skill_pool
                    .iter_mut()
                    .find(|e| e.name.eq_ignore_ascii_case(&sk.name))
                {
                    existing.last_cooldown_ms = sk.total_cooldown_ms;
                    existing.last_total_uses = sk.total_uses;
                } else {
                    let default_show = match cfg.display_mode {
                        SkillDisplayMode::AutoCooldowns => {
                            sk.total_cooldown_ms > 0 || sk.active_cooldowns > 0
                        }
                        SkillDisplayMode::ManualOnly => false,
                        SkillDisplayMode::AllDetected => true,
                    };
                    cfg.skill_pool.push(SkillPoolEntry {
                        name: sk.name.clone(),
                        show_on_bar: default_show,
                        last_cooldown_ms: sk.total_cooldown_ms,
                        last_total_uses: sk.total_uses,
                    });
                }
            }
        }

        // Map of which skills are allowed to show/alert from pool
        let pool_show_map: HashMap<String, bool> = cfg
            .skill_pool
            .iter()
            .map(|e| (e.name.to_ascii_lowercase(), e.show_on_bar))
            .collect();

        // 2. Update cooldown timers and fire ready sound
        let mut live_by_name: HashMap<String, (&PlayerSkillInfo, f32, f32, bool)> = HashMap::new();
        for sk in &snap.player_skills {
            let entry = self.tracked.entry(sk.skill_key).or_insert_with(|| TrackedSkillCd {
                last_active_count: sk.active_cooldowns,
                last_usable: sk.is_usable,
                cd_started_at: if sk.active_cooldowns > 0 {
                    Some(now)
                } else {
                    None
                },
                total_cd_sec: (sk.total_cooldown_ms.max(0) as f32) / 1000.0,
                ready_flash_until: None,
            });

            if sk.total_cooldown_ms > 0 {
                entry.total_cd_sec = (sk.total_cooldown_ms as f32) / 1000.0;
            }

            let is_enabled_on_bar = pool_show_map
                .get(&sk.name.to_ascii_lowercase())
                .copied()
                .unwrap_or_else(|| match cfg.display_mode {
                    SkillDisplayMode::AutoCooldowns => {
                        sk.total_cooldown_ms > 0 || sk.active_cooldowns > 0
                    }
                    SkillDisplayMode::ManualOnly => false,
                    SkillDisplayMode::AllDetected => true,
                });

            if sk.active_cooldowns > entry.last_active_count {
                entry.cd_started_at = Some(now);
            } else if (sk.active_cooldowns == 0 && entry.last_active_count > 0)
                || (!entry.last_usable && sk.is_usable && entry.last_active_count > 0)
            {
                if sk.active_cooldowns == 0 {
                    entry.cd_started_at = None;
                } else {
                    entry.cd_started_at = Some(now);
                }
                entry.ready_flash_until = Some(now + std::time::Duration::from_millis(950));
                if cfg.sound_enabled && is_enabled_on_bar {
                    let s_key = sk.name.to_ascii_lowercase();
                    let recently_played = self
                        .last_sound_at
                        .get(&s_key)
                        .map(|t| now.duration_since(*t).as_millis() < 350)
                        .unwrap_or(false);
                    if !recently_played {
                        self.last_sound_at.insert(s_key, now);
                        let (preset, custom) = if let Some(ov) = cfg.per_skill_sounds.get(&sk.name) {
                            (ov.preset, ov.custom_path.as_str())
                        } else {
                            (cfg.default_sound, cfg.custom_sound_path.as_str())
                        };
                        play_sound_async(preset, custom, cfg.sound_volume);
                    }
                }
            }

            entry.last_active_count = sk.active_cooldowns;
            entry.last_usable = sk.is_usable;

            let rem_sec = if sk.active_cooldowns > 0 {
                if let Some(started) = entry.cd_started_at {
                    let elapsed = now.duration_since(started).as_secs_f32();
                    (entry.total_cd_sec - elapsed).max(0.0)
                } else {
                    entry.total_cd_sec
                }
            } else {
                0.0
            };
            let flashing = entry
                .ready_flash_until
                .map(|until| now < until)
                .unwrap_or(false);

            let key = sk.name.to_ascii_lowercase();
            let candidate = (sk, rem_sec, entry.total_cd_sec, flashing);
            match live_by_name.get(&key) {
                Some(&(prev_sk, prev_rem, _, prev_flash))
                    if prev_sk.active_cooldowns > sk.active_cooldowns
                        || (prev_sk.active_cooldowns == sk.active_cooldowns
                            && (prev_rem > rem_sec || (prev_flash && !flashing))) => {}
                _ => {
                    live_by_name.insert(key, candidate);
                }
            }
        }

        // 3. Build ordered list of tiles from settings pool
        let mut visible_skills: Vec<RenderSkillTile> = Vec::new();
        let mut seen_lower = HashSet::new();

        for p in &cfg.skill_pool {
            if !p.show_on_bar {
                continue;
            }
            let key = p.name.to_ascii_lowercase();
            seen_lower.insert(key.clone());
            if let Some(&(sk, rem_sec, total_sec, flashing)) = live_by_name.get(&key) {
                visible_skills.push(RenderSkillTile {
                    name: sk.name.clone(),
                    active_cooldowns: sk.active_cooldowns,
                    total_uses: sk.total_uses,
                    is_usable: sk.is_usable,
                    rem_sec,
                    total_sec,
                    flashing,
                    is_live: true,
                });
            } else if menu_open {
                visible_skills.push(RenderSkillTile {
                    name: p.name.clone(),
                    active_cooldowns: 0,
                    total_uses: p.last_total_uses.max(1),
                    is_usable: true,
                    rem_sec: 0.0,
                    total_sec: (p.last_cooldown_ms.max(0) as f32) / 1000.0,
                    flashing: false,
                    is_live: false,
                });
            }
        }

        // Fallback when auto_add_to_pool is disabled: still show unpooled live skills in Auto/All modes
        if !cfg.auto_add_to_pool && cfg.display_mode != SkillDisplayMode::ManualOnly {
            for sk in &snap.player_skills {
                let key = sk.name.to_ascii_lowercase();
                if seen_lower.contains(&key) || pool_show_map.contains_key(&key) {
                    continue;
                }
                if cfg.display_mode == SkillDisplayMode::AutoCooldowns
                    && sk.total_cooldown_ms <= 0
                    && sk.active_cooldowns == 0
                {
                    continue;
                }
                if let Some(&(_, rem_sec, total_sec, flashing)) = live_by_name.get(&key) {
                    visible_skills.push(RenderSkillTile {
                        name: sk.name.clone(),
                        active_cooldowns: sk.active_cooldowns,
                        total_uses: sk.total_uses,
                        is_usable: sk.is_usable,
                        rem_sec,
                        total_sec,
                        flashing,
                        is_live: true,
                    });
                }
            }
        }

        let total_before_limit = visible_skills.len();
        if cfg.max_visible_skills > 0 {
            visible_skills.truncate(cfg.max_visible_skills);
        }

        if visible_skills.is_empty() && !menu_open {
            return;
        }
        if snap.any_large_panel_open && !menu_open {
            return;
        }

        let item_w = cfg.bar_width.clamp(22.0, 320.0);
        let item_h = cfg.bar_height.clamp(14.0, 200.0);
        let gap = cfg.item_spacing.clamp(2.0, 28.0);
        let thickness = cfg.bar_thickness.clamp(1.0, 18.0);
        let bg_alpha = (cfg.bg_opacity.clamp(0.0, 1.0) * 255.0) as u8;
        let count = visible_skills.len().max(1);

        let (total_w, total_h) = match cfg.layout {
            SkillBarLayout::Horizontal => (
                count as f32 * item_w + (count.saturating_sub(1) as f32) * gap,
                item_h + 10.0,
            ),
            SkillBarLayout::Vertical => (
                item_w,
                count as f32 * item_h + (count.saturating_sub(1) as f32) * gap + 6.0,
            ),
        };

        let anchor = Pos2::new(
            (screen_rect.width() * cfg.pos_x_pct).clamp(
                total_w * 0.5 + 8.0,
                (screen_rect.width() - total_w * 0.5 - 8.0).max(total_w * 0.5 + 8.0),
            ),
            (screen_rect.height() * cfg.pos_y_pct).clamp(
                total_h * 0.5 + 8.0,
                (screen_rect.height() - total_h * 0.5 - 8.0).max(total_h * 0.5 + 8.0),
            ),
        );
        let bar_rect = Rect::from_center_size(anchor, Vec2::new(total_w, total_h));

        // Allow mouse dragging + slot +/- controls directly on screen while Insert settings menu is open
        if menu_open {
            egui::Area::new(egui::Id::new("poe2_skillbar_drag_handle"))
                .fixed_pos(bar_rect.min - Vec2::new(0.0, 24.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    egui::Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(24, 40, 68, 220))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (drag_rect, resp) = ui.allocate_exact_size(
                                    Vec2::new((total_w - 64.0).max(96.0), 16.0),
                                    Sense::drag(),
                                );
                                if resp.dragged() {
                                    let d = resp.drag_delta();
                                    cfg.pos_x_pct = ((anchor.x + d.x) / screen_rect.width().max(1.0))
                                        .clamp(0.05, 0.95);
                                    cfg.pos_y_pct = ((anchor.y + d.y) / screen_rect.height().max(1.0))
                                        .clamp(0.05, 0.95);
                                }
                                ui.painter().text(
                                    drag_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    ":: Drag Skill Bar ::",
                                    FontId::proportional(11.0),
                                    Color32::from_rgb(200, 230, 255),
                                );
                                if ui.small_button("-").clicked() {
                                    let cur = if cfg.max_visible_skills == 0 {
                                        total_before_limit.max(1)
                                    } else {
                                        cfg.max_visible_skills
                                    };
                                    cfg.max_visible_skills = cur.saturating_sub(1).max(1);
                                }
                                let cap_lbl = if cfg.max_visible_skills == 0 {
                                    "All".to_string()
                                } else {
                                    cfg.max_visible_skills.to_string()
                                };
                                ui.label(
                                    egui::RichText::new(cap_lbl)
                                        .size(11.0)
                                        .color(Color32::from_rgb(230, 240, 255)),
                                );
                                if ui.small_button("+").clicked() {
                                    if cfg.max_visible_skills > 0 {
                                        let next = cfg.max_visible_skills + 1;
                                        if total_before_limit > 0 && next >= total_before_limit {
                                            cfg.max_visible_skills = 0;
                                        } else {
                                            cfg.max_visible_skills = next.min(16);
                                        }
                                    }
                                }
                            });
                        });
                });
        }

        if visible_skills.is_empty() {
            painter.rect_filled(bar_rect, 6.0, Color32::from_rgba_unmultiplied(15, 18, 25, 160));
            painter.text(
                bar_rect.center(),
                egui::Align2::CENTER_CENTER,
                "Skills Bar (add skills in Skills & Sounds)",
                FontId::proportional(11.5),
                Color32::from_rgb(170, 185, 205),
            );
            return;
        }

        let start_x = bar_rect.min.x;
        let top_y = bar_rect.min.y;
        for (i, sk) in visible_skills.iter().enumerate() {
            let r = match cfg.layout {
                SkillBarLayout::Horizontal => {
                    let x = start_x + i as f32 * (item_w + gap);
                    Rect::from_min_size(Pos2::new(x, top_y), Vec2::new(item_w, item_h))
                }
                SkillBarLayout::Vertical => {
                    let y = top_y + i as f32 * (item_h + gap);
                    Rect::from_min_size(Pos2::new(start_x, y), Vec2::new(item_w, item_h))
                }
            };
            draw_skill_item(painter, r, sk, cfg.skin, thickness, bg_alpha);
        }
    }
}

fn draw_skill_item(
    painter: &Painter,
    r: Rect,
    sk: &RenderSkillTile,
    skin: SkillBarSkin,
    thickness: f32,
    bg_alpha: u8,
) {
    let on_cd = sk.active_cooldowns > 0 || !sk.is_usable;
    let cd_frac = if on_cd && sk.total_sec > 0.05 {
        (sk.rem_sec / sk.total_sec).clamp(0.0, 1.0)
    } else if on_cd {
        1.0
    } else {
        0.0
    };
    let ready_frac = 1.0 - cd_frac;

    let timer_str = if !sk.is_live {
        "...".to_string()
    } else if on_cd {
        if sk.rem_sec > 0.05 {
            format!("{:.1}s", sk.rem_sec)
        } else {
            "...".to_string()
        }
    } else {
        "RDY".to_string()
    };

    let charges_str = if sk.total_uses > 1 {
        let avail = (sk.total_uses - sk.active_cooldowns).max(0);
        Some(format!("{avail}/{}", sk.total_uses))
    } else {
        None
    };

    match skin {
        SkillBarSkin::HorizontalBars => {
            let rounding = (r.height() * 0.28).clamp(3.0, 10.0);
            let border_w = (thickness * 0.35).clamp(1.0, 3.0);
            let accent = if !sk.is_live {
                Color32::from_rgb(120, 130, 150)
            } else if sk.flashing {
                Color32::from_rgb(120, 255, 190)
            } else if !on_cd {
                Color32::from_rgb(72, 205, 155)
            } else {
                Color32::from_rgb(240, 155, 65)
            };

            painter.rect_filled(r, rounding, Color32::from_rgba_unmultiplied(16, 20, 30, bg_alpha));

            // Inner progress bar (drains or fills left-to-right)
            let fill_w = (r.width() * ready_frac).clamp(0.0, r.width());
            if fill_w > 1.0 {
                let fill_col = if sk.flashing {
                    Color32::from_rgba_unmultiplied(100, 255, 180, 150)
                } else if !on_cd {
                    Color32::from_rgba_unmultiplied(55, 185, 135, 115)
                } else {
                    Color32::from_rgba_unmultiplied(235, 135, 50, 125)
                };
                let fill_rect = Rect::from_min_size(r.min, Vec2::new(fill_w, r.height()));
                painter.rect_filled(fill_rect, rounding, fill_col);
            }

            // Bottom accent progress line with exact thickness
            let line_h = thickness.clamp(1.5, (r.height() * 0.35).max(2.0));
            let line_rect = Rect::from_min_size(
                Pos2::new(r.min.x, r.max.y - line_h),
                Vec2::new((r.width() * ready_frac).max(2.0), line_h),
            );
            painter.rect_filled(line_rect, 2.0, accent);

            painter.rect_stroke(
                r,
                rounding,
                Stroke::new(border_w, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 180)),
                egui::StrokeKind::Inside,
            );

            let font_sz = (r.height() * 0.48).clamp(10.0, 16.0);
            let label = fit_label(&sk.name, r.width() - 56.0, font_sz);
            painter.text(
                Pos2::new(r.min.x + 8.0, r.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                FontId::proportional(font_sz),
                Color32::from_rgb(238, 244, 255),
            );

            let right_txt = if let Some(ch) = charges_str {
                format!("{ch}  {timer_str}")
            } else {
                timer_str
            };
            painter.text(
                Pos2::new(r.max.x - 8.0, r.center().y),
                egui::Align2::RIGHT_CENTER,
                right_txt,
                FontId::proportional(font_sz),
                if on_cd {
                    Color32::from_rgb(255, 225, 135)
                } else {
                    Color32::from_rgb(135, 255, 185)
                },
            );
        }

        SkillBarSkin::VerticalBars => {
            let rounding = (r.width() * 0.25).clamp(3.0, 10.0);
            let border_w = (thickness * 0.35).clamp(1.0, 3.0);
            let accent = if !sk.is_live {
                Color32::from_rgb(120, 130, 150)
            } else if sk.flashing {
                Color32::from_rgb(120, 255, 190)
            } else if !on_cd {
                Color32::from_rgb(72, 205, 155)
            } else {
                Color32::from_rgb(240, 155, 65)
            };

            painter.rect_filled(r, rounding, Color32::from_rgba_unmultiplied(16, 20, 30, bg_alpha));

            let fill_h = (r.height() * ready_frac).clamp(0.0, r.height());
            if fill_h > 1.0 {
                let fill_col = if sk.flashing {
                    Color32::from_rgba_unmultiplied(100, 255, 180, 150)
                } else if !on_cd {
                    Color32::from_rgba_unmultiplied(55, 185, 135, 115)
                } else {
                    Color32::from_rgba_unmultiplied(235, 135, 50, 135)
                };
                let fill_rect = Rect::from_min_size(
                    Pos2::new(r.min.x, r.max.y - fill_h),
                    Vec2::new(r.width(), fill_h),
                );
                painter.rect_filled(fill_rect, rounding, fill_col);
            }

            // Left accent edge strip controlled by thickness
            let strip_w = thickness.clamp(1.5, (r.width() * 0.30).max(2.0));
            let strip_rect = Rect::from_min_size(
                Pos2::new(r.min.x, r.max.y - fill_h.max(3.0)),
                Vec2::new(strip_w, fill_h.max(3.0)),
            );
            painter.rect_filled(strip_rect, 2.0, accent);

            painter.rect_stroke(
                r,
                rounding,
                Stroke::new(border_w, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 185)),
                egui::StrokeKind::Inside,
            );

            let short = abbreviate_skill(&sk.name);
            painter.text(
                Pos2::new(r.center().x, r.min.y + 4.0),
                egui::Align2::CENTER_TOP,
                short,
                FontId::proportional((r.width() * 0.28).clamp(9.0, 12.5)),
                Color32::from_rgb(235, 242, 255),
            );
            painter.text(
                Pos2::new(r.center().x, r.max.y - 4.0),
                egui::Align2::CENTER_BOTTOM,
                timer_str,
                FontId::proportional((r.width() * 0.30).clamp(9.5, 14.0)),
                if on_cd {
                    Color32::from_rgb(255, 225, 135)
                } else {
                    Color32::from_rgb(135, 255, 185)
                },
            );
        }

        SkillBarSkin::MinimalLine => {
            let accent = if !sk.is_live {
                Color32::from_rgb(130, 140, 160)
            } else if sk.flashing {
                Color32::from_rgb(130, 255, 200)
            } else if !on_cd {
                Color32::from_rgb(95, 225, 175)
            } else {
                Color32::from_rgb(245, 165, 75)
            };

            if bg_alpha > 20 {
                painter.rect_filled(
                    r,
                    4.0,
                    Color32::from_rgba_unmultiplied(10, 12, 18, (bg_alpha as f32 * 0.45) as u8),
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
                Color32::from_rgba_unmultiplied(255, 255, 255, 38),
            );
            let prog_w = (track_rect.width() * ready_frac).clamp(0.0, track_rect.width());
            if prog_w > 0.5 {
                let prog_rect = Rect::from_min_size(track_rect.min, Vec2::new(prog_w, line_h));
                painter.rect_filled(prog_rect, line_h * 0.5, accent);
            }

            let font_sz = ((r.height() - line_h) * 0.62).clamp(10.0, 15.0);
            let text_y = (r.min.y + track_rect.min.y) * 0.5;
            let label = fit_label(&sk.name, r.width() - 46.0, font_sz);
            painter.text(
                Pos2::new(r.min.x + 4.0, text_y),
                egui::Align2::LEFT_CENTER,
                label,
                FontId::proportional(font_sz),
                Color32::from_rgb(240, 245, 255),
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
                SkillBarSkin::ModernTiles => 5.0,
                SkillBarSkin::NeonGlow => 3.0,
                _ => 5.0,
            };
            let border_w = match skin {
                SkillBarSkin::NeonGlow => (thickness * 0.65).clamp(1.8, 5.0),
                SkillBarSkin::GlassPill => (thickness * 0.40).clamp(1.0, 3.0),
                _ => (thickness * 0.45).clamp(1.2, 4.0),
            };

            let (bg_col, border_col, fill_col) = match skin {
                SkillBarSkin::GlassPill => {
                    let bg = Color32::from_rgba_unmultiplied(24, 30, 44, bg_alpha);
                    let border = if !sk.is_live {
                        Color32::from_rgba_unmultiplied(160, 175, 200, 120)
                    } else if sk.flashing {
                        Color32::from_rgb(145, 255, 210)
                    } else if !on_cd {
                        Color32::from_rgba_unmultiplied(120, 230, 195, 210)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 185, 110, 210)
                    };
                    let fill = Color32::from_rgba_unmultiplied(245, 145, 75, 90);
                    (bg, border, fill)
                }
                SkillBarSkin::NeonGlow => {
                    let bg = Color32::from_rgba_unmultiplied(8, 10, 18, bg_alpha);
                    let border = if !sk.is_live {
                        Color32::from_rgb(95, 105, 130)
                    } else if sk.flashing {
                        Color32::from_rgb(0, 255, 220)
                    } else if !on_cd {
                        Color32::from_rgb(40, 235, 255)
                    } else {
                        Color32::from_rgb(255, 70, 175)
                    };
                    let fill = Color32::from_rgba_unmultiplied(255, 50, 155, 95);
                    (bg, border, fill)
                }
                _ => {
                    let bg = Color32::from_rgba_unmultiplied(12, 15, 22, bg_alpha);
                    let border = if !sk.is_live {
                        Color32::from_rgb(110, 120, 140)
                    } else if sk.flashing {
                        Color32::from_rgb(110, 255, 160)
                    } else if !on_cd {
                        Color32::from_rgb(75, 205, 130)
                    } else {
                        Color32::from_rgb(225, 145, 50)
                    };
                    let fill = Color32::from_rgba_unmultiplied(210, 95, 35, 95);
                    (bg, border, fill)
                }
            };

            painter.rect_filled(r, rounding, bg_col);

            // Subtle frosted top highlight for GlassPill
            if skin == SkillBarSkin::GlassPill {
                let top_gloss = Rect::from_min_size(r.min, Vec2::new(r.width(), r.height() * 0.36));
                painter.rect_filled(
                    top_gloss,
                    rounding,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 18),
                );
            }

            if on_cd && cd_frac > 0.01 {
                let fill_h = r.height() * cd_frac;
                let overlay_rect = Rect::from_min_size(
                    Pos2::new(r.min.x, r.max.y - fill_h),
                    Vec2::new(r.width(), fill_h),
                );
                painter.rect_filled(overlay_rect, (rounding * 0.6).max(2.0), fill_col);
            } else if sk.flashing {
                painter.rect_filled(
                    r,
                    rounding,
                    Color32::from_rgba_unmultiplied(90, 255, 185, 70),
                );
            }

            // Outer glow ring for NeonGlow
            if skin == SkillBarSkin::NeonGlow {
                painter.rect_stroke(
                    r.expand(1.5),
                    rounding + 1.0,
                    Stroke::new(
                        border_w + 2.0,
                        Color32::from_rgba_unmultiplied(border_col.r(), border_col.g(), border_col.b(), 65),
                    ),
                    egui::StrokeKind::Outside,
                );
            }

            painter.rect_stroke(
                r,
                rounding,
                Stroke::new(if sk.flashing { border_w + 0.8 } else { border_w }, border_col),
                egui::StrokeKind::Outside,
            );

            let short = abbreviate_skill(&sk.name);
            painter.text(
                Pos2::new(r.center().x, r.min.y + 4.0),
                egui::Align2::CENTER_TOP,
                short,
                FontId::proportional((min_dim * 0.21).clamp(9.5, 13.5)),
                Color32::from_rgb(230, 238, 252),
            );

            let center_col = if !sk.is_live {
                Color32::from_rgb(150, 160, 180)
            } else if on_cd {
                Color32::from_rgb(255, 220, 120)
            } else if skin == SkillBarSkin::NeonGlow {
                Color32::from_rgb(80, 245, 255)
            } else {
                Color32::from_rgb(115, 255, 175)
            };
            painter.text(
                r.center() + Vec2::new(0.0, 4.0),
                egui::Align2::CENTER_CENTER,
                timer_str,
                FontId::proportional((min_dim * if on_cd { 0.30 } else { 0.24 }).clamp(10.5, 22.0)),
                center_col,
            );

            if let Some(ch) = charges_str {
                painter.text(
                    Pos2::new(r.center().x, r.max.y + 2.0),
                    egui::Align2::CENTER_TOP,
                    ch,
                    FontId::proportional(10.5),
                    Color32::from_rgb(185, 220, 255),
                );
            }
        }
    }
}

fn fit_label(name: &str, max_px: f32, font_sz: f32) -> String {
    let max_chars = ((max_px / (font_sz * 0.58)).floor() as usize).max(4);
    if name.chars().count() <= max_chars {
        name.to_string()
    } else {
        let mut s: String = name.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

fn abbreviate_skill(name: &str) -> String {
    let clean = name.trim();
    if clean.chars().count() <= 8 {
        return clean.to_string();
    }
    let mut caps = String::new();
    for ch in clean.chars() {
        if ch.is_uppercase() {
            caps.push(ch);
        }
    }
    if caps.chars().count() >= 2 && caps.chars().count() <= 5 {
        return caps;
    }
    clean.chars().take(7).collect()
}

impl Plugin for SkillBarTracker {
    fn id(&self) -> &'static str {
        "skills"
    }

    fn name(&self) -> &'static str {
        "Skills & Sounds"
    }

    fn on_frame(&mut self, frame: &mut FrameContext<'_>) {
        if frame.town_ok || frame.menu_open {
            self.update_and_draw(
                frame.ctx,
                frame.painter,
                frame.snap,
                &mut frame.cfg.skills,
                frame.menu_open,
                frame.screen_rect,
            );
        }
    }

    fn on_settings_ui(&mut self, ui: &mut egui::Ui, ctx: &mut UiContext<'_>) {
        let s = &mut ctx.cfg.skills;
        let snap = ctx.snap;
        let local_sounds = &mut *ctx.local_sounds;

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
        ui.add(
            egui::Slider::new(&mut s.bar_thickness, 1.0..=18.0)
                .text("Line / Border Thickness (px)"),
        );
        ui.add(egui::Slider::new(&mut s.item_spacing, 2.0..=28.0).text("Spacing (px)"));
        ui.add(egui::Slider::new(&mut s.bg_opacity, 0.0..=1.0).text("Background Opacity"));
        ui.add(egui::Slider::new(&mut s.pos_x_pct, 0.05..=0.95).text("Bar X (% screen)"));
        ui.add(egui::Slider::new(&mut s.pos_y_pct, 0.05..=0.95).text("Bar Y (% screen)"));
        ui.separator();

        ui.checkbox(
            &mut s.sound_enabled,
            "Play Sound When Skill Cooldown Finishes",
        );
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
                            let fname = p
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("sound");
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
                egui::TextEdit::singleline(&mut self.new_skill_name)
                    .desired_width(180.0)
                    .hint_text("Exact skill name..."),
            );
            if ui.button("+ Add").clicked() {
                let trimmed = self.new_skill_name.trim().to_string();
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
                    self.new_skill_name.clear();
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
                                        let fname = p
                                            .file_name()
                                            .and_then(|n| n.to_str())
                                            .unwrap_or("sound");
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
}
