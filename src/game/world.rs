use crate::memory::offsets::*;
use crate::memory::types::{read_val, StdVector, Vec2f, Vec3f};
use crate::memory::{is_valid_addr, ProcessMemory};
use glam::{Mat4, Vec2};
use std::collections::HashMap;

const BASE_RES_X: f64 = 2560.0;
const BASE_RES_Y: f64 = 1600.0;
const CAMERA_ANGLE_RAD: f64 = 38.7 * std::f64::consts::PI / 180.0;

#[derive(Debug, Clone, Default)]
pub struct MapElementInfo {
    pub is_visible: bool,
    pub pos: Vec2,
    pub size: Vec2,
    pub shift: Vec2,
    pub default_shift: Vec2,
    pub zoom: f32,
}

#[derive(Debug, Clone)]
pub struct WindowScale {
    pub values: [f32; 6],
    pub cull_size: i32,
}

impl WindowScale {
    pub fn compute(win_w: f32, win_h: f32, cull_size: i32) -> Self {
        if win_w <= 0.0 || win_h <= 0.0 {
            return Self {
                values: [1.0; 6],
                cull_size: 0,
            };
        }
        let v1 = ((win_w as f64 - cull_size as f64 * 2.0) / BASE_RES_X) as f32;
        let v2 = (win_h as f64 / BASE_RES_Y) as f32;
        Self {
            values: [v1, v1, v2, v2, v1, v2],
            cull_size,
        }
    }

    pub fn get_scale(&self, scale_index: u8, mult: f32) -> (f32, f32) {
        match scale_index {
            1 => (mult * self.values[0], mult * self.values[1]),
            2 => (mult * self.values[2], mult * self.values[3]),
            3 => (mult * self.values[4], mult * self.values[5]),
            _ => (mult, mult),
        }
    }
}

#[derive(Clone, Default)]
struct RawUiElement {
    parent: u64,
    rel_pos: Vec2f,
    pos_mod: Vec2f,
    local_scale_mult: f32,
    scale_index: u8,
    flags: u32,
    unscaled_size: Vec2f,
    children_vec: StdVector,
}

fn read_raw_ui_raw(mem: &ProcessMemory, addr: u64, check_self: bool) -> Option<RawUiElement> {
    if !is_valid_addr(addr) {
        return None;
    }
    let buf = mem.read_bytes(addr, 0x280).ok()?;
    let self_ptr = read_val::<u64>(&buf, UI_ELEM_SELF)?;
    if check_self && self_ptr != 0 && self_ptr != addr {
        return None;
    }
    Some(RawUiElement {
        parent: read_val::<u64>(&buf, UI_ELEM_PARENT_PTR)?,
        rel_pos: read_val::<Vec2f>(&buf, UI_ELEM_REL_POS)?,
        pos_mod: read_val::<Vec2f>(&buf, UI_ELEM_POS_MODIFIER)?,
        local_scale_mult: read_val::<f32>(&buf, UI_ELEM_LOCAL_SCALE_MULT)?,
        scale_index: buf[UI_ELEM_SCALE_INDEX],
        flags: read_val::<u32>(&buf, UI_ELEM_FLAGS)?,
        unscaled_size: read_val::<Vec2f>(&buf, UI_ELEM_UNSCALED_SIZE)?,
        children_vec: read_val::<StdVector>(&buf, UI_ELEM_CHILDREN_VEC)?,
    })
}

fn read_raw_ui(mem: &ProcessMemory, addr: u64) -> Option<RawUiElement> {
    read_raw_ui_raw(mem, addr, true)
}

pub fn resolve_child_addr(mem: &ProcessMemory, root: u64, path: &[usize]) -> u64 {
    let mut cur = root;
    for (step, &idx) in path.iter().enumerate() {
        let Some(el) = read_raw_ui_raw(mem, cur, step > 0) else {
            return 0;
        };
        let count = el.children_vec.count(8);
        if idx >= count || !is_valid_addr(el.children_vec.first) {
            return 0;
        }
        let Some(child) = mem.read::<u64>(el.children_vec.first + (idx as u64) * 8) else {
            return 0;
        };
        cur = child;
    }
    if read_raw_ui(mem, cur).is_some() {
        cur
    } else {
        0
    }
}

pub fn is_ui_visible(mem: &ProcessMemory, addr: u64, root_mgr: u64) -> bool {
    if !is_valid_addr(addr) {
        return false;
    }
    let mut cur = addr;
    for _ in 0..64 {
        if cur == root_mgr {
            return true;
        }
        let Some(el) = read_raw_ui(mem, cur) else {
            return false;
        };
        if (el.flags & (1 << 0x0B)) == 0 {
            return false;
        }
        if !is_valid_addr(el.parent) {
            return true;
        }
        cur = el.parent;
    }
    false
}

