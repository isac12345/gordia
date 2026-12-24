//! Karakter Gordia hidup: gambar datar dibengkokkan halus di GPU (kepala, rambut, napas, kedip, lirikan).
//! Digambar ke tekstur OpenGL lalu dipakai Slint seperti gambar biasa.
use crate::App;
use glow::HasContext;
use slint::{BorrowedOpenGLTextureBuilder, ComponentHandle, GraphicsAPI, RenderingState};
use std::time::Instant;

const W: u32 = 888;
const H: u32 = 608;
const ART: &[u8] = include_bytes!("../assets/gordia.webp");
const VS: &str = "attribute vec2 a;varying vec2 v;void main(){v=a*.5+.5;gl_Position=vec4(a,0.,1.);}";
const FS: &str = include_str!("avatar.frag");

fn art() -> Option<image::RgbaImage> { image::load_from_memory(ART).ok().map(|i| i.to_rgba8()) }

/// Gambar diam, dipakai kalau penggambar GPU tidak tersedia.
pub fn still() -> slint::Image {
    let Some(a) = art() else { return slint::Image::default() };
    let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(a.as_raw(), a.width(), a.height());
    slint::Image::from_rgba8(buf)
}

struct Target { tex: [glow::Texture; 2], fbo: glow::Framebuffer, size: (u32, u32), next: usize }
struct Gl {
    gl: glow::Context,
    program: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    art: glow::Texture,
    u: [Option<glow::UniformLocation>; 5], // t, b, g, L, V
    targets: [Option<Target>; 2],
}

#[derive(Default)]
struct Motion { look: (f32, f32), blink: f32, react: f32, start: f32, next: f32, down: bool, seed: u32 }
impl Motion {
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (self.seed >> 16) as f32 / 65_535.0
    }
    /// Sama dengan preview: melirik ke jari, kalau tidak disentuh mata bergerak pelan sendiri.
    fn step(&mut self, t: f32, dt: f32, window: (f32, f32)) -> (f32, f32) {
        #[cfg(target_os = "android")]
        let touch = i_slint_backend_android_activity::last_touch();
        #[cfg(not(target_os = "android"))]
        let touch: Option<(f32, f32, bool, Instant)> = None;
        let mut target = ((t * 0.42).sin() * 0.5 + (t * 1.03 + 1.2).sin() * 0.16, (t * 0.31 + 0.4).sin() * 0.3);
        let mut down = false;
        if let Some((x, y, held, at)) = touch {
            if held || at.elapsed().as_secs_f32() < 1.4 {
                target = ((x / window.0 * 2.0 - 1.0).clamp(-1.0, 1.0), (y / window.1 * 2.6 - 1.0).clamp(-1.0, 1.0));
            }
            down = held;
            if held && !self.down && y < window.1 * 0.45 { self.blink = 1.0; self.react = 1.0; }
        }
        self.down = down;
        // Dibuat mengikuti waktu, supaya kecepatannya sama di 30 maupun 120 fps.
        let frames = (dt * 60.0).min(6.0);
        let k = 1.0 - 0.93_f32.powf(frames);
        self.look.0 += (target.0 - self.look.0) * k;
        self.look.1 += (target.1 - self.look.1) * k;
        self.react *= 0.965_f32.powf(frames);
        self.blink *= 0.8_f32.powf(frames);
        if t > self.next {
            self.start = t;
            self.next = t + if self.random() < 0.22 { 1.5 } else { 2.7 + self.random() * 3.4 };
        }
        let k = (t - self.start) / 0.26;
        let auto = if (0.0..=1.0).contains(&k) { (k * std::f32::consts::PI).sin().max(0.0).powf(0.7) } else { 0.0 };
        (self.blink.max(auto), self.react.min(1.2))
    }
}

unsafe fn shader(gl: &glow::Context, p: glow::Program, kind: u32, src: &str) -> Result<(), String> {
    unsafe {
        let s = gl.create_shader(kind)?;
        gl.shader_source(s, src);
        gl.compile_shader(s);
        if !gl.get_shader_compile_status(s) { return Err(gl.get_shader_info_log(s)); }
        gl.attach_shader(p, s);
        gl.delete_shader(s);
        Ok(())
    }
}
unsafe fn texture(gl: &glow::Context, w: u32, h: u32, data: Option<&[u8]>) -> Result<glow::Texture, String> {
    unsafe {
        let t = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(t));
        for (k, v) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
        }
        gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA as i32, w as i32, h as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(data));
        Ok(t)
    }
}

