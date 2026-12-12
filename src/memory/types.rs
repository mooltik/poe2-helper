use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct StdVector {
    pub first: u64,
    pub last: u64,
    pub end: u64,
}

impl StdVector {
    pub fn len_bytes(&self) -> Option<usize> {
        if self.first == 0 || self.last < self.first {
            return None;
        }
        let diff = self.last - self.first;
        if diff > 100_000_000 {
            return None;
        }
        Some(diff as usize)
    }

    pub fn count(&self, elem_size: usize) -> usize {
        if elem_size == 0 {
            return 0;
        }
        match self.len_bytes() {
            Some(bytes) if bytes % elem_size == 0 => bytes / elem_size,
            _ => 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct StdMap {
    pub head: u64,
    pub size: i32,
    pub _pad: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct StdBucket {
    pub data: StdVector,
    pub buckets: StdVector,
    pub capacity: i32,
    pub _pad0: i32,
    pub max_load_factor: f32,
    pub _pad1: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct StdWString {
    pub buffer: u64,
    pub reserved: u64,
    pub length: i32,
    pub _pad0: i32,
    pub capacity: i32,
    pub _pad1: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Vec2f {
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Vec3f {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Vec2i {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Vec2i64 {
    pub x: i64,
    pub y: i64,
}

#[inline]
pub fn read_val<T: Pod>(buf: &[u8], offset: usize) -> Option<T> {
    let size = std::mem::size_of::<T>();
    if offset.checked_add(size)? > buf.len() {
        return None;
    }
    Some(bytemuck::pod_read_unaligned(&buf[offset..offset + size]))
}
