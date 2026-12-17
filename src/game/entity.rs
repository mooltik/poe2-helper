use crate::memory::offsets::*;
use crate::memory::types::{read_val, StdBucket, StdVector, StdWString, Vec3f};
use crate::memory::{is_valid_addr, ProcessMemory};
use glam::Vec2;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rarity {
    Normal = 0,
    Magic = 1,
    Rare = 2,
    Unique = 3,
}

impl Rarity {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Magic,
            2 => Self::Rare,
            3 => Self::Unique,
            _ => Self::Normal,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntityKind {
    Unknown,
    PlayerSelf,
    PlayerOther,
    Monster,
    Npc,
    Chest { strongbox: bool },
    Shrine,
    Quest,
    Transition,
    BossCheckpoint,
    WorldItem { is_quest: bool, is_unique: bool },
    Breach,
    Delirium,
    Ritual,
    Expedition,
    Abyss,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Vital {
    pub total: i32,
    pub current: i32,
    pub reserved_flat: i32,
    pub reserved_pct: i32,
}

impl Vital {
    pub fn unreserved(&self) -> i32 {
        let pct_res = ((self.reserved_pct as f64 / 10000.0) * self.total as f64).ceil() as i32;
        self.total - pct_res - self.reserved_flat
    }

    pub fn pct(&self) -> i32 {
        if self.total <= 0 {
            return 0;
        }
        let u = self.unreserved();
        if u <= 0 {
            return 0;
        }
        ((100.0 * self.current as f64 / u as f64).round() as i32).clamp(0, 100)
    }
}

#[derive(Debug, Clone, Default)]
pub struct LifeData {
    pub health: Vital,
    pub mana: Vital,
    pub es: Vital,
    pub ward: Vital,
}

impl LifeData {
    pub fn is_alive(&self) -> bool {
        self.health.current > 0
    }

    pub fn combined_hp_pct(&self) -> i32 {
        let total = self.health.unreserved() + self.ward.unreserved();
        if total <= 0 {
            return 0;
        }
        ((100.0 * (self.health.current + self.ward.current) as f64 / total as f64).round() as i32)
            .clamp(0, 100)
    }
}

#[derive(Debug, Clone)]
pub struct BuffEntry {
    pub name: String,
    pub time_left: f32,
    pub total_time: f32,
    pub charges: i16,
    pub raw_stage: u32,
    pub flask_slot: i16,
    pub buff_type: u8,
}

#[derive(Debug, Clone)]
pub struct PlayerSkillInfo {
    pub skill_key: u32,
    pub name: String,
    pub total_uses: i32,
    pub active_cooldowns: i32,
    pub total_cooldown_ms: i32,
    pub is_usable: bool,
}

#[derive(Debug, Clone)]
pub struct EntitySnapshot {
    pub id: u32,
    pub path: String,
    pub label: String,
    pub minimap_icon: Option<String>,
    pub kind: EntityKind,
    pub rarity: Rarity,
    pub world_pos: Vec3f,
    pub model_bounds: Vec3f,
    pub grid_pos: Vec2,
    pub terrain_height: f32,
    pub life: Option<LifeData>,
    pub is_friendly: bool,
    pub is_dead: bool,
    pub is_hidden: bool,
    pub is_opened_or_used: bool,
    #[allow(dead_code)]
    pub is_targetable: bool,
}

#[derive(Clone)]
pub struct CachedEntityMeta {
    pub addr: u64,
    pub id: u32,
    pub path: String,
    pub label: String,
    pub minimap_icon: Option<String>,
    pub kind: EntityKind,
    pub rarity: Rarity,
    pub is_friendly: bool,
    pub comp_addrs: HashMap<String, u64>,
}

const WORLD_TO_GRID_RATIO: f32 = TILE_TO_WORLD / TILE_TO_GRID as f32;

fn read_component_map(
    mem: &ProcessMemory,
    addr: u64,
    comp_name_cache: &mut HashMap<u64, String>,
) -> Option<(u32, String, HashMap<String, u64>)> {
    let ebuf = mem.read_bytes(addr, 0x90).ok()?;
    let is_valid = (ebuf[ENTITY_IS_VALID] & 1) == 0;
    if !is_valid {
        return None;
    }
    let id = read_val::<u32>(&ebuf, ENTITY_ID)?;
    let details_ptr = read_val::<u64>(&ebuf, ENTITY_DETAILS_PTR)?;
    let comp_vec = read_val::<StdVector>(&ebuf, ENTITY_COMPONENT_LIST_VEC)?;
    if !is_valid_addr(details_ptr) {
        return None;
    }
    let dbuf = mem.read_bytes(details_ptr, 0x30).ok()?;
    let path_ws = read_val::<StdWString>(&dbuf, ENTITY_DETAILS_NAME_WSTRING)?;
    let path = mem.read_std_wstring(path_ws);
    if path.is_empty() {
        return None;
    }

    let lookup_ptr = read_val::<u64>(&dbuf, ENTITY_DETAILS_LOOKUP_PTR)?;
    if !is_valid_addr(lookup_ptr) {
        return None;
    }
    let lbuf = mem.read_bytes(lookup_ptr, 0x68).ok()?;
    let bucket = read_val::<StdBucket>(&lbuf, COMP_LOOKUP_BUCKET)?;
    if bucket.capacity <= 0 || bucket.capacity > 60 {
        return None;
    }

    let comp_ptrs = mem.read_vec::<u64>(comp_vec, 128);
    if comp_ptrs.is_empty() {
        return None;
    }

    let bucket_bytes = mem.read_vec::<[u8; 16]>(bucket.data, 128);
    let mut comp_addrs = HashMap::new();
    for entry in bucket_bytes {
        let name_ptr = u64::from_le_bytes(entry[0..8].try_into().ok()?);
        let idx = i32::from_le_bytes(entry[8..12].try_into().ok()?);
        if idx >= 0 && (idx as usize) < comp_ptrs.len() && is_valid_addr(name_ptr) {
            let name = comp_name_cache
                .entry(name_ptr)
                .or_insert_with(|| mem.read_c_string(name_ptr, 64))
                .clone();
            if !name.is_empty() {
                let c_addr = comp_ptrs[idx as usize];
                if is_valid_addr(c_addr) {
                    comp_addrs.insert(name, c_addr);
                }
            }
        }
    }
    Some((id, path, comp_addrs))
}

fn read_minimap_icon_name(mem: &ProcessMemory, addr: u64) -> Option<String> {
    let dat_ptr = mem.read::<u64>(addr + MINIMAP_ICON_DAT_PTR as u64)?;
    if !is_valid_addr(dat_ptr) {
        return None;
    }
    let name_ptr = mem.read::<u64>(dat_ptr)?;
    if !is_valid_addr(name_ptr) {
        return None;
    }
    let s = mem.read_utf16_null(name_ptr, 256);
    if s.is_empty() { None } else { Some(s) }
}

pub fn parse_entity_meta(
    mem: &ProcessMemory,
    addr: u64,
    local_player_id: u32,
    comp_name_cache: &mut HashMap<u64, String>,
) -> Option<CachedEntityMeta> {
    let (id, path, comp_addrs) = read_component_map(mem, addr, comp_name_cache)?;

    if !comp_addrs.contains_key("Render") {
        return None;
    }

    let is_friendly = comp_addrs
        .get("Positioned")
        .and_then(|&p| mem.read_bytes(p + POSITIONED_REACTION as u64, 1).ok())
        .map(|b| (b[0] & 0x7F) == 1)
        .unwrap_or(false);

    let mut rarity = Rarity::Normal;
    if let Some(&omp_addr) = comp_addrs.get("ObjectMagicProperties") {
        if let Some(r) = mem.read::<i32>(omp_addr + OMP_RARITY as u64) {
            rarity = Rarity::from_i32(r);
        }
    }

    let minimap_icon = comp_addrs
        .get("MinimapIcon")
        .and_then(|&a| read_minimap_icon_name(mem, a));

    let (kind, label) = classify_entity(
        &path,
        id,
        local_player_id,
        is_friendly,
        &comp_addrs,
        minimap_icon.as_deref(),
        mem,
        comp_name_cache,
    );

    Some(CachedEntityMeta {
        addr,
        id,
        path,
        label,
        minimap_icon,
        kind,
        rarity,
        is_friendly,
        comp_addrs,
    })
}

#[allow(clippy::too_many_arguments)]
fn classify_entity(
    path: &str,
    id: u32,
    local_player_id: u32,
    is_friendly: bool,
    comps: &HashMap<String, u64>,
    minimap_icon: Option<&str>,
    mem: &ProcessMemory,
    comp_name_cache: &mut HashMap<u64, String>,
) -> (EntityKind, String) {
    // 1. Ground WorldItem (check quest items & unique drops)
    if let Some(&wi_addr) = comps.get("WorldItem") {
        if let Some(inner_addr) = mem.read::<u64>(wi_addr + WORLD_ITEM_ENTITY_PTR as u64) {
            if is_valid_addr(inner_addr) {
                if let Some((_, inner_path, inner_comps)) = read_component_map(mem, inner_addr, comp_name_cache) {
                    let mut display_name = String::new();
                    if let Some(&base_addr) = inner_comps.get("Base") {
                        if let Some(row_ptr) = mem.read::<u64>(base_addr + BASE_DISPLAY_NAME_ROW_PTR as u64) {
                            if is_valid_addr(row_ptr) {
                                if let Some(nptr) = mem.read::<u64>(row_ptr + BASE_DISPLAY_NAME_OFFSET as u64) {
                                    display_name = mem.read_utf16_null(nptr, 256);
                                }
                            }
                        }
                    }
                    let inner_rarity = inner_comps
                        .get("ObjectMagicProperties")
                        .and_then(|&a| mem.read::<i32>(a + OMP_RARITY as u64))
                        .map(Rarity::from_i32)
                        .unwrap_or(Rarity::Normal);

                    let is_quest = inner_path.contains("QuestItem")
                        || inner_path.contains("/Quest/")
                        || path.contains("Quest");
                    let is_unique = inner_rarity == Rarity::Unique;
                    let is_priced_candidate = inner_comps.contains_key("Stack")
                        || inner_path.contains("/Currency/")
                        || inner_path.contains("/SoulCore")
                        || inner_path.contains("/Rune")
                        || inner_path.contains("/Gems/")
                        || inner_path.contains("/Waystone")
                        || inner_path.contains("/Relic")
                        || inner_path.contains("/Map");
                    if is_quest || is_unique || is_priced_candidate {
                        let lbl = if !display_name.is_empty() {
                            display_name
                        } else {
                            short_name(&inner_path)
                        };
                        return (EntityKind::WorldItem { is_quest, is_unique }, lbl);
                    }
                }
            }
        }
    }

    // 2. Chests & Strongboxes (including Quest Chests)
    if let Some(&chest_addr) = comps.get("Chest") {
        if path.contains("Quest") || minimap_icon.map(|m| m.contains("Quest")).unwrap_or(false) {
            return (EntityKind::Quest, short_name(path));
        }
        let strongbox = mem
            .read::<u64>(chest_addr + CHEST_DATA_PTR as u64)
            .filter(|&p| is_valid_addr(p))
            .and_then(|p| mem.read::<u64>(p + CHEST_INTERNAL_STRONGBOX_PTR as u64))
            .map(is_valid_addr)
            .unwrap_or(false)
            || path.contains("Strongbox");
        let lbl = if strongbox {
            short_name(path)
        } else {
            String::new()
        };
        return (EntityKind::Chest { strongbox }, lbl);
    }

    if comps.contains_key("Player") {
        return if id == local_player_id {
            (EntityKind::PlayerSelf, String::new())
        } else {
            (EntityKind::PlayerOther, String::new())
        };
    }

    if comps.contains_key("Shrine") {
        return (EntityKind::Shrine, "Shrine".to_string());
    }

    // 3. Boss Checkpoints & Area Transitions / Waypoints / Quest Objects
    if path.contains("Checkpoint_Endgame_Boss") {
        return (EntityKind::BossCheckpoint, "BOSS".to_string());
    }
    if path.contains("Quest") && !comps.contains_key("Monster") {
        return (EntityKind::Quest, short_name(path));
    }
    if let Some(icon) = minimap_icon {
        let low = icon.to_lowercase();
        if low.contains("quest") {
            return (EntityKind::Quest, icon.to_string());
        }
        if low.contains("areatransition") || low.contains("waypoint") || low.contains("door") || low.contains("portal") {
            return (EntityKind::Transition, icon.to_string());
        }
        if low.contains("boss") && !comps.contains_key("Life") {
            return (EntityKind::BossCheckpoint, icon.to_string());
        }
    }
    if comps.contains_key("AreaTransition") || path.contains("AreaTransition") {
        return (EntityKind::Transition, short_name(path));
    }

    if path.contains("Breach") && !comps.contains_key("Life") {
        return (EntityKind::Breach, "Breach".to_string());
    }
    if path.contains("RitualRune") || (path.contains("Ritual") && !comps.contains_key("Life")) {
        return (EntityKind::Ritual, "Ritual".to_string());
    }
    if path.contains("Expedition") && !comps.contains_key("Life") {
        return (EntityKind::Expedition, "Expedition".to_string());
    }
    if path.contains("AbyssCrack") || path.contains("AbyssFinalNodeBase") {
        return (EntityKind::Abyss, "Abyss".to_string());
    }
    if path.contains("Delirium")
        && (path.contains("ShardPack") || path.contains("DeliriumBomb") || path.contains("DeliriumShard"))
    {
        return (EntityKind::Delirium, "Delirium".to_string());
    }

    if comps.contains_key("Life")
        && !comps.contains_key("TriggerableBlockage")
        && comps.contains_key("Positioned")
    {
        if !is_friendly && comps.contains_key("DiesAfterTime") {
            let targetable = comps
                .get("Targetable")
                .and_then(|&t| mem.read::<u8>(t + TARGETABLE_IS_TARGETABLE as u64))
                .map(|v| v != 0)
                .unwrap_or(false);
            if !targetable {
                return (EntityKind::Unknown, String::new());
            }
        }
        if path.starts_with("Metadata/Monsters/LeagueDelirium/DoodadDaemons/DoodadDaemon")
            || (path.starts_with("Metadata/Monsters/LeagueDelirium/Volatile/") && !path.contains("ShardPack"))
        {
            return (EntityKind::Unknown, String::new());
        }
        if comps.contains_key("Monster")
            || comps.contains_key("Buffs")
            || comps.contains_key("ObjectMagicProperties")
        {
            return (EntityKind::Monster, short_name(path));
        }
    }

    if comps.contains_key("NPC") {
        return (EntityKind::Npc, short_name(path));
    }

    (EntityKind::Unknown, String::new())
}

fn short_name(path: &str) -> String {
    let s = path.rsplit('/').next().unwrap_or(path);
    s.split('@').next().unwrap_or(s).to_string()
}

pub fn read_render(mem: &ProcessMemory, render_addr: u64) -> Option<(Vec3f, Vec3f, Vec2, f32)> {
    let buf = mem.read_bytes(render_addr, 0x1B8).ok()?;
    let world = read_val::<Vec3f>(&buf, RENDER_WORLD_POS)?;
    let bounds = read_val::<Vec3f>(&buf, RENDER_MODEL_BOUNDS)?;
    let terrain_h = read_val::<f32>(&buf, RENDER_TERRAIN_HEIGHT)?;
    let grid = Vec2::new(world.x / WORLD_TO_GRID_RATIO, world.y / WORLD_TO_GRID_RATIO);
    Some((world, bounds, grid, terrain_h))
}

fn read_vital(buf: &[u8], offset: usize) -> Vital {
    Vital {
        reserved_flat: read_val::<i32>(buf, offset + VITAL_RESERVED_FLAT).unwrap_or(0),
        reserved_pct: read_val::<i32>(buf, offset + VITAL_RESERVED_PCT).unwrap_or(0),
        total: read_val::<i32>(buf, offset + VITAL_TOTAL).unwrap_or(0),
        current: read_val::<i32>(buf, offset + VITAL_CURRENT).unwrap_or(0),
    }
}

pub fn read_life(mem: &ProcessMemory, life_addr: u64) -> Option<LifeData> {
    let buf = mem.read_bytes(life_addr, LIFE_STRUCT_SIZE).ok()?;
    Some(LifeData {
        health: read_vital(&buf, LIFE_HEALTH_OFFSET),
        mana: read_vital(&buf, LIFE_MANA_OFFSET),
        es: read_vital(&buf, LIFE_ES_OFFSET),
        ward: read_vital(&buf, LIFE_WARD_OFFSET),
    })
}

pub fn read_stat_value(mem: &ProcessMemory, stats_addr: u64, target_stat: i32) -> Option<i32> {
    let sbuf = mem.read_bytes(stats_addr, 0x1D0).ok()?;
    for ptr_off in [STATS_BY_BUFFS_PTR, STATS_BY_ITEMS_PTR] {
        let internal_ptr = read_val::<u64>(&sbuf, ptr_off).unwrap_or(0);
        if !is_valid_addr(internal_ptr) {
            continue;
        }
        if let Some(vec) = mem.read::<StdVector>(internal_ptr + STATS_INTERNAL_VEC as u64) {
            let stats = mem.read_vec::<[i32; 2]>(vec, 4096);
            for [k, v] in stats {
                if k == target_stat {
                    return Some(v);
                }
            }
        }
    }
    None
}

pub fn read_buffs(
    mem: &ProcessMemory,
    buffs_addr: u64,
    player_id: u32,
    buff_def_cache: &mut HashMap<u64, (String, u8)>,
) -> (Vec<BuffEntry>, [bool; 5]) {
    let mut list = Vec::new();
    let mut flask_active = [false; 5];
    let Some(vec) = mem.read::<StdVector>(buffs_addr + BUFFS_STATUS_EFFECTS_VEC as u64) else {
        return (list, flask_active);
    };
    let ptrs = mem.read_vec::<u64>(vec, 256);
    for ptr in ptrs {
        let Ok(ebuf) = mem.read_bytes(ptr, STATUS_EFFECT_STRUCT_SIZE) else {
            continue;
        };
        let def_ptr = read_val::<u64>(&ebuf, STATUS_EFFECT_BUFF_DEF_PTR).unwrap_or(0);
        if !is_valid_addr(def_ptr) {
            continue;
        }
        let (name, buff_type) = buff_def_cache
            .entry(def_ptr)
            .or_insert_with(|| {
                if let Ok(dbuf) = mem.read_bytes(def_ptr, 0x68) {
                    let nptr = read_val::<u64>(&dbuf, BUFF_DEF_NAME_PTR).unwrap_or(0);
                    let bt = dbuf[BUFF_DEF_TYPE];
                    (mem.read_utf16_null(nptr, 256), bt)
                } else {
                    (String::new(), 0)
                }
            })
            .clone();

        let source_id = read_val::<u32>(&ebuf, STATUS_EFFECT_SOURCE_ENTITY_ID).unwrap_or(0);
        let mut flask_slot = read_val::<i16>(&ebuf, STATUS_EFFECT_FLASK_SLOT).unwrap_or(-1);
        if buff_type != 0x04 || source_id != player_id {
            flask_slot = -1;
        } else if (0..5).contains(&flask_slot) {
            flask_active[flask_slot as usize] = true;
        }

        list.push(BuffEntry {
            name,
            time_left: read_val::<f32>(&ebuf, STATUS_EFFECT_TIME_LEFT).unwrap_or(0.0),
            total_time: read_val::<f32>(&ebuf, STATUS_EFFECT_TOTAL_TIME).unwrap_or(0.0),
            charges: read_val::<i16>(&ebuf, STATUS_EFFECT_CHARGES).unwrap_or(0),
            raw_stage: read_val::<u32>(&ebuf, STATUS_EFFECT_RAW_STAGE).unwrap_or(0),
            flask_slot,
            buff_type,
        });
    }
    (list, flask_active)
}

fn is_plausible_skill_name(s: &str) -> bool {
    let char_cnt = s.chars().count();
    char_cnt >= 2
        && s.chars().any(|c| c.is_alphabetic())
        && s.chars().all(|c| !c.is_control())
}

fn read_skill_name(
    mem: &ProcessMemory,
    granted_row_ptr: u64,
    cache: &mut HashMap<u64, String>,
) -> String {
    if let Some(cached) = cache.get(&granted_row_ptr) {
        return cached.clone();
    }
    let mut name = String::new();
    if let Some(p1) = mem.read::<u64>(granted_row_ptr) {
        if is_valid_addr(p1) {
            let s1 = mem.read_utf16_null(p1, 128);
            if s1.chars().count() >= 2
                && s1.chars().any(|c| c.is_ascii_alphabetic())
                && s1.chars().all(|c| c.is_ascii_graphic() || c == ' ')
            {
                name = s1;
            } else if let Some(p2) = mem.read::<u64>(p1) {
                if is_valid_addr(p2) {
                    let s2 = mem.read_utf16_null(p2, 128);
                    if is_plausible_skill_name(&s2) {
                        name = s2;
                    }
                }
            }
        }
    }
    cache.insert(granted_row_ptr, name.clone());
    name
}

pub fn read_actor_skills(
    mem: &ProcessMemory,
    actor_addr: u64,
    skill_name_cache: &mut HashMap<u64, String>,
) -> Vec<PlayerSkillInfo> {
    let Ok(abuf) = mem.read_bytes(actor_addr, ACTOR_COOLDOWNS_VEC + std::mem::size_of::<StdVector>()) else {
        return Vec::new();
    };
    let skills_vec = read_val::<StdVector>(&abuf, ACTOR_ACTIVE_SKILLS_VEC).unwrap_or_default();
    let cooldowns_vec = read_val::<StdVector>(&abuf, ACTOR_COOLDOWNS_VEC).unwrap_or_default();

    // Map skill_key -> (active_cooldowns, max_uses, total_cooldown_ms)
    let mut cd_map: HashMap<u32, (i32, i32, i32)> = HashMap::new();
    let cd_count = cooldowns_vec.count(SKILL_CD_STRUCT_SIZE).min(128);
    if cd_count > 0 && is_valid_addr(cooldowns_vec.first) {
        if let Ok(cd_raw) = mem.read_bytes(cooldowns_vec.first, cd_count * SKILL_CD_STRUCT_SIZE) {
            for cbuf in cd_raw.chunks_exact(SKILL_CD_STRUCT_SIZE) {
                let key = read_val::<u32>(cbuf, SKILL_CD_EQUIP_INFO).unwrap_or(0);
                let list_vec = read_val::<StdVector>(cbuf, SKILL_CD_LIST_VEC).unwrap_or_default();
                let active_cnt = list_vec.count(0x10) as i32;
                let max_uses = read_val::<i32>(cbuf, SKILL_CD_MAX_USES).unwrap_or(1).max(1);
                let total_ms = read_val::<i32>(cbuf, SKILL_CD_TOTAL_MS).unwrap_or(0);
                cd_map.insert(key, (active_cnt, max_uses, total_ms));
            }
        }
    }

    let skill_structs = mem.read_vec::<[u64; 2]>(skills_vec, 128);
    let mut out = Vec::new();
    let mut seen_keys = std::collections::HashSet::new();

    for pair in skill_structs {
        let details_ptr = pair[0];
        if !is_valid_addr(details_ptr) {
            continue;
        }
        let Ok(sbuf) = mem.read_bytes(details_ptr, 0xF0) else {
            continue;
        };
        let skill_key = read_val::<u32>(&sbuf, ACTIVE_SKILL_EQUIP_INFO).unwrap_or(0);
        if (skill_key >> 16) < 0x8000 || !seen_keys.insert(skill_key) {
            continue;
        }
        let granted_ptr = read_val::<u64>(&sbuf, ACTIVE_SKILL_GRANTED_ROW_PTR).unwrap_or(0);
        if !is_valid_addr(granted_ptr) {
            continue;
        }
        let name = read_skill_name(mem, granted_ptr, skill_name_cache);
        if name.is_empty() {
            continue;
        }
        let total_uses_raw = read_val::<i32>(&sbuf, ACTIVE_SKILL_TOTAL_USES).unwrap_or(1);
        let cd_ms_raw = read_val::<i32>(&sbuf, ACTIVE_SKILL_COOLDOWN_MS).unwrap_or(0);

        let (active_cd, max_uses, cd_ms_from_cd) = cd_map
            .get(&skill_key)
            .copied()
            .unwrap_or((0, total_uses_raw.max(1), cd_ms_raw));

        let total_uses = max_uses.max(total_uses_raw).max(1);
        let total_cooldown_ms = cd_ms_from_cd.max(cd_ms_raw);
        let is_usable = active_cd < total_uses;

        out.push(PlayerSkillInfo {
            skill_key,
            name,
            total_uses,
            active_cooldowns: active_cd,
            total_cooldown_ms,
            is_usable,
        });
    }
    out
}

pub fn update_entity_dynamic(
    mem: &ProcessMemory,
    meta: &CachedEntityMeta,
) -> Option<EntitySnapshot> {
    let ebuf = mem.read_bytes(meta.addr, 0x90).ok()?;
    let is_valid = (ebuf[ENTITY_IS_VALID] & 1) == 0;
    if !is_valid {
        return None;
    }

    let &render_addr = meta.comp_addrs.get("Render")?;
    let (world_pos, model_bounds, grid_pos, terrain_height) = read_render(mem, render_addr)?;

    let life = meta
        .comp_addrs
        .get("Life")
        .and_then(|&addr| read_life(mem, addr));

    let mut is_dead = false;
    let mut is_hidden = false;
    if meta.kind == EntityKind::Monster {
        if let Some(&stats_addr) = meta.comp_addrs.get("Stats") {
            if let Some(dead_val) = read_stat_value(mem, stats_addr, STAT_IS_DEAD) {
                is_dead = dead_val > 0;
            } else if let Some(ref l) = life {
                is_dead = !l.is_alive();
            }
            if let Some(h) = read_stat_value(mem, stats_addr, STAT_IS_HIDDEN_MONSTER) {
                is_hidden = h == 1;
            }
        } else if let Some(ref l) = life {
            is_dead = !l.is_alive();
        }
    }

    let is_opened_or_used = match meta.kind {
        EntityKind::Chest { .. } => meta
            .comp_addrs
            .get("Chest")
            .and_then(|&a| mem.read::<u8>(a + CHEST_IS_OPENED as u64))
            .map(|v| v != 0)
            .unwrap_or(false),
        EntityKind::Shrine => meta
            .comp_addrs
            .get("Shrine")
            .and_then(|&a| mem.read::<u8>(a + SHRINE_IS_USED as u64))
            .map(|v| v != 0)
            .unwrap_or(false),
        _ => false,
    };

    let is_targetable = meta
        .comp_addrs
        .get("Targetable")
        .and_then(|&a| mem.read::<u8>(a + TARGETABLE_IS_TARGETABLE as u64))
        .map(|v| v != 0)
        .unwrap_or(true);

    Some(EntitySnapshot {
        id: meta.id,
        path: meta.path.clone(),
        label: meta.label.clone(),
        minimap_icon: meta.minimap_icon.clone(),
        kind: meta.kind.clone(),
        rarity: meta.rarity,
        world_pos,
        model_bounds,
        grid_pos,
        terrain_height,
        life,
        is_friendly: meta.is_friendly,
        is_dead,
        is_hidden,
        is_opened_or_used,
        is_targetable,
    })
}
