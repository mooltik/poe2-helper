# poe2-helper

Lightweight native overlay for **Path of Exile 2** written in Rust — works on **Windows** and **Linux (Wayland)**.

- **Version:** `0.2.0`
- **Platforms:** Windows (`x86_64`) & Linux Wayland (`x86_64`)
- **License:** MIT License ([LICENSE](LICENSE))

---

## Features

- **Map Reveal & A\* Corridor Routing (Radar)**
  - Full walkable terrain reveal with crisp adjustable contours and zoom.
  - Enemy markers on minimap (normal, magic, rare, unique/bosses), waypoints, chests, and quest objects.
  - Fast weighted **A\* corridor pathing** with per-category route toggles: **Exits**, **Bosses**, **Quests**, **Stashes & Chests**, **Unique Drops**, and **League Mechanics**.
  - Auto-hides town/hideout clutter and only renders while the game window is active.
- **Health Bars & Culling Strike**
  - Slim enemy HP/ES bars above monsters with Culling Strike threshold highlight.
- **Movable Skill Cooldown Bar & Custom Sounds**
  - Automatically reads active skills and cooldowns from memory into a persistent skill pool.
  - Drag-and-drop positioning, `+ / -` visible slot controls, horizontal/vertical layout, and 6 skins (`iOS Glass Cards`, `Modern Tiles`, `Horizontal Bars`, `Vertical Bars`, `Minimal Thin Line`, `Neon Cyber`) with size/thickness/opacity sliders.
  - 21 built-in synthesized soft & alert sound presets + custom `.mp3` / `.wav` / `.oga` support with dedicated volume control.
- **Movable Debuffs HUD**
  - Displays active debuffs with live countdown progress bars and peak duration tracking.
  - Full skin/layout customization, alert sounds, and separate volume slider.
- **AutoFlask**
  - Automatic life/mana flask triggers based on configurable HP/MP thresholds.
- **Read-Only Memory Access**
  - Pure external memory reader — no DLL injection, no game memory patching.

---

## Screenshots

### Map Reveal, Waypoints & Corridor Routing
![Radar and Map Reveal](docs/screenshots/radar.jpg)

### Movable Skill Cooldown Bar, Debuffs HUD & Settings
![HUD and Settings Menu](docs/screenshots/hud-and-menu.jpg)

---

## Requirements & Dependencies

### Windows (`poe2-helper-windows-x86_64.exe`)

- **No external dependencies required.** It is a single standalone `.exe` linked only against standard built-in Windows 10/11 system DLLs (`user32`, `gdi32`, `winmm`, `kernel32`, `ole32`, `shell32`, and the built-in Universal CRT).
  - No `.NET Runtime` required
  - No `Visual C++ Redistributable` required
  - No `DirectX / Vulkan / OpenGL` runtime required (uses native Win32 layered window rendering)
- **OS:** Windows 10 or Windows 11 (`x86_64`).
- **Game Video Mode:** Set Path of Exile 2 to **Windowed Fullscreen** or **Windowed** (exclusive fullscreen hides transparent overlays).
- **Permissions:** Run `poe2-helper-windows-x86_64.exe` as **Administrator** if PoE 2 runs elevated (needed for `ReadProcessMemory`).

### Linux (`poe2-helper-linux-x86_64`)

- **OS:** Linux `x86_64` with a Wayland compositor supporting `wlr-layer-shell` (Hyprland, Sway, KDE Wayland, etc.) running PoE 2 under Wine/Proton.
- **Permissions:** Grant `cap_sys_ptrace` once so the overlay can read `PathOfExile.exe` memory without running as root:
  ```bash
  chmod +x poe2-helper-linux-x86_64
  sudo setcap cap_sys_ptrace+eip ./poe2-helper-linux-x86_64
  ./poe2-helper-linux-x86_64
  ```
- **Audio (optional):** Any standard audio tool (`pw-play`, `paplay`, `ffplay`, or `mpv`) for cooldown/debuff sound alerts.

---

## Controls

- **`Insert`** — Toggle the settings menu (hotkey is configurable in settings). While the menu is open, you can drag the **Skill Bar** and **Debuffs HUD** directly on screen.
- Config is automatically saved to:
  - **Windows:** `%APPDATA%\poe2-linux-helper\config.json`
  - **Linux:** `~/.config/poe2-linux-helper/config.json`

---

## Download

Grab the latest prebuilt binaries from the [Releases](https://github.com/mooltik/poe2-helper/releases) page:
- `poe2-helper-windows-x86_64.exe` (Windows)
- `poe2-helper-linux-x86_64` (Linux Wayland)

---

## Project Structure & Adding Plugins

```text
src/
├── main.rs            # CLI entry (--probe, --test-sound, overlay launch)
├── core/              # Shared infrastructure (config, audio, input)
├── memory/            # Read-only process memory reader, AOB patterns & offsets
├── game/              # PoE 2 game state, entities, terrain & A* pathfinder
├── plugins/           # Self-contained feature plugins + PluginManager
│   ├── mod.rs         # Plugin trait, FrameContext, UiContext, PluginManager
│   ├── radar.rs       # Map reveal, POIs & A* corridor routing
│   ├── healthbars.rs  # Enemy HP/ES bars & Culling Strike
│   ├── alerts.rs      # Debuffs HUD, status panel & alerts
│   ├── skills.rs      # Movable Skill Cooldown Bar & custom sounds
│   ├── autoflask.rs   # Automated flask/macro triggers
│   └── inspector.rs   # Debug inspector tab
└── overlay/           # Thin platform shells (Wayland / Win32) & dynamic Settings UI
    ├── mod.rs         # Platform dispatch
    ├── linux.rs       # Wayland wlr-layer-shell + egui_glow backend
    ├── win.rs         # Win32 UpdateLayeredWindow backend
    └── ui.rs          # Generic Settings window iterating over PluginManager
```

To add a new module or plugin:
1. Create `src/plugins/my_plugin.rs` implementing `Plugin` (`id`, `name`, `on_tick`, `on_frame`, `on_settings_ui`).
2. Register `Box::new(my_plugin::MyPlugin::new())` in `PluginManager::with_defaults()` inside `src/plugins/mod.rs`.

No edits to `overlay/linux.rs`, `overlay/win.rs`, or `overlay/ui.rs` are needed.
