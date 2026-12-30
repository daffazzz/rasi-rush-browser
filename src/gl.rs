//! Menempelkan lapisan bilah alat (bitmap ARGB) ke jendela lewat OpenGL.
use glow::HasContext;
pub struct Lapis { prog: glow::Program, vao: glow::VertexArray, tex: glow::Texture, size: (i32, i32), u: Option<glow::UniformLocation> }
impl Lapis {
    pub fn new(gl: &glow::Context) -> Result<Lapis, String> { unsafe {
        let es = gl.version().is_embedded; let v = if es { "#version 300 es\nprecision highp float;\n" } else { "#version 150\n" };
        let prog = gl.create_program()?;
        for (k, s) in [(glow::VERTEX_SHADER, "uniform vec4 r;out vec2 t;void main(){vec2 p=vec2(float(gl_VertexID&1),float(gl_VertexID>>1));t=p;gl_Position=vec4(mix(r.x,r.z,p.x),mix(r.y,r.w,p.y),0.0,1.0);}"), (glow::FRAGMENT_SHADER, "in vec2 t;out vec4 o;uniform sampler2D s;void main(){o=texture(s,t).bgra;}")] {
            let sh = gl.create_shader(k)?; gl.shader_source(sh, &format!("{v}{s}")); gl.compile_shader(sh); if !gl.get_shader_compile_status(sh) { return Err(gl.get_shader_info_log(sh)); } gl.attach_shader(prog, sh); gl.delete_shader(sh);
        }
        gl.link_program(prog); if !gl.get_program_link_status(prog) { return Err(gl.get_program_info_log(prog)); }
        let u = gl.get_uniform_location(prog, "r"); let vao = gl.create_vertex_array()?; let tex = gl.create_texture()?; Ok(Lapis { prog, vao, tex, size: (0, 0), u })
    } }
    /// Unggah bitmap dengan lebar `w` dan tinggi `h` piksel.
    pub fn isi(&mut self, gl: &glow::Context, w: i32, h: i32, px: &[u32]) { unsafe {
        let b = std::slice::from_raw_parts(px.as_ptr() as *const u8, px.len() * 4); gl.active_texture(glow::TEXTURE0); gl.bind_texture(glow::TEXTURE_2D, Some(self.tex)); gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, None); gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4); gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
        if self.size == (w, h) { gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, w, h, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(b))); } else { self.size = (w, h); gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w, h, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(b))); for (k, v) in [(glow::TEXTURE_MIN_FILTER, glow::NEAREST), (glow::TEXTURE_MAG_FILTER, glow::NEAREST), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] { gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32); } }
        gl.bind_texture(glow::TEXTURE_2D, None);
    } }
    /// Gambar lapisan di tepi atas jendela berukuran `w` x `h`.
    pub fn gambar(&self, gl: &glow::Context, w: i32, h: i32) { unsafe {
        if self.size.0 == 0 { return; } gl.viewport(0, 0, w, h); gl.disable(glow::SCISSOR_TEST); gl.disable(glow::DEPTH_TEST); gl.disable(glow::CULL_FACE); gl.enable(glow::BLEND); gl.blend_equation(glow::FUNC_ADD); gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA); gl.color_mask(true, true, true, true);
        gl.use_program(Some(self.prog)); let (rw, rh) = (self.size.0 as f32 / w as f32 * 2.0, self.size.1 as f32 / h as f32 * 2.0); gl.uniform_4_f32(self.u.as_ref(), -1.0, 1.0, -1.0 + rw, 1.0 - rh);
        gl.active_texture(glow::TEXTURE0); gl.bind_sampler(0, None); gl.bind_texture(glow::TEXTURE_2D, Some(self.tex)); gl.bind_vertex_array(Some(self.vao)); gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4); gl.bind_vertex_array(None); gl.bind_texture(glow::TEXTURE_2D, None); gl.use_program(None); gl.disable(glow::BLEND);
    } }
}
