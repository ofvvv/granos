//! Aspect-ratio-locked egui editor backed by `egui-baseview` and `nih_plug`.
//! Keeps the exact same serde layout (`size: (u32, u32)`) as `nih_plug_egui::EguiState`
//! so existing DAW projects deserialize cleanly while enforcing a strict 4:3 aspect ratio.

use baseview::gl::GlConfig;
use baseview::{PhySize, Size, WindowOpenOptions, WindowScalePolicy};
use crossbeam::atomic::AtomicCell;
use egui_baseview::egui::{Context, Vec2, ViewportCommand};
use egui_baseview::EguiWindow;
use nih_plug::params::persist::PersistentField;
use nih_plug::prelude::{Editor, GuiContext, ParamSetter, ParentWindowHandle};
use parking_lot::RwLock;
use raw_window_handle::{HasRawWindowHandle, RawWindowHandle};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

#[cfg(target_os = "windows")]
extern "system" {
    fn SetFocus(hwnd: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    fn GetFocus() -> *mut core::ffi::c_void;
}

pub const BASE_WIDTH: f32 = 1120.0;
pub const BASE_HEIGHT_COMPACT: f32 = 650.0;
pub const BASE_HEIGHT_EXPANDED: f32 = 936.0;
pub const BASE_HEIGHT: f32 = BASE_HEIGHT_COMPACT;
pub const DEFAULT_SCALE: f32 = 1.25;
pub const MIN_SCALE: f32 = 0.75;
pub const MAX_SCALE: f32 = 1.85;

/// Snap any `(width, height)` to the active base aspect ratio clamped to `[MIN_SCALE, MAX_SCALE]`.
#[inline]
pub fn snap_to_aspect_size_for_height(width: u32, height: u32, base_h: f32) -> (u32, u32) {
    let bh = base_h.max(400.0);
    let sx = width as f32 / BASE_WIDTH;
    let sy = height as f32 / bh;
    let s = (0.5 * (sx + sy)).clamp(MIN_SCALE, MAX_SCALE);
    ((BASE_WIDTH * s).round() as u32, (bh * s).round() as u32)
}

#[inline]
pub fn snap_to_aspect_size(width: u32, height: u32) -> (u32, u32) {
    snap_to_aspect_size_for_height(width, height, BASE_HEIGHT_COMPACT)
}

#[inline]
pub fn size_for_scale_and_height(scale: f32, base_h: f32) -> (u32, u32) {
    let s = scale.clamp(MIN_SCALE, MAX_SCALE);
    (
        (BASE_WIDTH * s).round() as u32,
        (base_h.max(400.0) * s).round() as u32,
    )
}

#[inline]
pub fn size_for_scale(scale: f32) -> (u32, u32) {
    size_for_scale_and_height(scale, BASE_HEIGHT_COMPACT)
}

/// Persistent window state locked to exact uniform scaling while supporting dynamic
/// compact (0 FX cards) ↔ expanded (1+ FX cards or picker open) height transitions.
#[derive(Debug, Serialize, Deserialize)]
pub struct AspectWindowState {
    #[serde(with = "nih_plug::params::persist::serialize_atomic_cell")]
    size: AtomicCell<(u32, u32)>,

    #[serde(skip)]
    requested_size: AtomicCell<Option<(u32, u32)>>,

    #[serde(skip)]
    base_height: AtomicCell<f32>,

    #[serde(skip)]
    target_base_height: AtomicCell<f32>,

    #[serde(skip)]
    user_scale: AtomicCell<f32>,

    #[serde(skip)]
    open: AtomicBool,
}

impl<'a> PersistentField<'a, AspectWindowState> for Arc<AspectWindowState> {
    fn set(&self, new_value: AspectWindowState) {
        let (w, h) = new_value.size.load();
        let bh = if h as f32 / (w.max(1) as f32) > 0.72 {
            BASE_HEIGHT_EXPANDED
        } else {
            BASE_HEIGHT_COMPACT
        };
        let snapped = snap_to_aspect_size_for_height(w, h, bh);
        self.base_height.store(bh);
        self.target_base_height.store(bh);
        self.user_scale
            .store((snapped.0 as f32 / BASE_WIDTH).clamp(MIN_SCALE, MAX_SCALE));
        self.size.store(snapped);
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&AspectWindowState) -> R,
    {
        f(self)
    }
}

impl AspectWindowState {
    pub fn from_size(width: u32, height: u32) -> Arc<Self> {
        let bh = if height as f32 / (width.max(1) as f32) > 0.72 {
            BASE_HEIGHT_EXPANDED
        } else {
            BASE_HEIGHT_COMPACT
        };
        let snapped = snap_to_aspect_size_for_height(width, height, bh);
        let scale = (snapped.0 as f32 / BASE_WIDTH).clamp(MIN_SCALE, MAX_SCALE);
        Arc::new(Self {
            size: AtomicCell::new(snapped),
            requested_size: AtomicCell::new(None),
            base_height: AtomicCell::new(bh),
            target_base_height: AtomicCell::new(bh),
            user_scale: AtomicCell::new(scale),
            open: AtomicBool::new(false),
        })
    }

    pub fn from_scale(scale: f32) -> Arc<Self> {
        let clamped = scale.clamp(MIN_SCALE, MAX_SCALE);
        let sz = size_for_scale_and_height(clamped, BASE_HEIGHT_COMPACT);
        Arc::new(Self {
            size: AtomicCell::new(sz),
            requested_size: AtomicCell::new(None),
            base_height: AtomicCell::new(BASE_HEIGHT_COMPACT),
            target_base_height: AtomicCell::new(BASE_HEIGHT_COMPACT),
            user_scale: AtomicCell::new(clamped),
            open: AtomicBool::new(false),
        })
    }

    pub fn base_height(&self) -> f32 {
        let bh = self.base_height.load();
        if bh < 400.0 {
            BASE_HEIGHT_COMPACT
        } else {
            bh
        }
    }

    pub fn target_base_height(&self) -> f32 {
        let th = self.target_base_height.load();
        if th < 400.0 {
            BASE_HEIGHT_COMPACT
        } else {
            th
        }
    }

    pub fn is_height_animating(&self) -> bool {
        (self.target_base_height() - self.base_height()).abs() > 0.5
    }

    pub fn set_rack_expanded(&self, expanded: bool) {
        let target_bh = if expanded {
            BASE_HEIGHT_EXPANDED
        } else {
            BASE_HEIGHT_COMPACT
        };
        if (target_bh - self.target_base_height()).abs() > 0.5 {
            self.target_base_height.store(target_bh);
        }
    }

    /// Advance smooth window height interpolation by `dt` seconds.
    /// Returns `true` while still animating toward `target_base_height`.
    pub fn step_height_animation(&self, dt: f32, reduce_motion: bool) -> bool {
        let cur = self.base_height();
        let target = self.target_base_height();
        let diff = target - cur;
        if diff.abs() <= 0.5 {
            if diff.abs() > 0.001 {
                self.base_height.store(target);
                let next_sz = size_for_scale_and_height(self.current_scale(), target);
                if next_sz != self.size.load() {
                    self.requested_size.store(Some(next_sz));
                }
            }
            return false;
        }
        if reduce_motion {
            self.base_height.store(target);
            self.requested_size
                .store(Some(size_for_scale_and_height(self.current_scale(), target)));
            return false;
        }
        let alpha = 1.0 - (-dt.clamp(0.004, 0.05) * 16.0).exp();
        let mut next = cur + diff * alpha;
        if (target - next).abs() < 1.5 {
            next = target;
        }
        self.base_height.store(next);
        let cur_sz = self.size.load();
        let next_sz = size_for_scale_and_height(self.current_scale(), next);
        let at_target = (target - next).abs() <= 0.5;
        if next_sz != cur_sz && (at_target || (next_sz.1 as i32 - cur_sz.1 as i32).abs() >= 4) {
            self.requested_size.store(Some(next_sz));
        }
        !at_target
    }

    pub fn size(&self) -> (u32, u32) {
        self.size.load()
    }

    pub fn current_scale(&self) -> f32 {
        let us = self.user_scale.load();
        if us >= MIN_SCALE && us <= MAX_SCALE {
            return us;
        }
        let (w, h) = self.size.load();
        let bh = self.base_height();
        (w as f32 / BASE_WIDTH)
            .min(h as f32 / bh)
            .clamp(MIN_SCALE, MAX_SCALE)
    }

    pub fn request_scale(&self, scale: f32) {
        let clamped = scale.clamp(MIN_SCALE, MAX_SCALE);
        self.user_scale.store(clamped);
        let next = size_for_scale_and_height(clamped, self.base_height());
        self.requested_size.store(Some(next));
    }

    pub fn request_and_save_scale(&self, scale: f32) {
        let clamped = scale.clamp(MIN_SCALE, MAX_SCALE);
        self.request_scale(clamped);
        crate::ui::user_store::save_user_scale(clamped);
    }

    pub fn save_current_scale(&self) {
        crate::ui::user_store::save_user_scale(self.current_scale());
    }

    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }
}

