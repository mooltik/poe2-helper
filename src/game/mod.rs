pub mod entity;
pub mod terrain;
pub mod world;

use crate::memory::offsets::*;
use crate::memory::pattern::{resolve_rip_relative, ParsedPattern};
use crate::memory::types::{read_val, StdBucket, StdMap, StdVector};
use crate::memory::{is_valid_addr, ProcessMemory};
use anyhow::{Context, Result};
use entity::{
    parse_entity_meta, read_actor_skills, read_buffs, read_life, read_render,
    update_entity_dynamic, BuffEntry, CachedEntityMeta, EntityKind, EntitySnapshot, LifeData,
    PlayerSkillInfo,
};
use glam::{Mat4, Vec2};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use terrain::TerrainData;
use world::{
    is_ui_visible, read_map_ui_element, resolve_child_addr, MapElementInfo, WindowScale,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameStateKind {
    AreaLoading = 0,
    ChangePassword = 1,
    Credits = 2,
    Escape = 3,
    InGame = 4,
    PreGame = 5,
    Login = 6,
    Waiting = 7,
    CreateCharacter = 8,
    SelectCharacter = 9,
    DeleteCharacter = 10,
    Loading = 11,
    Unknown = 12,
    GameNotLoaded = 13,
}

impl GameStateKind {
    fn from_index(i: usize) -> Self {
        match i {
            0 => Self::AreaLoading,
            1 => Self::ChangePassword,
            2 => Self::Credits,
            3 => Self::Escape,
            4 => Self::InGame,
            5 => Self::PreGame,
            6 => Self::Login,
            7 => Self::Waiting,
            8 => Self::CreateCharacter,
            9 => Self::SelectCharacter,
            10 => Self::DeleteCharacter,
            11 => Self::Loading,
            12 => Self::Unknown,
            _ => Self::GameNotLoaded,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedStaticOffsets {
    pub game_states_ptr_addr: u64,
    #[allow(dead_code)]
    pub area_change_counter_addr: u64,
    pub game_cull_size_addr: u64,
    pub rot_selector: Vec<u8>,
    pub rot_helper: Vec<u8>,
}

#[derive(Clone)]
pub struct GameSnapshot {
    pub connected: bool,
    pub pid: i32,
    pub state: GameStateKind,
    pub area_id: String,
    pub area_name: String,
    pub area_hash: u32,
    pub area_level: u8,
    pub is_town: bool,
    pub is_hideout: bool,
    pub any_large_panel_open: bool,
    pub player_id: u32,
    pub player_grid: Vec2,
    pub player_terrain_height: f32,
    pub player_life: LifeData,
    pub player_buffs: Vec<BuffEntry>,
    pub player_skills: Vec<PlayerSkillInfo>,
    pub player_actor_addr: u64,
    pub player_comps: Vec<(String, u64)>,
    pub flask_active: [bool; 5],
    pub flask_charges: [i32; 5],
    pub w2s_matrix: Mat4,
    pub large_map: MapElementInfo,
    pub mini_map: MapElementInfo,
    pub world_map_visible: bool,
    pub terrain: Option<Arc<TerrainData>>,
    pub entities: Vec<EntitySnapshot>,
    pub far_entities: Vec<EntitySnapshot>,
    pub status_msg: String,
}

impl Default for GameSnapshot {
    fn default() -> Self {
        Self {
            connected: false,
            pid: 0,
            state: GameStateKind::GameNotLoaded,
            area_id: String::new(),
            area_name: String::new(),
            area_hash: 0,
            area_level: 0,
            is_town: false,
            is_hideout: false,
            any_large_panel_open: false,
            player_id: 0,
            player_grid: Vec2::ZERO,
            player_terrain_height: 0.0,
            player_life: LifeData::default(),
            player_buffs: Vec::new(),
            player_skills: Vec::new(),
            player_actor_addr: 0,
            player_comps: Vec::new(),
            flask_active: [false; 5],
            flask_charges: [0; 5],
            w2s_matrix: Mat4::IDENTITY,
            large_map: MapElementInfo::default(),
            mini_map: MapElementInfo::default(),
            world_map_visible: false,
            terrain: None,
            entities: Vec::new(),
            far_entities: Vec::new(),
            status_msg: "Waiting for PathOfExile.exe...".to_string(),
        }
    }
}

pub struct GameReader {
    pub mem: Option<ProcessMemory>,
    pub offsets: Option<ResolvedStaticOffsets>,
    state_map: HashMap<u64, GameStateKind>,
    in_game_state_addr: u64,
    last_area_addr: u64,
    last_area_hash: u32,
    last_world_details_ptr: u64,
    cached_area_id: String,
    cached_area_name: String,
    cached_is_town: bool,
    cached_is_hideout: bool,
    cached_terrain: Option<Arc<TerrainData>>,
    entity_meta_cache: HashMap<u64, CachedEntityMeta>,
    comp_name_cache: HashMap<u64, String>,
    buff_def_cache: HashMap<u64, (String, u8)>,
    skill_name_cache: HashMap<u64, String>,
    flask_frame_skip: u32,
    cached_flask_charges: [i32; 5],
    last_connect_attempt: Instant,
    last_connect_err: String,
    last_sleeping_scan: Instant,
    far_tracked: HashMap<u32, EntitySnapshot>,
}

impl GameReader {
    pub fn new() -> Self {
        Self {
            mem: None,
            offsets: None,
            state_map: HashMap::new(),
            in_game_state_addr: 0,
            last_area_addr: 0,
            last_area_hash: 0,
            last_world_details_ptr: 0,
            cached_area_id: String::new(),
            cached_area_name: String::new(),
            cached_is_town: false,
            cached_is_hideout: false,
            cached_terrain: None,
            entity_meta_cache: HashMap::new(),
            comp_name_cache: HashMap::new(),
            buff_def_cache: HashMap::new(),
            skill_name_cache: HashMap::new(),
            flask_frame_skip: 0,
            cached_flask_charges: [0; 5],
            last_connect_attempt: Instant::now() - Duration::from_secs(10),
            last_connect_err: String::from("Waiting for PathOfExile.exe..."),
            last_sleeping_scan: Instant::now() - Duration::from_secs(10),
            far_tracked: HashMap::new(),
        }
    }

    pub fn try_connect(&mut self) -> Result<()> {
        let mem = ProcessMemory::find_poe2()?;
        let module_buf = mem
            .read_module_image()
            .with_context(|| format!("reading module 0x{:X} ({} bytes) of PID {}", mem.base_address, mem.module_size, mem.pid))?;

        let gs_off = ParsedPattern::parse(PAT_GAME_STATES)?
            .find_unique(&module_buf)
            .with_context(|| format!("pattern 'Game States' in 0x{:X} ({} bytes)", mem.base_address, mem.module_size))?;
        let ac_off = ParsedPattern::parse(PAT_AREA_CHANGE_COUNTER)?
            .find_unique(&module_buf)
            .context("pattern 'AreaChangeCounter'")?;
        let cull_off = ParsedPattern::parse(PAT_GAME_CULL_SIZE)?
            .find_unique(&module_buf)
            .context("pattern 'GameCullSize'")?;
        let rsel_off = ParsedPattern::parse(PAT_TERRAIN_ROTATION_SELECTOR)?
            .find_unique(&module_buf)
            .context("pattern 'Terrain Rotation Selector'")?;
        let rhelp_off = ParsedPattern::parse(PAT_TERRAIN_ROTATOR_HELPER)?
            .find_unique(&module_buf)
            .context("pattern 'Terrain Rotator Helper'")?;

        let game_states_ptr_addr =
            resolve_rip_relative(&module_buf, mem.base_address, gs_off)
                .ok_or_else(|| anyhow::anyhow!("bad GameStates RIP"))?;
        let area_change_counter_addr =
            resolve_rip_relative(&module_buf, mem.base_address, ac_off)
                .ok_or_else(|| anyhow::anyhow!("bad AreaChangeCounter RIP"))?;
        let game_cull_size_addr =
            resolve_rip_relative(&module_buf, mem.base_address, cull_off)
                .ok_or_else(|| anyhow::anyhow!("bad GameCullSize RIP"))?;

        let rsel_addr = resolve_rip_relative(&module_buf, mem.base_address, rsel_off)
            .ok_or_else(|| anyhow::anyhow!("bad RotSelector RIP"))?;
        let rhelp_addr = resolve_rip_relative(&module_buf, mem.base_address, rhelp_off)
            .ok_or_else(|| anyhow::anyhow!("bad RotHelper RIP"))?;

        let rot_selector = mem.read_bytes(rsel_addr, 9).unwrap_or_default();
        let rot_helper = mem.read_bytes(rhelp_addr, 27).unwrap_or_default();

        let gs_root = mem.read::<u64>(game_states_ptr_addr).unwrap_or(0);
        if !is_valid_addr(gs_root) {
            return Err(anyhow::anyhow!("GameState pointer is null (0x{gs_root:X})"));
        }

        let gs_buf = mem.read_bytes(gs_root, GAME_STATE_STATES_ARRAY + TOTAL_GAME_STATES * 16)?;
        self.state_map.clear();
        for i in 0..TOTAL_GAME_STATES {
            let ptr = read_val::<u64>(&gs_buf, GAME_STATE_STATES_ARRAY + i * 16).unwrap_or(0);
            if is_valid_addr(ptr) {
                self.state_map.insert(ptr, GameStateKind::from_index(i));
                if i == 4 {
                    self.in_game_state_addr = ptr;
                }
            }
        }

        self.offsets = Some(ResolvedStaticOffsets {
            game_states_ptr_addr,
            area_change_counter_addr,
            game_cull_size_addr,
            rot_selector,
            rot_helper,
        });
        self.mem = Some(mem);
        Ok(())
    }

    pub fn poll(&mut self, win_w: f32, win_h: f32) -> GameSnapshot {
        if self.mem.is_none() || self.offsets.is_none() {
            if self.last_connect_attempt.elapsed() >= Duration::from_secs(2) {
                self.last_connect_attempt = Instant::now();
                if let Err(e) = self.try_connect() {
                    self.last_connect_err = format!("Waiting for PoE 2: {e}");
                }
            }
            if self.mem.is_none() || self.offsets.is_none() {
                return GameSnapshot {
                    status_msg: self.last_connect_err.clone(),
                    ..Default::default()
                };
            }
        }

        let Some(mem) = self.mem.clone() else {
            return GameSnapshot::default();
        };
        let Some(offsets) = self.offsets.clone() else {
            return GameSnapshot::default();
        };

        // Check if process is still alive
        let Some(gs_root) = mem.read::<u64>(offsets.game_states_ptr_addr) else {
            self.mem = None;
            self.offsets = None;
            self.entity_meta_cache.clear();
            return GameSnapshot {
                status_msg: "PoE 2 closed, waiting...".to_string(),
                ..Default::default()
            };
        };

        let mut snap = GameSnapshot {
            connected: true,
            pid: mem.pid as i32,
            status_msg: format!("Attached PID {} (0x{:X})", mem.pid, mem.base_address),
            ..Default::default()
        };

        let Ok(gs_buf) = mem.read_bytes(gs_root, 0x30) else {
            return snap;
        };
        let current_vec = read_val::<StdVector>(&gs_buf, GAME_STATE_CURRENT_PTR_VEC).unwrap_or_default();
        if current_vec.last >= 0x10 {
            if let Some(cur_state_addr) = mem.read::<u64>(current_vec.last - 0x10) {
                snap.state = self
                    .state_map
                    .get(&cur_state_addr)
                    .copied()
                    .unwrap_or(GameStateKind::GameNotLoaded);
            }
        }

        if !matches!(snap.state, GameStateKind::InGame | GameStateKind::Escape) {
            return snap;
        }
        if !is_valid_addr(self.in_game_state_addr) {
            return snap;
        }

        let Ok(igs_buf) = mem.read_bytes(self.in_game_state_addr, 0x340) else {
            return snap;
        };
        let area_addr = read_val::<u64>(&igs_buf, INGAME_AREA_INSTANCE).unwrap_or(0);
        let world_addr = read_val::<u64>(&igs_buf, INGAME_WORLD_DATA).unwrap_or(0);
        let mut ui_mgr_addr = read_val::<u64>(&igs_buf, INGAME_UI_ROOT_STRUCT).unwrap_or(0);
        if !is_valid_addr(ui_mgr_addr) {
            ui_mgr_addr = read_val::<u64>(&igs_buf, INGAME_GAMEPAD_UI_ROOT_STRUCT).unwrap_or(0);
        }

        // WorldData & Camera
        if is_valid_addr(world_addr) {
            if let Ok(wbuf) = mem.read_bytes(world_addr, WORLD_TO_SCREEN_MATRIX + 64) {
                let area_det_ptr = read_val::<u64>(&wbuf, WORLD_AREA_DETAILS_PTR).unwrap_or(0);
                if area_det_ptr != self.last_world_details_ptr && is_valid_addr(area_det_ptr) {
                    self.last_world_details_ptr = area_det_ptr;
                    if let Some(row_ptr) = mem.read::<u64>(area_det_ptr + WORLD_AREA_DAT_ROW_PTR as u64) {
                        if let Ok(rbuf) = mem.read_bytes(row_ptr, 0x20) {
                            let id_ptr = read_val::<u64>(&rbuf, WORLD_AREA_DAT_ID_PTR).unwrap_or(0);
                            let name_ptr = read_val::<u64>(&rbuf, WORLD_AREA_DAT_NAME_PTR).unwrap_or(0);
                            let is_town_flag = rbuf[WORLD_AREA_DAT_IS_TOWN] != 0;
                            let id = mem.read_utf16_null(id_ptr, 256);
                            let name = mem.read_utf16_null(name_ptr, 256);
                            let lower_id = id.to_lowercase();
                            self.cached_is_town = is_town_flag
                                || id == "HeistHub"
                                || id == "KalguuranSettlersLeague"
                                || lower_id.ends_with("_town");
                            self.cached_is_hideout =
                                lower_id.contains("hideout") && !lower_id.contains("map");
                            self.cached_area_id = id;
                            self.cached_area_name = name;
                        }
                    }
                }
                if let Some(floats) = read_val::<[f32; 16]>(&wbuf, WORLD_TO_SCREEN_MATRIX) {
                    snap.w2s_matrix = Mat4::from_cols_array(&floats);
                }
            }
        }
        snap.area_id = self.cached_area_id.clone();
        snap.area_name = self.cached_area_name.clone();
        snap.is_town = self.cached_is_town;
        snap.is_hideout = self.cached_is_hideout;

        // UI Elements (LargeMap, MiniMap, blocking panels)
        let cull_size = mem.read::<i32>(offsets.game_cull_size_addr).unwrap_or(0);
        let scale = WindowScale::compute(win_w, win_h, cull_size);
        if is_valid_addr(ui_mgr_addr) {
            if let Ok(ubuf) = mem.read_bytes(ui_mgr_addr, UI_CONTROLLER_MAP_PARENT_PTR + 8) {
                let left_p = read_val::<u64>(&ubuf, UI_LEFT_PANEL_PTR).unwrap_or(0);
                let right_p = read_val::<u64>(&ubuf, UI_RIGHT_PANEL_PTR).unwrap_or(0);

                let world_map_parent = read_val::<u64>(&ubuf, UI_WORLD_MAP_PANEL_PTR)
                    .filter(|&p| is_valid_addr(p))
                    .unwrap_or_else(|| resolve_child_addr(&mem, ui_mgr_addr, &[23]));
                let world_map_p = resolve_child_addr(&mem, world_map_parent, &[0]);

                let passive_parent = read_val::<u64>(&ubuf, UI_PASSIVE_TREE_PANEL_PTR)
                    .filter(|&p| is_valid_addr(p))
                    .unwrap_or_else(|| resolve_child_addr(&mem, ui_mgr_addr, &[25]));
                let passive_p = resolve_child_addr(&mem, passive_parent, &[2]);

                let atlas_parent = read_val::<u64>(&ubuf, UI_ATLAS_SKILLS_PANEL_PTR)
                    .filter(|&p| is_valid_addr(p))
                    .unwrap_or_else(|| resolve_child_addr(&mem, ui_mgr_addr, &[26]));
                let atlas_skills_p = resolve_child_addr(&mem, atlas_parent, &[0]);

                snap.world_map_visible = is_ui_visible(&mem, world_map_p, ui_mgr_addr);
                snap.any_large_panel_open = is_ui_visible(&mem, left_p, ui_mgr_addr)
                    || is_ui_visible(&mem, right_p, ui_mgr_addr)
                    || snap.world_map_visible
                    || is_ui_visible(&mem, passive_p, ui_mgr_addr)
                    || is_ui_visible(&mem, atlas_skills_p, ui_mgr_addr);

                let map_parent = read_val::<u64>(&ubuf, UI_MAP_PARENT_PTR)
                    .filter(|&p| is_valid_addr(p))
                    .or_else(|| {
                        read_val::<u64>(&ubuf, UI_CONTROLLER_MAP_PARENT_PTR)
                            .filter(|&p| is_valid_addr(p))
                    })
                    .unwrap_or_else(|| resolve_child_addr(&mem, ui_mgr_addr, &[6]));

                let large_map_addr = resolve_child_addr(&mem, map_parent, &[0]);
                let mini_map_addr = resolve_child_addr(&mem, map_parent, &[1]);
                snap.large_map = read_map_ui_element(&mem, large_map_addr, &scale, ui_mgr_addr);
                snap.mini_map = read_map_ui_element(&mem, mini_map_addr, &scale, ui_mgr_addr);
            }
        }

        // AreaInstance
        if !is_valid_addr(area_addr) {
            return snap;
        }
        let Ok(area_buf) = mem.read_bytes(area_addr, AREA_TERRAIN_METADATA + TERRAIN_STRUCT_SIZE) else {
            return snap;
        };
        let area_level = area_buf[AREA_CURRENT_LEVEL];
        let area_hash = read_val::<u32>(&area_buf, AREA_CURRENT_HASH).unwrap_or(0);
        snap.area_level = area_level;
        snap.area_hash = area_hash;

        if area_addr != self.last_area_addr || area_hash != self.last_area_hash {
            self.last_area_addr = area_addr;
            self.last_area_hash = area_hash;
            self.entity_meta_cache.clear();
            self.far_tracked.clear();
            self.last_sleeping_scan = Instant::now() - Duration::from_secs(10);
            self.cached_terrain = TerrainData::load_from_area_buf(
                &mem,
                &area_buf,
                &offsets.rot_selector,
                &offsets.rot_helper,
            )
            .map(Arc::new);
        }
        snap.terrain = self.cached_terrain.clone();

        // Local Player
        let local_player_ptr = read_val::<u64>(&area_buf, AREA_LOCAL_PLAYER_PTR).unwrap_or(0);
        let server_data_ptr = read_val::<u64>(&area_buf, AREA_LOCAL_PLAYER_SERVER_DATA).unwrap_or(0);

        if is_valid_addr(local_player_ptr) {
            if !self.entity_meta_cache.contains_key(&local_player_ptr) {
                let pid = mem.read::<u32>(local_player_ptr + ENTITY_ID as u64).unwrap_or(0);
                if let Some(meta) = parse_entity_meta(&mem, local_player_ptr, pid, &mut self.comp_name_cache) {
                    self.entity_meta_cache.insert(local_player_ptr, meta);
                }
            }
            if let Some(p_meta) = self.entity_meta_cache.get(&local_player_ptr) {
                snap.player_id = p_meta.id;
                snap.player_comps = p_meta.comp_addrs.iter().map(|(k, v)| (k.clone(), *v)).collect();
                if let Some(&r_addr) = p_meta.comp_addrs.get("Render") {
                    if let Some((_, _, grid, th)) = read_render(&mem, r_addr) {
                        snap.player_grid = grid;
                        snap.player_terrain_height = th;
                    }
                }
                if let Some(&l_addr) = p_meta.comp_addrs.get("Life") {
                    if let Some(life) = read_life(&mem, l_addr) {
                        snap.player_life = life;
                    }
                }
                if let Some(&b_addr) = p_meta.comp_addrs.get("Buffs") {
                    let (buffs, flask_active) =
                        read_buffs(&mem, b_addr, p_meta.id, &mut self.buff_def_cache);
                    snap.player_buffs = buffs;
                    snap.flask_active = flask_active;
                }
                if let Some(&a_addr) = p_meta.comp_addrs.get("Actor") {
                    snap.player_actor_addr = a_addr;
                    snap.player_skills =
                        read_actor_skills(&mem, a_addr, &mut self.skill_name_cache);
                }
            }
        }

        // Flask charges (on first poll and every 6 frames to keep reads minimal)
        let read_flasks_now = self.flask_frame_skip % 6 == 0;
        self.flask_frame_skip = self.flask_frame_skip.wrapping_add(1);
        if read_flasks_now && is_valid_addr(server_data_ptr) {
            self.cached_flask_charges = read_flask_charges(&mem, server_data_ptr);
        }
        snap.flask_charges = self.cached_flask_charges;

        // AwakeEntities
        let awake_map = read_val::<StdMap>(&area_buf, AREA_AWAKE_ENTITIES_MAP).unwrap_or_default();
        let mut seen_addrs = Vec::with_capacity(512);
        mem.read_std_map(awake_map, 8, 16, 40_000, |entry| {
            let key_id = u32::from_le_bytes(entry[0..4].try_into().unwrap_or([0; 4]));
            if key_id >= 0x4000_0000 {
                return;
            }
            let e_ptr = u64::from_le_bytes(entry[8..16].try_into().unwrap_or([0; 8]));
            if is_valid_addr(e_ptr) {
                seen_addrs.push((key_id, e_ptr));
            }
        });

        let mut entities = Vec::with_capacity(seen_addrs.len());
        for (key_id, e_ptr) in seen_addrs {
            if let Some(existing) = self.entity_meta_cache.get(&e_ptr) {
                if existing.id != key_id {
                    self.entity_meta_cache.remove(&e_ptr);
                }
            }
            if !self.entity_meta_cache.contains_key(&e_ptr) {
                if let Some(meta) = parse_entity_meta(&mem, e_ptr, snap.player_id, &mut self.comp_name_cache) {
                    self.entity_meta_cache.insert(e_ptr, meta);
                } else {
                    continue;
                }
            }
            let meta = &self.entity_meta_cache[&e_ptr];
            let has_landmark_icon = meta.minimap_icon.is_some();
            if meta.kind == EntityKind::Unknown && !has_landmark_icon {
                continue;
            }
            if let Some(esnap) = update_entity_dynamic(&mem, meta) {
                if esnap.is_opened_or_used || esnap.is_dead {
                    self.far_tracked.remove(&esnap.id);
                } else if has_landmark_icon
                    || matches!(
                        esnap.kind,
                        EntityKind::Chest { strongbox: true }
                            | EntityKind::Quest
                            | EntityKind::Transition
                            | EntityKind::BossCheckpoint
                            | EntityKind::Shrine
                            | EntityKind::Abyss
                    )
                    || (esnap.kind == EntityKind::Monster && esnap.rarity == entity::Rarity::Unique)
                {
                    self.far_tracked.insert(esnap.id, esnap.clone());
                }
                entities.push(esnap);
            }
        }

        // Throttled SleepingEntities scan (every 1.5s) for far Strongboxes, Bosses, Quests, Transitions
        if self.last_sleeping_scan.elapsed() >= Duration::from_millis(1500) {
            self.last_sleeping_scan = Instant::now();
            let sleeping_map = read_val::<StdMap>(&area_buf, AREA_SLEEPING_ENTITIES_MAP).unwrap_or_default();
            let mut sleep_addrs = Vec::with_capacity(256);
            mem.read_std_map(sleeping_map, 8, 16, 80_000, |entry| {
                let key_id = u32::from_le_bytes(entry[0..4].try_into().unwrap_or([0; 4]));
                if key_id >= 0x4000_0000 {
                    return;
                }
                let e_ptr = u64::from_le_bytes(entry[8..16].try_into().unwrap_or([0; 8]));
                if is_valid_addr(e_ptr) {
                    sleep_addrs.push((key_id, e_ptr));
                }
            });
            for (key_id, e_ptr) in sleep_addrs {
                if self.far_tracked.contains_key(&key_id) {
                    continue;
                }
                if !self.entity_meta_cache.contains_key(&e_ptr) {
                    if let Some(meta) = parse_entity_meta(&mem, e_ptr, snap.player_id, &mut self.comp_name_cache) {
                        self.entity_meta_cache.insert(e_ptr, meta);
                    } else {
                        continue;
                    }
                }
                let meta = &self.entity_meta_cache[&e_ptr];
                let interesting = meta.minimap_icon.is_some()
                    || matches!(
                        meta.kind,
                        EntityKind::Chest { strongbox: true }
                            | EntityKind::Quest
                            | EntityKind::Transition
                            | EntityKind::BossCheckpoint
                            | EntityKind::Shrine
                            | EntityKind::Abyss
                    )
                    || (meta.kind == EntityKind::Monster && meta.rarity == entity::Rarity::Unique);
                if interesting {
                    if let Some(esnap) = update_entity_dynamic(&mem, meta) {
                        if !esnap.is_opened_or_used && !esnap.is_dead {
                            self.far_tracked.insert(esnap.id, esnap);
                        }
                    }
                }
            }
        }

        let awake_ids: std::collections::HashSet<u32> = entities.iter().map(|e| e.id).collect();
        snap.far_entities = self
            .far_tracked
            .values()
            .filter(|e| !awake_ids.contains(&e.id))
            .cloned()
            .collect();
        snap.entities = entities;
        snap
    }
}

fn read_flask_charges(mem: &ProcessMemory, server_data_ptr: u64) -> [i32; 5] {
    let mut charges = [0i32; 5];
    let Some(pvec) = mem.read::<StdVector>(server_data_ptr + SERVER_DATA_PLAYER_VEC as u64) else {
        return charges;
    };
    let p_ptrs = mem.read_vec::<u64>(pvec, 8);
    let Some(&player_sd_ptr) = p_ptrs.first() else {
        return charges;
    };
    if !is_valid_addr(player_sd_ptr) {
        return charges;
    }
    let Some(inv_vec) = mem.read::<StdVector>(player_sd_ptr + SERVER_DATA_INVENTORIES_VEC as u64) else {
        return charges;
    };
    // InventoryArrayStruct = 24 bytes: i32 id, i32 pad, u64 ptr0, u64 ptr1
    let invs = mem.read_vec::<[u8; 24]>(inv_vec, 256);
    let mut flask_inv_ptr = 0u64;
    for row in invs {
        let inv_id = i32::from_le_bytes(row[0..4].try_into().unwrap_or([0; 4]));
        if inv_id == INVENTORY_FLASK_ID {
            flask_inv_ptr = u64::from_le_bytes(row[8..16].try_into().unwrap_or([0; 8]));
            break;
        }
    }
    if !is_valid_addr(flask_inv_ptr) {
        return charges;
    }
    let Ok(ibuf) = mem.read_bytes(flask_inv_ptr, 0x1F0) else {
        return charges;
    };
    let item_vec = read_val::<StdVector>(&ibuf, INVENTORY_ITEM_LIST_VEC).unwrap_or_default();
    let item_ptrs = mem.read_vec::<u64>(item_vec, 32);
    for (slot_idx, item_struct_ptr) in item_ptrs.into_iter().take(16).enumerate() {
        if !is_valid_addr(item_struct_ptr) {
            continue;
        }
        // InventoryItemStruct: +0x00 Item (Entity/ItemStruct ptr), +0x08 SlotStart.x
        let Ok(iibuf) = mem.read_bytes(item_struct_ptr, 0x18) else {
            continue;
        };
        let item_addr = read_val::<u64>(&iibuf, 0x00).unwrap_or(0);
        let slot_x = read_val::<i32>(&iibuf, 0x08).unwrap_or(slot_idx as i32);
        if !is_valid_addr(item_addr) || !(0..5).contains(&slot_x) {
            continue;
        }
        // Read item component list + details to find Charges component
        if let Ok(ebuf) = mem.read_bytes(item_addr, 0x28) {
            let details_ptr = read_val::<u64>(&ebuf, ENTITY_DETAILS_PTR).unwrap_or(0);
            if !is_valid_addr(details_ptr) {
                continue;
            }
            let comp_vec = read_val::<StdVector>(&ebuf, ENTITY_COMPONENT_LIST_VEC).unwrap_or_default();
            let comp_ptrs = mem.read_vec::<u64>(comp_vec, 32);
            if let Some(lookup_ptr) = mem.read::<u64>(details_ptr + ENTITY_DETAILS_LOOKUP_PTR as u64) {
                if !is_valid_addr(lookup_ptr) {
                    continue;
                }
                if let Ok(lbuf) = mem.read_bytes(lookup_ptr, 0x68) {
                    if let Some(bucket) = read_val::<StdBucket>(&lbuf, COMP_LOOKUP_BUCKET) {
                        let entries = mem.read_vec::<[u8; 16]>(bucket.data, 64);
                        for entry in entries {
                            let nptr = u64::from_le_bytes(entry[0..8].try_into().unwrap_or([0; 8]));
                            let idx = i32::from_le_bytes(entry[8..12].try_into().unwrap_or([0; 4]));
                            if idx >= 0 && (idx as usize) < comp_ptrs.len() && is_valid_addr(nptr) {
                                let cname = mem.read_c_string(nptr, 32);
                                if cname == "Charges" {
                                    let caddr = comp_ptrs[idx as usize];
                                    if is_valid_addr(caddr) {
                                        if let Some(cur) = mem.read::<i32>(caddr + CHARGES_CURRENT as u64) {
                                            charges[slot_x as usize] = cur;
                                        }
                                    }
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    charges
}
