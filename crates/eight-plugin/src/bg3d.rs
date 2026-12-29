// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! OpenGL 3.2 Core architectural hidden-line renderer of the Sculta Yamaha FS1R 1U rack CAD,
//! implementing `zerosize_ui::Backdrop` with skin-driven linear colors and per-tab camera views.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nih_plug_egui::egui::{self, PaintCallback, Rect, Shape};
use nih_plug_egui::egui_glow::{self, glow, glow::HasContext as _};
use zerosize_ui::{Backdrop, Skin};

static FS1R_GLB: &[u8] = include_bytes!("../assets/eight_cad.glb");

/// Camera preset for every tab in `eight-rs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BgView {
    Home,
    Programs,
    Parts,
    Ops,
    Formant,
    Filter,
    Fx,
    Analyzer,
    Setup,
}

impl BgView {
    #[must_use]
    pub fn from_page(page: usize) -> Self {
        match page {
            0 => Self::Home,
            1 => Self::Programs,
            2 => Self::Parts,
            3 => Self::Ops,
            4 => Self::Formant,
            5 => Self::Filter,
            6 | 7 => Self::Fx,
            8 => Self::Analyzer,
            _ => Self::Setup,
        }
    }

    /// `(yaw_deg, pitch_deg, dist, target_x, target_y, target_z)` in normalized unit-mesh space.
    #[must_use]
    fn target_pose(self) -> [f32; 6] {
        match self {
            // Classic 3/4 hero overview showing steel-blue 1U faceplate, green LCD & 4 knobs
            Self::Home => [-24.0, 20.0, 1.52, 0.0, -0.02, 0.0],
            // Tight angle focusing on the recessed LCD & navigation matrix
            Self::Programs => [-12.0, 14.0, 1.28, -0.14, -0.01, 0.04],
            // Wide architectural isometric angle across the full 19" 1U faceplate
            Self::Parts => [18.0, 26.0, 1.58, 0.02, -0.02, 0.0],
            // Close-up angled onto the 4 realtime performance knobs & matrix
            Self::Ops => [28.0, 17.0, 1.24, 0.22, -0.01, 0.05],
            // Dramatic low-angle oblique sweep across front bezel & knobs
            Self::Formant => [-34.0, 12.0, 1.38, 0.08, -0.02, 0.02],
            // Centered front-left close-up on LCD & volume/phones section
            Self::Filter => [-18.0, 22.0, 1.32, -0.18, -0.01, 0.03],
            // Rear-right angle highlighting 1/4" Main & Individual audio output jacks
            Self::Fx => [154.0, 20.0, 1.34, -0.16, -0.01, 0.0],
            // Elevated rear 3/4 chassis overview with cooling vents & I/O
            Self::Analyzer => [146.0, 28.0, 1.56, 0.0, -0.02, 0.0],
            // Rear panel view showing DIN MIDI In/Out/Thru & IEC AC power inlet
            Self::Setup => [-152.0, 18.0, 1.36, 0.16, -0.01, 0.0],
        }
    }
}

struct MeshData {
    tri_verts: Vec<f32>,  // packed [x, y, z] per triangle vertex
    edge_verts: Vec<f32>, // packed [x, y, z] per crease-edge segment endpoint
}

fn visit_gltf_node(
    node: &gltf::Node<'_>,
    parent: [[f32; 4]; 4],
    buffers: &[gltf::buffer::Data],
    raw_pos: &mut Vec<[f32; 3]>,
    raw_tris: &mut Vec<[u32; 3]>,
) {
    let local = node.transform().matrix();
    let world = mat4_mul(parent, local);
    if let Some(mesh) = node.mesh() {
        for prim in mesh.primitives() {
            let reader = prim.reader(|b| Some(&buffers[b.index()]));
            let Some(iter) = reader.read_positions() else {
                continue;
            };
            let base = raw_pos.len() as u32;
            for p in iter {
                raw_pos.push(mat4_mul_point(world, p));
            }
            if let Some(indices) = reader.read_indices() {
                let idx: Vec<u32> = indices.into_u32().collect();
                for tri in idx.as_chunks::<3>().0 {
                    raw_tris.push([base + tri[0], base + tri[1], base + tri[2]]);
                }
            } else {
                let count = (raw_pos.len() as u32) - base;
                for k in (0..count).step_by(3) {
                    if k + 2 < count {
                        raw_tris.push([base + k, base + k + 1, base + k + 2]);
                    }
                }
            }
        }
    }
    for child in node.children() {
        visit_gltf_node(&child, world, buffers, raw_pos, raw_tris);
    }
}

