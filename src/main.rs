mod keymap;
mod layout;
mod niri_binds;
mod render;
mod suggest;
mod tablet;
mod theme;

use layout::{build_layout, KeyAction, KeyRect, Layer, StickyMods, OSK_HEIGHT};
use memmap2::MmapMut;
use niri_binds::NiriBinds;
use render::Renderer;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::io::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender},
    Arc, Mutex,
};
use std::thread;
use std::time::{Duration, Instant};
use suggest::{current_word_prefix, Suggester};
use theme::Theme;
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_shm, wl_shm_pool,
    wl_surface, wl_touch,
};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1, wp_fractional_scale_v1,
};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_manager_v2, zwp_input_method_v2,
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1, zwp_virtual_keyboard_v1,
};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

const PURPOSE_PASSWORD: u32 = 8;
const PURPOSE_PIN: u32 = 9;
const HINT_HIDDEN: u32 = 0x40;
const HINT_SENSITIVE: u32 = 0x80;

enum CtrlMsg {
    Show,
    Hide,
    Toggle,
    ReloadTheme,
    TabletChanged(bool),
    Status(UnixStream),
}

struct WakePipe {
    read: OwnedFd,
    write: Arc<Mutex<OwnedFd>>,
}

impl WakePipe {
    fn new() -> Option<Self> {
        let mut fds = [0i32; 2];
        // O_NONBLOCK (0o4000) | O_CLOEXEC (0o2000000) on Linux x86_64/aarch64
        let rc = unsafe { pipe2(fds.as_mut_ptr(), 0o2004000) };
        if rc != 0 {
            return None;
        }
        let read = unsafe { OwnedFd::from_raw_fd(fds[0]) };
        let write = unsafe { OwnedFd::from_raw_fd(fds[1]) };
        Some(Self {
            read,
            write: Arc::new(Mutex::new(write)),
        })
    }

    fn waker(&self) -> impl Fn() + Send + Sync + Clone {
        let w = self.write.clone();
        move || {
            if let Ok(fd) = w.lock() {
                let b = [1u8; 1];
                let _ = unsafe { write(fd.as_raw_fd(), b.as_ptr() as *const _, 1) };
            }
        }
    }

    fn drain(&self) {
        let mut buf = [0u8; 64];
        loop {
            let n = unsafe { read(self.read.as_raw_fd(), buf.as_mut_ptr() as *mut _, buf.len()) };
            if n <= 0 {
                break;
            }
        }
    }
}

struct ImPending {
    active: bool,
    surrounding: String,
    cursor: usize,
    hint: u32,
    purpose: u32,
}

impl Default for ImPending {
    fn default() -> Self {
        Self {
            active: false,
            surrounding: String::new(),
            cursor: 0,
            hint: 0,
            purpose: 0,
        }
    }
}

struct App {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    seat: Option<wl_seat::WlSeat>,
    layer_shell: Option<zwlr_layer_shell_v1::ZwlrLayerShellV1>,
    viewporter: Option<wp_viewporter::WpViewporter>,
    fs_manager: Option<wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1>,
    im_manager: Option<zwp_input_method_manager_v2::ZwpInputMethodManagerV2>,
    vk_manager: Option<zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1>,

    input_method: Option<zwp_input_method_v2::ZwpInputMethodV2>,
    virtual_kb: Option<zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1>,
    pointer: Option<wl_pointer::WlPointer>,
    touch: Option<wl_touch::WlTouch>,

    surface: Option<wl_surface::WlSurface>,
    viewport: Option<wp_viewport::WpViewport>,
    frac_scale: Option<wp_fractional_scale_v1::WpFractionalScaleV1>,
    layer_surface: Option<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1>,
    pool: Option<wl_shm_pool::WlShmPool>,
    buffer: Option<wl_buffer::WlBuffer>,
    mmap: Option<MmapMut>,
    buf_w: u32,
    buf_h: u32,

    /// Logical size in compositor coords.
    width: u32,
    height: u32,
    /// Exact fractional scale factor (e.g. 1.333333 at 160/120).
    scale: f32,
    configured: bool,
    visible: bool,
    manual_show: bool,
    dismissed_for_focus: bool,
    always_auto: bool,
    tablet_mode: Arc<AtomicBool>,

    im_pending: ImPending,
    im_active: bool,
    im_surrounding: String,
    im_cursor: usize,
    im_sensitive: bool,
    local_buf: String,
    last_prefix: Option<String>,