#[allow(clippy::type_complexity)]
pub fn create_aspect_locked_editor<T, B, U>(
    window_state: Arc<AspectWindowState>,
    user_state: T,
    build: B,
    update: U,
) -> Option<Box<dyn Editor>>
where
    T: 'static + Send + Sync,
    B: Fn(&Context, &mut T) + 'static + Send + Sync,
    U: Fn(&Context, &ParamSetter, &mut T) + 'static + Send + Sync,
{
    Some(Box::new(AspectEguiEditor {
        window_state,
        user_state: Arc::new(RwLock::new(user_state)),
        build: Arc::new(build),
        update: Arc::new(update),
        #[cfg(target_os = "macos")]
        scaling_factor: AtomicCell::new(None),
        #[cfg(not(target_os = "macos"))]
        scaling_factor: AtomicCell::new(Some(1.0)),
    }))
}

#[allow(clippy::type_complexity)]
struct AspectEguiEditor<T> {
    window_state: Arc<AspectWindowState>,
    user_state: Arc<RwLock<T>>,
    build: Arc<dyn Fn(&Context, &mut T) + 'static + Send + Sync>,
    update: Arc<dyn Fn(&Context, &ParamSetter, &mut T) + 'static + Send + Sync>,
    scaling_factor: AtomicCell<Option<f32>>,
}

