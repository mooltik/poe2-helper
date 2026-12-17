use crate::core::config::RadarConfig;
use crate::plugins::{FrameContext, Plugin, UiContext};
use crate::game::entity::EntityKind;
use crate::game::entity::Rarity;
use crate::game::terrain::{find_path, is_line_clear, TerrainData};
use crate::game::world::MapProjection;
use crate::game::{GameSnapshot, GameStateKind};
use egui::{Color32, ColorImage, FontId, Mesh, Painter, Pos2, Rect, Stroke, TextureHandle, TextureOptions, Vec2};
use glam::Vec2 as GVec2;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const POI_REACHED_DIST: f32 = 38.0;
const WAYPOINT_REACHED_DIST: f32 = 16.0;
const OFF_PATH_DIST: f32 = 22.0;
const GOAL_MOVED_DIST: f32 = 6.0;
const PLAYER_MOVED_REPLAN_DIST: f32 = 24.0;
const ROUTE_STALE_SECS: f32 = 2.5;
const MIN_REPLAN_SPACING_MS: u128 = 300;
const MAX_ROUTED_POIS: usize = 16;

const IMPORTANT_TGTS_JSON: &str = include_str!("../../assets/important_tgt_files.txt");
const BOSS_TGTS_JSON: &str = include_str!("../../assets/boss_arena_tgt_files.txt");
const STAIRS_TGTS_JSON: &str = include_str!("../../assets/stairs_tgt_files.txt");

const TEMPLE_TGT_PREFIX: &str = "Metadata/Terrain/Leagues/Incursion/Tiles/Features/Waygates/WaygateDevice";
const RUNESTONE_TGT_PREFIX: &str = "Metadata/Terrain/Leagues/Expedition/Tiles/CampaignRunes/";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PoiCategory {
    Exit,
    Boss,
    SideQuest,
    Stash,
    ValuableItem,
    Mechanic,
}

impl PoiCategory {
    fn route_enabled(self, cfg: &RadarConfig) -> bool {
        match self {
            Self::Exit => cfg.route_exits,
            Self::Boss => cfg.route_bosses,
            Self::SideQuest => cfg.route_quests,
            Self::Stash => cfg.route_stashes,
            Self::ValuableItem => cfg.route_valuable_items,
            Self::Mechanic => cfg.route_mechanics,
        }
    }

    fn route_color(self, alpha: u8) -> Color32 {
        match self {
            Self::Exit => Color32::from_rgba_unmultiplied(0, 230, 255, alpha),
            Self::Boss => Color32::from_rgba_unmultiplied(255, 130, 35, alpha),
            Self::SideQuest => Color32::from_rgba_unmultiplied(80, 255, 130, alpha),
            Self::Stash => Color32::from_rgba_unmultiplied(255, 210, 45, alpha),
            Self::ValuableItem => Color32::from_rgba_unmultiplied(255, 95, 230, alpha),
            Self::Mechanic => Color32::from_rgba_unmultiplied(175, 130, 255, alpha),
        }
    }
}

struct PoiTarget {
    key: String,
    label: String,
    loc: GVec2,
    category: PoiCategory,
    draw_label: bool,
}

fn matches_area_key(area_id: &str, key_pattern: &str) -> bool {
    if key_pattern == "common" || key_pattern == "*" {
        return true;
    }
    if let Some(prefix) = key_pattern.strip_suffix('*') {
        return area_id.starts_with(prefix);
    }
    area_id == key_pattern
}

fn matches_minimap_landmark(icon_name: &str, landmark_key: &str) -> bool {
    let base = landmark_key.strip_prefix("minimap:").unwrap_or(landmark_key);
    icon_name == base
        || icon_name == format!("{base}Active")
        || icon_name == format!("{base}Inactive")
}

