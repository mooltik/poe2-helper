pub mod alerts;
pub mod autoflask;
pub mod healthbars;
pub mod inspector;
pub mod radar;
pub mod skills;

use crate::core::config::AppConfig;
use crate::core::input::WindowTracker;
use crate::game::GameSnapshot;
use std::path::PathBuf;

/// Per-frame context passed to every registered plugin during overlay rendering.
pub struct FrameContext<'a> {
    pub ctx: &'a egui::Context,
    pub painter: &'a egui::Painter,
    pub snap: &'a GameSnapshot,
    pub cfg: &'a mut AppConfig,
    pub screen_rect: egui::Rect,
    pub menu_open: bool,
    pub town_ok: bool,
}

/// Context passed to a plugin when rendering its own tab in the Settings window.
pub struct UiContext<'a> {
    pub cfg: &'a mut AppConfig,
    pub snap: &'a GameSnapshot,
    pub local_sounds: &'a mut Vec<PathBuf>,
}

/// Unified interface for overlay modules and plugins.
///
/// To add a new plugin:
/// 1. Create `src/plugins/my_plugin.rs` implementing `Plugin`.
/// 2. Register `Box::new(my_plugin::MyPlugin::new())` inside `PluginManager::with_defaults()`.
pub trait Plugin {
    /// Stable unique identifier (e.g. `"radar"`, `"skills"`).
    fn id(&self) -> &'static str;

    /// Tab label shown in the Settings window.
    fn name(&self) -> &'static str;

    /// Background tick called at ~60 Hz (even when the overlay is hidden).
    fn on_tick(
        &mut self,
        _snap: &GameSnapshot,
        _cfg: &AppConfig,
        _win_tracker: &mut WindowTracker,
    ) {
    }

    /// Overlay render hook called every frame when the game window is focused.
    fn on_frame(&mut self, _frame: &mut FrameContext<'_>) {}

    /// Settings UI tab content for this plugin.
    fn on_settings_ui(&mut self, _ui: &mut egui::Ui, _ctx: &mut UiContext<'_>) {}
}

/// Owns and dispatches all registered plugins in deterministic draw order.
pub struct PluginManager {
    plugins: Vec<Box<dyn Plugin>>,
}

impl PluginManager {
    /// Registers all built-in plugins in render & tab order.
    pub fn with_defaults() -> Self {
        Self {
            plugins: vec![
                Box::new(radar::RadarState::new()),
                Box::new(healthbars::HealthBarsState::new()),
                Box::new(alerts::AlertsPlugin::new()),
                Box::new(skills::SkillBarTracker::new()),
                Box::new(autoflask::AutoFlaskRunner::new()),
                Box::new(inspector::InspectorPlugin::new()),
            ],
        }
    }

    #[allow(dead_code)]
    pub fn register(&mut self, plugin: Box<dyn Plugin>) {
        self.plugins.push(plugin);
    }

    pub fn tick_all(
        &mut self,
        snap: &GameSnapshot,
        cfg: &AppConfig,
        win_tracker: &mut WindowTracker,
    ) {
        for plugin in &mut self.plugins {
            plugin.on_tick(snap, cfg, win_tracker);
        }
    }

    pub fn render_all(&mut self, frame: &mut FrameContext<'_>) {
        for plugin in &mut self.plugins {
            plugin.on_frame(frame);
        }
    }

    pub fn plugins(&self) -> &[Box<dyn Plugin>] {
        &self.plugins
    }

    pub fn plugins_mut(&mut self) -> &mut [Box<dyn Plugin>] {
        &mut self.plugins
    }
}
