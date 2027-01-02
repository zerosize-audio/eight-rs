// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Headless OpenGL 3.2 Core Retina screenshot renderer for **eight-rs**.
//!
//! Renders every live page (`home`, `programs`, `parts`, `ops`, `formant`, `filter`, `fx`,
//! `xmod`, `all params`, `analyzer`, `setup`) with both the Sculta Yamaha FS1R 3D CAD wireframe (`bg3d.rs`) AND
//! live FSVR audio driving `ANALYZER`, `OPS` waveform/meters, and `FX` EQ response!
//!
//! It draws without a window: through CGL on macOS, and through EGL on Linux, where Mesa's software
//! renderer is enough.
//!
//! Usage:
//!   cargo run --release -p eight-plugin --example screenshots -- screenshots

#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::fs::File;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::io::BufWriter;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::path::{Path, PathBuf};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::sync::Arc;

#[cfg(any(target_os = "macos", target_os = "linux"))]
use egui::{self, ClippedPrimitive, Pos2, RawInput, Rect, vec2};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use egui_glow::{self, glow, glow::HasContext as _};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use eight_core::Fs1rState;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use eight_plugin::editor::Page;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use eight_plugin::editor::snapshot::SnapshotGui;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use eight_plugin::engine::{Engine, Shared};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use eight_plugin::params::{EDITOR_SIZE, EightParams, fs1r_skin};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use zerosize_ui::Skin;

#[cfg(any(target_os = "macos", target_os = "linux"))]
const NATIVE_PPP: f32 = 1.5; // 1920 x 1440 crisp hi-DPI output

#[cfg(target_os = "macos")]
mod context {
    use std::ffi::{CString, c_char, c_int, c_void};

    use super::glow;

    type CGLPixelFormatObj = *mut c_void;
    type CGLContextObj = *mut c_void;
    type CGLError = i32;

    const K_CGL_PFA_COLOR_SIZE: u32 = 8;
    const K_CGL_PFA_ALPHA_SIZE: u32 = 11;
    const K_CGL_PFA_DEPTH_SIZE: u32 = 12;
    const K_CGL_PFA_STENCIL_SIZE: u32 = 13;
    const K_CGL_PFA_ACCELERATED: u32 = 73;
    const K_CGL_PFA_ALLOW_OFFLINE_RENDERERS: u32 = 96;
    const K_CGL_PFA_OPENGL_PROFILE: u32 = 99;
    const K_CGL_OGLP_VERSION_3_2_CORE: u32 = 0x3200;

