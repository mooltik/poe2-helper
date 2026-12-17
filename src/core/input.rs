#[cfg(target_os = "linux")]
mod platform {
    use evdev::{Device, InputEventKind, Key};
    use std::os::fd::AsRawFd;
    use std::process::Command;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    pub fn parse_toggle_key(name: &str) -> Key {
        match name.to_lowercase().as_str() {
            "insert" | "ins" => Key::KEY_INSERT,
            "home" => Key::KEY_HOME,
            "end" => Key::KEY_END,
            "f9" => Key::KEY_F9,
            "f10" => Key::KEY_F10,
            "f11" => Key::KEY_F11,
            "f12" => Key::KEY_F12,
            _ => Key::KEY_INSERT,
        }
    }

    /// Spawns non-blocking evdev keyboard listeners for all readable keyboard devices.
    /// Toggles `menu_open` when the configured key is pressed.
    pub fn spawn_hotkey_listener(menu_open: Arc<AtomicBool>, key_name: String) {
        let target_key = parse_toggle_key(&key_name);
        std::thread::spawn(move || {
            let mut devices: Vec<Device> = Vec::new();
            if let Ok(entries) = std::fs::read_dir("/dev/input") {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .map(|s| s.starts_with("event"))
                        .unwrap_or(false)
                    {
                        if let Ok(dev) = Device::open(&path) {
                            if dev
                                .supported_keys()
                                .map(|k| k.contains(target_key) || k.contains(Key::KEY_ENTER))
                                .unwrap_or(false)
                            {
                                unsafe {
                                    let fd = dev.as_raw_fd();
                                    let flags = libc::fcntl(fd, libc::F_GETFL);
                                    libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
                                }
                                devices.push(dev);
                            }
                        }
                    }
                }
            }
            loop {
                for dev in &mut devices {
                    if let Ok(events) = dev.fetch_events() {
                        for ev in events {
                            if let InputEventKind::Key(k) = ev.kind() {
                                if k == target_key && ev.value() == 1 {
                                    let prev = menu_open.load(Ordering::Relaxed);
                                    menu_open.store(!prev, Ordering::Relaxed);
                                }
                            }
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        });
    }

    pub struct WindowTracker {
        poe_wid: Option<String>,
        last_lookup: Instant,
        last_focus_check: Instant,
        is_focused: bool,
    }

    impl WindowTracker {
        pub fn new() -> Self {
            Self {
                poe_wid: None,
                last_lookup: Instant::now() - Duration::from_secs(10),
                last_focus_check: Instant::now() - Duration::from_secs(10),
                is_focused: false,
            }
        }

        pub fn update_and_is_poe_focused(&mut self) -> bool {
            let now = Instant::now();
            if now.duration_since(self.last_lookup) > Duration::from_secs(3) {
                self.last_lookup = now;
                if let Ok(out) = Command::new("xdotool")
                    .args(["search", "--name", "^Path of Exile 2$"])
                    .output()
                {
                    let s = String::from_utf8_lossy(&out.stdout);
                    self.poe_wid = s
                        .lines()
                        .next()
                        .map(|l| l.trim().to_string())
                        .filter(|l| !l.is_empty());
                }
            }
            if now.duration_since(self.last_focus_check) > Duration::from_millis(200) {
                self.last_focus_check = now;
                if let Some(ref wid) = self.poe_wid {
                    if let Ok(out) = Command::new("xdotool").args(["getactivewindow"]).output() {
                        let active = String::from_utf8_lossy(&out.stdout).trim().to_string();
                        self.is_focused = active == *wid;
                    } else {
                        self.is_focused = false;
                    }
                } else {
                    self.is_focused = false;
                }
            }
            self.is_focused
        }

        pub fn send_key_to_poe(&self, key: &str) {
            if let Some(ref wid) = self.poe_wid {
                let wid_clone = wid.clone();
                let key_clone = key.to_string();
                std::thread::spawn(move || {
                    let _ = Command::new("xdotool")
                        .args(["key", "--window", &wid_clone, &key_clone])
                        .output();
                });
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
        KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC, VK_END, VK_F1, VK_F10, VK_F11,
        VK_F12, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_HOME, VK_INSERT,
        VK_SPACE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClientRect, GetForegroundWindow, GetWindowTextW, IsIconic,
        IsWindowVisible,
    };

    fn parse_toggle_vk(name: &str) -> i32 {
        match name.to_lowercase().as_str() {
            "insert" | "ins" => VK_INSERT as i32,
            "home" => VK_HOME as i32,
            "end" => VK_END as i32,
            "f9" => VK_F9 as i32,
            "f10" => VK_F10 as i32,
            "f11" => VK_F11 as i32,
            "f12" => VK_F12 as i32,
            _ => VK_INSERT as i32,
        }
    }

    fn parse_send_vk(name: &str) -> Option<u16> {
        let lower = name.trim().to_lowercase();
        if lower.len() == 1 {
            let b = lower.as_bytes()[0];
            if b.is_ascii_digit() {
                return Some(b as u16);
            }
            if b.is_ascii_lowercase() {
                return Some(b.to_ascii_uppercase() as u16);
            }
        }
        match lower.as_str() {
            "space" => Some(VK_SPACE),
            "f1" => Some(VK_F1),
            "f2" => Some(VK_F2),
            "f3" => Some(VK_F3),
            "f4" => Some(VK_F4),
            "f5" => Some(VK_F5),
            "f6" => Some(VK_F6),
            "f7" => Some(VK_F7),
            "f8" => Some(VK_F8),
            "f9" => Some(VK_F9),
            "f10" => Some(VK_F10),
            "f11" => Some(VK_F11),
            "f12" => Some(VK_F12),
            _ => None,
        }
    }

    pub fn spawn_hotkey_listener(menu_open: Arc<AtomicBool>, key_name: String) {
        let vk = parse_toggle_vk(&key_name);
        std::thread::spawn(move || {
            let mut was_down = false;
            loop {
                let down = unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 };
                if down && !was_down {
                    let prev = menu_open.load(Ordering::Relaxed);
                    menu_open.store(!prev, Ordering::Relaxed);
                }
                was_down = down;
                std::thread::sleep(Duration::from_millis(20));
            }
        });
    }

    unsafe extern "system" fn enum_poe_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len > 0 {
            let title = String::from_utf16_lossy(&buf[..len as usize]);
            if title.eq_ignore_ascii_case("Path of Exile 2") {
                let out = lparam as *mut HWND;
                *out = hwnd;
                return 0;
            }
        }
        1
    }

    pub struct WindowTracker {
        poe_hwnd: HWND,
        last_lookup: Instant,
        last_focus_check: Instant,
        is_focused: bool,
    }

    impl WindowTracker {
        pub fn new() -> Self {
            Self {
                poe_hwnd: std::ptr::null_mut(),
                last_lookup: Instant::now() - Duration::from_secs(10),
                last_focus_check: Instant::now() - Duration::from_secs(10),
                is_focused: false,
            }
        }

        fn refresh_hwnd(&mut self) {
            let now = Instant::now();
            if now.duration_since(self.last_lookup) > Duration::from_secs(2) {
                self.last_lookup = now;
                let mut found: HWND = std::ptr::null_mut();
                unsafe {
                    EnumWindows(Some(enum_poe_cb), (&mut found as *mut HWND) as LPARAM);
                }
                self.poe_hwnd = found;
            }
        }

        pub fn update_and_is_poe_focused(&mut self) -> bool {
            self.refresh_hwnd();
            let now = Instant::now();
            if now.duration_since(self.last_focus_check) > Duration::from_millis(120) {
                self.last_focus_check = now;
                if !self.poe_hwnd.is_null() {
                    let fg = unsafe { GetForegroundWindow() };
                    self.is_focused = fg == self.poe_hwnd;
                } else {
                    self.is_focused = false;
                }
            }
            self.is_focused
        }

        pub fn get_poe_client_rect(&mut self) -> Option<(i32, i32, i32, i32)> {
            self.refresh_hwnd();
            if self.poe_hwnd.is_null() {
                return None;
            }
            unsafe {
                if IsIconic(self.poe_hwnd) != 0 {
                    return None;
                }
                let mut rc: RECT = std::mem::zeroed();
                if GetClientRect(self.poe_hwnd, &mut rc) == 0 {
                    return None;
                }
                let w = rc.right - rc.left;
                let h = rc.bottom - rc.top;
                if w < 200 || h < 200 {
                    return None;
                }
                let mut pt = POINT { x: 0, y: 0 };
                if ClientToScreen(self.poe_hwnd, &mut pt) == 0 {
                    return None;
                }
                Some((pt.x, pt.y, w, h))
            }
        }

        pub fn send_key_to_poe(&self, key: &str) {
            let Some(vk) = parse_send_vk(key) else {
                return;
            };
            std::thread::spawn(move || unsafe {
                let scan = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16;
                let down = INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: vk,
                            wScan: scan,
                            dwFlags: KEYEVENTF_SCANCODE,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                };
                let up = INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: vk,
                            wScan: scan,
                            dwFlags: KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                };
                SendInput(1, &down, std::mem::size_of::<INPUT>() as i32);
                std::thread::sleep(Duration::from_millis(12));
                SendInput(1, &up, std::mem::size_of::<INPUT>() as i32);
            });
        }
    }
}

pub use platform::{spawn_hotkey_listener, WindowTracker};
