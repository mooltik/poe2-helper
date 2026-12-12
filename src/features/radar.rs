use crate::config::RadarConfig;
use crate::game::entity::EntityKind;
use crate::game::entity::Rarity;
use crate::game::terrain::{find_path, is_line_clear, TerrainData};
use crate::game::world::MapProjection;
use crate::game::{GameSnapshot, GameStateKind};
use egui::{Color32, ColorImage, FontId, Mesh, Painter, Pos2, Rect, Stroke, TextureHandle, TextureOptions, Vec2};
use glam::Vec2 as GVec2;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

const IMPORTANT_TGTS_JSON: &str = include_str!("../../assets/important_tgt_files.txt");
const BOSS_TGTS_JSON: &str = include_str!("../../assets/boss_arena_tgt_files.txt");
const STAIRS_TGTS_JSON: &str = include_str!("../../assets/stairs_tgt_files.txt");

const TEMPLE_TGT_PREFIX: &str = "Metadata/Terrain/Leagues/Incursion/Tiles/Features/Waygates/WaygateDevice";
const RUNESTONE_TGT_PREFIX: &str = "Metadata/Terrain/Leagues/Expedition/Tiles/CampaignRunes/";

pub struct PoiDatabase {
    pub important_by_area: HashMap<String, HashMap<String, String>>,
    pub boss_tgts: HashSet<String>,
    pub stairs_tgts: HashSet<String>,
}

impl PoiDatabase {
    pub fn load() -> Self {
        let important_by_area = serde_json::from_str(IMPORTANT_TGTS_JSON).unwrap_or_default();
        let boss_map: HashMap<String, String> =
            serde_json::from_str(BOSS_TGTS_JSON).unwrap_or_default();
        let stairs_map: HashMap<String, String> =
            serde_json::from_str(STAIRS_TGTS_JSON).unwrap_or_default();
        Self {
            important_by_area,
            boss_tgts: boss_map.into_keys().collect(),
            stairs_tgts: stairs_map.into_keys().collect(),
        }
    }
}

pub struct RadarState {
    poi_db: PoiDatabase,
    cached_area_hash: u32,
    cached_color: [u8; 4],
    map_texture: Option<TextureHandle>,
    map_tex_dims: (f32, f32),
    last_path_compute: Instant,
    cached_poi_paths: HashMap<String, Vec<GVec2>>,
}

impl RadarState {
    pub fn new() -> Self {
        Self {
            poi_db: PoiDatabase::load(),
            cached_area_hash: 0,
            cached_color: [0; 4],
            map_texture: None,
            map_tex_dims: (0.0, 0.0),
            last_path_compute: Instant::now() - Duration::from_secs(10),
            cached_poi_paths: HashMap::new(),
        }
    }

