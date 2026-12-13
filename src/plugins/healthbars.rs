use crate::core::config::HealthBarsConfig;
use crate::plugins::{FrameContext, Plugin, UiContext};
use crate::game::entity::{EntityKind, Rarity};
use crate::game::world::world_to_screen;
use crate::game::{GameSnapshot, GameStateKind};
use egui::{Color32, FontId, Painter, Pos2, Rect, Stroke, Vec2};
use std::collections::HashMap;

pub struct HealthBarsState {
    smooth_pos: HashMap<u32, Pos2>,
    last_area_hash: u32,
}

impl HealthBarsState {
    pub fn new() -> Self {
        Self {
            smooth_pos: HashMap::new(),
            last_area_hash: 0,
        }
    }

    pub fn draw(
        &mut self,
        painter: &Painter,
        snap: &GameSnapshot,
        cfg: &HealthBarsConfig,
        screen_rect: Rect,
    ) {
        if !cfg.enabled || snap.state != GameStateKind::InGame || snap.any_large_panel_open {
            return;
        }
        if snap.area_hash != self.last_area_hash {
            self.last_area_hash = snap.area_hash;
            self.smooth_pos.clear();
        }

        let win_w = screen_rect.width();
        let win_h = screen_rect.height();

        for ent in &snap.entities {
            if ent.is_dead || ent.is_hidden {
                continue;
            }
            let Some(ref life) = ent.life else {
                continue;
            };
            if !life.is_alive() {
                continue;
            }

            let (show, border_col, fill_col, cull_pct) = match ent.kind {
                EntityKind::PlayerSelf => (
                    cfg.show_self,
                    Color32::WHITE,
                    Color32::from_rgb(45, 200, 90),
                    0,
                ),
                EntityKind::PlayerOther => (
                    cfg.show_friendly,
                    Color32::from_rgb(120, 255, 160),
                    Color32::from_rgb(45, 200, 90),
                    0,
                ),
                EntityKind::Monster => {
                    if ent.is_friendly {
                        (
                            cfg.show_friendly,
                            Color32::from_rgb(80, 220, 120),
                            Color32::from_rgb(45, 190, 85),
                            0,
                        )
                    } else {
                        match ent.rarity {
                            Rarity::Normal => (
                                cfg.show_normal,
                                Color32::from_rgb(140, 140, 140),
                                Color32::from_rgb(205, 45, 45),
                                cfg.cull_normal_pct,
                            ),
                            Rarity::Magic => (
                                cfg.show_magic,
                                Color32::from_rgb(75, 150, 255),
                                Color32::from_rgb(220, 55, 55),
                                cfg.cull_magic_pct,
                            ),
                            Rarity::Rare => (
                                cfg.show_rare,
                                Color32::from_rgb(255, 215, 40),
                                Color32::from_rgb(235, 65, 40),
                                cfg.cull_rare_pct,
                            ),
                            Rarity::Unique => (
                                cfg.show_unique,
                                Color32::from_rgb(255, 115, 20),
                                Color32::from_rgb(245, 75, 25),
                                cfg.cull_unique_pct,
                            ),
                        }
                    }
                }
                _ => continue,
            };

            if !show {
                continue;
            }

            let height = ent.world_pos.z - ent.model_bounds.z - 15.0;
            let Some(raw_pos) = world_to_screen(&snap.w2s_matrix, ent.world_pos, height, win_w, win_h) else {
                continue;
            };
            if raw_pos.x < -100.0 || raw_pos.x > win_w + 100.0 || raw_pos.y < -100.0 || raw_pos.y > win_h + 100.0 {
                continue;
            }
            let target = Pos2::new(raw_pos.x, raw_pos.y);
            let pos = if let Some(&prev) = self.smooth_pos.get(&ent.id) {
                if prev.distance(target) < 120.0 {
                    Pos2::new(prev.x + (target.x - prev.x) * 0.45, prev.y + (target.y - prev.y) * 0.45)
                } else {
                    target
                }
            } else {
                target
            };
            self.smooth_pos.insert(ent.id, pos);

            let bar_rect = Rect::from_center_size(pos, Vec2::new(cfg.bar_width, cfg.bar_height));
            painter.rect_filled(bar_rect, 1.5, Color32::from_rgba_unmultiplied(12, 12, 16, 215));

            let hp_pct = life.health.pct().max(life.combined_hp_pct()) as f32 / 100.0;
            let cullable = cull_pct > 0 && life.combined_hp_pct() <= cull_pct;
            let bar_fill = if cullable { Color32::WHITE } else { fill_col };
            let fill_w = (cfg.bar_width * hp_pct).clamp(0.0, cfg.bar_width);
            if fill_w > 0.5 {
                let fill_rect = Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, cfg.bar_height));
                painter.rect_filled(fill_rect, 1.0, bar_fill);
            }

            if cfg.show_es_overlay && life.es.total > 0 {
                let es_pct = life.es.pct() as f32 / 100.0;
                let es_w = (cfg.bar_width * es_pct).clamp(0.0, cfg.bar_width);
                if es_w > 0.5 {
                    let es_rect = Rect::from_min_size(
                        bar_rect.min,
                        Vec2::new(es_w, (cfg.bar_height * 0.38).max(2.5)),
                    );
                    painter.rect_filled(es_rect, 0.5, Color32::from_rgb(95, 215, 255));
                }
            }

            painter.rect_stroke(
                bar_rect,
                1.5,
                Stroke::new(if cullable { 1.8_f32 } else { 1.1_f32 }, if cullable { Color32::GOLD } else { border_col }),
                egui::StrokeKind::Outside,
            );

            if cfg.show_hp_text {
                let total_pool = life.health.current + life.ward.current + life.es.current;
                let txt = format_hp(total_pool);
                painter.text(
                    Pos2::new(bar_rect.center().x, bar_rect.min.y - 2.0),
                    egui::Align2::CENTER_BOTTOM,
                    txt,
                    FontId::proportional(11.0),
                    Color32::WHITE,
                );
            }
        }
    }
}

fn format_hp(v: i32) -> String {
    if v >= 1_000_000 {
        format!("{:.2}M", v as f32 / 1_000_000.0)
    } else if v >= 1_000 {
        format!("{:.1}K", v as f32 / 1_000.0)
    } else {
        v.to_string()
    }
}

impl Plugin for HealthBarsState {
    fn id(&self) -> &'static str {
        "healthbars"
    }

    fn name(&self) -> &'static str {
        "HealthBars"
    }

    fn on_frame(&mut self, frame: &mut FrameContext<'_>) {
        if frame.town_ok {
            self.draw(
                frame.painter,
                frame.snap,
                &frame.cfg.healthbars,
                frame.screen_rect,
            );
        }
    }

    fn on_settings_ui(&mut self, ui: &mut egui::Ui, ctx: &mut UiContext<'_>) {
        let h = &mut ctx.cfg.healthbars;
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
}
