// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The editor's window, as the host sees it.
//!
//! The window is the one of `nice_plug_egui`, made anew each time the host opens the editor. That one
//! counts egui's zoom as part of the display's scale, so on macOS, where hosts are told logical sizes,
//! it would name the size of the design. Here the host gets the size of the real window, which opens
//! at the size that was saved.

use std::error::Error;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use nice_plug::context::gui::GuiContext;
use nice_plug::editor::dpi::{LogicalSize, NativeSize, Size};
use nice_plug::editor::{
    Editor, EditorHandle, HostMethods, Modifiers, ParentWindowHandle, ResizeHint, SizeConstraints,
    SpawnedEditor, VirtualKeyCode,
};
use nice_plug_egui::baseview::{HandlerError, WindowSize};
use nice_plug_egui::{
    EguiEditorHandle, EguiEditorState, EguiNiceSettings, Frame, NiceEguiApp, RepaintNotifier,
    create_egui_editor,
};

use super::EditorUi;
use super::keys::HostKeys;
use crate::params::fs1r_skin;
use crate::scale::{self, DESIGN_SIZE, EditorSize, MAX_SCALE, MIN_SCALE};

const fn logical(scale: f32) -> LogicalSize<f32> {
    LogicalSize::new(DESIGN_SIZE.0 as f32 * scale, DESIGN_SIZE.1 as f32 * scale)
}

const HINT: ResizeHint = ResizeHint {
    preserve_aspect_ratio: true,
    aspect_ratio_width: DESIGN_SIZE.0,
    aspect_ratio_height: DESIGN_SIZE.1,
    size_constraints: SizeConstraints::Logical {
        min_size: Some(logical(MIN_SCALE)),
        max_size: Some(logical(MAX_SCALE)),
    },
    ..ResizeHint::RESIZABLE
};

/// The frames that all editors drew, for `examples/window`.
pub static FRAMES: AtomicU32 = AtomicU32::new(0);

/// The window that is open, or was last.
struct Opened {
    state: Arc<EguiEditorState>,
    size: NativeSize<u32>,
    display: f64,
}

pub struct EditorWindow {
    ui: Arc<Mutex<EditorUi>>,
    size: Arc<EditorSize>,
    opened: Arc<Mutex<Option<Opened>>>,
    keys: Arc<HostKeys>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl EditorWindow {
    #[must_use]
    pub fn new(ui: EditorUi) -> Self {
        Self {
            size: ui.params.editor_state.clone(),
            ui: Arc::new(Mutex::new(ui)),
            opened: Arc::default(),
            keys: Arc::default(),
        }
    }

    /// The size the next window opens at, on a display with this scale.
    fn next(&self, display: f64) -> Size {
        let (w, h) = scale::opening_size(self.size.size());
        let size = LogicalSize::new(w, h);
        // Until the window is there, egui's state takes the display's scale for 1.
        if cfg!(target_os = "macos") {
            size.into()
        } else {
            size.to_physical::<u32>(display).into()
        }
    }

    /// The scale of the display it was last on. An unknown one counts as 1, and the first frame then
    /// asks for the right size.
    fn display(&self) -> f64 {
        lock(&self.opened).as_ref().map_or(1.0, |o| o.display)
    }
}

impl Editor for EditorWindow {
    type Handle = Handle;

    fn spawn(
        &self,
        parent: Option<ParentWindowHandle>,
        wait_for_parent: bool,
        fallback_scale_factor: Option<f64>,
        gui: GuiContext,
        host: Option<HostMethods>,
    ) -> Result<SpawnedEditor<Self::Handle>, Box<dyn Error>> {
        let state = EguiEditorState::from_size(self.next(self.display()), 1.0);
        let mut settings = EguiNiceSettings::default().with_resize_hint(HINT);
        // egui does its own gamma, and the window does not open where the driver has no sRGB one.
        settings.graphics.gl_config.srgb = false;
        let page = Page {
            ui: self.ui.clone(),
            size: self.size.clone(),
            opened: self.opened.clone(),
            keys: self.keys.clone(),
            wanted: Some(scale::opening_size(self.size.size())),
            window: None,
        };
        let repaint = RepaintNotifier::new();
        let editor = create_egui_editor(state.clone(), repaint.clone(), settings, page)
            .ok_or("there is no editor")?;
        let spawned = editor.spawn(parent, wait_for_parent, fallback_scale_factor, gui, host)?;
        let real = spawned.window.size();
        *lock(&self.opened) = Some(Opened {
            state,
            size: native(real),
            display: real.scale_factor,
        });
        Ok(SpawnedEditor {
            handle: Handle {
                egui: spawned.handle,
                keys: self.keys.clone(),
                repaint,
            },
            window: spawned.window,
        })
    }

