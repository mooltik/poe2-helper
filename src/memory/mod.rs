pub mod offsets;
pub mod pattern;
pub mod types;

use anyhow::{anyhow, Result};
use bytemuck::Pod;
use types::{read_val, StdBucket, StdMap, StdVector, StdWString};

const MIN_VALID_ADDR: u64 = 0x10000;
const MAX_USER_ADDR: u64 = 0x7FFF_FFFF_FFFF;

#[inline]
pub fn is_valid_addr(addr: u64) -> bool {
    addr >= MIN_VALID_ADDR && addr <= MAX_USER_ADDR
}

fn is_poe2_exe_name(name: &str) -> bool {
    let base = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .trim()
        .to_ascii_lowercase();
    base.starts_with("pathofexile")
        && base.ends_with(".exe")
        && !base.contains("installer")
        && !base.contains("updater")
        && !base.contains("launcher")
        && !base.contains("crash")
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{is_poe2_exe_name, is_valid_addr};
    use anyhow::{anyhow, Context, Result};
    use libc::{iovec, pid_t, process_vm_readv};
    use std::fs;
    use std::io;

    #[derive(Debug, Clone)]
    pub struct ProcessMemory {
        pub pid: pid_t,
        pub base_address: u64,
        pub module_size: usize,
    }

    impl ProcessMemory {
        pub fn find_poe2() -> Result<Self> {
            let mut candidates = Vec::new();
            let mut attach_errs = Vec::new();
            for entry in fs::read_dir("/proc").context("reading /proc")? {
                let entry = match entry {
                    Ok(e) => e,
                    Err(_) => continue,
                };
                let name = entry.file_name();
                let pid_str = name.to_string_lossy();
                let Ok(pid) = pid_str.parse::<pid_t>() else {
                    continue;
                };
                let comm = fs::read_to_string(entry.path().join("comm")).unwrap_or_default();
                let cmdline = fs::read(entry.path().join("cmdline")).unwrap_or_default();
                let cmdline_str = String::from_utf8_lossy(&cmdline);
                if cmdline_str.contains("umu")
                    || cmdline_str.contains("proton waitforexitandrun")
                    || cmdline_str.contains("pv-adverb")
                    || cmdline_str.contains("srt-bwrap")
                {
                    continue;
                }
                let matched_exe = cmdline_str
                    .split(['\0', ' '])
                    .find(|tok| is_poe2_exe_name(tok))
                    .map(|tok| tok.rsplit(['/', '\\']).next().unwrap_or(tok).to_string())
                    .or_else(|| {
                        let c = comm.trim();
                        if c.to_ascii_lowercase().starts_with("pathofexile") {
                            Some(c.to_string())
                        } else {
                            None
                        }
                    });

                if let Some(exe_name) = matched_exe {
                    match Self::inspect_pe_module(pid, &exe_name) {
                        Ok(proc_mem) => candidates.push(proc_mem),
                        Err(e) => attach_errs.push(format!("{exe_name} (PID {pid}): {e}")),
                    }
                }
            }
            if let Some(best) = candidates.into_iter().max_by_key(|c| c.module_size) {
                return Ok(best);
            }
            if let Some(first_err) = attach_errs.first() {
                return Err(anyhow!(
                    "Found PoE 2 ({first_err}) - check cap_sys_ptrace+eip"
                ));
            }
            Err(anyhow!(
                "PathOfExile*.exe process not found (or missing ptrace permission)"
            ))
        }

        fn inspect_pe_module(pid: pid_t, module_name: &str) -> Result<Self> {
            let maps = fs::read_to_string(format!("/proc/{pid}/maps"))?;
            let needle = module_name.to_ascii_lowercase();
            let mut candidate_starts = Vec::new();
            let mut fallback_end = 0u64;
            for line in maps.lines() {
                if !line.to_ascii_lowercase().contains(&needle) {
                    continue;
                }
                let Some(range) = line.split_whitespace().next() else {
                    continue;
                };
                let Some((s, e)) = range.split_once('-') else {
                    continue;
                };
                let (Ok(start), Ok(stop)) =
                    (u64::from_str_radix(s, 16), u64::from_str_radix(e, 16))
                else {
                    continue;
                };
                candidate_starts.push(start);
                if stop > fallback_end {
                    fallback_end = stop;
                }
            }
            candidate_starts.sort_unstable();
            candidate_starts.dedup();

            for &base in &candidate_starts {
                let probe = Self {
                    pid,
                    base_address: base,
                    module_size: 4096,
                };
                if let Ok(hdr) = probe.read_bytes(base, 4096) {
                    if hdr.len() >= 0x40 && &hdr[0..2] == b"MZ" {
                        let pe_off =
                            u32::from_le_bytes(hdr[0x3C..0x40].try_into().unwrap()) as usize;
                        if pe_off + 24 + 60 <= hdr.len() && &hdr[pe_off..pe_off + 4] == b"PE\0\0" {
                            let size_of_image = u32::from_le_bytes(
                                hdr[pe_off + 24 + 56..pe_off + 24 + 60].try_into().unwrap(),
                            ) as usize;
                            if (1_000_000..=512 * 1024 * 1024).contains(&size_of_image) {
                                return Ok(Self {
                                    pid,
                                    base_address: base,
                                    module_size: size_of_image,
                                });
                            }
                        }
                    }
                }
            }

            if let Some(&base) = candidate_starts.first() {
                if fallback_end > base {
                    return Ok(Self {
                        pid,
                        base_address: base,
                        module_size: (fallback_end - base) as usize,
                    });
                }
            }
            Err(anyhow!("module {module_name} not mapped in pid {pid}"))
        }

        pub fn read_bytes_into(&self, addr: u64, buf: &mut [u8]) -> Result<()> {
            if !is_valid_addr(addr) || buf.is_empty() {
                return Err(anyhow!("invalid read address 0x{addr:X}"));
            }
            let local_iov = iovec {
                iov_base: buf.as_mut_ptr() as *mut libc::c_void,
                iov_len: buf.len(),
            };
            let remote_iov = iovec {
                iov_base: addr as *mut libc::c_void,
                iov_len: buf.len(),
            };
            let n = unsafe { process_vm_readv(self.pid, &local_iov, 1, &remote_iov, 1, 0) };
            if n < 0 {
                let err = io::Error::last_os_error();
                return Err(anyhow!(
                    "process_vm_readv(0x{addr:X}, {}) failed: {err}",
                    buf.len()
                ));
            }
            if (n as usize) != buf.len() {
                return Err(anyhow!(
                    "short read at 0x{addr:X}: got {n} of {} bytes",
                    buf.len()
                ));
            }
            Ok(())
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{is_poe2_exe_name, is_valid_addr};
    use anyhow::{anyhow, Result};
    use std::ffi::c_void;
    use std::io;
    use std::mem::size_of;
    use std::sync::Arc;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, Process32FirstW, Process32NextW,
        MODULEENTRY32W, PROCESSENTRY32W, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        EnumProcessModulesEx, GetModuleInformation, LIST_MODULES_ALL, MODULEINFO,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
    };

    #[derive(Debug)]
    struct HandleGuard(HANDLE);
    unsafe impl Send for HandleGuard {}
    unsafe impl Sync for HandleGuard {}
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    #[derive(Debug, Clone)]
    pub struct ProcessMemory {
        pub pid: u32,
        pub base_address: u64,
        pub module_size: usize,
        handle: Arc<HandleGuard>,
    }

    fn utf16_cstr(slice: &[u16]) -> String {
        let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        String::from_utf16_lossy(&slice[..end])
    }

    impl ProcessMemory {
        pub fn find_poe2() -> Result<Self> {
            let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
            if snap == INVALID_HANDLE_VALUE {
                return Err(anyhow!(
                    "CreateToolhelp32Snapshot(PROCESS) failed: {}",
                    io::Error::last_os_error()
                ));
            }
            let _snap_guard = HandleGuard(snap);

            let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;

            let mut candidates = Vec::new();
            let mut attach_errs = Vec::new();
            let mut ok = unsafe { Process32FirstW(snap, &mut entry) };
            while ok != 0 {
                let exe = utf16_cstr(&entry.szExeFile);
                if is_poe2_exe_name(&exe) {
                    match Self::attach_pid(entry.th32ProcessID, &exe) {
                        Ok(pm) => candidates.push(pm),
                        Err(e) => attach_errs.push(format!("{exe} (PID {}): {e}", entry.th32ProcessID)),
                    }
                }
                ok = unsafe { Process32NextW(snap, &mut entry) };
            }

            if let Some(best) = candidates.into_iter().max_by_key(|c| c.module_size) {
                return Ok(best);
            }
            if let Some(first_err) = attach_errs.first() {
                return Err(anyhow!(
                    "Found {first_err} — try running poe2-helper as Administrator"
                ));
            }
            Err(anyhow!(
                "PathOfExile*.exe not found (launch PoE 2 or run as Administrator)"
            ))
        }

        fn attach_pid(pid: u32, exe_name: &str) -> Result<Self> {
            let h = unsafe {
                OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)
            };
            if h.is_null() {
                return Err(anyhow!(
                    "OpenProcess denied/failed ({})",
                    io::Error::last_os_error()
                ));
            }
            let handle = Arc::new(HandleGuard(h));

            // Prefer EnumProcessModulesEx + GetModuleInformation (reliable with QUERY_LIMITED_INFORMATION)
            let mut needed = 0u32;
            let mut mods = [0 as HMODULE; 64];
            let enum_ok = unsafe {
                EnumProcessModulesEx(
                    h,
                    mods.as_mut_ptr(),
                    (mods.len() * size_of::<HMODULE>()) as u32,
                    &mut needed,
                    LIST_MODULES_ALL,
                )
            };
            if enum_ok != 0 && needed >= size_of::<HMODULE>() as u32 {
                let mut info: MODULEINFO = unsafe { std::mem::zeroed() };
                if unsafe {
                    GetModuleInformation(h, mods[0], &mut info, size_of::<MODULEINFO>() as u32)
                } != 0
                {
                    return Ok(Self {
                        pid,
                        base_address: info.lpBaseOfDll as usize as u64,
                        module_size: info.SizeOfImage as usize,
                        handle,
                    });
                }
            }

            // Fallback to ToolHelp32 module snapshot
            let msnap =
                unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid) };
            if msnap == INVALID_HANDLE_VALUE {
                return Err(anyhow!(
                    "Module lookup failed ({})",
                    io::Error::last_os_error()
                ));
            }
            let _msnap_guard = HandleGuard(msnap);

            let mut me: MODULEENTRY32W = unsafe { std::mem::zeroed() };
            me.dwSize = size_of::<MODULEENTRY32W>() as u32;
            let mut ok = unsafe { Module32FirstW(msnap, &mut me) };
            while ok != 0 {
                let mname = utf16_cstr(&me.szModule);
                if mname.eq_ignore_ascii_case(exe_name) {
                    return Ok(Self {
                        pid,
                        base_address: me.modBaseAddr as usize as u64,
                        module_size: me.modBaseSize as usize,
                        handle,
                    });
                }
                ok = unsafe { Module32NextW(msnap, &mut me) };
            }
            Err(anyhow!("main module {exe_name} not found in pid {pid}"))
        }

        pub fn read_bytes_into(&self, addr: u64, buf: &mut [u8]) -> Result<()> {
            if !is_valid_addr(addr) || buf.is_empty() {
                return Err(anyhow!("invalid read address 0x{addr:X}"));
            }
            let mut read_len = 0usize;
            let ok = unsafe {
                ReadProcessMemory(
                    self.handle.0,
                    addr as usize as *const c_void,
                    buf.as_mut_ptr() as *mut c_void,
                    buf.len(),
                    &mut read_len,
                )
            };
            if ok == 0 {
                let err = io::Error::last_os_error();
                return Err(anyhow!(
                    "ReadProcessMemory(0x{addr:X}, {}) failed: {err}",
                    buf.len()
                ));
            }
            if read_len != buf.len() {
                return Err(anyhow!(
                    "short read at 0x{addr:X}: got {read_len} of {} bytes",
                    buf.len()
                ));
            }
            Ok(())
        }
    }
}

