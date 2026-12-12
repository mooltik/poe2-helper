use crate::memory::offsets::*;
use crate::memory::types::{read_val, StdVector, Vec2i64};
use crate::memory::{is_valid_addr, ProcessMemory};
use glam::Vec2;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

#[derive(Clone, Default)]
pub struct TerrainData {
    pub bytes_per_row: i32,
    pub grid_width: usize,
    pub grid_height: usize,
    pub walkable: Vec<u8>,
    pub heights: Vec<f32>, // flat grid_height * grid_width
    pub tgt_locations: HashMap<String, Vec<Vec2>>,
}

impl TerrainData {
    #[inline]
    pub fn height_at(&self, gx: usize, gy: usize) -> f32 {
        if gx < self.grid_width && gy < self.grid_height {
            let idx = gy * self.grid_width + gx;
            if idx < self.heights.len() {
                return self.heights[idx];
            }
        }
        0.0
    }

    #[inline]
    pub fn nibble_at(&self, x: i32, y: i32) -> u8 {
        if x < 0 || y < 0 || self.bytes_per_row <= 0 {
            return 0;
        }
        let ux = x as usize;
        let uy = y as usize;
        let bpr = self.bytes_per_row as usize;
        let idx = uy * bpr + (ux / 2);
        if idx >= self.walkable.len() {
            return 0;
        }
        let shift = if ux % 2 == 0 { 0 } else { 4 };
        (self.walkable[idx] >> shift) & 0xF
    }

    #[inline]
    pub fn is_walkable(&self, x: i32, y: i32) -> bool {
        self.nibble_at(x, y) != 0
    }

    pub fn is_border(&self, x: i32, y: i32) -> bool {
        if self.nibble_at(x, y) != 0 {
            return false;
        }
        self.nibble_at(x, y + 1) != 0
            || self.nibble_at(x, y - 1) != 0
            || self.nibble_at(x - 1, y) != 0
            || self.nibble_at(x + 1, y) != 0
    }

    /// Generates an RGBA8 texture buffer matching Radar.cs's GenerateMapTexture
    pub fn build_walkable_rgba(&self, color: [u8; 4]) -> Option<(usize, usize, Vec<u8>)> {
        if self.bytes_per_row <= 0 || self.walkable.is_empty() || self.grid_height == 0 || self.grid_width == 0 {
            return None;
        }
        let width = (self.bytes_per_row as usize) * 2;
        let height = self.walkable.len() / (self.bytes_per_row as usize);
        if width == 0 || height == 0 || width.saturating_mul(height) > 100_000_000 {
            return None;
        }

        let world_to_grid_mult = (TILE_TO_WORLD / TILE_TO_GRID as f32) * 2.0;
        let mut rgba = vec![0u8; width * height * 4];
        let max_y = self.grid_height.min(height);
        let max_x = self.grid_width.min(width);

        for y in 0..max_y {
            for x in 1..max_x.saturating_sub(1) {
                if !self.is_border(x as i32, y as i32) {
                    continue;
                }
                let h = (self.height_at(x, y) / world_to_grid_mult) as i32;
                let ix = x as i32 - h;
                let iy = y as i32 - h;
                if ix >= 0 && iy >= 0 && (ix as usize) < width && (iy as usize) < height {
                    let p = ((iy as usize) * width + (ix as usize)) * 4;
                    rgba[p..p + 4].copy_from_slice(&color);
                }
            }
        }
        Some((width, height, rgba))
    }