    layer: Layer,
    mods: StickyMods,
    keys: Vec<KeyRect>,
    suggestions: Vec<String>,
    pointer_pos: (f32, f32),
    active_touches: HashMap<i32, u32>,
    pressed_id: Option<u32>,
    repeat_state: Option<(u32, Instant)>,

    theme: Theme,
    renderer: Renderer,
    suggester: Suggester,
    niri_binds: NiriBinds,
    ctrl_rx: Receiver<CtrlMsg>,
    needs_redraw: bool,
}

impl App {
    fn new(
        renderer: Renderer,
        suggester: Suggester,
        niri_binds: NiriBinds,
        tablet_mode: Arc<AtomicBool>,
        always_auto: bool,
        ctrl_rx: Receiver<CtrlMsg>,
    ) -> Self {
        Self {
            compositor: None,
            shm: None,
            seat: None,
            layer_shell: None,
            viewporter: None,
            fs_manager: None,
            im_manager: None,
            vk_manager: None,
            input_method: None,
            virtual_kb: None,
            pointer: None,
            touch: None,
            surface: None,
            viewport: None,
            frac_scale: None,
            layer_surface: None,
            pool: None,
            buffer: None,
            mmap: None,
            buf_w: 0,
            buf_h: 0,
            width: 1440,
            height: OSK_HEIGHT as u32,
            scale: 1.0,
            configured: false,
            visible: false,
            manual_show: false,
            dismissed_for_focus: false,
            always_auto,
            tablet_mode,
            im_pending: ImPending::default(),
            im_active: false,
            im_surrounding: String::new(),
            im_cursor: 0,
            im_sensitive: false,
            local_buf: String::new(),
            last_prefix: None,
            layer: Layer::Alpha,
            mods: StickyMods::default(),
            keys: Vec::new(),
            suggestions: Vec::new(),
            pointer_pos: (0.0, 0.0),
            active_touches: HashMap::new(),
            pressed_id: None,
            repeat_state: None,
            theme: Theme::load(None),
            renderer,
            suggester,
            niri_binds,
            ctrl_rx,
            needs_redraw: false,
        }
    }

    fn init_input_and_vk(&mut self, qh: &QueueHandle<Self>) {
        if let (Some(seat), Some(im_mgr)) = (&self.seat, &self.im_manager) {
            if self.input_method.is_none() {
                self.input_method = Some(im_mgr.get_input_method(seat, qh, ()));
            }
        }
        if let (Some(seat), Some(vk_mgr)) = (&self.seat, &self.vk_manager) {
            if self.virtual_kb.is_none() {
                let vk = vk_mgr.create_virtual_keyboard(seat, qh, ());
                match keymap::create_keymap_fd() {
                    Ok((fd, len)) => {
                        vk.keymap(wl_keyboard::KeymapFormat::XkbV1.into(), fd.as_fd(), len);
                    }
                    Err(e) => eprintln!("nami-osk: keymap failed: {e}"),
                }
                self.virtual_kb = Some(vk);
            }
        }
    }

    fn status_json(&self) -> String {
        format!(
            "{{\"visible\":{},\"manual_show\":{},\"tablet_mode\":{},\"im_active\":{},\"sensitive\":{},\"scale\":{:.3},\"niri_binds\":{},\"theme\":\"{}\",\"dark\":{},\"layer\":\"{:?}\"}}",
            self.visible,
            self.manual_show,
            self.tablet_mode.load(Ordering::Relaxed),
            self.im_active,
            self.im_sensitive,
            self.scale,
            self.niri_binds.len(),
            self.theme.name,
            self.theme.dark,
            self.layer,
        )
    }

    fn current_prefix(&self) -> String {
        if !self.im_surrounding.is_empty() {
            let cur = self.im_cursor.min(self.im_surrounding.len());
            let slice = if self.im_surrounding.is_char_boundary(cur) {
                &self.im_surrounding[..cur]
            } else {
                &self.im_surrounding
            };
            current_word_prefix(slice)
        } else {
            current_word_prefix(&self.local_buf)
        }
    }

    fn update_suggestions(&mut self) -> bool {
        if self.im_sensitive {
            let changed = !self.suggestions.is_empty() || self.last_prefix.is_some();
            self.suggestions.clear();
            self.last_prefix = None;
            return changed;
        }
        let prefix = self.current_prefix();
        if self.last_prefix.as_deref() == Some(prefix.as_str()) {
            return false;
        }
        self.last_prefix = Some(prefix.clone());
        let next = if prefix.is_empty() {
            Vec::new()
        } else {
            self.suggester.suggest(&prefix, 4)
        };
        let changed = next != self.suggestions;
        self.suggestions = next;
        changed
    }

