use super::ui::SettingsUiState;
use crate::config::AppConfig;
use crate::features::alerts::draw_alerts_and_hud;
use crate::features::autoflask::AutoFlaskRunner;
use crate::features::healthbars::HealthBarsState;
use crate::features::radar::RadarState;
use crate::features::skills::SkillBarTracker;
use crate::game::{GameReader, GameSnapshot};
use crate::input::WindowTracker;
use anyhow::{anyhow, Result};
use egui::epaint::ImageDelta;
use egui::{ClippedPrimitive, Color32, ImageData, TextureId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessagePos,
    GetSystemMetrics, GetWindowLongPtrW, LoadCursorW, PeekMessageW, PostQuitMessage,
    RegisterClassExW, SetForegroundWindow, SetProcessDPIAware, SetWindowLongPtrW, SetWindowPos,
    TranslateMessage, UpdateLayeredWindow, GWL_EXSTYLE, HWND_TOPMOST, IDC_ARROW, MSG, PM_REMOVE,
    SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_SHOWWINDOW, ULW_ALPHA, WM_CHAR, WM_DESTROY,
    WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP, WS_VISIBLE,
};

thread_local! {
    static PENDING_EVENTS: RefCell<Vec<egui::Event>> = const { RefCell::new(Vec::new()) };
    static SHOULD_EXIT: RefCell<bool> = const { RefCell::new(false) };
}

fn enable_dpi_awareness() {
    unsafe {
        let user32_name: Vec<u16> = "user32.dll\0".encode_utf16().collect();
        let hmod = LoadLibraryW(user32_name.as_ptr());
        if !hmod.is_null() {
            if let Some(proc_ptr) = GetProcAddress(hmod, b"SetProcessDpiAwarenessContext\0".as_ptr())
            {
                let func: extern "system" fn(isize) -> i32 = std::mem::transmute(proc_ptr);
                // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
                if func(-4) != 0 {
                    return;
                }
            }
        }
        SetProcessDPIAware();
    }
}

fn lparam_to_pos(lparam: LPARAM) -> egui::Pos2 {
    let x = (lparam as u32 & 0xFFFF) as i16 as f32;
    let y = ((lparam as u32 >> 16) & 0xFFFF) as i16 as f32;
    egui::Pos2::new(x, y)
}