fn classify_tgt_poi(tgt_key: &str, label: &str) -> PoiCategory {
    let kl = tgt_key.to_ascii_lowercase();
    let ll = label.to_ascii_lowercase();
    if ll.contains("boss")
        || ll.contains("arena")
        || ll.contains("magnus,")
        || kl.contains("boss")
        || kl.contains("arena")
        || kl.contains("pleasuredaddy")
        || kl.contains("blightcore")
        || ll.starts_with("to devourer")
    {
        return PoiCategory::Boss;
    }
    if ll.contains("vault")
        || ll.contains("secret")
        || ll.contains("riches")
        || ll.contains("cache")
        || ll.contains("chest")
        || ll.contains("stash")
        || ll.contains("strongbox")
        || ll.contains("treasury")
        || kl.contains("secret")
        || kl.contains("vault")
    {
        return PoiCategory::Stash;
    }
    if tgt_key.starts_with("entity:")
        || tgt_key.starts_with("minimap:")
        || kl.contains("landmark")
        || (ll.contains('(') && !ll.contains("(waypoint)"))
        || ll.contains("quest")
        || ll.contains("hut")
        || ll.contains("altar")
        || ll.contains("shrine")
        || ll.contains("relic")
        || ll.contains("trial")
        || ll.contains("skill gem")
        || ll.contains("support gem")
        || ll.contains("spirit")
        || ll.contains("passive")
        || ll.contains("encounter")
        || ll.contains("puzzle")
        || ll.contains("ambush")
        || ll.contains("caretaker")
        || ll.contains("sculptor")
        || ll.contains("waterwheel")
        || ll.contains("cellar")
        || ll.contains("prison")
        || ll.contains("greenhouse")
        || ll.contains("cannoneer")
        || ll.contains("cockroach den")
        || ll.contains("blighted nest")
    {
        return PoiCategory::SideQuest;
    }
    PoiCategory::Exit
}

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

#[derive(Clone)]
struct TrackedRoute {
    waypoints: Vec<GVec2>,
    cursor: usize,
    planned_start: GVec2,
    planned_goal: GVec2,
    planned_at: Instant,
}