impl MeshData {
    fn from_glb(bytes: &[u8]) -> Self {
        let (doc, buffers, _) = gltf::import_slice(bytes).expect("valid embedded eight_cad.glb");
        let mut raw_pos: Vec<[f32; 3]> = Vec::new();
        let mut raw_tris: Vec<[u32; 3]> = Vec::new();

        let ident = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        for scene in doc.scenes() {
            for node in scene.nodes() {
                visit_gltf_node(&node, ident, &buffers, &mut raw_pos, &mut raw_tris);
            }
        }

        // Normalize bounding box to centered unit scale (largest extent = 1.0)
        let mut mn = [f32::INFINITY; 3];
        let mut mx = [f32::NEG_INFINITY; 3];
        for p in &raw_pos {
            for k in 0..3 {
                mn[k] = mn[k].min(p[k]);
                mx[k] = mx[k].max(p[k]);
            }
        }
        let center = [
            f32::midpoint(mn[0], mx[0]),
            f32::midpoint(mn[1], mx[1]),
            f32::midpoint(mn[2], mx[2]),
        ];
        let extent = (mx[0] - mn[0])
            .max(mx[1] - mn[1])
            .max(mx[2] - mn[2])
            .max(1e-5);
        for p in &mut raw_pos {
            for k in 0..3 {
                p[k] = (p[k] - center[k]) / extent;
            }
        }

        // Vertex-weld positions at 1e-4 tolerance to extract sharp architectural crease edges
        let mut weld_map: HashMap<(i32, i32, i32), u32> = HashMap::new();
        let mut welded_pos: Vec<[f32; 3]> = Vec::new();
        let mut remap: Vec<u32> = Vec::with_capacity(raw_pos.len());
        for &p in &raw_pos {
            let key = (
                (p[0] * 10_000.0).round() as i32,
                (p[1] * 10_000.0).round() as i32,
                (p[2] * 10_000.0).round() as i32,
            );
            let idx = *weld_map.entry(key).or_insert_with(|| {
                let id = welded_pos.len() as u32;
                welded_pos.push(p);
                id
            });
            remap.push(idx);
        }

        let mut tri_verts = Vec::with_capacity(raw_tris.len() * 9);
        let mut edge_normals: HashMap<(u32, u32), Vec<[f32; 3]>> = HashMap::new();

        for &[i0, i1, i2] in &raw_tris {
            let p0 = raw_pos[i0 as usize];
            let p1 = raw_pos[i1 as usize];
            let p2 = raw_pos[i2 as usize];
            tri_verts.extend_from_slice(&p0);
            tri_verts.extend_from_slice(&p1);
            tri_verts.extend_from_slice(&p2);

            let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
            let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
            let n = normalize(cross(e1, e2));
            let w0 = remap[i0 as usize];
            let w1 = remap[i1 as usize];
            let w2 = remap[i2 as usize];
            for (a, b) in [(w0, w1), (w1, w2), (w2, w0)] {
                if a == b {
                    continue;
                }
                let key = if a < b { (a, b) } else { (b, a) };
                edge_normals.entry(key).or_default().push(n);
            }
        }

        // Keep edges with dihedral angle >= 24 deg (cos <= 0.9135) or boundary edges
        let cos_thresh = 24.0_f32.to_radians().cos();
        let mut edge_verts = Vec::new();
        for ((a, b), norms) in edge_normals {
            let keep = if norms.len() < 2 {
                true
            } else {
                let mut sharp = false;
                for i in 0..norms.len() {
                    for j in (i + 1)..norms.len() {
                        if dot(norms[i], norms[j]) < cos_thresh {
                            sharp = true;
                            break;
                        }
                    }
                    if sharp {
                        break;
                    }
                }
                sharp
            };
            if keep {
                edge_verts.extend_from_slice(&welded_pos[a as usize]);
                edge_verts.extend_from_slice(&welded_pos[b as usize]);
            }
        }

        Self {
            tri_verts,
            edge_verts,
        }
    }
}