    fn ensure_map_texture(
        &mut self,
        ctx: &egui::Context,
        area_hash: u32,
        terrain: &TerrainData,
        color: [u8; 4],
    ) {
        if self.cached_area_hash == area_hash && self.cached_color == color && self.map_texture.is_some() {
            return;
        }
        self.cached_area_hash = area_hash;
        self.cached_color = color;
        self.cached_poi_paths.clear();
        self.map_texture = None;
        if let Some((w, h, rgba)) = terrain.build_walkable_rgba(color) {
            let img = ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            let tex = ctx.load_texture("poe2_walkable_map", img, TextureOptions::LINEAR);
            self.map_tex_dims = (w as f32, h as f32);
            self.map_texture = Some(tex);
        }
    }

    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        painter: &Painter,
        snap: &GameSnapshot,
        cfg: &RadarConfig,
        screen_rect: Rect,
    ) {
        if !cfg.enabled || !matches!(snap.state, GameStateKind::InGame | GameStateKind::Escape) {
            return;
        }
        if snap.any_large_panel_open {
            return;
        }
        let Some(ref terrain) = snap.terrain else {
            return;
        };

        if cfg.draw_walkable_map {
            self.ensure_map_texture(ctx, snap.area_hash, terrain, cfg.walkable_color);
        }

        // Collect POI targets for current area
        let mut pois: Vec<(String, String, GVec2)> = Vec::new();
        for area_key in [snap.area_id.as_str(), "common"] {
            if let Some(map) = self.poi_db.important_by_area.get(area_key) {
                for (tgt_key, label) in map {
                    if let Some(locs) = terrain.tgt_locations.get(tgt_key) {
                        for (idx, &loc) in locs.iter().enumerate() {
                            pois.push((format!("{area_key}|{tgt_key}|{idx}"), label.clone(), loc));
                        }
                    }
                }
            }
        }
        for (tgt_key, locs) in &terrain.tgt_locations {
            if self.poi_db.boss_tgts.contains(tgt_key) {
                for (idx, &loc) in locs.iter().enumerate() {
                    pois.push((format!("boss|{tgt_key}|{idx}"), "BOSS".to_string(), loc));
                }
            } else if self.poi_db.stairs_tgts.contains(tgt_key) {
                for (idx, &loc) in locs.iter().enumerate() {
                    pois.push((format!("stairs|{tgt_key}|{idx}"), "Stairs".to_string(), loc));
                }
            } else if tgt_key.starts_with(TEMPLE_TGT_PREFIX) && tgt_key.ends_with(":1-y:1") {
                for (idx, &loc) in locs.iter().enumerate() {
                    pois.push((format!("temple|{tgt_key}|{idx}"), "Vaal Ruins".to_string(), loc));
                }
            } else if tgt_key.starts_with(RUNESTONE_TGT_PREFIX) && tgt_key.ends_with(":1-y:1") {
                for (idx, &loc) in locs.iter().enumerate() {
                    pois.push((format!("rune|{tgt_key}|{idx}"), "Runes".to_string(), loc));
                }
            }
        }

        // Throttled A* path recomputation for POIs
        if cfg.show_poi_paths && !pois.is_empty() && self.last_path_compute.elapsed().as_millis() >= 250 {
            self.last_path_compute = Instant::now();
            self.cached_poi_paths.clear();
            for (k, _, loc) in &pois {
                if snap.player_grid.distance(*loc) > 15.0 {
                    if let Some(path) = find_path(terrain, snap.player_grid, *loc) {
                        self.cached_poi_paths.insert(k.clone(), path);
                    }
                }
            }
        }

        if cfg.draw_large_map && snap.large_map.is_visible && !snap.world_map_visible {
            let lm = &snap.large_map;
            // In LargeMapUiElement, lm.pos IS already the map Center (base.Position).
            let center = GVec2::new(
                lm.pos.x + lm.shift.x + lm.default_shift.x + 0.6 + cfg.large_map_x_offset,
                lm.pos.y + lm.shift.y + lm.default_shift.y + 0.3 + cfg.large_map_y_offset,
            );
            let modified_zoom = cfg.large_map_scale_mult * lm.zoom * 0.187812;
            let proj = MapProjection::new(center, screen_rect.height(), modified_zoom);
            self.draw_map_layer(painter, snap, terrain, cfg, &pois, proj, screen_rect);
        }

        if cfg.draw_minimap && snap.mini_map.is_visible {
            let mm = &snap.mini_map;
            let center = GVec2::new(
                mm.pos.x + (mm.size.x * 0.5) + mm.default_shift.x + mm.shift.x - 5.0 + cfg.minimap_x_offset,
                mm.pos.y + (mm.size.y * 0.5) + mm.default_shift.y + mm.shift.y,
            );
            let scale = mm.zoom * cfg.minimap_zoom_mult * 0.748;
            let proj = MapProjection::new(center, mm.size.y, scale);
            let clip = Rect::from_min_size(
                Pos2::new(mm.pos.x, mm.pos.y),
                Vec2::new(mm.size.x.max(50.0), mm.size.y.max(50.0)),
            );
            let clipped = painter.with_clip_rect(clip);
            self.draw_map_layer(&clipped, snap, terrain, cfg, &pois, proj, clip);
        }

        // Monster directional arrows around screen center
        if cfg.show_monster_arrows {
            let p_screen = screen_rect.center();
            for ent in &snap.entities {
                if ent.kind != EntityKind::Monster || ent.is_dead || ent.is_friendly {
                    continue;
                }
                if !matches!(ent.rarity, Rarity::Rare | Rarity::Unique) {
                    continue;
                }
                let delta = ent.grid_pos - snap.player_grid;
                let dist = delta.length();
                if dist < 25.0 || dist > 180.0 {
                    continue;
                }
                // Isometric screen direction approx (rot 45 deg)
                let dir = GVec2::new(delta.x - delta.y, -(delta.x + delta.y)).normalize_or_zero();
                let r = 135.0;
                let tip = p_screen + Vec2::new(dir.x * r, dir.y * r);
                let perp = Vec2::new(-dir.y, dir.x);
                let base = tip - Vec2::new(dir.x * 13.0, dir.y * 13.0);
                let col = if ent.rarity == Rarity::Unique {
                    Color32::from_rgba_unmultiplied(255, 110, 20, 220)
                } else {
                    Color32::from_rgba_unmultiplied(255, 225, 40, 200)
                };
                painter.add(egui::Shape::convex_polygon(
                    vec![tip, base + perp * 6.0, base - perp * 6.0],
                    col,
                    Stroke::new(1.0_f32, Color32::BLACK),
                ));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_map_layer(
        &self,
        painter: &Painter,
        snap: &GameSnapshot,
        terrain: &TerrainData,
        cfg: &RadarConfig,
        pois: &[(String, String, GVec2)],
        proj: MapProjection,
        clip_rect: Rect,
    ) {
        let ppos = snap.player_grid;
        let ph = snap.player_terrain_height;

        // 1. Walkable map reveal textured quad
        if cfg.draw_walkable_map {
            if let Some(ref tex) = self.map_texture {
                let (w, h) = self.map_tex_dims;
                let left = -ppos.x;
                let top = -ppos.y;
                let right = left + w;
                let bottom = top + h;
                let p1 = proj.grid_delta_to_screen(GVec2::new(left, top), -ph);
                let p2 = proj.grid_delta_to_screen(GVec2::new(right, top), -ph);
                let p3 = proj.grid_delta_to_screen(GVec2::new(right, bottom), -ph);
                let p4 = proj.grid_delta_to_screen(GVec2::new(left, bottom), -ph);

                let mut mesh = Mesh::with_texture(tex.id());
                let uv = [
                    Pos2::new(0.0, 0.0),
                    Pos2::new(1.0, 0.0),
                    Pos2::new(1.0, 1.0),
                    Pos2::new(0.0, 1.0),
                ];
                let pts = [p1, p2, p3, p4];
                for i in 0..4 {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: Pos2::new(pts[i].x, pts[i].y),
                        uv: uv[i],
                        color: Color32::WHITE,
                    });
                }
                mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                painter.add(mesh);
            }
        }

        // 2. POIs + paths
        if cfg.show_poi_labels || cfg.show_poi_paths || cfg.show_straight_line {
            let p_screen = Pos2::new(proj.center.x, proj.center.y);
            for (idx, (key, label, loc)) in pois.iter().enumerate() {
                let th = terrain.height_at(loc.x as usize, loc.y as usize);
                let sp = proj.grid_delta_to_screen(*loc - ppos, -ph + th);
                let pos = Pos2::new(sp.x, sp.y);

                let line_alpha = (cfg.poi_line_opacity.clamp(0.05, 1.0) * 255.0).round() as u8;
                let straight_alpha = ((cfg.poi_line_opacity.clamp(0.05, 1.0) * 0.8) * 255.0).round() as u8;

                if cfg.show_straight_line && ppos.distance(*loc) > 12.0 {
                    let clear = is_line_clear(terrain, ppos, *loc);
                    let col = if clear {
                        Color32::from_rgba_unmultiplied(60, 255, 100, straight_alpha)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 80, 80, straight_alpha)
                    };
                    painter.line_segment([p_screen, pos], Stroke::new(1.0_f32, col));
                }

                if cfg.show_poi_paths {
                    if let Some(path) = self.cached_poi_paths.get(key) {
                        if path.len() >= 2 {
                            let palette = [
                                Color32::from_rgba_unmultiplied(0, 225, 255, line_alpha),
                                Color32::from_rgba_unmultiplied(255, 210, 0, line_alpha),
                                Color32::from_rgba_unmultiplied(255, 105, 180, line_alpha),
                                Color32::from_rgba_unmultiplied(80, 255, 140, line_alpha),
                            ];
                            let col = palette[idx % palette.len()];
                            let pts: Vec<Pos2> = path
                                .iter()
                                .map(|pt| {
                                    let h = terrain.height_at(pt.x as usize, pt.y as usize);
                                    let s = proj.grid_delta_to_screen(*pt - ppos, -ph + h);
                                    Pos2::new(s.x, s.y)
                                })
                                .collect();
                            painter.add(egui::Shape::line(pts, Stroke::new(1.5_f32, col)));
                        }
                    }
                }

                if cfg.show_poi_labels && clip_rect.contains(pos) {
                    let is_boss_poi = key.starts_with("boss|")
                        || label.eq_ignore_ascii_case("BOSS")
                        || label.to_ascii_lowercase().contains("boss");
                    if is_boss_poi {
                        draw_skull(painter, pos, 8.5, Color32::from_rgb(255, 130, 35));
                        painter.text(
                            pos - Vec2::new(0.0, 10.0),
                            egui::Align2::CENTER_BOTTOM,
                            label,
                            FontId::proportional(11.5),
                            Color32::from_rgb(255, 165, 60),
                        );
                    } else {
                        let bg = Rect::from_center_size(pos, Vec2::new((label.len() as f32 * 7.2) + 8.0, 16.0));
                        painter.rect_filled(bg, 3.0, Color32::from_rgba_unmultiplied(10, 12, 18, 200));
                        painter.text(
                            pos,
                            egui::Align2::CENTER_CENTER,
                            label,
                            FontId::proportional(12.0),
                            Color32::from_rgb(255, 220, 90),
                        );
                    }
                }
            }
        }

        // 3. Entities on map (awake + far tracked from sleeping scan)
        for ent in snap.entities.iter().chain(snap.far_entities.iter()) {
            if ent.kind == EntityKind::PlayerSelf {
                continue;
            }
            let sp = proj.grid_delta_to_screen(ent.grid_pos - ppos, ent.terrain_height - ph);
            let pos = Pos2::new(sp.x, sp.y);
            if !clip_rect.contains(pos) {
                continue;
            }
            match &ent.kind {
                EntityKind::Monster => {
                    if !cfg.show_monsters || ent.is_dead {
                        continue;
                    }
                    if ent.is_friendly {
                        painter.circle_filled(pos, 2.8, Color32::from_rgb(80, 230, 120));
                        continue;
                    }
                    let (show, col, rad, stroke) = match ent.rarity {
                        Rarity::Normal => (cfg.show_normal_monsters, Color32::from_rgb(235, 75, 75), 2.0, false),
                        Rarity::Magic => (cfg.show_magic_monsters, Color32::from_rgb(80, 160, 255), 2.8, true),
                        Rarity::Rare => (cfg.show_rare_monsters, Color32::from_rgb(255, 225, 40), 3.8, true),
                        Rarity::Unique => (cfg.show_unique_monsters, Color32::from_rgb(255, 130, 35), 8.5, true),
                    };
                    if show {
                        if ent.rarity == Rarity::Unique {
                            draw_skull(painter, pos, rad, col);
                            let lbl = if ent.label.is_empty() { "BOSS" } else { ent.label.as_str() };
                            painter.text(
                                pos - Vec2::new(0.0, 10.0),
                                egui::Align2::CENTER_BOTTOM,
                                lbl,
                                FontId::proportional(11.5),
                                Color32::from_rgb(255, 165, 60),
                            );
                        } else {
                            painter.circle_filled(pos, rad, col);
                            if stroke {
                                painter.circle_stroke(pos, rad, Stroke::new(1.0_f32, Color32::BLACK));
                            }
                        }
                    }
                }
                EntityKind::Chest { strongbox } => {
                    if !cfg.show_chests || ent.is_opened_or_used {
                        continue;
                    }
                    if *strongbox {
                        let r = Rect::from_center_size(pos, Vec2::splat(9.5));
                        painter.rect_filled(r, 1.0, Color32::from_rgb(255, 150, 40));
                        painter.rect_stroke(r, 1.0, Stroke::new(1.2_f32, Color32::BLACK), egui::StrokeKind::Outside);
                        painter.text(
                            pos - Vec2::new(0.0, 8.0),
                            egui::Align2::CENTER_BOTTOM,
                            "SB",
                            FontId::proportional(10.5),
                            Color32::from_rgb(255, 190, 70),
                        );
                    } else if matches!(ent.rarity, Rarity::Magic | Rarity::Rare | Rarity::Unique) {
                        let col = if ent.rarity == Rarity::Magic {
                            Color32::from_rgb(90, 170, 255)
                        } else {
                            Color32::from_rgb(255, 220, 60)
                        };
                        let r = Rect::from_center_size(pos, Vec2::splat(6.5));
                        painter.rect_filled(r, 1.0, col);
                    }
                }
                EntityKind::Quest => {
                    if !cfg.show_quests || ent.is_opened_or_used {
                        continue;
                    }
                    let d = 6.5;
                    painter.add(egui::Shape::convex_polygon(
                        vec![
                            pos + Vec2::new(0.0, -d),
                            pos + Vec2::new(d, 0.0),
                            pos + Vec2::new(0.0, d),
                            pos + Vec2::new(-d, 0.0),
                        ],
                        Color32::from_rgb(65, 255, 110),
                        Stroke::new(1.2_f32, Color32::BLACK),
                    ));
                    let lbl = if ent.label.is_empty() { "Quest" } else { ent.label.as_str() };
                    painter.text(
                        pos - Vec2::new(0.0, 9.0),
                        egui::Align2::CENTER_BOTTOM,
                        format!("[Q] {lbl}"),
                        FontId::proportional(11.0),
                        Color32::from_rgb(90, 255, 130),
                    );
                }
                EntityKind::WorldItem { is_quest, is_unique } => {
                    if *is_quest && !cfg.show_quests {
                        continue;
                    }
                    let col = if *is_quest {
                        Color32::from_rgb(70, 255, 115)
                    } else {
                        Color32::from_rgb(255, 130, 40)
                    };
                    painter.circle_filled(pos, 5.0, col);
                    painter.circle_stroke(pos, 5.0, Stroke::new(1.2_f32, Color32::BLACK));
                    let prefix = if *is_quest { "[Q] " } else if *is_unique { "[U] " } else { "" };
                    painter.text(
                        pos - Vec2::new(0.0, 8.0),
                        egui::Align2::CENTER_BOTTOM,
                        format!("{prefix}{}", ent.label),
                        FontId::proportional(11.0),
                        col,
                    );
                }
                EntityKind::Transition => {
                    if !cfg.show_transitions {
                        continue;
                    }
                    let d = 5.5;
                    painter.add(egui::Shape::convex_polygon(
                        vec![
                            pos + Vec2::new(0.0, -d),
                            pos + Vec2::new(d, 0.0),
                            pos + Vec2::new(0.0, d),
                            pos + Vec2::new(-d, 0.0),
                        ],
                        Color32::from_rgb(130, 235, 255),
                        Stroke::new(1.1_f32, Color32::BLACK),
                    ));
                    if !ent.label.is_empty() {
                        painter.text(
                            pos - Vec2::new(0.0, 8.0),
                            egui::Align2::CENTER_BOTTOM,
                            &ent.label,
                            FontId::proportional(10.5),
                            Color32::from_rgb(170, 245, 255),
                        );
                    }
                }
                EntityKind::BossCheckpoint => {
                    draw_skull(painter, pos, 8.5, Color32::from_rgb(255, 130, 35));
                    painter.text(
                        pos - Vec2::new(0.0, 10.0),
                        egui::Align2::CENTER_BOTTOM,
                        "BOSS",
                        FontId::proportional(11.5),
                        Color32::from_rgb(255, 165, 60),
                    );
                }
                EntityKind::Shrine => {
                    if cfg.show_shrines && !ent.is_opened_or_used {
                        painter.circle_filled(pos, 5.0, Color32::from_rgb(0, 255, 240));
                        painter.circle_stroke(pos, 5.0, Stroke::new(1.2_f32, Color32::BLACK));
                    }
                }
                EntityKind::Npc => {
                    if cfg.show_npcs {
                        painter.circle_filled(pos, 4.0, Color32::from_rgb(255, 175, 225));
                    }
                }
                EntityKind::PlayerOther => {
                    painter.circle_filled(pos, 4.5, Color32::from_rgb(100, 255, 140));
                }
                EntityKind::Breach | EntityKind::Delirium | EntityKind::Ritual | EntityKind::Expedition | EntityKind::Abyss => {
                    if cfg.show_delirium_breach_ritual {
                        let col = match ent.kind {
                            EntityKind::Breach => Color32::from_rgb(185, 70, 255),
                            EntityKind::Delirium => Color32::from_rgb(200, 220, 255),
                            EntityKind::Ritual => Color32::from_rgb(255, 65, 95),
                            EntityKind::Expedition => Color32::from_rgb(70, 235, 210),
                            _ => Color32::from_rgb(140, 255, 80),
                        };
                        painter.circle_filled(pos, 5.2, col);
                        painter.circle_stroke(pos, 5.2, Stroke::new(1.2_f32, Color32::BLACK));
                    }
                }
                EntityKind::PlayerSelf | EntityKind::Unknown => {}
            }
        }
    }
}

