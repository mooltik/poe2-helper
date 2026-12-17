mod core;
mod game;
mod memory;
mod overlay;
mod plugins;

use anyhow::Result;
use core::config::AppConfig;
use game::GameReader;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mut reader = GameReader::new();

    if args.iter().any(|a| a == "--test-sound") {
        println!("Testing NeonDing playback from poe2-helper (pid={})...", std::process::id());
        let xdg = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|e| format!("ERR:{e}"));
        println!("XDG_RUNTIME_DIR={xdg}");
        core::audio::play_sound_async(core::config::SoundPreset::SoftGlass, "", 0.8);
        std::thread::sleep(std::time::Duration::from_millis(1200));
        return Ok(());
    }

    if args.iter().any(|a| a == "--probe") {
        println!("Probing PathOfExile.exe memory...");
        if let Err(e) = reader.try_connect() {
            eprintln!("Connect failed: {e:#}");
            return Err(e);
        }
        if let Some(ref mem) = reader.mem {
            println!("Module base=0x{:X}, size=0x{:X} ({} MB)", mem.base_address, mem.module_size, mem.module_size / (1024 * 1024));
        }
        let snap = reader.poll(2560.0, 1440.0);
        println!("Connected: {} PID: {} State: {:?}", snap.connected, snap.pid, snap.state);
        println!(
            "Area: {} ({}) Lv={} Hash=0x{:X} town={} hideout={}",
            snap.area_name, snap.area_id, snap.area_level, snap.area_hash, snap.is_town, snap.is_hideout
        );
        println!(
            "Player HP: {}/{} ES: {}/{} MP: {}/{} Grid: ({:.1}, {:.1})",
            snap.player_life.health.current,
            snap.player_life.health.unreserved(),
            snap.player_life.es.current,
            snap.player_life.es.total,
            snap.player_life.mana.current,
            snap.player_life.mana.unreserved(),
            snap.player_grid.x,
            snap.player_grid.y
        );
        println!("Flask charges: {:?}, active: {:?}", snap.flask_charges, snap.flask_active);
        println!(
            "Entities parsed: {}, Buffs: {}, Skills: {}",
            snap.entities.len(),
            snap.player_buffs.len(),
            snap.player_skills.len()
        );
        for b in &snap.player_buffs {
            println!(
                "  Buff:  {:35} type=0x{:02X} charges={} stage={} time={:.1}/{:.1}",
                b.name, b.buff_type, b.charges, b.raw_stage, b.time_left, b.total_time
            );
        }
        for sk in &snap.player_skills {
            println!(
                "  Skill: {:35} key=0x{:08X} active_cd={} uses={} cd_ms={} usable={}",
                sk.name, sk.skill_key, sk.active_cooldowns, sk.total_uses, sk.total_cooldown_ms, sk.is_usable
            );
        }
        if snap.player_actor_addr != 0 {
            if let Some(ref mem) = reader.mem {
                if let Ok(abuf) = mem.read_bytes(snap.player_actor_addr, 0xB80) {
                    let cd_vec = memory::types::read_val::<memory::types::StdVector>(&abuf, memory::offsets::ACTOR_COOLDOWNS_VEC).unwrap_or_default();
                    println!("Actor=0x{:X} CooldownsVec: first=0x{:X} last=0x{:X} bytes={:?} count(0x50)={}", snap.player_actor_addr, cd_vec.first, cd_vec.last, cd_vec.len_bytes(), cd_vec.count(memory::offsets::SKILL_CD_STRUCT_SIZE));
                }
            }
        }
        println!(
            "UI: any_large_panel_open={} world_map_visible={} LargeMap(vis={}, pos=({:.1},{:.1}), size=({:.1},{:.1}), shift=({:.1},{:.1}), def=({:.1},{:.1}), zoom={:.3}) MiniMap(vis={}, pos=({:.1},{:.1}), size=({:.1},{:.1}), zoom={:.3})",
            snap.any_large_panel_open,
            snap.world_map_visible,
            snap.large_map.is_visible,
            snap.large_map.pos.x, snap.large_map.pos.y,
            snap.large_map.size.x, snap.large_map.size.y,
            snap.large_map.shift.x, snap.large_map.shift.y,
            snap.large_map.default_shift.x, snap.large_map.default_shift.y,
            snap.large_map.zoom,
            snap.mini_map.is_visible,
            snap.mini_map.pos.x, snap.mini_map.pos.y,
            snap.mini_map.size.x, snap.mini_map.size.y,
            snap.mini_map.zoom,
        );
        if let Some(ref t) = snap.terrain {
            let border_px = t.build_walkable_rgba([255, 255, 255, 255]).map(|(w, h, rgba)| {
                let non_zero = rgba.chunks_exact(4).filter(|c| c[3] > 0).count();
                (w, h, non_zero)
            });
            println!("Terrain: {}x{} bpr={} TGTs={} map_tex={:?}", t.grid_width, t.grid_height, t.bytes_per_row, t.tgt_locations.len(), border_px);
            let db = plugins::radar::PoiDatabase::load();
            if let Some(area_map) = db.important_by_area.get(&snap.area_id) {
                for (k, lbl) in area_map {
                    if let Some(locs) = t.tgt_locations.get(k) {
                        println!("  POI TGT matched: {} -> {:?} ({})", lbl, locs, k);
                    } else {
                        println!("  POI TGT defined (not in current tile set): {} ({})", lbl, k);
                    }
                }
            }
        }
        return Ok(());
    }

    let cfg = AppConfig::load();
    let menu_open = Arc::new(AtomicBool::new(false));
    core::input::spawn_hotkey_listener(Arc::clone(&menu_open), cfg.toggle_menu_key.clone());

    overlay::run_overlay(cfg, menu_open, reader)
}