    pub fn load_from_area_buf(
        mem: &ProcessMemory,
        area_buf: &[u8],
        rot_selector: &[u8],
        rot_helper: &[u8],
    ) -> Option<Self> {
        let meta = &area_buf[AREA_TERRAIN_METADATA..AREA_TERRAIN_METADATA + TERRAIN_STRUCT_SIZE];
        let total_tiles = read_val::<Vec2i64>(meta, TERRAIN_TOTAL_TILES)?;
        let tile_vec = read_val::<StdVector>(meta, TERRAIN_TILE_DETAILS_VEC)?;
        let walkable_vec = read_val::<StdVector>(meta, TERRAIN_GRID_WALKABLE_VEC)?;
        let bytes_per_row = read_val::<i32>(meta, TERRAIN_BYTES_PER_ROW)?;
        let tile_height_mult = read_val::<i16>(meta, TERRAIN_TILE_HEIGHT_MULT)?;

        if total_tiles.x <= 0 || total_tiles.y <= 0 || bytes_per_row <= 0 {
            return None;
        }
        let tile_count_x = total_tiles.x as usize;
        let tile_count_y = total_tiles.y as usize;
        let grid_w = tile_count_x.checked_mul(TILE_TO_GRID as usize)?;
        let grid_h = tile_count_y.checked_mul(TILE_TO_GRID as usize)?;
        if grid_w.saturating_mul(grid_h) > 100_000_000 {
            return None;
        }

        let expected_tile_bytes = tile_count_x * tile_count_y * TILE_SIZE;
        if tile_vec.len_bytes()? != expected_tile_bytes {
            return None;
        }

        let walkable = mem.read_vec::<u8>(walkable_vec, 100_000_000);
        if walkable.is_empty() {
            return None;
        }

        let tiles_raw = mem.read_bytes(tile_vec.first, expected_tile_bytes).ok()?;
        let mut subtile_cache: HashMap<u64, Vec<i8>> = HashMap::new();
        let mut tgt_locations: HashMap<String, Vec<Vec2>> = HashMap::new();

        // Parse tiles for TGT names + subtile height vectors
        for (tile_idx, tbuf) in tiles_raw.chunks_exact(TILE_SIZE).enumerate() {
            let subtile_ptr = read_val::<u64>(tbuf, TILE_SUBTILE_PTR).unwrap_or(0);
            let tgt_ptr = read_val::<u64>(tbuf, TILE_TGT_FILE_PTR).unwrap_or(0);
            let tile_id_x = tbuf[TILE_ID_X];
            let tile_id_y = tbuf[TILE_ID_Y];
            let rot_sel = tbuf[TILE_ROTATION_SELECTOR];

            if is_valid_addr(subtile_ptr) && !subtile_cache.contains_key(&subtile_ptr) {
                if let Some(sub_vec) = mem.read::<StdVector>(subtile_ptr) {
                    let heights = mem.read_vec::<i8>(sub_vec, 4096);
                    subtile_cache.insert(subtile_ptr, heights);
                }
            }

            if is_valid_addr(tgt_ptr) {
                if let Ok(tgt_buf) = mem.read_bytes(tgt_ptr, 0x28) {
                    if let Some(ws) = read_val::<crate::memory::types::StdWString>(&tgt_buf, 0x08) {
                        let mut tgt_name = mem.read_std_wstring(ws);
                        if !tgt_name.is_empty() {
                            if rot_sel % 2 == 0 {
                                tgt_name.push_str(&format!("x:{tile_id_x}-y:{tile_id_y}"));
                            } else {
                                tgt_name.push_str(&format!("x:{tile_id_y}-y:{tile_id_x}"));
                            }
                            let loc = Vec2::new(
                                ((tile_idx % tile_count_x) as i32 * TILE_TO_GRID) as f32,
                                ((tile_idx / tile_count_x) as i32 * TILE_TO_GRID) as f32,
                            );
                            tgt_locations.entry(tgt_name).or_default().push(loc);
                        }
                    }
                }
            }
        }

        let mut heights = vec![0.0f32; grid_w * grid_h];
        if !rot_selector.is_empty() && rot_helper.len() >= 27 {
            let conv = TILE_TO_GRID as usize;
            for y in 0..grid_h {
                let tile_row = (y / conv) * tile_count_x;
                let gy_rem = (y % conv) as i32;
                for x in 0..grid_w {
                    let tile_idx = tile_row + (x / conv);
                    let tbuf = &tiles_raw[tile_idx * TILE_SIZE..(tile_idx + 1) * TILE_SIZE];
                    let sub_ptr = read_val::<u64>(tbuf, TILE_SUBTILE_PTR).unwrap_or(0);
                    let Some(sub_arr) = subtile_cache.get(&sub_ptr) else {
                        continue;
                    };
                    let tile_h = read_val::<i16>(tbuf, TILE_HEIGHT).unwrap_or(0) as f32;
                    let rot_sel_val = tbuf[TILE_ROTATION_SELECTOR] as usize;
                    let rot_idx = if rot_sel_val < rot_selector.len() {
                        ((rot_selector[rot_sel_val] as usize) * 3).min(24)
                    } else {
                        24
                    };

                    let gx_rem = (x % conv) as i32;
                    let mat = [
                        TILE_TO_GRID - gx_rem - 1,
                        gx_rem,
                        TILE_TO_GRID - gy_rem - 1,
                        gy_rem,
                    ];
                    let rx0 = rot_helper[rot_idx] as usize;
                    let rx1 = rot_helper[rot_idx + 1] as usize;
                    let ry0 = rot_helper[rot_idx + 2] as usize;
                    let ry1 = if rx0 == 0 { 2 } else { 0 };
                    let fx = mat[(rx0 * 2 + rx1).min(3)];
                    let fy = mat[(ry0 + ry1).min(3)];
                    let sub_h = get_sub_terrain_height(sub_arr, fy, fx) as f32;
                    let h = (tile_h * tile_height_mult as f32 + sub_h) * TILE_HEIGHT_FINAL_MULT * -1.0;
                    heights[y * grid_w + x] = h;
                }
            }
        }

        Some(Self {
            bytes_per_row,
            grid_width: grid_w,
            grid_height: grid_h,
            walkable,
            heights,
            tgt_locations,
        })
    }
}

