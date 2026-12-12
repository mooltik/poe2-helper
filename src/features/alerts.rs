use crate::config::AlertsConfig;
use crate::game::entity::{EntityKind, Rarity};
use crate::game::world::world_to_screen;
use crate::game::{GameSnapshot, GameStateKind};
use egui::{Color32, FontId, Painter, Pos2, Rect, Stroke, Vec2};

pub fn draw_alerts_and_hud(
    painter: &Painter,
    snap: &GameSnapshot,
    cfg: &AlertsConfig,
    menu_open: bool,
    toggle_key: &str,
    screen_rect: Rect,
    town_ok: bool,
) {
    // 1. World threat lines to nearby Rare / Unique monsters (WhereAreYouGoing-style)
    if town_ok && cfg.show_world_threat_lines && snap.state == GameStateKind::InGame && !snap.any_large_panel_open {
            let win_w = screen_rect.width();
            let win_h = screen_rect.height();
            let p_screen = screen_rect.center();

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

    // 2. Compact Status / Alerts HUD
    if !cfg.show_hud_panel && !menu_open {
        return;
    }

    let mut lines: Vec<(String, Color32)> = Vec::new();
    if !snap.connected {
        lines.push((format!("PoE2 Helper | {}", snap.status_msg), Color32::from_rgb(255, 180, 90)));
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