pub use platform::ProcessMemory;

impl ProcessMemory {
    pub fn read_bytes(&self, addr: u64, len: usize) -> Result<Vec<u8>> {
        let mut buf = vec![0u8; len];
        self.read_bytes_into(addr, &mut buf)?;
        Ok(buf)
    }

    /// Reads module memory page-by-page (tolerating unmapped guard pages inside PE image)
    pub fn read_module_image(&self) -> Result<Vec<u8>> {
        let mut buf = vec![0u8; self.module_size];
        const CHUNK: usize = 4096 * 16; // 64 KiB chunks, fallback 4 KiB on fault
        let mut off = 0usize;
        let mut any_ok = false;
        while off < self.module_size {
            let len = (self.module_size - off).min(CHUNK);
            if self
                .read_bytes_into(self.base_address + off as u64, &mut buf[off..off + len])
                .is_ok()
            {
                any_ok = true;
                off += len;
            } else {
                // Read page-by-page so only unmapped pages stay zeroed
                let end_chunk = off + len;
                let mut p = off;
                while p < end_chunk {
                    let plen = (end_chunk - p).min(4096);
                    if self
                        .read_bytes_into(self.base_address + p as u64, &mut buf[p..p + plen])
                        .is_ok()
                    {
                        any_ok = true;
                    }
                    p += plen;
                }
                off = end_chunk;
            }
        }
        if !any_ok {
            return Err(anyhow!(
                "cannot read memory of PID {} (check CAP_SYS_PTRACE / ptrace_scope)",
                self.pid
            ));
        }
        Ok(buf)
    }