fn get_sub_terrain_height(arr: &[i8], y: i32, x: i32) -> i32 {
    if x < 0 || y < 0 || x >= TILE_TO_GRID || y >= TILE_TO_GRID || arr.is_empty() {
        return 0;
    }
    let idx = (y * TILE_TO_GRID + x) as usize;
    match arr.len() {
        0x01 => arr[0] as i32,
        0x45 => {
            let b = arr.get((idx >> 3) + 2).copied().unwrap_or(0) as u8;
            let k = ((b >> (idx & 7)) & 0x01) as usize;
            arr.get(k).copied().unwrap_or(0) as i32
        }
        0x89 => {
            let b = arr.get((idx >> 2) + 4).copied().unwrap_or(0) as u8;
            let k = ((b >> ((idx & 3) << 1)) & 0x03) as usize;
            arr.get(k).copied().unwrap_or(0) as i32
        }
        0x119 => {
            let b = arr.get((idx >> 1) + 16).copied().unwrap_or(0) as u8;
            let k = ((b >> ((idx & 1) << 2)) & 0x0F) as usize;
            arr.get(k).copied().unwrap_or(0) as i32
        }
        len => {
            if idx < len {
                arr[idx] as i32
            } else {
                0
            }
        }
    }
}

/// Checks straight-line walkability via Bresenham-like sampling
pub fn is_line_clear(terrain: &TerrainData, from: Vec2, to: Vec2) -> bool {
    let dist = from.distance(to);
    let steps = (dist.ceil() as i32).max(1).min(2000);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let p = from.lerp(to, t);
        if !terrain.is_walkable(p.x as i32, p.y as i32) {
            return false;
        }
    }
    true
}

#[derive(Copy, Clone, Eq, PartialEq)]
struct Node {
    cost: i32,
    pos: (i32, i32),
}

impl Ord for Node {
    fn cmp(&self, other: &Self) -> Ordering {
        other.cost.cmp(&self.cost)
    }
}
impl PartialOrd for Node {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Fast downsampled A* pathfinder on walkable grid (step=2 cells for speed)
pub fn find_path(terrain: &TerrainData, start: Vec2, goal: Vec2) -> Option<Vec<Vec2>> {
    if terrain.walkable.is_empty() || terrain.grid_width == 0 {
        return None;
    }
    if is_line_clear(terrain, start, goal) {
        return Some(vec![start, goal]);
    }
    const STEP: i32 = 3;
    let sx = (start.x as i32 / STEP) * STEP;
    let sy = (start.y as i32 / STEP) * STEP;
    let gx = (goal.x as i32 / STEP) * STEP;
    let gy = (goal.y as i32 / STEP) * STEP;

    let mut heap = BinaryHeap::new();
    let mut dist: HashMap<(i32, i32), i32> = HashMap::new();
    let mut parent: HashMap<(i32, i32), (i32, i32)> = HashMap::new();

    heap.push(Node {
        cost: 0,
        pos: (sx, sy),
    });
    dist.insert((sx, sy), 0);

    let dirs = [
        (STEP, 0, 10),
        (-STEP, 0, 10),
        (0, STEP, 10),
        (0, -STEP, 10),
        (STEP, STEP, 14),
        (STEP, -STEP, 14),
        (-STEP, STEP, 14),
        (-STEP, -STEP, 14),
    ];

    let mut visited = 0usize;
    let max_visited = 28_000usize;
    let mut reached = None;

    while let Some(Node { pos, .. }) = heap.pop() {
        visited += 1;
        if visited > max_visited {
            break;
        }
        if (pos.0 - gx).abs() <= STEP && (pos.1 - gy).abs() <= STEP {
            reached = Some(pos);
            break;
        }
        let g = dist[&pos];
        for (dx, dy, move_cost) in dirs {
            let nx = pos.0 + dx;
            let ny = pos.1 + dy;
            if nx < 0 || ny < 0 || nx >= terrain.grid_width as i32 || ny >= terrain.grid_height as i32 {
                continue;
            }
            if !terrain.is_walkable(nx, ny) {
                continue;
            }
            let ng = g + move_cost;
            if ng < *dist.get(&(nx, ny)).unwrap_or(&i32::MAX) {
                dist.insert((nx, ny), ng);
                parent.insert((nx, ny), pos);
                let h = ((nx - gx).abs() + (ny - gy).abs()) * 3;
                heap.push(Node {
                    cost: ng + h,
                    pos: (nx, ny),
                });
            }
        }
    }

    let mut cur = reached?;
    let mut path = vec![goal];
    while cur != (sx, sy) {
        path.push(Vec2::new(cur.0 as f32, cur.1 as f32));
        cur = *parent.get(&cur)?;
    }
    path.push(start);
    path.reverse();

    // Smooth path greedily
    if path.len() > 2 {
        let mut smoothed = vec![path[0]];
        let mut i = 0;
        while i + 1 < path.len() {
            let mut best = i + 1;
            for j in ((i + 2)..path.len()).rev() {
                if is_line_clear(terrain, path[i], path[j]) {
                    best = j;
                    break;
                }
            }
            smoothed.push(path[best]);
            i = best;
        }
        return Some(smoothed);
    }

    Some(path)
}