fn map_vk_to_egui(vk: u16) -> Option<egui::Key> {
    match vk {
        VK_BACK => Some(egui::Key::Backspace),
        VK_RETURN => Some(egui::Key::Enter),
        VK_TAB => Some(egui::Key::Tab),
        VK_ESCAPE => Some(egui::Key::Escape),
        VK_DELETE => Some(egui::Key::Delete),
        VK_LEFT => Some(egui::Key::ArrowLeft),
        VK_RIGHT => Some(egui::Key::ArrowRight),
        VK_UP => Some(egui::Key::ArrowUp),
        VK_DOWN => Some(egui::Key::ArrowDown),
        _ => None,
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_DESTROY => {
            SHOULD_EXIT.with(|f| *f.borrow_mut() = true);
            PostQuitMessage(0);
            0
        }
        WM_SETCURSOR => {
            let cursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
            windows_sys::Win32::UI::WindowsAndMessaging::SetCursor(cursor);
            1
        }
        WM_MOUSEMOVE => {
            let pos = lparam_to_pos(lparam);
            PENDING_EVENTS.with(|ev| ev.borrow_mut().push(egui::Event::PointerMoved(pos)));
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN
        | WM_MBUTTONUP => {
            let pos = lparam_to_pos(lparam);
            let (button, pressed) = match msg {
                WM_LBUTTONDOWN => (egui::PointerButton::Primary, true),
                WM_LBUTTONUP => (egui::PointerButton::Primary, false),
                WM_RBUTTONDOWN => (egui::PointerButton::Secondary, true),
                WM_RBUTTONUP => (egui::PointerButton::Secondary, false),
                WM_MBUTTONDOWN => (egui::PointerButton::Middle, true),
                _ => (egui::PointerButton::Middle, false),
            };
            PENDING_EVENTS.with(|ev| {
                ev.borrow_mut().push(egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
            });
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as i16) as f32 / 120.0;
            PENDING_EVENTS.with(|ev| {
                ev.borrow_mut().push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::Vec2::new(0.0, delta * 3.0),
                    modifiers: egui::Modifiers::NONE,
                });
            });
            0
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam as u32) {
                if !ch.is_control() {
                    PENDING_EVENTS.with(|ev| ev.borrow_mut().push(egui::Event::Text(ch.to_string())));
                }
            }
            0
        }
        WM_KEYDOWN | WM_KEYUP => {
            let pressed = msg == WM_KEYDOWN;
            if let Some(key) = map_vk_to_egui(wparam as u16) {
                PENDING_EVENTS.with(|ev| {
                    ev.borrow_mut().push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                });
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

struct LayeredDib {
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_obj: *mut c_void,
    bits: *mut u32,
    width: i32,
    height: i32,
}

impl LayeredDib {
    fn new(width: i32, height: i32) -> Result<Self> {
        let screen_dc = unsafe { GetDC(std::ptr::null_mut()) };
        let mem_dc = unsafe { CreateCompatibleDC(screen_dc) };
        if mem_dc.is_null() {
            unsafe { ReleaseDC(std::ptr::null_mut(), screen_dc) };
            return Err(anyhow!("CreateCompatibleDC failed"));
        }

        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width;
        bmi.bmiHeader.biHeight = -height; // top-down DIB
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits_raw: *mut c_void = std::ptr::null_mut();
        let bitmap = unsafe {
            CreateDIBSection(
                mem_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits_raw,
                std::ptr::null_mut(),
                0,
            )
        };
        unsafe { ReleaseDC(std::ptr::null_mut(), screen_dc) };
        if bitmap.is_null() || bits_raw.is_null() {
            unsafe { DeleteDC(mem_dc) };
            return Err(anyhow!("CreateDIBSection({width}x{height}) failed"));
        }
        let old_obj = unsafe { SelectObject(mem_dc, bitmap as *mut c_void) };
        Ok(Self {
            mem_dc,
            bitmap,
            old_obj,
            bits: bits_raw as *mut u32,
            width,
            height,
        })
    }

    fn as_slice_mut(&mut self) -> &mut [u32] {
        let len = (self.width as usize).saturating_mul(self.height as usize);
        unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
    }

    fn present(&self, hwnd: HWND, dst_x: i32, dst_y: i32) {
        let pt_dst = POINT { x: dst_x, y: dst_y };
        let sz = SIZE {
            cx: self.width,
            cy: self.height,
        };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                std::ptr::null_mut(),
                &pt_dst,
                &sz,
                self.mem_dc,
                &pt_src,
                0,
                &blend,
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for LayeredDib {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.is_null() {
                SelectObject(self.mem_dc, self.old_obj);
                DeleteObject(self.bitmap as *mut c_void);
                DeleteDC(self.mem_dc);
            }
        }
    }
}

struct SoftTexture {
    width: usize,
    height: usize,
    pixels: Vec<Color32>,
}

impl SoftTexture {
    fn sample_nearest(&self, u: f32, v: f32) -> Color32 {
        if self.width == 0 || self.height == 0 {
            return Color32::TRANSPARENT;
        }
        let tx = ((u.rem_euclid(1.0)) * self.width as f32) as usize;
        let ty = ((v.rem_euclid(1.0)) * self.height as f32) as usize;
        let idx = ty.min(self.height - 1) * self.width + tx.min(self.width - 1);
        self.pixels[idx]
    }
}

struct SoftRenderer {
    textures: HashMap<TextureId, SoftTexture>,
}

impl SoftRenderer {
    fn new() -> Self {
        Self {
            textures: HashMap::new(),
        }
    }

    fn apply_textures_delta(&mut self, delta: &egui::TexturesDelta) {
        for (id, img_delta) in &delta.set {
            self.set_texture(*id, img_delta);
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    fn set_texture(&mut self, id: TextureId, delta: &ImageDelta) {
        let (w, h, pixels): (usize, usize, Vec<Color32>) = match &delta.image {
            ImageData::Color(color_img) => {
                (color_img.size[0], color_img.size[1], color_img.pixels.clone())
            }
            ImageData::Font(font_img) => (
                font_img.size[0],
                font_img.size[1],
                font_img.srgba_pixels(None).collect(),
            ),
        };
        if let Some([ox, oy]) = delta.pos {
            if let Some(existing) = self.textures.get_mut(&id) {
                for row in 0..h {
                    let dy = oy + row;
                    if dy >= existing.height {
                        break;
                    }
                    for col in 0..w {
                        let dx = ox + col;
                        if dx >= existing.width {
                            break;
                        }
                        existing.pixels[dy * existing.width + dx] = pixels[row * w + col];
                    }
                }
                return;
            }
        }
        self.textures.insert(
            id,
            SoftTexture {
                width: w,
                height: h,
                pixels,
            },
        );
    }

    fn render(&self, fb: &mut [u32], fb_w: i32, fb_h: i32, primitives: &[ClippedPrimitive]) {
        fb.fill(0);
        for clipped in primitives {
            let egui::epaint::Primitive::Mesh(ref mesh) = clipped.primitive else {
                continue;
            };
            let min_x = (clipped.clip_rect.min.x.floor() as i32).max(0);
            let min_y = (clipped.clip_rect.min.y.floor() as i32).max(0);
            let max_x = (clipped.clip_rect.max.x.ceil() as i32).min(fb_w);
            let max_y = (clipped.clip_rect.max.y.ceil() as i32).min(fb_h);
            if min_x >= max_x || min_y >= max_y {
                continue;
            }
            let tex = self.textures.get(&mesh.texture_id);
            let is_default_tex = mesh.texture_id == TextureId::default();

            for tri in mesh.indices.chunks_exact(3) {
                let v0 = mesh.vertices[tri[0] as usize];
                let v1 = mesh.vertices[tri[1] as usize];
                let v2 = mesh.vertices[tri[2] as usize];
                rasterize_triangle(
                    fb,
                    fb_w,
                    min_x,
                    min_y,
                    max_x,
                    max_y,
                    v0,
                    v1,
                    v2,
                    tex,
                    is_default_tex,
                );
            }
        }
    }
}

#[inline(always)]
fn edge_fn(ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32) -> f32 {
    (cx - ax) * (by - ay) - (cy - ay) * (bx - ax)
}

#[inline(always)]
fn blend_premul_bgra(dst: u32, sr: u32, sg: u32, sb: u32, sa: u32) -> u32 {
    if sa == 0 {
        return dst;
    }
    if sa >= 255 {
        return (255u32 << 24) | (sr << 16) | (sg << 8) | sb;
    }
    let inv = 255 - sa;
    let db = dst & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let dr = (dst >> 16) & 0xFF;
    let da = (dst >> 24) & 0xFF;

    let or = (sr + ((dr * inv) / 255)).min(255);
    let og = (sg + ((dg * inv) / 255)).min(255);
    let ob = (sb + ((db * inv) / 255)).min(255);
    let oa = (sa + ((da * inv) / 255)).min(255);
    (oa << 24) | (or << 16) | (og << 8) | ob
}

#[allow(clippy::too_many_arguments)]
fn rasterize_triangle(
    fb: &mut [u32],
    fb_w: i32,
    clip_min_x: i32,
    clip_min_y: i32,
    clip_max_x: i32,
    clip_max_y: i32,
    v0: egui::epaint::Vertex,
    mut v1: egui::epaint::Vertex,
    mut v2: egui::epaint::Vertex,
    tex: Option<&SoftTexture>,
    is_default_tex: bool,
) {
    let mut area = edge_fn(v0.pos.x, v0.pos.y, v1.pos.x, v1.pos.y, v2.pos.x, v2.pos.y);
    if area.abs() < 1e-4 {
        return;
    }
    if area < 0.0 {
        std::mem::swap(&mut v1, &mut v2);
        area = -area;
    }
    let inv_area = 1.0 / area;

    let x0 = (v0.pos.x.min(v1.pos.x).min(v2.pos.x).floor() as i32).max(clip_min_x);
    let y0 = (v0.pos.y.min(v1.pos.y).min(v2.pos.y).floor() as i32).max(clip_min_y);
    let x1 = (v0.pos.x.max(v1.pos.x).max(v2.pos.x).ceil() as i32).min(clip_max_x - 1);
    let y1 = (v0.pos.y.max(v1.pos.y).max(v2.pos.y).ceil() as i32).min(clip_max_y - 1);
    if x0 > x1 || y0 > y1 {
        return;
    }

    let flat_color = v0.color == v1.color && v1.color == v2.color;
    let untextured = is_default_tex
        && (v0.uv.x <= 0.0001 && v1.uv.x <= 0.0001 && v2.uv.x <= 0.0001)
        && (v0.uv.y <= 0.0001 && v1.uv.y <= 0.0001 && v2.uv.y <= 0.0001);

    let dx01 = v1.pos.y - v0.pos.y;
    let dy01 = v0.pos.x - v1.pos.x;
    let dx12 = v2.pos.y - v1.pos.y;
    let dy12 = v1.pos.x - v2.pos.x;
    let dx20 = v0.pos.y - v2.pos.y;
    let dy20 = v2.pos.x - v0.pos.x;

    let sx = x0 as f32 + 0.5;
    let sy = y0 as f32 + 0.5;
    let mut row_w0 = edge_fn(v1.pos.x, v1.pos.y, v2.pos.x, v2.pos.y, sx, sy);
    let mut row_w1 = edge_fn(v2.pos.x, v2.pos.y, v0.pos.x, v0.pos.y, sx, sy);
    let mut row_w2 = edge_fn(v0.pos.x, v0.pos.y, v1.pos.x, v1.pos.y, sx, sy);

    let stride = fb_w as usize;
    for y in y0..=y1 {
        let mut w0 = row_w0;
        let mut w1 = row_w1;
        let mut w2 = row_w2;
        let row_off = (y as usize) * stride;
        for x in x0..=x1 {
            if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                let b0 = w0 * inv_area;
                let b1 = w1 * inv_area;
                let b2 = w2 * inv_area;

                let (vr, vg, vb, va) = if flat_color {
                    (
                        v0.color.r() as u32,
                        v0.color.g() as u32,
                        v0.color.b() as u32,
                        v0.color.a() as u32,
                    )
                } else {
                    (
                        (v0.color.r() as f32 * b0 + v1.color.r() as f32 * b1 + v2.color.r() as f32 * b2)
                            .round() as u32,
                        (v0.color.g() as f32 * b0 + v1.color.g() as f32 * b1 + v2.color.g() as f32 * b2)
                            .round() as u32,
                        (v0.color.b() as f32 * b0 + v1.color.b() as f32 * b1 + v2.color.b() as f32 * b2)
                            .round() as u32,
                        (v0.color.a() as f32 * b0 + v1.color.a() as f32 * b1 + v2.color.a() as f32 * b2)
                            .round() as u32,
                    )
                };

                let (sr, sg, sb, sa) = if untextured || tex.is_none() {
                    (vr, vg, vb, va)
                } else {
                    let u = v0.uv.x * b0 + v1.uv.x * b1 + v2.uv.x * b2;
                    let v = v0.uv.y * b0 + v1.uv.y * b1 + v2.uv.y * b2;
                    let tc = tex.unwrap().sample_nearest(u, v);
                    if tc == Color32::WHITE {
                        (vr, vg, vb, va)
                    } else if vr == 255 && vg == 255 && vb == 255 && va == 255 {
                        (tc.r() as u32, tc.g() as u32, tc.b() as u32, tc.a() as u32)
                    } else {
                        (
                            (vr * tc.r() as u32) / 255,
                            (vg * tc.g() as u32) / 255,
                            (vb * tc.b() as u32) / 255,
                            (va * tc.a() as u32) / 255,
                        )
                    }
                };

                let idx = row_off + x as usize;
                fb[idx] = blend_premul_bgra(fb[idx], sr, sg, sb, sa);
            }
            w0 += dx12;
            w1 += dx20;
            w2 += dx01;
        }
        row_w0 += dy12;
        row_w1 += dy20;
        row_w2 += dy01;
    }
}

pub fn run_overlay(
    mut cfg: AppConfig,
    menu_open: Arc<AtomicBool>,
    mut reader: GameReader,
) -> Result<()> {
    enable_dpi_awareness();

    let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let class_name: Vec<u16> = "PoE2HelperOverlayClass\0".encode_utf16().collect();
    let title: Vec<u16> = "PoE2 Helper Overlay\0".encode_utf16().collect();

    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) },
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    unsafe { RegisterClassExW(&wc) };

    let mut cur_x = 0i32;
    let mut cur_y = 0i32;
    let mut cur_w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1280);
    let mut cur_h = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(720);

    let ex_style_base = WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW;
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style_base | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            cur_x,
            cur_y,
            cur_w,
            cur_h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        return Err(anyhow!("CreateWindowExW failed"));
    }

    let mut dib = LayeredDib::new(cur_w, cur_h)?;
    let mut renderer = SoftRenderer::new();
    let egui_ctx = egui::Context::default();
    let mut raw_input = egui::RawInput::default();

    let mut radar = RadarState::new();
    let mut healthbars = HealthBarsState::new();
    let mut skill_bar = SkillBarTracker::new();
    let mut autoflask = AutoFlaskRunner::new();
    let mut win_tracker = WindowTracker::new();
    let mut ui_state = SettingsUiState::new();
    let mut last_snap = GameSnapshot::default();
    let mut last_poll = Instant::now() - Duration::from_secs(1);
    let mut last_interactive = false;
    let mut msg: MSG = unsafe { std::mem::zeroed() };

    println!("Windows overlay initialized: {cur_w}x{cur_h}");

    loop {
        while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            if msg.message == windows_sys::Win32::UI::WindowsAndMessaging::WM_QUIT {
                SHOULD_EXIT.with(|f| *f.borrow_mut() = true);
            }
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if SHOULD_EXIT.with(|f| *f.borrow()) {
            break;
        }

        // Keep overlay aligned to PoE 2 client area when PoE 2 is open
        if let Some((px, py, pw, ph)) = win_tracker.get_poe_client_rect() {
            if px != cur_x || py != cur_y || pw != cur_w || ph != cur_h {
                cur_x = px;
                cur_y = py;
                cur_w = pw;
                cur_h = ph;
                dib = LayeredDib::new(cur_w, cur_h)?;
                unsafe {
                    SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        cur_x,
                        cur_y,
                        cur_w,
                        cur_h,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
        }

        let want_menu = menu_open.load(Ordering::Relaxed);
        if want_menu != last_interactive {
            last_interactive = want_menu;
            unsafe {
                let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                if want_menu {
                    ex &= !(WS_EX_TRANSPARENT | WS_EX_NOACTIVATE);
                    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
                    SetForegroundWindow(hwnd);
                } else {
                    ex |= WS_EX_TRANSPARENT | WS_EX_NOACTIVATE;
                    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
                }
                let _ = GetMessagePos();
            }
        }

        let now = Instant::now();
        if now.duration_since(last_poll) >= Duration::from_millis(16) {
            last_poll = now;
            last_snap = reader.poll(cur_w as f32, cur_h as f32);
            autoflask.tick(&last_snap, &cfg.autoflask, &mut win_tracker);
        }

        let focused_ok =
            !cfg.draw_only_when_focused || win_tracker.update_and_is_poe_focused() || want_menu;
        let town_ok =
            !cfg.hide_in_town_or_hideout || !(last_snap.is_town || last_snap.is_hideout);

        raw_input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::Vec2::new(cur_w as f32, cur_h as f32),
        ));
        PENDING_EVENTS.with(|ev| {
            raw_input.events.extend(ev.borrow_mut().drain(..));
        });

        let mut open_flag = want_menu;
        let full_output = egui_ctx.run(raw_input.take(), |ctx| {
            let screen_rect = ctx.screen_rect();
            let bg = ctx.layer_painter(egui::LayerId::background());
            if focused_ok {
                if town_ok {
                    radar.draw(
                        ctx,
                        &bg,
                        &last_snap,
                        &cfg.radar,
                        screen_rect,
                    );
                    healthbars.draw(&bg, &last_snap, &cfg.healthbars, screen_rect);
                }
                if town_ok || open_flag {
                    skill_bar.update_and_draw(
                        ctx,
                        &bg,
                        &last_snap,
                        &mut cfg.skills,
                        open_flag,
                        screen_rect,
                    );
                }
                draw_alerts_and_hud(
                    ctx,
                    &bg,
                    &last_snap,
                    &mut cfg.alerts,
                    open_flag,
                    &cfg.toggle_menu_key,
                    screen_rect,
                    town_ok,
                );
            }
            ui_state.draw(ctx, &mut cfg, &last_snap, &autoflask, &mut open_flag);
        });
        if open_flag != want_menu {
            menu_open.store(open_flag, Ordering::Relaxed);
        }

        renderer.apply_textures_delta(&full_output.textures_delta);
        let prims = egui_ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
        renderer.render(dib.as_slice_mut(), cur_w, cur_h, &prims);
        dib.present(hwnd, cur_x, cur_y);

        std::thread::sleep(Duration::from_millis(12));
    }

    unsafe { DestroyWindow(hwnd) };
    cfg.save();
    Ok(())
}