    fn sync_visibility(&mut self, qh: &QueueHandle<Self>) {
        let in_tablet = self.tablet_mode.load(Ordering::Relaxed) || self.always_auto;
        let auto_want = in_tablet && self.im_active && !self.dismissed_for_focus;
        let want = self.manual_show || auto_want;
        if want && !self.visible {
            self.theme = Theme::load(None);
            self.show_surface(qh);
        } else if !want && self.visible {
            self.hide_surface();
        }
    }

    fn show_surface(&mut self, qh: &QueueHandle<Self>) {
        let (Some(comp), Some(ls)) = (&self.compositor, &self.layer_shell) else {
            return;
        };
        if self.layer_surface.is_some() {
            return;
        }
        let surface = comp.create_surface(qh, ());
        let viewport = self.viewporter.as_ref().map(|vp| vp.get_viewport(&surface, qh, ()));
        let frac_scale = self
            .fs_manager
            .as_ref()
            .map(|fsm| fsm.get_fractional_scale(&surface, qh, ()));

        let layer_surface = ls.get_layer_surface(
            &surface,
            None,
            zwlr_layer_shell_v1::Layer::Overlay,
            "nami-osk".to_string(),
            qh,
            (),
        );
        layer_surface.set_anchor(
            zwlr_layer_surface_v1::Anchor::Bottom
                | zwlr_layer_surface_v1::Anchor::Left
                | zwlr_layer_surface_v1::Anchor::Right,
        );
        layer_surface.set_size(0, OSK_HEIGHT as u32);
        layer_surface.set_exclusive_zone(OSK_HEIGHT as i32);
        // Never steal keyboard focus from the target text input.
        layer_surface.set_keyboard_interactivity(
            zwlr_layer_surface_v1::KeyboardInteractivity::None,
        );
        surface.commit();

        self.surface = Some(surface);
        self.viewport = viewport;
        self.frac_scale = frac_scale;
        self.layer_surface = Some(layer_surface);
        self.configured = false;
        self.visible = true;
        self.needs_redraw = true;
    }

    fn hide_surface(&mut self) {
        self.visible = false;
        self.configured = false;
        self.pressed_id = None;
        self.repeat_state = None;
        self.active_touches.clear();
        if let Some(buf) = self.buffer.take() {
            buf.destroy();
        }
        if let Some(pool) = self.pool.take() {
            pool.destroy();
        }
        self.mmap = None;
        self.buf_w = 0;
        self.buf_h = 0;
        if let Some(ls) = self.layer_surface.take() {
            ls.destroy();
        }
        if let Some(fs) = self.frac_scale.take() {
            fs.destroy();
        }
        if let Some(vp) = self.viewport.take() {
            vp.destroy();
        }
        if let Some(surf) = self.surface.take() {
            surf.destroy();
        }
    }

    fn ensure_buffer(&mut self, phys_w: u32, phys_h: u32, qh: &QueueHandle<Self>) -> bool {
        let Some(shm) = &self.shm else { return false };
        if self.buf_w == phys_w && self.buf_h == phys_h && self.buffer.is_some() {
            return true;
        }
        if let Some(b) = self.buffer.take() {
            b.destroy();
        }
        if let Some(p) = self.pool.take() {
            p.destroy();
        }
        self.mmap = None;

        let stride = phys_w * 4;
        let size = (stride * phys_h) as usize;
        let Ok(file) = keymap::create_anon_file("nami-osk-shm", size) else {
            return false;
        };
        let Ok(mmap) = (unsafe { MmapMut::map_mut(&file) }) else {
            return false;
        };
        let pool = shm.create_pool(file.as_fd(), size as i32, qh, ());
        let buffer = pool.create_buffer(
            0,
            phys_w as i32,
            phys_h as i32,
            stride as i32,
            wl_shm::Format::Argb8888,
            qh,
            (),
        );
        self.pool = Some(pool);
        self.buffer = Some(buffer);
        self.mmap = Some(mmap);
        self.buf_w = phys_w;
        self.buf_h = phys_h;
        true
    }