    #[link(name = "OpenGL", kind = "framework")]
    unsafe extern "C" {
        fn CGLChoosePixelFormat(
            attribs: *const u32,
            pix: *mut CGLPixelFormatObj,
            npix: *mut c_int,
        ) -> CGLError;
        fn CGLDestroyPixelFormat(pix: CGLPixelFormatObj) -> CGLError;
        fn CGLCreateContext(
            pix: CGLPixelFormatObj,
            share: CGLContextObj,
            ctx: *mut CGLContextObj,
        ) -> CGLError;
        fn CGLDestroyContext(ctx: CGLContextObj) -> CGLError;
        fn CGLSetCurrentContext(ctx: CGLContextObj) -> CGLError;
    }

    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }

    /// The current context, until it is dropped.
    pub struct Context(CGLContextObj);

    impl Context {
        /// Makes an OpenGL 3.2 core context, as the plugin's window has.
        pub fn new() -> (Self, glow::Context) {
            let attribs = [
                K_CGL_PFA_OPENGL_PROFILE,
                K_CGL_OGLP_VERSION_3_2_CORE,
                K_CGL_PFA_COLOR_SIZE,
                24,
                K_CGL_PFA_ALPHA_SIZE,
                8,
                K_CGL_PFA_DEPTH_SIZE,
                24,
                K_CGL_PFA_STENCIL_SIZE,
                8,
                K_CGL_PFA_ACCELERATED,
                K_CGL_PFA_ALLOW_OFFLINE_RENDERERS,
                0,
            ];
            let mut pix: CGLPixelFormatObj = std::ptr::null_mut();
            let mut npix: c_int = 0;
            let err =
                unsafe { CGLChoosePixelFormat(attribs.as_ptr(), &raw mut pix, &raw mut npix) };
            assert!(
                err == 0 && !pix.is_null(),
                "CGLChoosePixelFormat failed: {err}"
            );

            let mut cgl_ctx: CGLContextObj = std::ptr::null_mut();
            let err = unsafe { CGLCreateContext(pix, std::ptr::null_mut(), &raw mut cgl_ctx) };
            unsafe {
                CGLDestroyPixelFormat(pix);
            }
            assert!(
                err == 0 && !cgl_ctx.is_null(),
                "CGLCreateContext failed: {err}"
            );
            let err = unsafe { CGLSetCurrentContext(cgl_ctx) };
            assert!(err == 0, "CGLSetCurrentContext failed: {err}");

            let gl_lib_path =
                CString::new("/System/Library/Frameworks/OpenGL.framework/OpenGL").unwrap();
            let handle = unsafe { dlopen(gl_lib_path.as_ptr(), 1) };
            assert!(!handle.is_null(), "dlopen OpenGL.framework failed");

            let gl = unsafe {
                glow::Context::from_loader_function(|name| {
                    let c = CString::new(name).unwrap();
                    dlsym(handle, c.as_ptr()).cast_const()
                })
            };
            (Self(cgl_ctx), gl)
        }
    }

    impl Drop for Context {
        fn drop(&mut self) {
            unsafe {
                CGLSetCurrentContext(std::ptr::null_mut());
                CGLDestroyContext(self.0);
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod context {
    use khronos_egl as egl;

    use super::glow;

    /// `EGL_PLATFORM_SURFACELESS_MESA`: a display without a window system.
    const SURFACELESS: egl::Enum = 0x31DD;

    /// The current context, until it is dropped.
    pub struct Context {
        egl: egl::DynamicInstance<egl::EGL1_5>,
        display: egl::Display,
        surface: egl::Surface,
        current: egl::Context,
    }

    impl Context {
        /// Makes an OpenGL 3.2 core context, as the plugin's window has.
        pub fn new() -> (Self, glow::Context) {
            // SAFETY: the system's own library.
            let egl = unsafe { egl::DynamicInstance::<egl::EGL1_5>::load_required() }
                .expect("libEGL 1.5");
            // SAFETY: this platform takes no native display.
            let display = unsafe {
                egl.get_platform_display(SURFACELESS, egl::DEFAULT_DISPLAY, &[egl::ATTRIB_NONE])
            }
            .expect("Mesa's surfaceless EGL display");
            egl.initialize(display).expect("EGL initialised");
            let wanted = [
                [egl::SURFACE_TYPE, egl::PBUFFER_BIT],
                [egl::RENDERABLE_TYPE, egl::OPENGL_BIT],
                [egl::RED_SIZE, 8],
                [egl::GREEN_SIZE, 8],
                [egl::BLUE_SIZE, 8],
                [egl::ALPHA_SIZE, 8],
            ];
            let config = egl
                .choose_first_config(display, &[wanted.as_flattened(), &[egl::NONE]].concat())
                .expect("EGL configurations")
                .expect("a fitting EGL configuration");
            // The pages are drawn into a framebuffer of their own.
            let surface = egl
                .create_pbuffer_surface(
                    display,
                    config,
                    &[egl::WIDTH, 1, egl::HEIGHT, 1, egl::NONE],
                )
                .expect("an EGL surface");
            egl.bind_api(egl::OPENGL_API).expect("desktop OpenGL");
            let version = [
                egl::CONTEXT_MAJOR_VERSION,
                3,
                egl::CONTEXT_MINOR_VERSION,
                2,
                egl::CONTEXT_OPENGL_PROFILE_MASK,
                egl::CONTEXT_OPENGL_CORE_PROFILE_BIT,
                egl::NONE,
            ];
            let context = egl
                .create_context(display, config, None, &version)
                .expect("an OpenGL 3.2 core context");
            egl.make_current(display, Some(surface), Some(surface), Some(context))
                .expect("the context is current");
            // SAFETY: the context is current.
            let gl = unsafe {
                glow::Context::from_loader_function(|name| {
                    egl.get_proc_address(name)
                        .map_or(std::ptr::null(), |f| f as *const _)
                })
            };
            let this = Self {
                egl,
                display,
                surface,
                current: context,
            };
            (this, gl)
        }
    }

    impl Drop for Context {
        fn drop(&mut self) {
            let _ = self.egl.make_current(self.display, None, None, None);
            let _ = self.egl.destroy_context(self.display, self.current);
            let _ = self.egl.destroy_surface(self.display, self.surface);
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod offscreen {
    use super::*;

    pub struct OffscreenGl {
        w: usize,
        h: usize,
        gl: Arc<glow::Context>,
        painter: egui_glow::Painter,
        fbo: glow::Framebuffer,
        color_tex: glow::Texture,
        depth_rbo: glow::Renderbuffer,
        /// Last, so that it outlives what it holds.
        _context: super::context::Context,
    }

    impl OffscreenGl {
        pub fn new(w: usize, h: usize) -> Self {
            let (context, gl) = super::context::Context::new();
            #[allow(clippy::arc_with_non_send_sync)]
            let gl = Arc::new(gl);

            let (fbo, color_tex, depth_rbo) = unsafe {
                let fbo = gl.create_framebuffer().expect("create_framebuffer");
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));

                let color_tex = gl.create_texture().expect("create_texture");
                gl.bind_texture(glow::TEXTURE_2D, Some(color_tex));
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8 as i32,
                    w as i32,
                    h as i32,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(None),
                );
                gl.tex_parameter_i32(
                    glow::TEXTURE_2D,
                    glow::TEXTURE_MIN_FILTER,
                    glow::LINEAR as i32,
                );
                gl.tex_parameter_i32(
                    glow::TEXTURE_2D,
                    glow::TEXTURE_MAG_FILTER,
                    glow::LINEAR as i32,
                );
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    Some(color_tex),
                    0,
                );

                let depth_rbo = gl.create_renderbuffer().expect("create_renderbuffer");
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_rbo));
                gl.renderbuffer_storage(
                    glow::RENDERBUFFER,
                    glow::DEPTH24_STENCIL8,
                    w as i32,
                    h as i32,
                );
                gl.framebuffer_renderbuffer(
                    glow::FRAMEBUFFER,
                    glow::DEPTH_STENCIL_ATTACHMENT,
                    glow::RENDERBUFFER,
                    Some(depth_rbo),
                );

                let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
                assert_eq!(
                    status,
                    glow::FRAMEBUFFER_COMPLETE,
                    "FBO incomplete: 0x{status:x}"
                );
                (fbo, color_tex, depth_rbo)
            };

            let painter =
                egui_glow::Painter::new(gl.clone(), "", None, false).expect("egui_glow::Painter");

            Self {
                w,
                h,
                gl,
                painter,
                fbo,
                color_tex,
                depth_rbo,
                _context: context,
            }
        }

        pub fn paint_and_read(
            &mut self,
            prims: &[ClippedPrimitive],
            delta: &mut egui::TexturesDelta,
            ppp: f32,
            ground: egui::Color32,
        ) -> Vec<u8> {
            unsafe {
                self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
                self.gl.viewport(0, 0, self.w as i32, self.h as i32);
                self.gl.disable(glow::SCISSOR_TEST);
                self.gl.clear_color(
                    f32::from(ground.r()) / 255.0,
                    f32::from(ground.g()) / 255.0,
                    f32::from(ground.b()) / 255.0,
                    1.0,
                );
                self.gl.clear_depth_f32(1.0);
                self.gl.clear(
                    glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT | glow::STENCIL_BUFFER_BIT,
                );
            }

            self.painter.paint_and_update_textures(
                [self.w as u32, self.h as u32],
                ppp,
                prims,
                delta,
            );

            let mut raw = vec![0u8; self.w * self.h * 4];
            unsafe {
                self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
                self.gl.finish();
                self.gl.read_pixels(
                    0,
                    0,
                    self.w as i32,
                    self.h as i32,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelPackData::Slice(Some(&mut raw)),
                );
            }

            let row_bytes = self.w * 4;
            let mut flipped = vec![0u8; raw.len()];
            for y in 0..self.h {
                let src = (self.h - 1 - y) * row_bytes;
                let dst = y * row_bytes;
                flipped[dst..dst + row_bytes].copy_from_slice(&raw[src..src + row_bytes]);
            }
            for px in flipped.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
            flipped
        }
    }

    impl Drop for OffscreenGl {
        fn drop(&mut self) {
            self.painter.destroy();
            unsafe {
                self.gl.delete_framebuffer(self.fbo);
                self.gl.delete_texture(self.color_tex);
                self.gl.delete_renderbuffer(self.depth_rbo);
            }
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn save_png(path: &Path, w: u32, h: u32, rgba: &[u8]) {
    let file = File::create(path).expect("create png");
    let mut enc = png::Encoder::new(BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().expect("png header");
    writer.write_image_data(rgba).expect("png write");
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn capture_page(
    gl: &mut offscreen::OffscreenGl,
    ctx: &egui::Context,
    snap: &mut SnapshotGui,
    out_dir: &Path,
    filename: &str,
    time_s: f64,
) {
    let mut final_rgba = None;
    for i in 0..3 {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(EDITOR_SIZE.0 as f32, EDITOR_SIZE.1 as f32),
            )),
            time: Some(time_s + f64::from(i) * 0.016),
            ..RawInput::default()
        };
        input
            .viewports
            .entry(input.viewport_id)
            .or_default()
            .native_pixels_per_point = Some(NATIVE_PPP);
        let mut out = ctx.run_ui(input, |ui| snap.show(ui));
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        let ground = Skin::current(ctx).ground;
        let rgba = gl.paint_and_read(
            &prims,
            &mut out.textures_delta,
            out.pixels_per_point,
            ground,
        );
        out.textures_delta.clear();
        if i == 2 {
            final_rgba = Some(rgba);
        }
    }
    let w = (EDITOR_SIZE.0 as f32 * NATIVE_PPP) as u32;
    let h = (EDITOR_SIZE.1 as f32 * NATIVE_PPP) as u32;
    let path = out_dir.join(filename);
    save_png(
        &path,
        w,
        h,
        final_rgba
            .as_ref()
            .expect("capture loop always renders 3 frames"),
    );
    println!("Saved {}", path.display());
}

/// Gives the synth a neighbour, and routes between the two and within each.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn connect_to_another_synth(engine: &mut Engine, params: &EightParams) {
    const BLOCK: usize = 512;
    let studio = zerosize_xmod::Studio::loopback();
    let other_params = EightParams::default();
    let other_shared = Arc::new(Shared::new());
    other_shared.push_state(&Fs1rState::init_template(1));
    let mut other = Engine::new(other_shared);
    other.set_sample_rate(48_000.0);
    other.drain_commands();
    engine.join(&params.xmod, || studio.clone(), BLOCK);
    other.join(&other_params.xmod, || studio.clone(), BLOCK);
    let panels = [&params.xmod, &other_params.xmod].map(|seat| seat.panel().expect("joined"));
    let port = |synth: usize, port: &str| zerosize_xmod::Address {
        instance: panels[synth].id(),
        port: port.to_owned(),
    };
    panels[0].tick();
    panels[1].tick();
    for (from, to, depth) in [
        ((0, "feg"), (0, "op.3.u.level"), 0.5),
        ((0, "op.1.v"), (1, "part.1.cutoff"), 2.0),
        ((1, "lfo1"), (0, "part.1.formant_shift"), 12.0),
    ] {
        panels[to.0]
            .connect(port(from.0, from.1), port(to.0, to.1), depth)
            .expect("both ports exist");
    }
    let (mut l, mut r) = (vec![0.0; BLOCK], vec![0.0; BLOCK]);
    for synth in [&mut *engine, &mut other] {
        synth.send_midi_direct(&[0x90, 57, 118]);
    }
    for _ in 0..64 {
        for synth in [&mut *engine, &mut other] {
            synth.process_block(&mut l, &mut r);
        }
        panels[0].tick();
        panels[1].tick();
    }
    // The studio forgets a synth that is gone, and this one has to be in the picture.
    std::mem::forget((other, other_params));
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out_dir = args
        .get(1)
        .map_or_else(|| PathBuf::from("screenshots"), PathBuf::from);
    let igfx_only = args.iter().any(|a| a == "--igfx-only");
    std::fs::create_dir_all(&out_dir).expect("create out dir");

    let w = (EDITOR_SIZE.0 as f32 * NATIVE_PPP) as usize;
    let h = (EDITOR_SIZE.1 as f32 * NATIVE_PPP) as usize;
    let mut gl = offscreen::OffscreenGl::new(w, h);

    let params = Arc::new(EightParams::default());
    let shared = Arc::new(Shared::new());
    let mut engine = Engine::new(Arc::clone(&shared));
    engine.set_sample_rate(48_000.0);

    // Load Formant Pad (template 1) with an open bright filter and strike a full chord
    // so ANALYZER, OPS live meters/waveform, FILTER, and FX display vibrant real FSVR harmonics!
    let patch = Fs1rState::init_template(1);
    shared.push_state(&patch);
    shared.publish_patch(patch);
    engine.drain_commands();
    for &note in &[57u8, 64, 69, 73, 76] {
        engine.send_midi_direct(&[0x90, note, 118]);
    }
    let mut l = vec![0.0f32; 512];
    let mut r = vec![0.0f32; 512];
    for _ in 0..64 {
        engine.process_block(&mut l, &mut r);
    }

    let ctx = egui::Context::default();
    zerosize_ui::install(&ctx, fs1r_skin());
    let mut snap = SnapshotGui::new(Arc::clone(&shared), Arc::clone(&params));
    // Give the Formant tab visible unvoiced band bars & active EQ curve on FX tab
    snap.editor.patch.set_perf_fx(0x64, 68); // EQ Low +4 dB
    snap.editor.patch.set_perf_fx(0x68, 61); // EQ Mid -3 dB
    snap.editor.patch.set_perf_fx(0x6B, 69); // EQ High +5 dB
    snap.editor.patch.set_op(0, 0, 46, 72);
    snap.editor.patch.set_op(0, 1, 46, 58);
    snap.editor.patch.set_op(0, 2, 46, 84);
    snap.editor.patch.set_op(0, 3, 46, 46);
    snap.editor.patch.set_op(0, 4, 46, 66);
    snap.editor.patch.set_op(0, 5, 46, 38);
    snap.editor.patch.set_op(0, 6, 46, 52);
    snap.editor.patch.set_op(0, 7, 46, 28);

    let pages = [
        (Page::Home, "01_home.png"),
        (Page::Programs, "02_programs.png"),
        (Page::Parts, "03_parts.png"),
        (Page::Ops, "04_ops.png"),
        (Page::Formant, "05_formant.png"),
        (Page::Filter, "06_filter.png"),
        (Page::Fx, "07_fx.png"),
        (Page::AllParams, "09_all_params.png"),
        (Page::Analyzer, "10_analyzer.png"),
        (Page::Setup, "11_setup.png"),
        // Last, because its routes change what the synth plays.
        (Page::Xmod, "08_xmod.png"),
    ];

    if igfx_only {
        snap.set_page(Page::Home);
        capture_page(&mut gl, &ctx, &mut snap, &out_dir, "01_home.png", 1.0);
        snap.editor.igfx.category = eight_plugin::igfx::IgfxCategory::Bass;
        eight_plugin::igfx::ui::set_types_open(&ctx, true);
        capture_page(
            &mut gl,
            &ctx,
            &mut snap,
            &out_dir,
            "01b_home_igfx_popover.png",
            1.6,
        );
        println!(
            "Captured HOME + IGFX Popover screenshots in {}",
            out_dir.display()
        );
        return;
    }

    for (idx, (page, file)) in pages.iter().enumerate() {
        snap.set_page(*page);
        if *page == Page::Xmod {
            connect_to_another_synth(&mut engine, &params);
        }
        if *page == Page::Analyzer {
            for _ in 0..10 {
                snap.editor.analyzer.update_from_ring(&shared.analyzer);
            }
        }
        capture_page(
            &mut gl,
            &ctx,
            &mut snap,
            &out_dir,
            file,
            1.0 + idx as f64 * 0.4,
        );
    }

    println!(
        "All 11 Retina OpenGL screenshots captured in {}",
        out_dir.display()
    );
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn main() {
    eprintln!("The screenshot renderer needs macOS (CGL) or Linux (EGL).");
}