    fn size(&self) -> NativeSize<u32> {
        if let Some(opened) = &*lock(&self.opened)
            && opened.state.is_open()
        {
            return opened.size;
        }
        let display = self.display();
        NativeSize::from_size(self.next(display), display)
    }

    fn resize_hint(&self) -> ResizeHint {
        HINT
    }
}

/// The open editor: egui's, which also takes the keys that the host passes on.
pub struct Handle {
    egui: EguiEditorHandle,
    keys: Arc<HostKeys>,
    repaint: RepaintNotifier,
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.keys.set_wanted(false);
    }
}

type Window = <EguiEditorHandle as EditorHandle>::Window;
type Problem = <EguiEditorHandle as EditorHandle>::Error;

impl EditorHandle for Handle {
    type Window = Window;
    type Error = Problem;

    fn run_until_closed(window: Window) -> Result<(), Problem> {
        EguiEditorHandle::run_until_closed(window)
    }

    fn set_parent(&self, parent: ParentWindowHandle, window: &Window) -> Result<(), Problem> {
        self.egui.set_parent(parent, window)
    }

    fn show(&self, window: &Window) -> Result<(), Problem> {
        self.egui.show(window)
    }

    fn hide(&self, window: &Window) -> Result<(), Problem> {
        self.egui.hide(window)
    }

    fn host_main_thread_callback(&self, window: &Window) {
        self.egui.host_main_thread_callback(window);
    }

    fn set_size(&self, size: NativeSize<u32>, window: &Window) -> Result<(), Problem> {
        self.egui.set_size(size, window)
    }

    fn set_fallback_scale_factor(&self, scale: f64, window: &Window) -> Result<(), Problem> {
        self.egui.set_fallback_scale_factor(scale, window)
    }

    fn adjust_size(&self, size: NativeSize<u32>, window: &Window) -> Option<NativeSize<u32>> {
        self.egui.adjust_size(size, window)
    }

    fn on_virtual_key_from_host(&self, key: VirtualKeyCode, down: bool, held: Modifiers) -> bool {
        let taken = self.keys.take(key, down, held);
        if taken {
            self.repaint.request_repaint();
        }
        taken
    }

    fn state_changed(&self) {
        self.egui.state_changed();
    }

    fn param_value_changed(&self, id: &str, normalized_value: f32) {
        self.egui.param_value_changed(id, normalized_value);
    }

    fn param_modulation_changed(&self, id: &str, modulation_offset: f32) {
        self.egui.param_modulation_changed(id, modulation_offset);
    }
}

/// In the pixels that hosts on this system count in.
fn native(size: WindowSize) -> NativeSize<u32> {
    NativeSize::from_logical_or_physical(size.logical, size.physical)
}

/// The editor in one window.
struct Page {
    ui: Arc<Mutex<EditorUi>>,
    size: Arc<EditorSize>,
    opened: Arc<Mutex<Option<Opened>>>,
    keys: Arc<HostKeys>,
    /// The size to ask for in the first frame, if the window has another.
    wanted: Option<(u32, u32)>,
    window: Option<(egui::Context, GuiContext)>,
}

impl NiceEguiApp for Page {
    fn build(
        &mut self,
        ctx: egui::Context,
        gui: GuiContext,
        _frame: &mut Frame,
    ) -> Result<(), HandlerError> {
        zerosize_ui::install(&ctx, fs1r_skin());
        lock(&self.ui).bg3d.reset_gl_context();
        self.window = Some((ctx, gui));
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        let Some((_, gui)) = &self.window else { return };
        let real = frame.baseview_window().size().logical;
        let size = (real.width.round() as u32, real.height.round() as u32);
        self.size.opened_at(size, self.wanted.take());
        let ctx = &ui.ctx().clone();
        scale::apply_zoom(ctx, &self.size);
        self.keys.deliver(ctx);
        lock(&self.ui).show(ui, Some(&gui.param_setter()));
        scale::send_request(ctx, &self.size);
        self.keys.set_wanted(ctx.egui_wants_keyboard_input());
        FRAMES.fetch_add(1, Ordering::Relaxed);
    }

    fn resized(&mut self, size: WindowSize) {
        // The scale here has egui's zoom in it.
        let zoom = self
            .window
            .as_ref()
            .map_or(1.0, |(ctx, _)| f64::from(ctx.zoom_factor()));
        let real = WindowSize::from_physical(size.physical, size.scale_factor / zoom);
        if let Some(opened) = &mut *lock(&self.opened) {
            (opened.size, opened.display) = (native(real), real.scale_factor);
        }
    }
}