    fn draw(&mut self, qh: &QueueHandle<Self>) {
        if !self.visible || !self.configured {
            return;
        }
        self.update_suggestions();
        self.keys = build_layout(
            self.width as f32,
            self.height as f32,
            self.layer,
            &self.mods,
            &self.suggestions,
            self.im_sensitive,
        );
        let scale = self.scale.max(1.0);
        let phys_w = ((self.width as f32) * scale).round().max(1.0) as u32;
        let phys_h = ((self.height as f32) * scale).round().max(1.0) as u32;
        if !self.ensure_buffer(phys_w, phys_h, qh) {
            return;
        }
        let pixmap = self.renderer.render(
            self.width,
            self.height,
            scale,
            &self.theme,
            &self.keys,
            &self.mods,
            self.pressed_id,
            self.im_sensitive,
            !self.suggestions.is_empty(),
        );
        if let Some(mmap) = &mut self.mmap {
            Renderer::write_argb8888(&pixmap, &mut mmap[..]);
        }
        if let Some(vp) = &self.viewport {
            vp.set_destination(self.width as i32, self.height as i32);
        }
        if let (Some(surf), Some(buf)) = (&self.surface, &self.buffer) {
            surf.attach(Some(buf), 0, 0);
            surf.damage_buffer(0, 0, phys_w as i32, phys_h as i32);
            surf.commit();
        }
        self.needs_redraw = false;
    }

    fn emit_key(&self, code: u32, extra_shift: bool) {
        let Some(vk) = &self.virtual_kb else { return };
        let time = 0u32;
        let mod_codes = self.mods.active_keycodes();
        let mut mask = self.mods.active_mask();
        let add_shift = extra_shift && (mask & keymap::mods::SHIFT) == 0;
        if add_shift {
            mask |= keymap::mods::SHIFT;
            vk.key(time, keymap::key::LSHIFT, wl_keyboard::KeyState::Pressed.into());
        }
        for &mc in &mod_codes {
            vk.key(time, mc, wl_keyboard::KeyState::Pressed.into());
        }
        vk.modifiers(
            mask,
            0,
            if self.mods.caps_lock {
                keymap::mods::LOCK
            } else {
                0
            },
            0,
        );
        vk.key(time, code, wl_keyboard::KeyState::Pressed.into());
        vk.key(time, code, wl_keyboard::KeyState::Released.into());
        for &mc in mod_codes.iter().rev() {
            vk.key(time, mc, wl_keyboard::KeyState::Released.into());
        }
        if add_shift {
            vk.key(
                time,
                keymap::key::LSHIFT,
                wl_keyboard::KeyState::Released.into(),
            );
        }
        vk.modifiers(
            0,
            0,
            if self.mods.caps_lock {
                keymap::mods::LOCK
            } else {
                0
            },
            0,
        );
    }

    fn emit_raw_key(&self, code: u32, shift: bool) {
        let Some(vk) = &self.virtual_kb else { return };
        if shift {
            vk.key(0, keymap::key::LSHIFT, wl_keyboard::KeyState::Pressed.into());
            vk.modifiers(keymap::mods::SHIFT, 0, 0, 0);
        }
        vk.key(0, code, wl_keyboard::KeyState::Pressed.into());
        vk.key(0, code, wl_keyboard::KeyState::Released.into());
        if shift {
            vk.key(0, keymap::key::LSHIFT, wl_keyboard::KeyState::Released.into());
            vk.modifiers(0, 0, 0, 0);
        }
    }

    fn apply_suggestion(&mut self, index: usize) {
        let Some(word) = self.suggestions.get(index).cloned() else {
            return;
        };
        let prefix = self.current_prefix();
        for _ in 0..prefix.chars().count() {
            self.emit_raw_key(keymap::key::BKSP, false);
            self.local_buf.pop();
        }
        for ch in word.chars() {
            if let Some((code, sh)) = keymap::char_to_key(ch) {
                self.emit_raw_key(code, sh);
            }
        }
        self.emit_raw_key(keymap::key::SPACE, false);
        self.local_buf.clear();
        self.last_prefix = None;
        self.suggestions.clear();
        self.needs_redraw = true;
    }

