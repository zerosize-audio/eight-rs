// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Headless OpenGL 3.2 Core Retina screenshot renderer for **eight-rs**.
//!
//! Renders every live page (`home`, `programs`, `parts`, `ops`, `formant`, `filter`, `fx`,
//! `xmod`, `all params`, `analyzer`, `setup`) with both the Sculta Yamaha FS1R 3D CAD wireframe (`bg3d.rs`) AND
//! live FSVR audio driving `ANALYZER`, `OPS` waveform/meters, and `FX` EQ response!
//!
//! Usage:
//!   cargo run --release -p eight-plugin --example screenshots -- screenshots

#[cfg(target_os = "macos")]
use std::ffi::{CString, c_char, c_int, c_void};
#[cfg(target_os = "macos")]
use std::fs::File;
#[cfg(target_os = "macos")]
use std::io::BufWriter;
#[cfg(target_os = "macos")]
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::sync::Arc;

#[cfg(target_os = "macos")]
use eight_core::Fs1rState;
#[cfg(target_os = "macos")]
use eight_plugin::editor::Page;
#[cfg(target_os = "macos")]
use eight_plugin::editor::snapshot::SnapshotGui;
#[cfg(target_os = "macos")]
use eight_plugin::engine::{Engine, Shared};
#[cfg(target_os = "macos")]
use eight_plugin::params::{EDITOR_SIZE, EightParams, fs1r_skin};
#[cfg(target_os = "macos")]
use nih_plug_egui::egui::{self, ClippedPrimitive, Pos2, RawInput, Rect, vec2};
#[cfg(target_os = "macos")]
use nih_plug_egui::egui_glow::{self, glow, glow::HasContext as _};
#[cfg(target_os = "macos")]
use zerosize_ui::Skin;

#[cfg(target_os = "macos")]
const NATIVE_PPP: f32 = 1.5; // 1920 x 1440 crisp hi-DPI output

#[cfg(target_os = "macos")]
mod cgl {
    use super::*;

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

    pub struct OffscreenGl {
        w: usize,
        h: usize,
        gl: Arc<glow::Context>,
        painter: egui_glow::Painter,
        fbo: glow::Framebuffer,
        color_tex: glow::Texture,
        depth_rbo: glow::Renderbuffer,
        cgl_ctx: CGLContextObj,
    }

    impl OffscreenGl {
        pub fn new(w: usize, h: usize) -> Self {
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

            let gl = Arc::new(unsafe {
                glow::Context::from_loader_function(|name| {
                    let c = CString::new(name).unwrap();
                    dlsym(handle, c.as_ptr()).cast_const()
                })
            });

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
                cgl_ctx,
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
                CGLSetCurrentContext(std::ptr::null_mut());
                CGLDestroyContext(self.cgl_ctx);
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn save_png(path: &Path, w: u32, h: u32, rgba: &[u8]) {
    let file = File::create(path).expect("create png");
    let mut enc = png::Encoder::new(BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().expect("png header");
    writer.write_image_data(rgba).expect("png write");
}

#[cfg(target_os = "macos")]
fn capture_page(
    gl: &mut cgl::OffscreenGl,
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

#[cfg(target_os = "macos")]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out_dir = args
        .get(1)
        .map_or_else(|| PathBuf::from("screenshots"), PathBuf::from);
    let igfx_only = args.iter().any(|a| a == "--igfx-only");
    std::fs::create_dir_all(&out_dir).expect("create out dir");

    let w = (EDITOR_SIZE.0 as f32 * NATIVE_PPP) as usize;
    let h = (EDITOR_SIZE.1 as f32 * NATIVE_PPP) as usize;
    let mut gl = cgl::OffscreenGl::new(w, h);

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

    // A studio of its own for the XMOD page.
    engine.join(&params.xmod, zerosize_xmod::Studio::loopback, 512);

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
        (Page::Xmod, "08_xmod.png"),
        (Page::AllParams, "09_all_params.png"),
        (Page::Analyzer, "10_analyzer.png"),
        (Page::Setup, "11_setup.png"),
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

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("Offscreen CGL screenshot renderer is currently macOS-only.");
}
