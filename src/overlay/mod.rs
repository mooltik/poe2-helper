pub mod ui;

#[cfg(target_os = "windows")]
mod win;
#[cfg(target_os = "windows")]
pub use win::run_overlay;

#[cfg(target_os = "linux")]
pub use linux::run_overlay;

#[cfg(target_os = "linux")]
mod linux {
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
use glow::HasContext;
use khronos_egl as egl;
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer,
    delegate_registry, delegate_seat,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        Capability, SeatHandler, SeatState,
    },
    shell::{
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        WaylandSurface,
    },
};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wayland_client::{
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface},
    Connection, Proxy, QueueHandle,
};
use wayland_egl::WlEglSurface;

pub fn run_overlay(
    mut cfg: AppConfig,
    menu_open: Arc<AtomicBool>,
    mut reader: GameReader,
) -> Result<()> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut event_queue) = registry_queue_init(&conn)?;
    let qh = event_queue.handle();

    let compositor = CompositorState::bind(&globals, &qh)?;
    let layer_shell = LayerShell::bind(&globals, &qh)?;
    let output_state = OutputState::new(&globals, &qh);
    let seat_state = SeatState::new(&globals, &qh);

    let mut state = OverlayApp {
        registry_state: RegistryState::new(&globals),
        output_state,
        seat_state,
        compositor,
        layer_shell,
        layer_surface: None,
        wl_egl_surface: None,
        egl_ctx: None,
        glow_ctx: None,
        egui_painter: None,
        egui_ctx: egui::Context::default(),
        raw_input: egui::RawInput::default(),
        width: 2560,
        height: 1440,
        configured: false,
        exit: false,
        empty_region: None,
        last_interactive: true,
        pointer_pos: egui::Pos2::ZERO,
        kbd_seat: None,
        ptr_seat: None,
    };

    // Do an initial roundtrip so outputs & seats are enumerated
    event_queue.roundtrip(&mut state)?;

    // Choose target output (largest width, matching primary 2560x1440 monitor)
    let target_output = state
        .output_state
        .outputs()
        .max_by_key(|out| {
            state
                .output_state
                .info(out)
                .and_then(|i| i.modes.iter().find(|m| m.current).map(|m| m.dimensions.0))
                .unwrap_or(0)
        });
    if let Some(ref out) = target_output {
        if let Some(info) = state.output_state.info(out) {
            if let Some(mode) = info.modes.iter().find(|m| m.current) {
                state.width = mode.dimensions.0 as u32;
                state.height = mode.dimensions.1 as u32;
            }
        }
    }

    let surface = state.compositor.create_surface(&qh);
    let layer_surface = state.layer_shell.create_layer_surface(
        &qh,
        surface,
        Layer::Overlay,
        Some("poe2-linux-helper"),
        target_output.as_ref(),
    );
    layer_surface.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
    layer_surface.set_exclusive_zone(-1);
    layer_surface.set_keyboard_interactivity(KeyboardInteractivity::None);
    layer_surface.set_size(0, 0);

    let empty_region = Region::new(&state.compositor)?;
    layer_surface.wl_surface().set_input_region(Some(empty_region.wl_region()));
    layer_surface.commit();

    state.empty_region = Some(empty_region);
    state.layer_surface = Some(layer_surface);

    // Wait for initial configure
    while !state.configured {
        event_queue.blocking_dispatch(&mut state)?;
    }

    state.init_egl(&conn)?;
    println!("Wayland overlay initialized: {}x{}", state.width, state.height);

    let mut radar = RadarState::new();
    let mut healthbars = HealthBarsState::new();
    let mut skill_bar = SkillBarTracker::new();
    let mut autoflask = AutoFlaskRunner::new();
    let mut win_tracker = WindowTracker::new();
    let mut ui_state = SettingsUiState::new();
    let mut last_snap = GameSnapshot::default();
    let mut last_poll = Instant::now() - Duration::from_secs(1);

    while !state.exit {
        conn.flush()?;
        event_queue.dispatch_pending(&mut state)?;
        if let Some(guard) = conn.prepare_read() {
            let mut pfd = libc::pollfd {
                fd: guard.connection_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let ready = unsafe { libc::poll(&mut pfd, 1, 0) };
            if ready > 0 && (pfd.revents & libc::POLLIN) != 0 {
                let _ = guard.read();
            } else {
                drop(guard);
            }
        }
        event_queue.dispatch_pending(&mut state)?;

        let want_menu = menu_open.load(Ordering::Relaxed);
        state.sync_input_interactivity(want_menu);

        let now = Instant::now();
        if now.duration_since(last_poll) >= Duration::from_millis(16) {
            last_poll = now;
            last_snap = reader.poll(state.width as f32, state.height as f32);
            autoflask.tick(&last_snap, &cfg.autoflask, &mut win_tracker);
        }

        let focused_ok = !cfg.draw_only_when_focused || win_tracker.update_and_is_poe_focused() || want_menu;
        let town_ok = !cfg.hide_in_town_or_hideout || !(last_snap.is_town || last_snap.is_hideout);

        let mut open_flag = want_menu;
        state.render_frame(|ctx| {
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
        })?;
        if open_flag != want_menu {
            menu_open.store(open_flag, Ordering::Relaxed);
        }

        std::thread::sleep(Duration::from_millis(12));
    }

    cfg.save();
    Ok(())
}