    pub fn read<T: Pod>(&self, addr: u64) -> Option<T> {
        let size = std::mem::size_of::<T>();
        if !is_valid_addr(addr) || size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size];
        self.read_bytes_into(addr, &mut buf).ok()?;
        Some(bytemuck::pod_read_unaligned(&buf))
    }

    pub fn read_vec<T: Pod>(&self, vec: StdVector, max_elems: usize) -> Vec<T> {
        let elem_size = std::mem::size_of::<T>();
        if elem_size == 0 || !is_valid_addr(vec.first) {
            return Vec::new();
        }
        let count = vec.count(elem_size);
        if count == 0 || count > max_elems {
            return Vec::new();
        }
        let total_bytes = count * elem_size;
        let Ok(bytes) = self.read_bytes(vec.first, total_bytes) else {
            return Vec::new();
        };
        bytes
            .chunks_exact(elem_size)
            .map(bytemuck::pod_read_unaligned)
            .collect()
    }

    #[allow(dead_code)]
    pub fn read_bucket<T: Pod>(&self, bucket: StdBucket, max_elems: usize) -> Vec<T> {
        if bucket.capacity <= 0 {
            return Vec::new();
        }
        self.read_vec(bucket.data, max_elems)
    }

    pub fn read_c_string(&self, addr: u64, max_len: usize) -> String {
        if !is_valid_addr(addr) {
            return String::new();
        }
        let Ok(bytes) = self.read_bytes(addr, max_len) else {
            return String::new();
        };
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        String::from_utf8_lossy(&bytes[..end]).into_owned()
    }

    pub fn read_utf16_null(&self, addr: u64, max_bytes: usize) -> String {
        if !is_valid_addr(addr) {
            return String::new();
        }
        let Ok(bytes) = self.read_bytes(addr, max_bytes) else {
            return String::new();
        };
        let mut units = Vec::with_capacity(max_bytes / 2);
        for chunk in bytes.chunks_exact(2) {
            let u = u16::from_le_bytes([chunk[0], chunk[1]]);
            if u == 0 {
                break;
            }
            units.push(u);
        }
        String::from_utf16_lossy(&units)
    }

    pub fn read_std_wstring(&self, ws: StdWString) -> String {
        if ws.length <= 0 || ws.length > 1000 || ws.capacity <= 0 || ws.capacity > 1000 {
            return String::new();
        }
        let len = ws.length as usize;
        if ws.capacity <= 8 {
            let mut raw = [0u8; 16];
            raw[..8].copy_from_slice(&ws.buffer.to_le_bytes());
            raw[8..16].copy_from_slice(&ws.reserved.to_le_bytes());
            let mut units = Vec::with_capacity(len);
            for i in 0..len.min(8) {
                units.push(u16::from_le_bytes([raw[i * 2], raw[i * 2 + 1]]));
            }
            String::from_utf16_lossy(&units)
        } else {
            let Ok(bytes) = self.read_bytes(ws.buffer, len * 2) else {
                return String::new();
            };
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
    }

    /// Reads an MSVC C++ std::map<K, V> (red-black tree) up to max_nodes
    pub fn read_std_map<F>(&self, map: StdMap, value_offset_from_key: usize, entry_size: usize, max_nodes: usize, mut cb: F) -> usize
    where
        F: FnMut(&[u8]),
    {
        if map.size <= 0 || map.size as usize > max_nodes || !is_valid_addr(map.head) {
            return 0;
        }
        let node_size = 0x20 + entry_size;
        let Ok(head_buf) = self.read_bytes(map.head, 0x20) else {
            return 0;
        };
        let Some(root_ptr) = read_val::<u64>(&head_buf, 0x08) else {
            return 0;
        };
        if !is_valid_addr(root_ptr) {
            return 0;
        }
        let mut stack = Vec::with_capacity(128);
        stack.push(root_ptr);
        let mut visited = 0usize;
        let mut node_buf = vec![0u8; node_size];
        let _ = value_offset_from_key;
        while let Some(ptr) = stack.pop() {
            if visited >= max_nodes {
                break;
            }
            if !is_valid_addr(ptr) || self.read_bytes_into(ptr, &mut node_buf).is_err() {
                continue;
            }
            let left = read_val::<u64>(&node_buf, 0x00).unwrap_or(0);
            let right = read_val::<u64>(&node_buf, 0x10).unwrap_or(0);
            let color = node_buf[0x18];
            let is_nil = node_buf[0x19] != 0;
            if color > 1 {
                continue;
            }
            visited += 1;
            if !is_nil {
                cb(&node_buf[0x20..0x20 + entry_size]);
            }
            if is_valid_addr(right) && right != map.head {
                stack.push(right);
            }
            if is_valid_addr(left) && left != map.head {
                stack.push(left);
            }
        }
        visited
    }
}
