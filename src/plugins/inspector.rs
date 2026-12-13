use crate::plugins::{Plugin, UiContext};

pub struct InspectorPlugin {
    entity_filter: String,
}

impl InspectorPlugin {
    pub fn new() -> Self {
        Self {
            entity_filter: String::new(),
        }
    }
}

impl Plugin for InspectorPlugin {
    fn id(&self) -> &'static str {
        "inspector"
    }

    fn name(&self) -> &'static str {
        "Debug"
    }

    fn on_settings_ui(&mut self, ui: &mut egui::Ui, ctx: &mut UiContext<'_>) {
        let snap = ctx.snap;
        ui.label(format!("Status: {}", snap.status_msg));
        ui.label(format!(
            "State: {:?} | Area: {} ({}) Lv{} Hash: 0x{:X}",
            snap.state, snap.area_name, snap.area_id, snap.area_level, snap.area_hash
        ));
        ui.label(format!(
            "Player Grid: ({:.1}, {:.1}) Z={:.1}",
            snap.player_grid.x, snap.player_grid.y, snap.player_terrain_height
        ));
        ui.label(format!(
            "Flask Charges: {:?} | Active: {:?}",
            snap.flask_charges, snap.flask_active
        ));
        ui.label(format!(
            "LargeMap vis={} pos=({:.0},{:.0}) size=({:.0},{:.0}) zoom={:.2}",
            snap.large_map.is_visible,
            snap.large_map.pos.x,
            snap.large_map.pos.y,
            snap.large_map.size.x,
            snap.large_map.size.y,
            snap.large_map.zoom
        ));
        ui.label(format!(
            "MiniMap vis={} pos=({:.0},{:.0}) size=({:.0},{:.0}) zoom={:.2}",
            snap.mini_map.is_visible,
            snap.mini_map.pos.x,
            snap.mini_map.pos.y,
            snap.mini_map.size.x,
            snap.mini_map.size.y,
            snap.mini_map.zoom
        ));
        if let Some(ref t) = snap.terrain {
            ui.label(format!(
                "Terrain: {}x{} (bpr={}), TGTs={}",
                t.grid_width,
                t.grid_height,
                t.bytes_per_row,
                t.tgt_locations.len()
            ));
        }
        ui.separator();
        ui.label(format!("Player Buffs ({}):", snap.player_buffs.len()));
        for b in &snap.player_buffs {
            ui.label(format!(
                "  {} | type={} slot={} charges={} time={:.1}/{:.1}",
                b.name, b.buff_type, b.flask_slot, b.charges, b.time_left, b.total_time
            ));
        }
        ui.label(format!("Player Skills ({}):", snap.player_skills.len()));
        for sk in &snap.player_skills {
            ui.label(format!(
                "  {} | key=0x{:X} cd={}/{} ({}ms) usable={}",
                sk.name,
                sk.skill_key,
                sk.active_cooldowns,
                sk.total_uses,
                sk.total_cooldown_ms,
                sk.is_usable
            ));
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Entities filter:");
            ui.text_edit_singleline(&mut self.entity_filter);
        });
        let f_low = self.entity_filter.to_lowercase();
        for ent in snap
            .entities
            .iter()
            .chain(snap.far_entities.iter())
            .filter(|e| f_low.is_empty() || e.path.to_lowercase().contains(&f_low))
            .take(60)
        {
            ui.label(format!(
                "[{:?} {:?}] id={} ({:.0},{:.0}) {} ({})",
                ent.kind, ent.rarity, ent.id, ent.grid_pos.x, ent.grid_pos.y, ent.label, ent.path
            ));
        }
    }
}