struct GlState {
    program: glow::Program,
    tri_vao: glow::VertexArray,
    tri_vbo: glow::Buffer,
    edge_vao: glow::VertexArray,
    edge_vbo: glow::Buffer,
    tri_count: i32,
    edge_count: i32,
    u_mvp: Option<glow::UniformLocation>,
    u_color: Option<glow::UniformLocation>,
    u_zbias: Option<glow::UniformLocation>,
}

impl GlState {
    unsafe fn create(gl: &glow::Context, mesh: &MeshData) -> Self {
        const VS: &str = "#version 150 core\n\
            in vec3 a_pos;\n\
            uniform mat4 u_mvp;\n\
            uniform float u_zbias;\n\
            void main() {\n\
                vec4 p = u_mvp * vec4(a_pos, 1.0);\n\
                p.z += u_zbias * p.w;\n\
                gl_Position = p;\n\
            }\n";
        const FS: &str = "#version 150 core\n\
            uniform vec4 u_color;\n\
            out vec4 o_frag;\n\
            void main() {\n\
                o_frag = u_color;\n\
            }\n";

        unsafe {
            let program = gl.create_program().expect("create_program");
            let vs = gl.create_shader(glow::VERTEX_SHADER).expect("vs");
            gl.shader_source(vs, VS);
            gl.compile_shader(vs);
            assert!(
                gl.get_shader_compile_status(vs),
                "bg3d VS error: {}",
                gl.get_shader_info_log(vs)
            );
            let fs = gl.create_shader(glow::FRAGMENT_SHADER).expect("fs");
            gl.shader_source(fs, FS);
            gl.compile_shader(fs);
            assert!(
                gl.get_shader_compile_status(fs),
                "bg3d FS error: {}",
                gl.get_shader_info_log(fs)
            );
            gl.attach_shader(program, vs);
            gl.attach_shader(program, fs);
            gl.bind_attrib_location(program, 0, "a_pos");
            gl.link_program(program);
            assert!(
                gl.get_program_link_status(program),
                "bg3d link error: {}",
                gl.get_program_info_log(program)
            );
            gl.delete_shader(vs);
            gl.delete_shader(fs);

            let upload = |data: &[f32]| -> (glow::VertexArray, glow::Buffer) {
                let vao = gl.create_vertex_array().expect("vao");
                let vbo = gl.create_buffer().expect("vbo");
                gl.bind_vertex_array(Some(vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
                let bytes = std::slice::from_raw_parts(
                    data.as_ptr().cast::<u8>(),
                    std::mem::size_of_val(data),
                );
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::STATIC_DRAW);
                gl.enable_vertex_attrib_array(0);
                gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 12, 0);
                gl.bind_vertex_array(None);
                gl.bind_buffer(glow::ARRAY_BUFFER, None);
                (vao, vbo)
            };

            let (tri_array, tri_buf) = upload(&mesh.tri_verts);
            let (line_array, line_buf) = upload(&mesh.edge_verts);

            let u_mvp = gl.get_uniform_location(program, "u_mvp");
            let u_color = gl.get_uniform_location(program, "u_color");
            let u_zbias = gl.get_uniform_location(program, "u_zbias");

            Self {
                program,
                tri_vao: tri_array,
                tri_vbo: tri_buf,
                edge_vao: line_array,
                edge_vbo: line_buf,
                tri_count: (mesh.tri_verts.len() / 3) as i32,
                edge_count: (mesh.edge_verts.len() / 3) as i32,
                u_mvp,
                u_color,
                u_zbias,
            }
        }
    }