/// Simpan lalu kembalikan setelan GL yang kita ubah, supaya gambar Slint tidak rusak.
struct Saved { program: i32, fbo: i32, vbo: i32, vao: i32, unit: i32, tex0: i32, sampler: i32, pbo: i32, viewport: [i32; 4], align: i32, flags: [(u32, bool); 5] }
unsafe fn save(gl: &glow::Context) -> Saved {
    unsafe {
        let unit = gl.get_parameter_i32(glow::ACTIVE_TEXTURE);
        gl.active_texture(glow::TEXTURE0);
        let mut viewport = [0; 4];
        gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
        Saved {
            program: gl.get_parameter_i32(glow::CURRENT_PROGRAM),
            fbo: gl.get_parameter_i32(glow::FRAMEBUFFER_BINDING),
            vbo: gl.get_parameter_i32(glow::ARRAY_BUFFER_BINDING),
            vao: gl.get_parameter_i32(glow::VERTEX_ARRAY_BINDING),
            unit,
            tex0: gl.get_parameter_i32(glow::TEXTURE_BINDING_2D),
            sampler: gl.get_parameter_i32(glow::SAMPLER_BINDING),
            pbo: gl.get_parameter_i32(glow::PIXEL_UNPACK_BUFFER_BINDING),
            viewport,
            align: gl.get_parameter_i32(glow::UNPACK_ALIGNMENT),
            flags: [glow::BLEND, glow::SCISSOR_TEST, glow::STENCIL_TEST, glow::DEPTH_TEST, glow::CULL_FACE].map(|f| (f, gl.is_enabled(f))),
        }
    }
}
unsafe fn restore(gl: &glow::Context, s: Saved) {
    fn id(v: i32) -> Option<std::num::NonZeroU32> { std::num::NonZeroU32::new(v as u32) }
    unsafe {
        gl.use_program(id(s.program).map(glow::NativeProgram));
        gl.bind_framebuffer(glow::FRAMEBUFFER, id(s.fbo).map(glow::NativeFramebuffer));
        gl.bind_vertex_array(id(s.vao).map(glow::NativeVertexArray));
        gl.bind_buffer(glow::ARRAY_BUFFER, id(s.vbo).map(glow::NativeBuffer));
        gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, id(s.pbo).map(glow::NativeBuffer));
        gl.bind_texture(glow::TEXTURE_2D, id(s.tex0).map(glow::NativeTexture));
        gl.bind_sampler(0, id(s.sampler).map(glow::NativeSampler));
        gl.active_texture(s.unit as u32);
        gl.viewport(s.viewport[0], s.viewport[1], s.viewport[2], s.viewport[3]);
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, s.align);
        for (flag, on) in s.flags { if on { gl.enable(flag) } else { gl.disable(flag) } }
    }
}

impl Gl {
    unsafe fn new(gl: glow::Context) -> Result<Gl, String> {
        unsafe {
            let saved = save(&gl);
            let program = gl.create_program()?;
            shader(&gl, program, glow::VERTEX_SHADER, VS)?;
            shader(&gl, program, glow::FRAGMENT_SHADER, FS)?;
            gl.bind_attrib_location(program, 0, "a");
            gl.link_program(program);
            if !gl.get_program_link_status(program) { return Err(gl.get_program_info_log(program)); }
            let vao = gl.create_vertex_array()?;
            let vbo = gl.create_buffer()?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            let quad: Vec<u8> = [-1.0f32, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0].iter().flat_map(|f| f.to_ne_bytes()).collect();
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &quad, glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 0, 0);
            let mut pixels = self::art().ok_or("gambar rusak")?.into_raw();
            for p in pixels.chunks_exact_mut(4) {
                let a = p[3] as u16;
                for c in &mut p[..3] { *c = ((*c as u16 * a) / 255) as u8; }
            }
            gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, None);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            let art = texture(&gl, W, H, Some(&pixels))?;
            let u = ["t", "b", "g", "L", "V"].map(|n| gl.get_uniform_location(program, n));
            restore(&gl, saved);
            Ok(Gl { gl, program, vao, vbo, art, u, targets: [None, None] })
        }
    }

    /// Gambar satu bingkai ke slot (0 = beranda, 1 = banner). `view` dalam koordinat gambar.
    unsafe fn draw(&mut self, slot: usize, size: (u32, u32), view: [f32; 4], t: f32, b: f32, g: f32, look: (f32, f32)) -> Option<slint::Image> {
        unsafe {
            let gl = &self.gl;
            let saved = save(gl);
            if self.targets[slot].as_ref().is_none_or(|x| x.size != size) {
                if let Some(old) = self.targets[slot].take() {
                    for t in old.tex { gl.delete_texture(t); }
                    gl.delete_framebuffer(old.fbo);
                }
                gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, None);
                let made = (texture(gl, size.0, size.1, None), texture(gl, size.0, size.1, None), gl.create_framebuffer());
                if let (Ok(a), Ok(c), Ok(fbo)) = made { self.targets[slot] = Some(Target { tex: [a, c], fbo, size, next: 0 }); }
            }
            let Some(target) = self.targets[slot].as_mut() else { restore(gl, saved); return None };
            let tex = target.tex[target.next];
            target.next ^= 1;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
            for f in saved.flags { gl.disable(f.0); }
            gl.viewport(0, 0, size.0 as i32, size.1 as i32);
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_sampler(0, None);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.art));
            gl.uniform_1_f32(self.u[0].as_ref(), t);
            gl.uniform_1_f32(self.u[1].as_ref(), b);
            gl.uniform_1_f32(self.u[2].as_ref(), g);
            gl.uniform_2_f32(self.u[3].as_ref(), look.0, look.1);
            gl.uniform_4_f32(self.u[4].as_ref(), view[0], view[1], view[2], view[3]);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            restore(gl, saved);
            Some(BorrowedOpenGLTextureBuilder::new_gl_2d_rgba_texture(tex.0, [size.0, size.1].into()).build())
        }
    }

    unsafe fn free(self) {
        unsafe {
            self.gl.delete_program(self.program);
            self.gl.delete_vertex_array(self.vao);
            self.gl.delete_buffer(self.vbo);
            self.gl.delete_texture(self.art);
            for t in self.targets.into_iter().flatten() {
                for x in t.tex { self.gl.delete_texture(x); }
                self.gl.delete_framebuffer(t.fbo);
            }
        }
    }
}