    fn press_at(&mut self, x: f32, y: f32) -> Option<u32> {
        let k = self.keys.iter().find(|k| k.contains(x, y))?;
        let key_id = k.id;
        let action = k.action.clone();
        let repeatable = k.repeatable;
        self.pressed_id = Some(key_id);
        self.repeat_state =
            repeatable.then_some((key_id, Instant::now() + Duration::from_millis(400)));
        match action {
            KeyAction::Key { code, shift, typed } => {
                let effective_mask = self.mods.active_mask()
                    | if shift { keymap::mods::SHIFT } else { 0 };
                // niri ignores zwp_virtual_keyboard_v1 for compositor binds, so dispatch
                // Super/Mod (and Print) shortcuts directly via niri IPC / spawn.
                if let Some(bind) = self.niri_binds.lookup(effective_mask, code) {
                    NiriBinds::execute(bind);
                    self.local_buf.clear();
                    self.last_prefix = None;
                    self.mods.clear_armed();
                    self.needs_redraw = true;
                    return Some(key_id);
                }

                self.emit_key(code, shift);
                if (effective_mask
                    & (keymap::mods::CTRL | keymap::mods::ALT | keymap::mods::SUPER))
                    == 0
                {
                    if code == keymap::key::BKSP {
                        self.local_buf.pop();
                    } else if code == keymap::key::ENTER || code == keymap::key::ESC {
                        self.local_buf.clear();
                    } else if let Some(ch) = typed {
                        if ch.is_ascii_alphabetic() || ch == '\'' {
                            let c = if self.mods.alpha_upper() {
                                ch.to_ascii_uppercase()
                            } else {
                                ch
                            };
                            self.local_buf.push(c);
                            if self.local_buf.len() > 64 {
                                self.local_buf.clear();
                            }
                        } else {
                            self.local_buf.clear();
                        }
                    }
                } else {
                    self.local_buf.clear();
                }
                self.mods.clear_armed();
            }
            KeyAction::Mod(m) => {
                self.mods.tap(m);
            }
            KeyAction::CapsLock => {
                self.mods.caps_lock = !self.mods.caps_lock;
            }
            KeyAction::SwitchLayer(layer) => {
                self.layer = layer;
            }
            KeyAction::Hide => {
                self.manual_show = false;
                self.dismissed_for_focus = true;
                self.hide_surface();
                return Some(key_id);
            }
            KeyAction::Suggestion(i) => {
                self.apply_suggestion(i);
            }
        }
        self.needs_redraw = true;
        Some(key_id)
    }

    fn release_press(&mut self) {
        self.pressed_id = None;
        self.repeat_state = None;
        self.needs_redraw = true;
    }

    fn tick_repeat(&mut self) {
        let Some((key_id, next_at)) = self.repeat_state else {
            return;
        };
        if Instant::now() < next_at {
            return;
        }
        if let Some(k) = self.keys.iter().find(|k| k.id == key_id) {
            if let KeyAction::Key { code, shift, .. } = k.action {
                self.emit_key(code, shift);
                if code == keymap::key::BKSP {
                    self.local_buf.pop();
                    self.needs_redraw = true;
                }
            }
        }
        self.repeat_state = Some((key_id, Instant::now() + Duration::from_millis(45)));
    }