    unsafe fn destroy(self, gl: &glow::Context) {
        unsafe {
            gl.delete_vertex_array(self.tri_vao);
            gl.delete_buffer(self.tri_vbo);
            gl.delete_vertex_array(self.edge_vao);
            gl.delete_buffer(self.edge_vbo);
            gl.delete_program(self.program);
        }
    }
}

/// Interactive 3D CAD backdrop implementing `zerosize_ui::Backdrop`.
pub struct Bg3d {
    mesh: Arc<MeshData>,
    gl_state: Arc<Mutex<Option<GlState>>>,
    visible: bool,
    view: BgView,
    cur_pose: [f32; 6],
    pointer: [f32; 2],
    smooth_ptr: [f32; 2],
    energy: f32,
    phase: f32,
    backing_scale: f32,
}

impl Default for Bg3d {
    fn default() -> Self {
        Self::new()
    }
}

impl Bg3d {
    #[must_use]
    pub fn new() -> Self {
        let mesh = Arc::new(MeshData::from_glb(FS1R_GLB));
        Self {
            mesh,
            gl_state: Arc::new(Mutex::new(None)),
            visible: true,
            view: BgView::Home,
            cur_pose: BgView::Home.target_pose(),
            pointer: [0.0, 0.0],
            smooth_ptr: [0.0, 0.0],
            energy: 0.0,
            phase: 0.0,
            backing_scale: 1.0,
        }
    }

    pub fn set_visible(&mut self, on: bool) {
        self.visible = on;
    }

    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    #[must_use]
    pub fn has_gl_resources(&self) -> bool {
        self.gl_state.lock().is_ok_and(|g| g.is_some())
    }

    /// Clear cached GL handles when a DAW recreates the OpenGL context on editor reopen.
    pub fn reset_gl_context(&mut self) {
        if let Ok(mut g) = self.gl_state.lock() {
            *g = None;
        }
    }

    pub fn set_backing_scale(&mut self, ppp: f32) {
        self.backing_scale = ppp.max(1.0);
    }

    pub fn set_view(&mut self, view: BgView) {
        self.view = view;
    }