/// Ukuran tekstur (px) dan bagian gambar yang tampil, untuk kotak selebar `w` x `h` logis.
fn frame(w: f32, h: f32, scale: f32, crop_x: f32, crop_w: f32, top: f32) -> ((u32, u32), [f32; 4]) {
    // Dibatasi 600 px supaya GPU lemah punya sisa tenaga untuk animasi UI.
    let px = (w * scale).min(600.0).max(16.0);
    let size = (px.round() as u32, (px * h / w).round().max(16.0) as u32);
    (size, [crop_x, top, crop_w, crop_w * h / w])
}

/// Karakter digambar 30 kali per detik; animasi UI tetap mengikuti refresh layar.
/// Timer yang dikembalikan harus disimpan selama UI hidup.
#[must_use]
pub fn attach(ui: &App) -> slint::Timer {
    ui.set_hero(still());
    ui.set_banner(still());
    let weak = ui.as_weak();
    let born = Instant::now();
    let mut last = born;
    let mut state: Option<Gl> = None;
    let mut motion = Motion { next: 2.0, start: -9.0, seed: 7, ..Default::default() };
    let drawn = ui.window().set_rendering_notifier(move |stage, api| match stage {
        RenderingState::RenderingSetup => {
            let GraphicsAPI::NativeOpenGL { get_proc_address } = api else { return };
            // Penunjuk fungsi diberikan Slint untuk konteks GL yang sedang aktif.
            state = unsafe {
                let gl = glow::Context::from_loader_function_cstr(|s| get_proc_address(s));
                Gl::new(gl).map_err(|e| eprintln!("karakter: {e}")).ok()
            };
        }
        RenderingState::BeforeRendering => {
            let (Some(gl), Some(ui)) = (state.as_mut(), weak.upgrade()) else { return };
            let now = Instant::now();
            let (t, dt) = ((now - born).as_secs_f32(), (now - last).as_secs_f32());
            // Bingkai tambahan (geser, tombol) memakai gambar terakhir.
            if dt < 0.028 { return; }
            last = now;
            let scale = ui.window().scale_factor();
            let win = ui.window().size().to_logical(scale);
            let (b, g) = motion.step(t, dt, (win.width.max(1.0), win.height.max(1.0)));
            let home = !ui.get_entered() || ui.get_tab() == 0 || ui.get_sliding();
            // Selagi halaman bergeser gambar ditahan, kecuali slotnya belum pernah digambar.
            let hold = |slot: usize, gl: &Gl| ui.get_sliding() && gl.targets[slot].is_some();
            if home && !hold(0, gl) {
                let (size, view) = frame(win.width, ui.get_hero_h(), scale, 100.0, 660.0, -26.0);
                if let Some(img) = unsafe { gl.draw(0, size, view, t, b, g, motion.look) } { ui.set_hero(img); }
            }
            if ui.get_entered() && (ui.get_tab() != 0 || ui.get_sliding()) && !hold(1, gl) {
                let (size, view) = frame(win.width, ui.get_banner_h(), scale, 150.0, 560.0, 6.0);
                if let Some(img) = unsafe { gl.draw(1, size, view, t, b, g, motion.look) } { ui.set_banner(img); }
            }
        }
        RenderingState::RenderingTeardown => {
            if let Some(gl) = state.take() { unsafe { gl.free() } }
        }
        _ => {}
    });
    let timer = slint::Timer::default();
    if drawn.is_ok() {
        let weak = ui.as_weak();
        timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(33), move || {
            // Saat sheet terbuka karakter tertutup, tidak perlu digambar.
            if let Some(ui) = weak.upgrade() { if ui.get_sheet() == 0 { ui.window().request_redraw(); } }
        });
    }
    timer
}