struct ParentWindowHandleAdapter(ParentWindowHandle);

unsafe impl HasRawWindowHandle for ParentWindowHandleAdapter {
    fn raw_window_handle(&self) -> RawWindowHandle {
        match self.0 {
            ParentWindowHandle::X11Window(window) => {
                let mut handle = raw_window_handle::XcbWindowHandle::empty();
                handle.window = window;
                RawWindowHandle::Xcb(handle)
            }
            ParentWindowHandle::AppKitNsView(ns_view) => {
                let mut handle = raw_window_handle::AppKitWindowHandle::empty();
                handle.ns_view = ns_view;
                RawWindowHandle::AppKit(handle)
            }
            ParentWindowHandle::Win32Hwnd(hwnd) => {
                let mut handle = raw_window_handle::Win32WindowHandle::empty();
                handle.hwnd = hwnd;
                RawWindowHandle::Win32(handle)
            }
        }
    }
}

impl<T> Editor for AspectEguiEditor<T>
where
    T: 'static + Send + Sync,
{
    fn spawn(
        &self,
        parent: ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn std::any::Any + Send> {
        let build = self.build.clone();
        let update = self.update.clone();
        let state = self.user_state.clone();
        let window_state = self.window_state.clone();

        let (unscaled_width, unscaled_height) = self.window_state.size();
        let scaling_factor = self.scaling_factor.load();

        // Bridge Win32 keyboard focus for egui TextEdit widgets inside FL Studio.
        // baseview never calls SetFocus on WM_LBUTTONDOWN, so typing is swallowed by the DAW.
        let child_hwnd = Arc::new(AtomicUsize::new(0));
        let prev_focus = Arc::new(AtomicUsize::new(0));
        let had_kbd_focus = Arc::new(AtomicBool::new(false));
        let child_hwnd_upd = child_hwnd.clone();
        let prev_focus_upd = prev_focus.clone();
        let had_kbd_focus_upd = had_kbd_focus.clone();

        let window = EguiWindow::open_parented(
            &ParentWindowHandleAdapter(parent),
            WindowOpenOptions {
                title: String::from("granos"),
                size: Size::new(unscaled_width as f64, unscaled_height as f64),
                scale: scaling_factor
                    .map(|factor| WindowScalePolicy::ScaleFactor(factor as f64))
                    .unwrap_or(WindowScalePolicy::SystemScaleFactor),
                gl_config: Some(GlConfig {
                    version: (3, 2),
                    red_bits: 8,
                    blue_bits: 8,
                    green_bits: 8,
                    alpha_bits: 8,
                    depth_bits: 24,
                    stencil_bits: 8,
                    samples: None,
                    srgb: true,
                    double_buffer: true,
                    vsync: false,
                    ..Default::default()
                }),
            },
            Default::default(),
            state,
            move |egui_ctx, _queue, state| build(egui_ctx, &mut state.write()),
            move |egui_ctx, queue, state| {
                let setter = ParamSetter::new(context.as_ref());

                let anim_dt = egui_ctx.input(|i| i.unstable_dt).clamp(0.004, 0.05);
                if window_state.step_height_animation(
                    anim_dt,
                    crate::ui::i18n::is_reduce_motion(egui_ctx),
                ) {
                    egui_ctx.request_repaint_after(std::time::Duration::from_millis(16));
                }

                if let Some(new_size) = window_state.requested_size.swap(None) {
                    let bh = window_state.base_height();
                    let locked = snap_to_aspect_size_for_height(new_size.0, new_size.1, bh);
                    window_state.size.store(locked);
                    if context.request_resize() {
                        let sf = scaling_factor.unwrap_or_else(|| egui_ctx.pixels_per_point());
                        queue.resize(PhySize::new(
                            (locked.0 as f32 * sf).round() as u32,
                            (locked.1 as f32 * sf).round() as u32,
                        ));
                        egui_ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(
                            locked.0 as f32,
                            locked.1 as f32,
                        )));
                    } else {
                        let cur = (
                            egui_ctx.screen_rect().width().round() as u32,
                            egui_ctx.screen_rect().height().round() as u32,
                        );
                        if cur.0 >= 100 && cur.1 >= 100 {
                            window_state
                                .size
                                .store(snap_to_aspect_size_for_height(cur.0, cur.1, bh));
                        }
                    }
                }

                (update)(egui_ctx, &setter, &mut state.write());

                #[cfg(target_os = "windows")]
                {
                    let hwnd = child_hwnd_upd.load(Ordering::Relaxed);
                    if hwnd != 0 {
                        let wants = egui_ctx.wants_keyboard_input();
                        let was = had_kbd_focus_upd.load(Ordering::Relaxed);
                        unsafe {
                            let cur = GetFocus() as usize;
                            if wants {
                                if !was || cur != hwnd {
                                    if cur != 0 && cur != hwnd {
                                        prev_focus_upd.store(cur, Ordering::Relaxed);
                                    }
                                    SetFocus(hwnd as *mut core::ffi::c_void);
                                }
                                had_kbd_focus_upd.store(true, Ordering::Relaxed);
                            } else if was {
                                let prev = prev_focus_upd.swap(0, Ordering::Relaxed);
                                if prev != 0 && cur == hwnd {
                                    SetFocus(prev as *mut core::ffi::c_void);
                                }
                                had_kbd_focus_upd.store(false, Ordering::Relaxed);
                            }
                        }
                    }
                }
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = (&child_hwnd_upd, &prev_focus_upd, &had_kbd_focus_upd);
                }
            },
        );

        #[cfg(target_os = "windows")]
        if let RawWindowHandle::Win32(h) = window.raw_window_handle() {
            child_hwnd.store(h.hwnd as usize, Ordering::Release);
        }

        self.window_state.open.store(true, Ordering::Release);
        Box::new(AspectEditorHandle {
            window_state: self.window_state.clone(),
            window,
        })
    }

    fn size(&self) -> (u32, u32) {
        self.window_state
            .requested_size
            .load()
            .unwrap_or_else(|| self.window_state.size())
    }

    fn set_scale_factor(&self, factor: f32) -> bool {
        #[cfg(target_os = "macos")]
        {
            let _ = factor;
            false
        }
        #[cfg(not(target_os = "macos"))]
        {
            if self.window_state.is_open() {
                return false;
            }
            self.scaling_factor.store(Some(factor));
            true
        }
    }

    fn param_value_changed(&self, _id: &str, _normalized_value: f32) {}
    fn param_modulation_changed(&self, _id: &str, _modulation_offset: f32) {}
    fn param_values_changed(&self) {}
}

struct AspectEditorHandle {
    window_state: Arc<AspectWindowState>,
    window: baseview::WindowHandle,
}

unsafe impl Send for AspectEditorHandle {}

impl Drop for AspectEditorHandle {
    fn drop(&mut self) {
        self.window_state.open.store(false, Ordering::Release);
        self.window.close();
    }
}