fn unscaled_position(
    mem: &ProcessMemory,
    addr: u64,
    cache: &mut HashMap<u64, RawUiElement>,
    scale: &WindowScale,
    root_mgr: u64,
    depth: usize,
) -> Vec2 {
    if depth >= 64 || !is_valid_addr(addr) || addr == root_mgr {
        return Vec2::ZERO;
    }
    let el = if let Some(cached) = cache.get(&addr) {
        cached.clone()
    } else if let Some(raw) = read_raw_ui_raw(mem, addr, addr != root_mgr) {
        cache.insert(addr, raw.clone());
        raw
    } else {
        return Vec2::ZERO;
    };

    if !is_valid_addr(el.parent) || el.parent == root_mgr {
        return Vec2::new(el.rel_pos.x, el.rel_pos.y);
    }
    let mut p_pos = unscaled_position(mem, el.parent, cache, scale, root_mgr, depth + 1);
    let parent = cache.get(&el.parent).cloned();
    if let Some(ref p) = parent {
        if (el.flags & (1 << 0x0A)) != 0 {
            p_pos += Vec2::new(p.pos_mod.x, p.pos_mod.y);
        }
        if p.scale_index == el.scale_index && (p.local_scale_mult - el.local_scale_mult).abs() < 1e-6 {
            return p_pos + Vec2::new(el.rel_pos.x, el.rel_pos.y);
        }
        let (pw, ph) = scale.get_scale(p.scale_index, p.local_scale_mult);
        let (mw, mh) = scale.get_scale(el.scale_index, el.local_scale_mult);
        if mw.abs() > 1e-6 && mh.abs() > 1e-6 {
            return Vec2::new(
                p_pos.x * pw / mw + el.rel_pos.x,
                p_pos.y * ph / mh + el.rel_pos.y,
            );
        }
    }
    p_pos + Vec2::new(el.rel_pos.x, el.rel_pos.y)
}

pub fn read_map_ui_element(
    mem: &ProcessMemory,
    addr: u64,
    scale: &WindowScale,
    root_mgr: u64,
) -> MapElementInfo {
    if !is_valid_addr(addr) {
        return MapElementInfo::default();
    }
    let Ok(buf) = mem.read_bytes(addr, UI_MAP_STRUCT_SIZE) else {
        return MapElementInfo::default();
    };
    let mut cache = HashMap::new();
    let Some(raw) = read_raw_ui(mem, addr) else {
        return MapElementInfo::default();
    };
    cache.insert(addr, raw.clone());
    let visible = is_ui_visible(mem, addr, root_mgr);
    let (ws, hs) = scale.get_scale(raw.scale_index, raw.local_scale_mult);
    let unscaled_pos = unscaled_position(mem, addr, &mut cache, scale, root_mgr, 0);
    let pos = Vec2::new(
        unscaled_pos.x * ws + scale.cull_size as f32,
        unscaled_pos.y * hs,
    );
    let size = Vec2::new(raw.unscaled_size.x * ws, raw.unscaled_size.y * hs);

    let shift = read_val::<Vec2f>(&buf, UI_MAP_SHIFT).unwrap_or_default();
    let def_shift = read_val::<Vec2f>(&buf, UI_MAP_DEFAULT_SHIFT).unwrap_or_default();
    let zoom = read_val::<f32>(&buf, UI_MAP_ZOOM).unwrap_or(0.5);

    MapElementInfo {
        is_visible: visible,
        pos,
        size,
        shift: Vec2::new(shift.x, shift.y),
        default_shift: Vec2::new(def_shift.x, def_shift.y),
        zoom,
    }
}

/// Converts 3D world position to 2D screen pixels using PoE2's row-major Matrix4x4
pub fn world_to_screen(matrix: &Mat4, world: Vec3f, height: f32, win_w: f32, win_h: f32) -> Option<Vec2> {
    if win_w <= 0.0 || win_h <= 0.0 {
        return None;
    }
    // Note: C# Matrix4x4 is row-major; reading 16 floats into Mat4::from_cols_array means
    // matrix[j, i] in C# corresponds to m[j*4 + i] in flat array!
    let m = matrix.to_cols_array();
    let tmp0 = [world.x as f64, world.y as f64, height as f64, 1.0];
    let mut res = [0.0f64; 4];
    for i in 0..4 {
        let mut sum = 0.0;
        for j in 0..4 {
            sum += m[j * 4 + i] as f64 * tmp0[j];
        }
        res[i] = sum;
    }
    if res[3].abs() < 1e-4 {
        return None;
    }
    let nx = res[0] / res[3];
    let ny = res[1] / res[3];
    if !nx.is_finite() || !ny.is_finite() {
        return None;
    }
    let sx = ((nx + 1.0) * (win_w as f64 / 2.0)) as f32;
    let sy = ((1.0 - ny) * (win_h as f64 / 2.0)) as f32;
    Some(Vec2::new(sx, sy))
}

#[derive(Clone, Copy)]
pub struct MapProjection {
    pub center: Vec2,
    pub cos: f32,
    pub sin: f32,
}

impl MapProjection {
    pub fn new(center: Vec2, map_height: f32, scale: f32) -> Self {
        let base_diag = (BASE_RES_X * BASE_RES_X + BASE_RES_Y * BASE_RES_Y).sqrt();
        let diag = base_diag * (map_height as f64) / BASE_RES_Y;
        let map_scale = 240.0 / (scale.max(0.01) as f64);
        let cos = (diag * CAMERA_ANGLE_RAD.cos() / map_scale) as f32;
        let sin = (diag * CAMERA_ANGLE_RAD.sin() / map_scale) as f32;
        Self { center, cos, sin }
    }

    #[inline]
    pub fn grid_delta_to_screen(&self, delta: Vec2, delta_z: f32) -> Vec2 {
        let dz = delta_z / 10.86957;
        self.center + Vec2::new((delta.x - delta.y) * self.cos, (dz - (delta.x + delta.y)) * self.sin)
    }
}