    pub fn set_pointer(&mut self, x: f32, y: f32) {
        self.pointer = [x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0)];
    }

    pub fn set_audio_energy(&mut self, e: f32) {
        self.energy = self.energy * 0.85 + e.clamp(0.0, 1.0) * 0.15;
    }

    pub fn step(&mut self, dt_raw: f32) {
        let dt = dt_raw.clamp(0.0, 0.05);
        self.phase = (self.phase + dt * 0.35) % std::f32::consts::TAU;
        let k = 1.0 - (-dt * 7.5).exp();
        let target = self.view.target_pose();
        for (i, (cur, tgt)) in self.cur_pose.iter_mut().zip(target).enumerate() {
            let mut delta = tgt - *cur;
            if i == 0 {
                // shortest angular path for yaw
                while delta > 180.0 {
                    delta -= 360.0;
                }
                while delta < -180.0 {
                    delta += 360.0;
                }
            }
            *cur += delta * k;
        }
        let pk = 1.0 - (-dt * 6.0).exp();
        self.smooth_ptr[0] += (self.pointer[0] - self.smooth_ptr[0]) * pk;
        self.smooth_ptr[1] += (self.pointer[1] - self.smooth_ptr[1]) * pk;
    }

    #[must_use]
    pub fn needs_repaint(&self) -> bool {
        if !self.visible {
            return false;
        }
        let target = self.view.target_pose();
        for (i, (tgt, cur)) in target.into_iter().zip(self.cur_pose).enumerate() {
            let mut d = (tgt - cur).abs();
            if i == 0 && d > 180.0 {
                d = 360.0 - d;
            }
            if d > 0.08 {
                return true;
            }
        }
        (self.pointer[0] - self.smooth_ptr[0]).abs() > 0.005
            || (self.pointer[1] - self.smooth_ptr[1]).abs() > 0.005
            || self.energy > 0.02
    }

    fn build_mvp(&self, aspect: f32) -> [f32; 16] {
        let yaw =
            (self.cur_pose[0] + self.smooth_ptr[0] * 5.0 + self.phase.sin() * 0.9).to_radians();
        let pitch = (self.cur_pose[1] - self.smooth_ptr[1] * 3.5)
            .clamp(4.0, 68.0)
            .to_radians();
        let dist = self.cur_pose[2] - self.energy * 0.03;
        let target = [self.cur_pose[3], self.cur_pose[4], self.cur_pose[5]];
        let eye = [
            target[0] + dist * pitch.cos() * yaw.sin(),
            target[1] + dist * pitch.sin(),
            target[2] + dist * pitch.cos() * yaw.cos(),
        ];
        let view = look_at(eye, target, [0.0, 1.0, 0.0]);
        let proj = perspective(30.0_f32.to_radians(), aspect.max(0.2), 0.05, 10.0);
        mat4_to_flat(mat4_mul(proj, view))
    }

    #[must_use]
    pub fn paint_callback(
        &self,
        rect: Rect,
        ground_srgb: [f32; 3],
        line_srgb: [f32; 3],
    ) -> PaintCallback {
        let mesh = Arc::clone(&self.mesh);
        let gl_state = Arc::clone(&self.gl_state);
        let aspect = (rect.width() / rect.height().max(1.0)).max(0.25);
        let mvp = self.build_mvp(aspect);
        let line_w = (1.15 * self.backing_scale).clamp(1.0, 2.0);

        PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                let gl = painter.gl();
                let Ok(mut guard) = gl_state.lock() else {
                    return;
                };
                let state = guard.get_or_insert_with(|| unsafe { GlState::create(gl, &mesh) });
                let vp = info.viewport_in_pixels();
                let clip = info.clip_rect_in_pixels();
                unsafe {
                    gl.viewport(vp.left_px, vp.from_bottom_px, vp.width_px, vp.height_px);
                    gl.enable(glow::SCISSOR_TEST);
                    gl.scissor(
                        clip.left_px,
                        clip.from_bottom_px,
                        clip.width_px,
                        clip.height_px,
                    );
                    gl.enable(glow::DEPTH_TEST);
                    gl.depth_func(glow::LEQUAL);
                    gl.depth_mask(true);
                    gl.clear_depth_f32(1.0);
                    gl.clear(glow::DEPTH_BUFFER_BIT);
                    gl.enable(glow::BLEND);
                    gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);

                    gl.use_program(Some(state.program));
                    gl.uniform_matrix_4_f32_slice(state.u_mvp.as_ref(), false, &mvp);

                    // Pass 1: depth-occluding solid body filled with exact faceplate ground color
                    gl.uniform_1_f32(state.u_zbias.as_ref(), 0.0);
                    gl.uniform_4_f32(
                        state.u_color.as_ref(),
                        ground_srgb[0],
                        ground_srgb[1],
                        ground_srgb[2],
                        1.0,
                    );
                    gl.bind_vertex_array(Some(state.tri_vao));
                    gl.draw_arrays(glow::TRIANGLES, 0, state.tri_count);

                    // Pass 2: crisp hidden-line architectural creases with subtle Z-bias
                    gl.depth_mask(false);
                    gl.line_width(line_w);
                    gl.uniform_1_f32(state.u_zbias.as_ref(), -0.0012);
                    gl.uniform_4_f32(
                        state.u_color.as_ref(),
                        line_srgb[0],
                        line_srgb[1],
                        line_srgb[2],
                        0.82,
                    );
                    gl.bind_vertex_array(Some(state.edge_vao));
                    gl.draw_arrays(glow::LINES, 0, state.edge_count);

                    gl.bind_vertex_array(None);
                    gl.use_program(None);
                    gl.depth_mask(true);
                    gl.disable(glow::DEPTH_TEST);
                }
            })),
        }
    }

    #[must_use]
    pub fn release_callback(&self, rect: Rect) -> PaintCallback {
        let gl_state = Arc::clone(&self.gl_state);
        PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
                if let Ok(mut guard) = gl_state.lock()
                    && let Some(st) = guard.take()
                {
                    unsafe { st.destroy(painter.gl()) };
                }
            })),
        }
    }
}

