use crate::core::audio::discover_local_sounds;
use crate::core::config::AppConfig;
use crate::game::GameSnapshot;
use crate::plugins::{PluginManager, UiContext};
use std::path::PathBuf;

pub struct SettingsUiState {
    pub active_plugin_id: &'static str,
    pub local_sounds: Vec<PathBuf>,
}

impl SettingsUiState {
    pub fn new() -> Self {
        Self {
            active_plugin_id: "radar",
            local_sounds: discover_local_sounds(),
        }
    }

    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        cfg: &mut AppConfig,
        snap: &GameSnapshot,
        plugins: &mut PluginManager,
        menu_open: &mut bool,
    ) {
        if !*menu_open {
            return;
        }

        let mut open = *menu_open;
        egui::Window::new("PoE 2 Helper")
            .open(&mut open)
            .default_size([620.0, 560.0])
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for plugin in plugins.plugins() {
                        ui.selectable_value(
                            &mut self.active_plugin_id,
                            plugin.id(),
                            plugin.name(),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Save").clicked() {
                            cfg.save();
                        }
                    });
                });
                ui.separator();

                egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut ui_ctx = UiContext {
                        cfg,
                        snap,
                        local_sounds: &mut self.local_sounds,
                    };
                    if let Some(active) = plugins
                        .plugins_mut()
                        .iter_mut()
                        .find(|p| p.id() == self.active_plugin_id)
                    {
                        active.on_settings_ui(ui, &mut ui_ctx);
                    }
                });
            });
        *menu_open = open;
    }
}