fn point_to_segment_dist(p: GVec2, a: GVec2, b: GVec2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_squared();
    if len_sq <= 1e-4 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

impl TrackedRoute {
    fn new(waypoints: Vec<GVec2>, planned_start: GVec2, planned_goal: GVec2) -> Self {
        let mut r = Self {
            waypoints,
            cursor: 1,
            planned_start,
            planned_goal,
            planned_at: Instant::now(),
        };
        if r.waypoints.len() <= 1 {
            r.cursor = 0;
        }
        r
    }

    fn advance_cursor(&mut self, ppos: GVec2) {
        let len = self.waypoints.len();
        if len < 2 {
            self.cursor = 0;
            return;
        }
        self.cursor = self.cursor.clamp(1, len - 1);

        // If the player cut across a corner or moved ahead along the path, jump cursor to
        // the furthest waypoint within a forward lookahead window that is either reached or
        // directly past the player's closest segment projection.
        let look_end = (self.cursor + 12).min(len);
        let mut best_seg_start = self.cursor - 1;
        let mut best_dist = f32::MAX;
        for i in (self.cursor - 1)..(look_end - 1) {
            let d = point_to_segment_dist(ppos, self.waypoints[i], self.waypoints[i + 1]);
            if d <= best_dist {
                best_dist = d;
                best_seg_start = i;
            }
        }
        if best_seg_start + 1 > self.cursor {
            self.cursor = best_seg_start + 1;
        }

        while self.cursor < len - 1 && ppos.distance(self.waypoints[self.cursor]) <= WAYPOINT_REACHED_DIST {
            self.cursor += 1;
        }
    }

    fn min_distance_to_remaining(&self, ppos: GVec2) -> f32 {
        let len = self.waypoints.len();
        if len < 2 {
            return f32::MAX;
        }
        let start = self.cursor.saturating_sub(1).min(len - 2);
        let end = (start + 10).min(len - 1);
        let mut min_d = f32::MAX;
        for i in start..end {
            let d = point_to_segment_dist(ppos, self.waypoints[i], self.waypoints[i + 1]);
            if d < min_d {
                min_d = d;
            }
        }
        min_d
    }

    fn should_replan(&self, ppos: GVec2, goal: GVec2) -> bool {
        if self.waypoints.len() < 2 {
            return true;
        }
        if goal.distance(self.planned_goal) > GOAL_MOVED_DIST {
            return true;
        }
        if self.min_distance_to_remaining(ppos) > OFF_PATH_DIST {
            return true;
        }
        let elapsed = self.planned_at.elapsed().as_secs_f32();
        if ppos.distance(self.planned_start) > PLAYER_MOVED_REPLAN_DIST && elapsed >= 1.2 {
            return true;
        }
        elapsed >= ROUTE_STALE_SECS
    }
}

struct RouteJob {
    area_hash: u32,
    generation: u64,
    terrain: Arc<TerrainData>,
    start: GVec2,
    targets: Vec<(String, GVec2)>,
}

struct RouteBatchResult {
    area_hash: u32,
    generation: u64,
    start: GVec2,
    paths: Vec<(String, GVec2, Option<Vec<GVec2>>)>,
}

struct RouteWorker {
    slot: Arc<(Mutex<Option<RouteJob>>, Condvar)>,
    result_rx: mpsc::Receiver<RouteBatchResult>,
    shutdown: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl RouteWorker {
    fn spawn() -> Self {
        let slot: Arc<(Mutex<Option<RouteJob>>, Condvar)> = Arc::new((Mutex::new(None), Condvar::new()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();

        let slot_bg = Arc::clone(&slot);
        let shutdown_bg = Arc::clone(&shutdown);
        let handle = std::thread::Builder::new()
            .name("poe2-astar".to_string())
            .spawn(move || {
                loop {
                    let job = {
                        let (lock, cvar) = &*slot_bg;
                        let mut guard = match lock.lock() {
                            Ok(g) => g,
                            Err(_) => break,
                        };
                        while guard.is_none() && !shutdown_bg.load(Ordering::Relaxed) {
                            guard = match cvar.wait(guard) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        if shutdown_bg.load(Ordering::Relaxed) {
                            break;
                        }
                        guard.take()
                    };

                    let Some(job) = job else {
                        continue;
                    };

                    let mut paths = Vec::with_capacity(job.targets.len());
                    for (key, goal) in job.targets {
                        if shutdown_bg.load(Ordering::Relaxed) {
                            return;
                        }
                        // Abort stale batch immediately if a newer generation/area arrived
                        if let Ok(guard) = slot_bg.0.try_lock() {
                            if let Some(ref newer) = *guard {
                                if newer.generation != job.generation || newer.area_hash != job.area_hash {
                                    break;
                                }
                            }
                        }
                        let path = find_path(&job.terrain, job.start, goal);
                        paths.push((key, goal, path));
                    }

                    let _ = tx.send(RouteBatchResult {
                        area_hash: job.area_hash,
                        generation: job.generation,
                        start: job.start,
                        paths,
                    });
                }
            })
            .ok();

        Self {
            slot,
            result_rx: rx,
            shutdown,
            handle,
        }
    }

    fn submit(&self, job: RouteJob) {
        if let Ok(mut guard) = self.slot.0.lock() {
            *guard = Some(job);
            self.slot.1.notify_one();
        }
    }

    fn clear_pending(&self) {
        if let Ok(mut guard) = self.slot.0.lock() {
            *guard = None;
        }
    }
}

impl Drop for RouteWorker {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        self.slot.1.notify_all();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

pub struct RadarState {
    poi_db: PoiDatabase,
    cached_area_hash: u32,
    cached_color: [u8; 4],
    map_texture: Option<TextureHandle>,
    map_tex_dims: (f32, f32),
    route_area_hash: u32,
    route_generation: u64,
    last_batch_sent: Instant,
    routes: HashMap<String, TrackedRoute>,
    reached_keys: HashSet<String>,
    in_flight_keys: HashSet<String>,
    worker: RouteWorker,
}

impl RadarState {
    pub fn new() -> Self {
        Self {
            poi_db: PoiDatabase::load(),
            cached_area_hash: 0,
            cached_color: [0; 4],
            map_texture: None,
            map_tex_dims: (0.0, 0.0),
            route_area_hash: 0,
            route_generation: 0,
            last_batch_sent: Instant::now() - Duration::from_secs(10),
            routes: HashMap::new(),
            reached_keys: HashSet::new(),
            in_flight_keys: HashSet::new(),
            worker: RouteWorker::spawn(),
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
        self.map_texture = None;
        if let Some((w, h, rgba)) = terrain.build_walkable_rgba(color) {
            let img = ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            let tex = ctx.load_texture("poe2_walkable_map", img, TextureOptions::LINEAR);
            self.map_tex_dims = (w as f32, h as f32);
            self.map_texture = Some(tex);
        }
    }

    fn maintain_routes(
        &mut self,
        area_hash: u32,
        terrain: &Arc<TerrainData>,
        ppos: GVec2,
        cfg: &RadarConfig,
        pois: &[PoiTarget],
    ) {
        if area_hash != self.route_area_hash {
            self.route_area_hash = area_hash;
            self.route_generation = self.route_generation.wrapping_add(1);
            self.routes.clear();
            self.reached_keys.clear();
            self.in_flight_keys.clear();
            self.worker.clear_pending();
        }

        // Drain completed background A* batches
        while let Ok(res) = self.worker.result_rx.try_recv() {
            if res.area_hash != self.route_area_hash || res.generation != self.route_generation {
                continue;
            }
            for (key, goal, path_opt) in res.paths {
                self.in_flight_keys.remove(&key);
                if let Some(waypoints) = path_opt {
                    if waypoints.len() >= 2 {
                        let mut tr = TrackedRoute::new(waypoints, res.start, goal);
                        tr.advance_cursor(ppos);
                        self.routes.insert(key, tr);
                    }
                }
            }
        }

        // Safety valve in case an aborted batch dropped some in-flight keys
        if !self.in_flight_keys.is_empty() && self.last_batch_sent.elapsed() > Duration::from_secs(6) {
            self.in_flight_keys.clear();
        }

        if !cfg.show_poi_paths {
            self.routes.clear();
            self.in_flight_keys.clear();
            return;
        }

        let active_keys: HashSet<&str> = pois
            .iter()
            .filter(|p| p.category.route_enabled(cfg))
            .map(|p| p.key.as_str())
            .collect();
        self.routes.retain(|k, _| active_keys.contains(k.as_str()));

        // Update reached flags & advance cursors for every active route
        let mut replan_candidates: Vec<(f32, &PoiTarget)> = Vec::new();
        for poi in pois {
            if !poi.category.route_enabled(cfg) {
                continue;
            }
            let dist = ppos.distance(poi.loc);
            if cfg.hide_reached_paths {
                if dist <= POI_REACHED_DIST {
                    self.reached_keys.insert(poi.key.clone());
                    self.routes.remove(&poi.key);
                    continue;
                }
                if self.reached_keys.contains(&poi.key) {
                    continue;
                }
            } else if dist <= 15.0 {
                continue;
            }

            let needs_replan = if let Some(route) = self.routes.get_mut(&poi.key) {
                route.advance_cursor(ppos);
                route.should_replan(ppos, poi.loc)
            } else {
                true
            };

            if needs_replan && !self.in_flight_keys.contains(&poi.key) {
                replan_candidates.push((dist, poi));
            }
        }

        if !replan_candidates.is_empty()
            && self.last_batch_sent.elapsed().as_millis() >= MIN_REPLAN_SPACING_MS
        {
            replan_candidates.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            let targets: Vec<(String, GVec2)> = replan_candidates
                .into_iter()
                .take(MAX_ROUTED_POIS)
                .map(|(_, poi)| {
                    self.in_flight_keys.insert(poi.key.clone());
                    (poi.key.clone(), poi.loc)
                })
                .collect();

            if !targets.is_empty() {
                self.last_batch_sent = Instant::now();
                self.worker.submit(RouteJob {
                    area_hash,
                    generation: self.route_generation,
                    terrain: Arc::clone(terrain),
                    start: ppos,
                    targets,
                });
            }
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

        // Collect POI targets for current area (terrain TGTs + entity/minimap landmarks + live entities)
        let mut pois: Vec<PoiTarget> = Vec::new();
        let mut entity_landmark_rules: Vec<(&str, &str, &str, PoiCategory)> = Vec::new();
        let mut seen_ent_ids = HashSet::new();

        for (area_key, map) in &self.poi_db.important_by_area {
            if !matches_area_key(&snap.area_id, area_key) {
                continue;
            }
            for (tgt_key, label) in map {
                let cat = classify_tgt_poi(tgt_key, label);
                if let Some(locs) = terrain.tgt_locations.get(tgt_key) {
                    for (idx, &loc) in locs.iter().enumerate() {
                        pois.push(PoiTarget {
                            key: format!("{area_key}|{tgt_key}|{idx}"),
                            label: label.clone(),
                            loc,
                            category: cat,
                            draw_label: true,
                        });
                    }
                } else if tgt_key.starts_with("entity:")
                    || tgt_key.starts_with("minimap:")
                    || !tgt_key.contains(".tdtx")
                {
                    entity_landmark_rules.push((area_key.as_str(), tgt_key.as_str(), label.as_str(), cat));
                }
            }
        }
        for (tgt_key, locs) in &terrain.tgt_locations {
            if self.poi_db.boss_tgts.contains(tgt_key) {
                for (idx, &loc) in locs.iter().enumerate() {
                    pois.push(PoiTarget {
                        key: format!("boss|{tgt_key}|{idx}"),
                        label: "BOSS".to_string(),
                        loc,
                        category: PoiCategory::Boss,
                        draw_label: true,
                    });
                }
            } else if self.poi_db.stairs_tgts.contains(tgt_key) {
                for (idx, &loc) in locs.iter().enumerate() {
                    pois.push(PoiTarget {
                        key: format!("stairs|{tgt_key}|{idx}"),
                        label: "Stairs".to_string(),
                        loc,
                        category: PoiCategory::Exit,
                        draw_label: true,
                    });
                }
            } else if tgt_key.starts_with(TEMPLE_TGT_PREFIX) && tgt_key.ends_with(":1-y:1") {
                for (idx, &loc) in locs.iter().enumerate() {
                    pois.push(PoiTarget {
                        key: format!("temple|{tgt_key}|{idx}"),
                        label: "Vaal Ruins".to_string(),
                        loc,
                        category: PoiCategory::Mechanic,
                        draw_label: true,
                    });
                }
            } else if tgt_key.starts_with(RUNESTONE_TGT_PREFIX) && tgt_key.ends_with(":1-y:1") {
                for (idx, &loc) in locs.iter().enumerate() {
                    pois.push(PoiTarget {
                        key: format!("rune|{tgt_key}|{idx}"),
                        label: "Runes".to_string(),
                        loc,
                        category: PoiCategory::Mechanic,
                        draw_label: true,
                    });
                }
            }
        }

        // Match entity:/minimap: landmarks + live entity route targets
        let mut matched_landmark_keys: HashSet<String> = HashSet::new();
        for ent in snap.entities.iter().chain(snap.far_entities.iter()) {
            if !seen_ent_ids.insert(ent.id) {
                continue;
            }
            if !ent.is_dead && !ent.is_opened_or_used && !entity_landmark_rules.is_empty() {
                let mut matched_landmark = false;
                for &(area_key, pat_key, label, cat) in &entity_landmark_rules {
                    let is_match = if let Some(paths_list) = pat_key.strip_prefix("entity:") {
                        paths_list.split('|').any(|p| ent.path.eq_ignore_ascii_case(p))
                    } else if pat_key.starts_with("minimap:") {
                        ent.minimap_icon
                            .as_deref()
                            .map(|ic| matches_minimap_landmark(ic, pat_key))
                            .unwrap_or(false)
                    } else {
                        ent.path.eq_ignore_ascii_case(pat_key)
                    };
                    if is_match {
                        let uniq_key = format!("land|{area_key}|{pat_key}");
                        if matched_landmark_keys.insert(uniq_key.clone()) {
                            pois.push(PoiTarget {
                                key: uniq_key,
                                label: label.to_string(),
                                loc: ent.grid_pos,
                                category: cat,
                                draw_label: true,
                            });
                            matched_landmark = true;
                        }
                    }
                }
                if matched_landmark {
                    continue;
                }
            }

            if !cfg.show_poi_paths {
                continue;
            }
            let cat_opt = match &ent.kind {
                EntityKind::Monster
                    if !ent.is_dead && !ent.is_friendly && ent.rarity == Rarity::Unique =>
                {
                    Some(PoiCategory::Boss)
                }
                EntityKind::BossCheckpoint => Some(PoiCategory::Boss),
                EntityKind::Transition
                    if !ent.label.to_ascii_lowercase().contains("waypoint") =>
                {
                    Some(PoiCategory::Exit)
                }
                EntityKind::Quest if !ent.is_opened_or_used => Some(PoiCategory::SideQuest),
                EntityKind::Chest { strongbox: true } if !ent.is_opened_or_used => {
                    Some(PoiCategory::Stash)
                }
                EntityKind::Chest { strongbox: false }
                    if !ent.is_opened_or_used
                        && matches!(ent.rarity, Rarity::Rare | Rarity::Unique) =>
                {
                    Some(PoiCategory::Stash)
                }
                EntityKind::WorldItem { is_quest, is_unique } => {
                    if *is_quest {
                        Some(PoiCategory::SideQuest)
                    } else if *is_unique {
                        Some(PoiCategory::ValuableItem)
                    } else {
                        None
                    }
                }
                EntityKind::Shrine if !ent.is_opened_or_used => Some(PoiCategory::Mechanic),
                EntityKind::Breach
                | EntityKind::Delirium
                | EntityKind::Ritual
                | EntityKind::Expedition
                | EntityKind::Abyss => Some(PoiCategory::Mechanic),
                _ => None,
            };
            if let Some(cat) = cat_opt {
                if cat.route_enabled(cfg) {
                    pois.push(PoiTarget {
                        key: format!("ent|{}", ent.id),
                        label: ent.label.clone(),
                        loc: ent.grid_pos,
                        category: cat,
                        draw_label: false,
                    });
                }
            }
        }

        // Smart background A* route tracking + cursor advancing + Hide Reached
        self.maintain_routes(snap.area_hash, terrain, snap.player_grid, cfg, &pois);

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
        pois: &[PoiTarget],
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
            for poi in pois {
                let loc = poi.loc;
                let th = terrain.height_at(loc.x as usize, loc.y as usize);
                let sp = proj.grid_delta_to_screen(loc - ppos, -ph + th);
                let pos = Pos2::new(sp.x, sp.y);

                let line_alpha = (cfg.poi_line_opacity.clamp(0.05, 1.0) * 255.0).round() as u8;
                let straight_alpha = ((cfg.poi_line_opacity.clamp(0.05, 1.0) * 0.8) * 255.0).round() as u8;

                let is_reached = cfg.hide_reached_paths && self.reached_keys.contains(&poi.key);

                if cfg.show_straight_line
                    && !is_reached
                    && poi.category.route_enabled(cfg)
                    && ppos.distance(loc) > 12.0
                {
                    let clear = is_line_clear(terrain, ppos, loc);
                    let col = if clear {
                        Color32::from_rgba_unmultiplied(60, 255, 100, straight_alpha)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 80, 80, straight_alpha)
                    };
                    painter.line_segment([p_screen, pos], Stroke::new(1.0_f32, col));
                }

                if cfg.show_poi_paths && !is_reached && poi.category.route_enabled(cfg) {
                    if let Some(route) = self.routes.get(&poi.key) {
                        if route.waypoints.len() >= 2 && route.cursor < route.waypoints.len() {
                            let col = poi.category.route_color(line_alpha);
                            let shadow = Color32::from_rgba_unmultiplied(0, 0, 0, (line_alpha as f32 * 0.55) as u8);
                            let mut pts = Vec::with_capacity(route.waypoints.len() - route.cursor + 1);
                            pts.push(p_screen);
                            for pt in &route.waypoints[route.cursor..] {
                                let h = terrain.height_at(pt.x as usize, pt.y as usize);
                                let s = proj.grid_delta_to_screen(*pt - ppos, -ph + h);
                                pts.push(Pos2::new(s.x, s.y));
                            }
                            if pts.len() >= 2 {
                                painter.add(egui::Shape::line(pts.clone(), Stroke::new(3.4_f32, shadow)));
                                painter.add(egui::Shape::line(pts, Stroke::new(2.0_f32, col)));
                            }
                        }
                    }
                }

                if cfg.show_poi_labels && poi.draw_label && clip_rect.contains(pos) {
                    let is_boss_poi = poi.category == PoiCategory::Boss;
                    if is_boss_poi {
                        draw_skull(painter, pos, 8.5, Color32::from_rgb(255, 130, 35));
                        painter.text(
                            pos - Vec2::new(0.0, 10.0),
                            egui::Align2::CENTER_BOTTOM,
                            &poi.label,
                            FontId::proportional(11.5),
                            Color32::from_rgb(255, 165, 60),
                        );
                    } else {
                        let bg = Rect::from_center_size(pos, Vec2::new((poi.label.len() as f32 * 7.2) + 8.0, 16.0));
                        painter.rect_filled(bg, 3.0, Color32::from_rgba_unmultiplied(10, 12, 18, 200));
                        painter.text(
                            pos,
                            egui::Align2::CENTER_CENTER,
                            &poi.label,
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
                    if !*is_quest && !*is_unique {
                        continue;
                    }
                    let col = if *is_quest {
                        Color32::from_rgb(70, 255, 115)
                    } else {
                        Color32::from_rgb(255, 130, 40)
                    };
                    painter.circle_filled(pos, 5.0, col);
                    painter.circle_stroke(pos, 5.0, Stroke::new(1.2_f32, Color32::BLACK));
                    let prefix = if *is_quest { "[Q] " } else { "[U] " };
                    let text = format!("{prefix}{}", ent.label);
                    painter.text(
                        pos - Vec2::new(0.0, 8.0),
                        egui::Align2::CENTER_BOTTOM,
                        text,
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

impl Plugin for RadarState {
    fn id(&self) -> &'static str {
        "radar"
    }

    fn name(&self) -> &'static str {
        "Radar"
    }

    fn on_frame(&mut self, frame: &mut FrameContext<'_>) {
        if frame.town_ok {
            self.draw(
                frame.ctx,
                frame.painter,
                frame.snap,
                &frame.cfg.radar,
                frame.screen_rect,
            );
        }
    }

    fn on_settings_ui(&mut self, ui: &mut egui::Ui, ctx: &mut UiContext<'_>) {
        let cfg = &mut *ctx.cfg;
        let r = &mut cfg.radar;
        ui.checkbox(&mut r.enabled, "Enable Radar");
        ui.checkbox(&mut cfg.hide_in_town_or_hideout, "Hide in Town / Hideout");
        ui.checkbox(
            &mut cfg.draw_only_when_focused,
            "Draw only when PoE 2 is focused",
        );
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
        ui.checkbox(
            &mut r.show_poi_labels,
            "Show Terrain POI Labels (Boss / Exits / Stairs)",
        );
        ui.checkbox(
            &mut r.show_poi_paths,
            "Show A* Corridor Routes (from you to targets)",
        );
        ui.checkbox(
            &mut r.hide_reached_paths,
            "Hide Reached Routes (resets on area change)",
        );
        ui.horizontal_wrapped(|ui| {
            ui.label("Route to:");
            ui.checkbox(&mut r.route_exits, "Exits / Stairs");
            ui.checkbox(&mut r.route_bosses, "Bosses / Mini-Bosses");
            ui.checkbox(&mut r.route_quests, "Side Quests / Quest Items");
            ui.checkbox(&mut r.route_stashes, "Caches / Strongboxes / Vaults");
            ui.checkbox(&mut r.route_valuable_items, "Unique Drops");
            ui.checkbox(&mut r.route_mechanics, "Shrines / League Mechanics");
        });
        ui.checkbox(
            &mut r.show_straight_line,
            "Show Straight Line to POIs (through walls)",
        );
        ui.add(egui::Slider::new(&mut r.poi_line_opacity, 0.05..=1.0).text("POI Line Brightness"));
        ui.checkbox(
            &mut r.show_monster_arrows,
            "Show Directional Arrows to Nearby Rare/Unique",
        );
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
            ui.checkbox(
                &mut r.show_delirium_breach_ritual,
                "Mechanics (Breach/Delirium/Ritual/Abyss)",
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_cursor_advances_and_detects_off_path() {
        let waypoints = vec![
            GVec2::new(0.0, 0.0),
            GVec2::new(50.0, 0.0),
            GVec2::new(100.0, 0.0),
            GVec2::new(150.0, 0.0),
        ];
        let mut route = TrackedRoute::new(waypoints, GVec2::new(0.0, 0.0), GVec2::new(150.0, 0.0));
        assert_eq!(route.cursor, 1);

        // Walking past first intermediate waypoint advances cursor
        route.advance_cursor(GVec2::new(55.0, 2.0));
        assert_eq!(route.cursor, 2);
        assert!(!route.should_replan(GVec2::new(55.0, 2.0), GVec2::new(150.0, 0.0)));

        // Walking way off the corridor triggers replan
        assert!(route.should_replan(GVec2::new(55.0, 40.0), GVec2::new(150.0, 0.0)));

        // Goal drift triggers replan
        assert!(route.should_replan(GVec2::new(55.0, 2.0), GVec2::new(165.0, 0.0)));
    }
}