/// Draws a crisp vector skull marker for bosses so it renders without emoji font dependencies.
fn draw_skull(painter: &Painter, center: Pos2, size: f32, fill: Color32) {
    let outline = Stroke::new(1.3_f32, Color32::BLACK);
    let cranium_center = center + Vec2::new(0.0, -size * 0.18);
    let cranium_r = size * 0.72;
    let jaw_rect = Rect::from_center_size(
        center + Vec2::new(0.0, size * 0.44),
        Vec2::new(size * 0.84, size * 0.48),
    );

    painter.rect_filled(jaw_rect, 1.5, fill);
    painter.rect_stroke(jaw_rect, 1.5, outline, egui::StrokeKind::Outside);
    painter.circle_filled(cranium_center, cranium_r, fill);
    painter.circle_stroke(cranium_center, cranium_r, outline);
    // Merge cranium and jaw seam cleanly
    painter.rect_filled(
        Rect::from_center_size(
            center + Vec2::new(0.0, size * 0.25),
            Vec2::new(size * 0.78, size * 0.32),
        ),
        0.0,
        fill,
    );

    // Eye sockets & nose
    let eye_r = (size * 0.21).max(1.5);
    painter.circle_filled(center + Vec2::new(-size * 0.27, -size * 0.14), eye_r, Color32::BLACK);
    painter.circle_filled(center + Vec2::new(size * 0.27, -size * 0.14), eye_r, Color32::BLACK);
    painter.circle_filled(center + Vec2::new(0.0, size * 0.12), (size * 0.11).max(1.0), Color32::BLACK);

    // Jaw teeth ticks
    for dx in [-size * 0.16, size * 0.16] {
        painter.line_segment(
            [
                center + Vec2::new(dx, size * 0.38),
                center + Vec2::new(dx, size * 0.64),
            ],
            Stroke::new(1.1_f32, Color32::BLACK),
        );
    }
}