impl Backdrop for Bg3d {
    fn prepare(&mut self, ctx: &egui::Context) {
        self.set_backing_scale(ctx.pixels_per_point());
    }

    fn step(&mut self, dt: f32) {
        Bg3d::step(self, dt);
    }

    fn set_page(&mut self, page: usize) {
        self.set_view(BgView::from_page(page));
    }

    fn set_pointer(&mut self, x: f32, y: f32) {
        Bg3d::set_pointer(self, x, y);
    }

    fn repaint_after(&self) -> Option<Duration> {
        self.needs_repaint().then(|| Duration::from_millis(33))
    }

    fn shape(&mut self, rect: Rect, skin: &Skin) -> Option<Shape> {
        if self.is_visible() {
            // `egui_glow` renders into an sRGB framebuffer without GL_FRAMEBUFFER_SRGB conversion
            // enabled on macOS, so pass normalized sRGB channels straight from `Skin`.
            let g = [
                f32::from(skin.ground.r()) / 255.0,
                f32::from(skin.ground.g()) / 255.0,
                f32::from(skin.ground.b()) / 255.0,
            ];
            let line_col = skin.mix(0.20);
            let l = [
                f32::from(line_col.r()) / 255.0,
                f32::from(line_col.g()) / 255.0,
                f32::from(line_col.b()) / 255.0,
            ];
            Some(Shape::Callback(self.paint_callback(rect, g, l)))
        } else if self.has_gl_resources() {
            Some(Shape::Callback(self.release_callback(rect)))
        } else {
            None
        }
    }
}

// ---- Minimal column-major 4x4 matrix math (no external linear algebra dep needed) ----

fn mat4_mul(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0f32; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            out[c][r] =
                a[0][r] * b[c][0] + a[1][r] * b[c][1] + a[2][r] * b[c][2] + a[3][r] * b[c][3];
        }
    }
    out
}

fn mat4_mul_point(m: [[f32; 4]; 4], p: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * p[0] + m[1][0] * p[1] + m[2][0] * p[2] + m[3][0],
        m[0][1] * p[0] + m[1][1] * p[1] + m[2][1] * p[2] + m[3][1],
        m[0][2] * p[0] + m[1][2] * p[1] + m[2][2] * p[2] + m[3][2],
    ]
}

fn mat4_to_flat(m: [[f32; 4]; 4]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for c in 0..4 {
        for r in 0..4 {
            out[c * 4 + r] = m[c][r];
        }
    }
    out
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = dot(v, v).sqrt().max(1e-8);
    [v[0] / l, v[1] / l, v[2] / l]
}

fn look_at(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> [[f32; 4]; 4] {
    let f = normalize([target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]]);
    let s = normalize(cross(f, up));
    let u = cross(s, f);
    [
        [s[0], u[0], -f[0], 0.0],
        [s[1], u[1], -f[1], 0.0],
        [s[2], u[2], -f[2], 0.0],
        [-dot(s, eye), -dot(u, eye), dot(f, eye), 1.0],
    ]
}

fn perspective(fovy: f32, aspect: f32, near: f32, far: f32) -> [[f32; 4]; 4] {
    let f = 1.0 / (0.5 * fovy).tan();
    [
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, (far + near) / (near - far), -1.0],
        [0.0, 0.0, (2.0 * far * near) / (near - far), 0.0],
    ]
}