struct EglState {
    instance: egl::DynamicInstance<egl::EGL1_4>,
    display: egl::Display,
    context: egl::Context,
    surface: egl::Surface,
}

struct OverlayApp {
    registry_state: RegistryState,
    output_state: OutputState,
    seat_state: SeatState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    layer_surface: Option<LayerSurface>,
    wl_egl_surface: Option<WlEglSurface>,
    egl_ctx: Option<EglState>,
    glow_ctx: Option<Arc<glow::Context>>,
    egui_painter: Option<egui_glow::Painter>,
    egui_ctx: egui::Context,
    raw_input: egui::RawInput,
    width: u32,
    height: u32,
    configured: bool,
    exit: bool,
    empty_region: Option<Region>,
    last_interactive: bool,
    pointer_pos: egui::Pos2,
    kbd_seat: Option<wl_keyboard::WlKeyboard>,
    ptr_seat: Option<wl_pointer::WlPointer>,
}

impl OverlayApp {
    fn sync_input_interactivity(&mut self, interactive: bool) {
        if interactive == self.last_interactive {
            return;
        }
        self.last_interactive = interactive;
        if let Some(ref ls) = self.layer_surface {
            if interactive {
                ls.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
                ls.wl_surface().set_input_region(None);
            } else {
                ls.set_keyboard_interactivity(KeyboardInteractivity::None);
                if let Some(ref reg) = self.empty_region {
                    ls.wl_surface().set_input_region(Some(reg.wl_region()));
                }
            }
            ls.commit();
        }
    }

    fn init_egl(&mut self, conn: &Connection) -> Result<()> {
        let lib = unsafe { libloading::Library::new("libEGL.so.1") }?;
        let egl_inst = unsafe { egl::DynamicInstance::<egl::EGL1_4>::load_required_from(lib) }
            .map_err(|e| anyhow!("load libEGL: {e}"))?;

        let display_ptr = conn.backend().display_ptr() as *mut std::ffi::c_void;
        let display = unsafe { egl_inst.get_display(display_ptr as egl::NativeDisplayType) }
            .ok_or_else(|| anyhow!("eglGetDisplay failed"))?;
        egl_inst.initialize(display)?;
        egl_inst.bind_api(egl::OPENGL_API)?;

        let attrs = [
            egl::SURFACE_TYPE,
            egl::WINDOW_BIT,
            egl::RENDERABLE_TYPE,
            egl::OPENGL_BIT,
            egl::RED_SIZE,
            8,
            egl::GREEN_SIZE,
            8,
            egl::BLUE_SIZE,
            8,
            egl::ALPHA_SIZE,
            8,
            egl::NONE,
        ];
        let config = egl_inst
            .choose_first_config(display, &attrs)?
            .ok_or_else(|| anyhow!("no suitable EGL config"))?;

        let ctx_attrs = [
            egl::CONTEXT_MAJOR_VERSION,
            3,
            egl::CONTEXT_MINOR_VERSION,
            2,
            egl::NONE,
        ];
        let context = egl_inst.create_context(display, config, None, &ctx_attrs)?;

        let ls = self.layer_surface.as_ref().ok_or_else(|| anyhow!("no layer surface"))?;
        let wl_egl = WlEglSurface::new(ls.wl_surface().id(), self.width as i32, self.height as i32)?;
        let surface = unsafe {
            egl_inst.create_window_surface(display, config, wl_egl.ptr() as egl::NativeWindowType, None)?
        };
        egl_inst.make_current(display, Some(surface), Some(surface), Some(context))?;
        let _ = egl_inst.swap_interval(display, 0);

        let gl = unsafe {
            Arc::new(glow::Context::from_loader_function(|name| {
                egl_inst
                    .get_proc_address(name)
                    .map(|p| p as *const _)
                    .unwrap_or(std::ptr::null())
            }))
        };
        let painter = egui_glow::Painter::new(Arc::clone(&gl), "", None, false)
            .map_err(|e| anyhow!("egui_glow::Painter::new: {e}"))?;

        self.wl_egl_surface = Some(wl_egl);
        self.egl_ctx = Some(EglState {
            instance: egl_inst,
            display,
            context,
            surface,
        });
        self.glow_ctx = Some(gl);
        self.egui_painter = Some(painter);
        Ok(())
    }