    fn drain_control(&mut self, qh: &QueueHandle<Self>) {
        while let Ok(msg) = self.ctrl_rx.try_recv() {
            match msg {
                CtrlMsg::Show => {
                    self.manual_show = true;
                    self.dismissed_for_focus = false;
                    self.sync_visibility(qh);
                }
                CtrlMsg::Hide => {
                    self.manual_show = false;
                    self.dismissed_for_focus = true;
                    self.hide_surface();
                }
                CtrlMsg::Toggle => {
                    if self.visible {
                        self.manual_show = false;
                        self.dismissed_for_focus = true;
                        self.hide_surface();
                    } else {
                        self.manual_show = true;
                        self.dismissed_for_focus = false;
                        self.sync_visibility(qh);
                    }
                }
                CtrlMsg::ReloadTheme => {
                    self.theme = Theme::load(None);
                    self.needs_redraw = true;
                }
                CtrlMsg::TabletChanged(is_tablet) => {
                    if !is_tablet {
                        self.dismissed_for_focus = false;
                    }
                    self.sync_visibility(qh);
                }
                CtrlMsg::Status(mut stream) => {
                    let _ = writeln!(stream, "{}", self.status_json());
                }
            }
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for App {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => {
                    state.compositor = Some(registry.bind(name, version.min(6), qh, ()));
                }
                "wl_shm" => {
                    state.shm = Some(registry.bind(name, version.min(1), qh, ()));
                }
                "wl_seat" => {
                    let seat: wl_seat::WlSeat = registry.bind(name, version.min(7), qh, ());
                    state.seat = Some(seat);
                    state.init_input_and_vk(qh);
                }
                "zwlr_layer_shell_v1" => {
                    state.layer_shell = Some(registry.bind(name, version.min(4), qh, ()));
                }
                "wp_viewporter" => {
                    state.viewporter = Some(registry.bind(name, version.min(1), qh, ()));
                }
                "wp_fractional_scale_manager_v1" => {
                    state.fs_manager = Some(registry.bind(name, version.min(1), qh, ()));
                }
                "zwp_input_method_manager_v2" => {
                    state.im_manager = Some(registry.bind(name, version.min(1), qh, ()));
                    state.init_input_and_vk(qh);
                }
                "zwp_virtual_keyboard_manager_v1" => {
                    state.vk_manager = Some(registry.bind(name, version.min(1), qh, ()));
                    state.init_input_and_vk(qh);
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wp_fractional_scale_v1::WpFractionalScaleV1, ()> for App {
    fn event(
        state: &mut Self,
        _: &wp_fractional_scale_v1::WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            let next = (scale as f32) / 120.0;
            if (next - state.scale).abs() > 0.001 && next >= 0.5 && next <= 4.0 {
                state.scale = next;
                state.needs_redraw = true;
            }
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for App {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        {
            if caps.contains(wl_seat::Capability::Pointer) && state.pointer.is_none() {
                state.pointer = Some(seat.get_pointer(qh, ()));
            }
            if caps.contains(wl_seat::Capability::Touch) && state.touch.is_none() {
                state.touch = Some(seat.get_touch(qh, ()));
            }
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for App {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            }
            | wl_pointer::Event::Enter {
                surface_x,
                surface_y,
                ..
            } => {
                state.pointer_pos = (surface_x as f32, surface_y as f32);
            }
            wl_pointer::Event::Button {
                button,
                state: WEnum::Value(st),
                ..
            } if button == 0x110 => {
                if st == wl_pointer::ButtonState::Pressed {
                    let (x, y) = state.pointer_pos;
                    state.press_at(x, y);
                } else {
                    state.release_press();
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_touch::WlTouch, ()> for App {
    fn event(
        state: &mut Self,
        _: &wl_touch::WlTouch,
        event: wl_touch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_touch::Event::Down { id, x, y, .. } => {
                if let Some(key_id) = state.press_at(x as f32, y as f32) {
                    state.active_touches.insert(id, key_id);
                }
            }
            wl_touch::Event::Up { id, .. } => {
                state.active_touches.remove(&id);
                if state.active_touches.is_empty() {
                    state.release_press();
                }
            }
            wl_touch::Event::Cancel => {
                state.active_touches.clear();
                state.release_press();
            }
            _ => {}
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for App {
    fn event(
        state: &mut Self,
        ls: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                ls.ack_configure(serial);
                if width > 0 {
                    state.width = width;
                }
                if height > 0 {
                    state.height = height;
                }
                state.configured = true;
                state.needs_redraw = true;
                state.draw(qh);
            }
            zwlr_layer_surface_v1::Event::Closed => {
                state.hide_surface();
            }
            _ => {}
        }
    }
}

impl Dispatch<zwp_input_method_v2::ZwpInputMethodV2, ()> for App {
    fn event(
        state: &mut Self,
        _: &zwp_input_method_v2::ZwpInputMethodV2,
        event: zwp_input_method_v2::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            zwp_input_method_v2::Event::Activate => {
                state.im_pending = ImPending {
                    active: true,
                    ..Default::default()
                };
            }
            zwp_input_method_v2::Event::Deactivate => {
                state.im_pending.active = false;
            }
            zwp_input_method_v2::Event::SurroundingText { text, cursor, .. } => {
                state.im_pending.surrounding = text;
                state.im_pending.cursor = cursor as usize;
            }
            zwp_input_method_v2::Event::ContentType { hint, purpose } => {
                state.im_pending.hint = hint.into();
                state.im_pending.purpose = purpose.into();
            }
            zwp_input_method_v2::Event::Done => {
                let was_active = state.im_active;
                let was_sensitive = state.im_sensitive;
                let prev_prefix = state.current_prefix();

                state.im_active = state.im_pending.active;
                state.im_surrounding = state.im_pending.surrounding.clone();
                state.im_cursor = state.im_pending.cursor;
                state.im_sensitive = state.im_pending.purpose == PURPOSE_PASSWORD
                    || state.im_pending.purpose == PURPOSE_PIN
                    || (state.im_pending.hint & (HINT_HIDDEN | HINT_SENSITIVE)) != 0;

                if state.im_active != was_active {
                    state.dismissed_for_focus = false;
                    state.local_buf.clear();
                    state.last_prefix = None;
                }
                state.sync_visibility(qh);
                let new_prefix = state.current_prefix();
                if state.visible
                    && (state.im_sensitive != was_sensitive || new_prefix != prev_prefix)
                {
                    state.needs_redraw = true;
                }
            }
            zwp_input_method_v2::Event::Unavailable => {
                eprintln!("nami-osk: input-method-v2 unavailable (another input method is active)");
                state.input_method = None;
            }
            _ => {}
        }
    }
}

wayland_client::delegate_noop!(App: ignore wl_compositor::WlCompositor);
wayland_client::delegate_noop!(App: ignore wl_surface::WlSurface);
wayland_client::delegate_noop!(App: ignore wl_shm::WlShm);
wayland_client::delegate_noop!(App: ignore wl_shm_pool::WlShmPool);
wayland_client::delegate_noop!(App: ignore wl_buffer::WlBuffer);
wayland_client::delegate_noop!(App: ignore zwlr_layer_shell_v1::ZwlrLayerShellV1);
wayland_client::delegate_noop!(App: ignore wp_viewporter::WpViewporter);
wayland_client::delegate_noop!(App: ignore wp_viewport::WpViewport);
wayland_client::delegate_noop!(App: ignore wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1);
wayland_client::delegate_noop!(App: ignore zwp_input_method_manager_v2::ZwpInputMethodManagerV2);
wayland_client::delegate_noop!(App: ignore zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1);
wayland_client::delegate_noop!(App: ignore zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1);

fn send_cmd(cmd: &str) -> Result<String, String> {
    let path = tablet::socket_path();
    let mut stream = UnixStream::connect(&path)
        .map_err(|e| format!("cannot connect to {}: {e}", path.display()))?;
    writeln!(stream, "{cmd}").map_err(|e| e.to_string())?;
    let mut resp = String::new();
    stream.read_to_string(&mut resp).map_err(|e| e.to_string())?;
    Ok(resp.trim().to_string())
}

fn spawn_socket_listener(tx: Sender<CtrlMsg>, wake: impl Fn() + Send + Sync + Clone + 'static) {
    let path = tablet::socket_path();
    let _ = fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else {
        eprintln!("nami-osk: warning: could not bind {}", path.display());
        return;
    };
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            match line.trim() {
                "show" => {
                    let _ = tx.send(CtrlMsg::Show);
                }
                "hide" => {
                    let _ = tx.send(CtrlMsg::Hide);
                }
                "toggle" => {
                    let _ = tx.send(CtrlMsg::Toggle);
                }
                "reload-theme" => {
                    let _ = tx.send(CtrlMsg::ReloadTheme);
                }
                "status" => {
                    let _ = tx.send(CtrlMsg::Status(stream));
                    wake();
                    continue;
                }
                _ => {}
            }
            let _ = tx.send(CtrlMsg::Status(stream));
            wake();
        }
    });
}

fn print_help() {
    println!(
        "nami-osk — native Rust Wayland on-screen keyboard styled after namiOS

Usage:
  nami-osk [OPTIONS]

Daemon options:
  --always                    Auto-show on text focus even outside tablet mode
  --show-now                  Start visible immediately
  --dump-preview <file.png>   Render a PNG preview using active namiOS design and exit
  --light / --dark            Override theme look for --dump-preview
  --scale <factor>            Scale factor for --dump-preview (default: 1.0)

Client commands ($XDG_RUNTIME_DIR/nami-osk):
  --show                      Show keyboard
  --hide                      Hide keyboard
  --toggle                    Toggle keyboard visibility
  --reload-theme              Reload active namiOS design / light-dark mode
  --status                    Print JSON status
  --help                      Show this help"
    );
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut always_auto = false;
    let mut show_now = false;
    let mut dump_path: Option<String> = None;
    let mut dark_override: Option<bool> = None;
    let mut preview_scale: f32 = 1.0;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                print_help();
                return;
            }
            "--show" | "--hide" | "--toggle" | "--reload-theme" | "--status" => {
                let cmd = args[i].trim_start_matches("--");
                match send_cmd(cmd) {
                    Ok(out) => {
                        println!("{out}");
                        return;
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                }
            }
            "--always" => always_auto = true,
            "--show-now" => show_now = true,
            "--light" => dark_override = Some(false),
            "--dark" => dark_override = Some(true),
            "--scale" => {
                i += 1;
                if let Some(v) = args.get(i).and_then(|s| s.parse::<f32>().ok()) {
                    preview_scale = v.clamp(0.5, 4.0);
                }
            }
            "--dump-preview" => {
                i += 1;
                if let Some(p) = args.get(i) {
                    dump_path = Some(p.clone());
                } else {
                    eprintln!("--dump-preview requires a path");
                    std::process::exit(2);
                }
            }
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }

    let renderer = Renderer::new().expect("font load");
    let suggester = Suggester::new();

    if let Some(out) = dump_path {
        let theme = Theme::load(dark_override);
        let mut mods = StickyMods::default();
        mods.shift = layout::ModState::Armed;
        mods.super_key = layout::ModState::Locked;
        let suggestions = suggester.suggest("nam", 4);
        let keys = build_layout(1440.0, OSK_HEIGHT, Layer::Alpha, &mods, &suggestions, false);
        let pix = renderer.render(
            1440,
            OSK_HEIGHT as u32,
            preview_scale,
            &theme,
            &keys,
            &mods,
            None,
            false,
            !suggestions.is_empty(),
        );
        Renderer::save_png(&pix, &out).expect("save preview png");
        println!(
            "saved {out} ({}x{}, theme={}, dark={})",
            pix.width(),
            pix.height(),
            theme.name,
            theme.dark
        );
        return;
    }

    let niri_binds = NiriBinds::load_default();
    eprintln!("nami-osk: loaded {} niri keybindings", niri_binds.len());

    let conn = Connection::connect_to_env().expect("connect to Wayland display");
    let display = conn.display();
    let mut event_queue = conn.new_event_queue();
    let qh = event_queue.handle();
    let _registry = display.get_registry(&qh, ());

    let wake = WakePipe::new().expect("wake pipe");
    let wake_fn = wake.waker();

    let (tx, rx) = mpsc::channel();
    spawn_socket_listener(tx.clone(), wake_fn.clone());

    let tablet_mode = Arc::new(AtomicBool::new(false));
    let initial = tablet::find_tablet_switch();
    let tx_tab = tx.clone();
    tablet::spawn_watcher(initial, tablet_mode.clone(), move |is_tablet| {
        let _ = tx_tab.send(CtrlMsg::TabletChanged(is_tablet));
        wake_fn();
    });

    let mut app = App::new(renderer, suggester, niri_binds, tablet_mode, always_auto, rx);
    event_queue.roundtrip(&mut app).expect("wayland roundtrip");
    event_queue
        .roundtrip(&mut app)
        .expect("wayland roundtrip 2");

    if show_now {
        app.manual_show = true;
        app.sync_visibility(&qh);
    }

    let _ = conn.flush();

    loop {
        app.drain_control(&qh);
        app.tick_repeat();
        if app.needs_redraw {
            app.draw(&qh);
        }
        let _ = conn.flush();

        // Block cleanly until a Wayland event or wake-pipe signal arrives (0% idle CPU).
        if let Some(guard) = conn.prepare_read() {
            let timeout_ms = if let Some((_, next_at)) = app.repeat_state {
                next_at
                    .saturating_duration_since(Instant::now())
                    .as_millis()
                    .clamp(1, 50) as i32
            } else {
                -1
            };
            let mut pfds = [
                PollFd {
                    fd: guard.connection_fd().as_raw_fd(),
                    events: 0x0001,
                    revents: 0,
                },
                PollFd {
                    fd: wake.read.as_raw_fd(),
                    events: 0x0001,
                    revents: 0,
                },
            ];
            let rc = unsafe { poll(pfds.as_mut_ptr(), 2, timeout_ms) };
            if rc > 0 && (pfds[0].revents & 0x0001) != 0 {
                let _ = guard.read();
            } else {
                drop(guard);
            }
            if rc > 0 && (pfds[1].revents & 0x0001) != 0 {
                wake.drain();
            }
        }
        event_queue
            .dispatch_pending(&mut app)
            .expect("wayland dispatch");
    }
}

#[repr(C)]
struct PollFd {
    fd: std::ffi::c_int,
    events: i16,
    revents: i16,
}

extern "C" {
    fn poll(fds: *mut PollFd, nfds: std::ffi::c_ulong, timeout: std::ffi::c_int) -> std::ffi::c_int;
    fn pipe2(fds: *mut std::ffi::c_int, flags: std::ffi::c_int) -> std::ffi::c_int;
    fn read(fd: std::ffi::c_int, buf: *mut std::ffi::c_void, count: usize) -> isize;
    fn write(fd: std::ffi::c_int, buf: *const std::ffi::c_void, count: usize) -> isize;
}