    fn render_frame<F>(&mut self, build_ui: F) -> Result<()>
    where
        F: FnMut(&egui::Context),
    {
        let (Some(ref egl_st), Some(ref gl), Some(ref mut painter)) =
            (&self.egl_ctx, &self.glow_ctx, &mut self.egui_painter)
        else {
            return Ok(());
        };

        egl_st.instance.make_current(
            egl_st.display,
            Some(egl_st.surface),
            Some(egl_st.surface),
            Some(egl_st.context),
        )?;

        self.raw_input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::Vec2::new(self.width as f32, self.height as f32),
        ));
        let input = self.raw_input.take();
        let full_output = self.egui_ctx.run(input, build_ui);
        let primitives = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);

        unsafe {
            gl.viewport(0, 0, self.width as i32, self.height as i32);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }

        painter.paint_and_update_textures(
            [self.width, self.height],
            full_output.pixels_per_point,
            &primitives,
            &full_output.textures_delta,
        );
        egl_st.instance.swap_buffers(egl_st.display, egl_st.surface)?;
        Ok(())
    }
}

impl CompositorHandler for OverlayApp {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: i32) {}
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for OverlayApp {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for OverlayApp {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.exit = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        if configure.new_size.0 > 0 {
            self.width = configure.new_size.0;
        }
        if configure.new_size.1 > 0 {
            self.height = configure.new_size.1;
        }
        if let Some(ref wl_egl) = self.wl_egl_surface {
            wl_egl.resize(self.width as i32, self.height as i32, 0, 0);
        }
        self.configured = true;
    }
}

impl SeatHandler for OverlayApp {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Keyboard && self.kbd_seat.is_none() {
            self.kbd_seat = self.seat_state.get_keyboard(qh, &seat, None).ok();
        }
        if cap == Capability::Pointer && self.ptr_seat.is_none() {
            self.ptr_seat = self.seat_state.get_pointer(qh, &seat).ok();
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Keyboard {
            if let Some(k) = self.kbd_seat.take() {
                k.release();
            }
        }
        if cap == Capability::Pointer {
            if let Some(p) = self.ptr_seat.take() {
                p.release();
            }
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for OverlayApp {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        for ev in events {
            match ev.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    self.pointer_pos = egui::Pos2::new(ev.position.0 as f32, ev.position.1 as f32);
                    self.raw_input.events.push(egui::Event::PointerMoved(self.pointer_pos));
                }
                PointerEventKind::Leave { .. } => {
                    self.raw_input.events.push(egui::Event::PointerGone);
                }
                PointerEventKind::Press { button, .. } | PointerEventKind::Release { button, .. } => {
                    let pressed = matches!(ev.kind, PointerEventKind::Press { .. });
                    let btn = match button {
                        0x110 => Some(egui::PointerButton::Primary),
                        0x111 => Some(egui::PointerButton::Secondary),
                        0x112 => Some(egui::PointerButton::Middle),
                        _ => None,
                    };
                    if let Some(b) = btn {
                        self.raw_input.events.push(egui::Event::PointerButton {
                            pos: self.pointer_pos,
                            button: b,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        });
                    }
                }
                PointerEventKind::Axis { vertical, horizontal, .. } => {
                    self.raw_input.events.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::Vec2::new(-horizontal.discrete as f32 * 24.0, -vertical.discrete as f32 * 24.0),
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
        }
    }
}

impl KeyboardHandler for OverlayApp {
    fn enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: &wl_surface::WlSurface, _: u32, _: &[u32], _: &[Keysym]) {}
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: &wl_surface::WlSurface, _: u32) {}
    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, event: KeyEvent) {
        if let Some(txt) = event.utf8 {
            if !txt.chars().all(|c| c.is_control()) {
                self.raw_input.events.push(egui::Event::Text(txt));
            }
        }
        if let Some(key) = map_keysym(event.keysym) {
            self.raw_input.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
    }
    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, event: KeyEvent) {
        if let Some(key) = map_keysym(event.keysym) {
            self.raw_input.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
    }
    fn update_modifiers(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, _: Modifiers, _: u32) {}
}

fn map_keysym(ks: Keysym) -> Option<egui::Key> {
    use smithay_client_toolkit::seat::keyboard::Keysym as K;
    match ks {
        K::BackSpace => Some(egui::Key::Backspace),
        K::Return => Some(egui::Key::Enter),
        K::Tab => Some(egui::Key::Tab),
        K::Escape => Some(egui::Key::Escape),
        K::Delete => Some(egui::Key::Delete),
        K::Left => Some(egui::Key::ArrowLeft),
        K::Right => Some(egui::Key::ArrowRight),
        K::Up => Some(egui::Key::ArrowUp),
        K::Down => Some(egui::Key::ArrowDown),
        _ => None,
    }
}

impl ProvidesRegistryState for OverlayApp {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(OverlayApp);
delegate_output!(OverlayApp);
delegate_layer!(OverlayApp);
delegate_registry!(OverlayApp);
delegate_seat!(OverlayApp);
delegate_pointer!(OverlayApp);
delegate_keyboard!(OverlayApp);
}
