//! Pelukis perangkat lunak untuk bilah alat, menu, dan dialog.
use crate::prim::*;
use crate::text::{Glyph, Raster};

pub struct Img { pub w: u32, pub h: u32, pub px: Vec<u32>, pub opaque: bool } // ARGB premultiplied

impl Img {
    pub fn from_rgba(w: u32, h: u32, d: &[u8]) -> Img {
        let mut opaque = true;
        let px = d.chunks_exact(4).map(|c| { let a = c[3] as u32; if a != 255 { opaque = false; } let m = |v: u8| (v as u32 * a + 127) / 255; a << 24 | m(c[0]) << 16 | m(c[1]) << 8 | m(c[2]) }).collect();
        Img { w, h, px, opaque }
    }
    pub fn from_pixmap(p: &resvg::tiny_skia::Pixmap) -> Img { Img { w: p.width(), h: p.height(), px: p.data().chunks_exact(4).map(|c| (c[3] as u32) << 24 | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32).collect(), opaque: false } }
    pub fn decode(bytes: &[u8], hint: (f32, f32)) -> Option<Img> {
        let head = &bytes[..bytes.len().min(600)]; let txt = String::from_utf8_lossy(head);
        if txt.trim_start_matches('\u{feff}').trim_start().starts_with('<') && (txt.contains("<svg") || txt.contains("<?xml") || txt.contains("<!--") || txt.contains("<!DOCTYPE svg")) { return svg(&String::from_utf8_lossy(bytes), hint); }
        let mut r = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
        let mut lim = image::Limits::default(); lim.max_image_width = Some(16000); lim.max_image_height = Some(16000); lim.max_alloc = Some(400 << 20); r.limits(lim);
        let i = r.decode().ok()?.into_rgba8(); Some(Img::from_rgba(i.width(), i.height(), i.as_raw()))
    }
}

/// Render SVG menjadi bitmap; `size` (0,0) berarti ukuran alami.
pub fn svg(src: &str, size: (f32, f32)) -> Option<Img> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(src.as_bytes(), &usvg::Options::default()).ok()?;
    let s = tree.size(); let (w, h) = if size.0 > 0.0 && size.1 > 0.0 { size } else { (s.width(), s.height()) };
    let (pw, ph) = ((w.ceil() as u32).clamp(1, 4096), (h.ceil() as u32).clamp(1, 4096));
    let mut pm = tiny_skia::Pixmap::new(pw, ph)?;
    let k = (pw as f32 / s.width()).min(ph as f32 / s.height());
    let t = tiny_skia::Transform::from_row(k, 0.0, 0.0, k, (pw as f32 - s.width() * k) / 2.0, (ph as f32 - s.height() * k) / 2.0);
    resvg::render(&tree, t, &mut pm.as_mut());
    Some(Img::from_pixmap(&pm))
}

/// Jari-jari sudut: empat nilai horizontal, lalu empat vertikal.
pub type Rad = [f32; 8];
pub struct Canvas { pub w: i32, pub h: i32, pub px: Vec<u32> }
#[derive(Clone, Copy, Debug)]
pub struct IR { x0: i32, y0: i32, x1: i32, y1: i32 }
impl IR { fn inter(self, o: IR) -> IR { IR { x0: self.x0.max(o.x0), y0: self.y0.max(o.y0), x1: self.x1.min(o.x1), y1: self.y1.min(o.y1) } } fn empty(&self) -> bool { self.x0 >= self.x1 || self.y0 >= self.y1 } }

#[inline(always)] pub fn scale_px(p: u32, a: u32) -> u32 { let rb = ((p & 0xff00ff) * a + 0x800080) >> 8 & 0xff00ff; let ag = ((p >> 8 & 0xff00ff) * a + 0x800080) & 0xff00ff00; rb | ag }
#[inline(always)] pub fn lerp(a: u32, b: u32, t: u32) -> u32 { let rb = ((a & 0xff00ff) * (256 - t) + (b & 0xff00ff) * t) >> 8 & 0xff00ff; let ag = ((a >> 8 & 0xff00ff) * (256 - t) + (b >> 8 & 0xff00ff) * t) & 0xff00ff00; rb | ag }
#[inline(always)] pub fn over(d: u32, s: u32) -> u32 { let a = s >> 24; if a == 255 { return s; } if a == 0 { return d; } s.wrapping_add(scale_px(d, 256 - a - (a >> 7))) }
pub fn pm(c: Color) -> u32 { let a = c.3 as u32; let m = |v: u8| (v as u32 * a + 127) / 255; a << 24 | m(c.0) << 16 | m(c.1) << 8 | m(c.2) }

#[derive(Clone, Copy)]
struct RR { x0: f32, y0: f32, x1: f32, y1: f32, r: Rad }
impl RR {
    fn cov(&self, x: f32, y: f32) -> f32 {
        // cakupan perkiraan memakai jarak bertanda ke persegi membulat
        let (cx, cy) = ((self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0);
        let r = if x < cx { if y < cy { self.r[0] } else { self.r[3] } } else if y < cy { self.r[1] } else { self.r[2] };
        let (dx, dy) = ((self.x0 - x).max(x - self.x1), (self.y0 - y).max(y - self.y1));
        let ry = if x < cx { if y < cy { self.r[4] } else { self.r[7] } } else if y < cy { self.r[5] } else { self.r[6] };
        if r <= 0.0 || ry <= 0.0 { return ((0.5 - dx).clamp(0.0, 1.0)) * ((0.5 - dy).clamp(0.0, 1.0)); }
        let (qx, qy) = (dx + r, dy + ry);
        if (r - ry).abs() > 0.5 { // sudut elips
            if qx <= 0.0 || qy <= 0.0 { return ((0.5 - dx).clamp(0.0, 1.0)) * ((0.5 - dy).clamp(0.0, 1.0)); }
            let k0 = (qx / r).hypot(qy / ry); let k1 = (qx / (r * r)).hypot(qy / (ry * ry)); return (0.5 - k0 * (k0 - 1.0) / k1.max(1e-6)).clamp(0.0, 1.0);
        }
        let d = qx.max(qy).min(0.0) + (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() - r;
        (0.5 - d).clamp(0.0, 1.0)
    }
}

pub struct Painter<'a> { pub cv: Canvas, clip: Vec<(IR, Option<RR>)>, pub ras: &'a mut Raster, scale: f32, dx: f32, dy: f32 }

/// Sudut tunggal boleh melebihi setengah sisi selama tetangganya tidak bertabrakan.
fn m0(r: &Rad, i: usize, side: f32, s: f32) -> f32 { let n = [1, 0, 3, 2, 7, 6, 5, 4][i]; (side - r[n] * s).max(0.0) }

impl<'a> Painter<'a> {
    pub fn new(w: i32, h: i32, bg: u32, ras: &'a mut Raster, scale: f32) -> Self { let full = IR { x0: 0, y0: 0, x1: w, y1: h }; Painter { cv: Canvas { w, h, px: vec![bg; (w.max(0) * h.max(0)) as usize] }, clip: vec![(full, None)], ras, scale, dx: 0.0, dy: 0.0 } }
    fn cur(&self) -> IR { self.clip.last().unwrap().0 }
    fn rounded(&self) -> Vec<RR> { self.clip.iter().filter_map(|c| c.1).collect() }
    fn rr(&self, r: &Rect, rad: &Rad) -> RR {
        let s = self.scale; let (x0, y0, x1, y1) = ((r.x + self.dx) * s, (r.y + self.dy) * s, (r.x + r.w + self.dx) * s, (r.y + r.h + self.dy) * s);
        let plain = rad.iter().all(|r| *r <= 0.0);
        // tepi lurus dibulatkan ke piksel supaya garis 1px tetap tajam
        let q = |v: f32| v.round();
        let (x0, y0, mut x1, mut y1) = (q(x0), q(y0), q(x1), q(y1)); if plain { if r.w > 0.0 && x1 == x0 { x1 += 1.0; } if r.h > 0.0 && y1 == y0 { y1 += 1.0; } }
        let (mx, my) = (((x1 - x0) / 2.0).max(0.0), ((y1 - y0) / 2.0).max(0.0)); let mut r = rad.map(|r| r * s); for i in 0..4 { r[i] = r[i].min(mx.max(m0(rad, i, x1 - x0, s))); r[i + 4] = r[i + 4].min(my.max(m0(rad, i + 4, y1 - y0, s))); } RR { x0, y0, x1, y1, r }
    }
    fn bounds(r: &RR) -> IR { IR { x0: r.x0.floor() as i32, y0: r.y0.floor() as i32, x1: r.x1.ceil() as i32, y1: r.y1.ceil() as i32 } }
    fn fill_with(&mut self, rr: RR, mut f: impl FnMut(i32, i32) -> u32) {
        let b = Self::bounds(&rr).inter(self.cur()); if b.empty() { return; }
        let clips = self.rounded(); let maxr = rr.r.iter().cloned().fold(0.0, f32::max); let plain = maxr <= 0.0 && clips.is_empty();
        for y in b.y0..b.y1 {
            let row = (y * self.cv.w) as usize; let yc = y as f32 + 0.5; let inner = yc > rr.y0 + maxr && yc < rr.y1 - maxr;
            for x in b.x0..b.x1 {
                let mut p = f(x, y); if p >> 24 == 0 { continue; }
                if !plain {
                    let xc = x as f32 + 0.5; let mut a = if inner || maxr <= 0.0 || (xc > rr.x0 + maxr && xc < rr.x1 - maxr) { 1.0 } else { rr.cov(xc, yc) };
                    for c in &clips { if a > 0.0 { a *= c.cov(xc, yc); } }
                    if a <= 0.0 { continue; } if a < 1.0 { p = scale_px(p, (a * 256.0) as u32); }
                }
                let d = &mut self.cv.px[row + x as usize]; *d = over(*d, p);
            }
        }
    }
    pub fn rect(&mut self, r: &Rect, c: Color, rad: &Rad) {
        if c.3 == 0 { return; } let p = pm(c); let rr = self.rr(r, rad);
        if c.3 == 255 && rad.iter().all(|r| *r <= 0.0) && self.clip.iter().all(|c| c.1.is_none()) { let b = Self::bounds(&rr).inter(self.cur()); if b.empty() { return; } for y in b.y0..b.y1 { let o = (y * self.cv.w) as usize; self.cv.px[o + b.x0 as usize..o + b.x1 as usize].fill(p); } return; }
        self.fill_with(rr, |_, _| p);
    }
    fn border(&mut self, r: &Rect, w: &[f32; 4], c: &[Color; 4], s: &[BorderStyle; 4], rad: &Rad) {
        let out = self.rr(r, rad); let sc = self.scale; let bw = w.map(|v| if v > 0.0 { (v * sc).round().max(1.0) } else { 0.0 });
        let same = (1..4).all(|i| c[i] == c[0] && s[i] == s[0] && w[i] > 0.0) && w[0] > 0.0; let round = rad.iter().any(|r| *r > 0.0);
        let shade = |c: Color, dark: bool| if dark { Color((c.0 as f32 * 0.6) as u8, (c.1 as f32 * 0.6) as u8, (c.2 as f32 * 0.6) as u8, c.3) } else { c };
        let col = |i: usize| match s[i] { BorderStyle::Inset | BorderStyle::Groove => shade(c[i], i == 0 || i == 3), BorderStyle::Outset | BorderStyle::Ridge => shade(c[i], i == 1 || i == 2), _ => c[i] };
        if round || (same && matches!(s[0], BorderStyle::Solid)) {
            let inn = RR { x0: out.x0 + bw[3], y0: out.y0 + bw[0], x1: out.x1 - bw[1], y1: out.y1 - bw[2], r: [out.r[0] - bw[3], out.r[1] - bw[1], out.r[2] - bw[1], out.r[3] - bw[3], out.r[4] - bw[0], out.r[5] - bw[0], out.r[6] - bw[2], out.r[7] - bw[2]].map(|v| v.max(0.0)) };
            let cs: Vec<Color> = (0..4).map(|i| if w[i] > 0.0 { col(i) } else { CLEAR }).collect(); let ps: Vec<u32> = cs.iter().map(|c| pm(*c)).collect(); let hollow = inn.x1 > inn.x0 && inn.y1 > inn.y0;
            let m = inn.r.iter().chain(out.r.iter()).cloned().fold(0.0, f32::max);
            let (ix0, iy0, ix1, iy1) = (inn.x0 + m, inn.y0, inn.x1 - m, inn.y1);
            self.fill_with(out, |x, y| {
                let (xc, yc) = (x as f32 + 0.5, y as f32 + 0.5);
                if hollow && ((xc > ix0 && xc < ix1 && yc > iy0 && yc < iy1) || (xc > inn.x0 && xc < inn.x1 && yc > inn.y0 + m && yc < inn.y1 - m)) { return 0; }
                let a = if hollow { 1.0 - inn.cov(xc, yc) } else { 1.0 }; if a <= 0.0 { return 0; }
                let i = if same { 0 } else { let d = [(yc - out.y0) / bw[0].max(0.01), (out.x1 - xc) / bw[1].max(0.01), (out.y1 - yc) / bw[2].max(0.01), (xc - out.x0) / bw[3].max(0.01)]; let mut k = 0; for j in 1..4 { if d[j] < d[k] { k = j; } } k };
                if a >= 1.0 { ps[i] } else { scale_px(ps[i], (a * 256.0) as u32) }
            });
            return;
        }
        for i in 0..4 {
            if bw[i] <= 0.0 || c[i].3 == 0 { continue; } let col = pm(col(i));
            let (x0, y0, x1, y1) = match i { 0 => (out.x0, out.y0, out.x1, out.y0 + bw[0]), 1 => (out.x1 - bw[1], out.y0, out.x1, out.y1), 2 => (out.x0, out.y1 - bw[2], out.x1, out.y1), _ => (out.x0, out.y0, out.x0 + bw[3], out.y1) };
            let rr = RR { x0, y0, x1, y1, r: [0.0; 8] }; let (st, th) = (s[i], bw[i]); let hor = i % 2 == 0; let (sx, sy) = (x0, y0);
            let o = out; let bwc = bw;
            self.fill_with(rr, move |x, y| {
                let (xc, yc) = (x as f32 + 0.5, y as f32 + 0.5);
                // sudut miring antara sisi yang berdekatan
                let a = if hor { (xc - o.x0) / bwc[3].max(0.01) } else { (yc - o.y0) / bwc[0].max(0.01) }; let z = if hor { (o.x1 - xc) / bwc[1].max(0.01) } else { (o.y1 - yc) / bwc[2].max(0.01) };
                let me = match i { 0 => (yc - o.y0) / th, 1 => (o.x1 - xc) / th, 2 => (o.y1 - yc) / th, _ => (xc - o.x0) / th };
                if (a < me && (if hor { bwc[3] } else { bwc[0] }) > 0.0) || (z < me && (if hor { bwc[1] } else { bwc[2] }) > 0.0) { return 0; }
                let t = if hor { xc - sx } else { yc - sy };
                match st { BorderStyle::Dashed => if (t / (th * 3.0)) as i32 % 2 == 1 { return 0; }, BorderStyle::Dotted => if (t / th) as i32 % 2 == 1 { return 0; }, BorderStyle::Double if th >= 3.0 => { if me > 0.34 && me < 0.67 { return 0; } } _ => {} }
                col
            });
        }
    }
    fn shadow(&mut self, r: &Rect, rad: &Rad, s: &Shadow) {
        let k = self.scale; let c = s.color; if c.3 == 0 { return; } let sig = (s.blur * k / 2.0).max(0.01);
        let full = self.rr(r, rad);
        if s.inset {
            let sp = s.spread * k; let h = RR { x0: full.x0 + s.x * k + sp, y0: full.y0 + s.y * k + sp, x1: full.x1 + s.x * k - sp, y1: full.y1 + s.y * k - sp, r: full.r };
            self.fill_with(full, |x, y| { let a = 1.0 - soft(&h, x as f32 + 0.5, y as f32 + 0.5, sig); if a <= 0.004 { 0 } else { pm(Color(c.0, c.1, c.2, (c.3 as f32 * a) as u8)) } }); return;
        }
        let sp = s.spread * k; let b = RR { x0: full.x0 + s.x * k - sp, y0: full.y0 + s.y * k - sp, x1: full.x1 + s.x * k + sp, y1: full.y1 + s.y * k + sp, r: full.r.map(|r| if r > 0.0 { (r + sp).max(0.0) } else { 0.0 }) };
        let e = (sig * 3.0).ceil(); let area = RR { x0: b.x0 - e, y0: b.y0 - e, x1: b.x1 + e, y1: b.y1 + e, r: [0.0; 8] };
        let m = full.r.iter().cloned().fold(0.0, f32::max);
        self.fill_with(area, |x, y| {
            let (xc, yc) = (x as f32 + 0.5, y as f32 + 0.5);
            if xc > full.x0 + m && xc < full.x1 - m && yc > full.y0 && yc < full.y1 { return 0; }
            let hole = full.cov(xc, yc); if hole >= 1.0 { return 0; }
            let a = soft(&b, xc, yc, sig) * (1.0 - hole); if a <= 0.004 { 0 } else { pm(Color(c.0, c.1, c.2, (c.3 as f32 * a) as u8)) }
        });
    }
    fn image(&mut self, clip: &Rect, rad: &Rad, tile: &Rect, rep: (bool, bool), img: &Img, tint: Option<Color>) {
        if img.w == 0 || img.h == 0 || tile.w <= 0.0 || tile.h <= 0.0 { return; }
        let k = self.scale; let (tx, ty) = (((tile.x + self.dx) * k).round(), ((tile.y + self.dy) * k).round()); let (tw, th) = ((tile.w * k).max(1.0), (tile.h * k).max(1.0)); let (tw, th) = (if (tw - tw.round()).abs() < 0.6 { tw.round() } else { tw }, if (th - th.round()).abs() < 0.6 { th.round() } else { th });
        let (sx, sy) = (img.w as f32 / tw, img.h as f32 / th); let (iw, ih) = (img.w as i32, img.h as i32); let cr = self.rr(clip, rad); let px = &img.px; let tint = tint.map(pm);
        let exact = (sx - 1.0).abs() < 0.001 && (sy - 1.0).abs() < 0.001;
        let get = |x: i32, y: i32| px[(y.clamp(0, ih - 1) * iw + x.clamp(0, iw - 1)) as usize];
        self.fill_with(cr, |x, y| {
            let (mut u, mut v) = (x as f32 + 0.5 - tx, y as f32 + 0.5 - ty);
            if u < 0.0 || u >= tw { if rep.0 { u = u.rem_euclid(tw) } else { return 0; } } if v < 0.0 || v >= th { if rep.1 { v = v.rem_euclid(th) } else { return 0; } }
            let p = if exact { get(u as i32, v as i32) } else if sx > 1.5 || sy > 1.5 {
                // perata kotak untuk pengecilan
                let (x0, x1) = (((u - 0.5) * sx) as i32, (((u + 0.5) * sx).ceil() as i32)); let (y0, y1) = (((v - 0.5) * sy) as i32, (((v + 0.5) * sy).ceil() as i32));
                let (stx, sty) = (((x1 - x0) / 4).max(1), ((y1 - y0) / 4).max(1)); let (mut a, mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32, 0u32); let mut yy = y0.max(0);
                while yy < y1.max(y0 + 1) { let mut xx = x0.max(0); while xx < x1.max(x0 + 1) { let p = get(xx, yy); a += p >> 24; r += p >> 16 & 255; g += p >> 8 & 255; b += p & 255; n += 1; xx += stx; } yy += sty; }
                let n = n.max(1); (a / n) << 24 | (r / n) << 16 | (g / n) << 8 | b / n
            } else {
                let (fx, fy) = (u * sx - 0.5, v * sy - 0.5); let (x0, y0) = (fx.floor(), fy.floor()); let (ax, ay) = (((fx - x0) * 256.0) as u32, ((fy - y0) * 256.0) as u32); let (x0, y0) = (x0 as i32, y0 as i32);
                let mix = lerp; mix(mix(get(x0, y0), get(x0 + 1, y0), ax), mix(get(x0, y0 + 1), get(x0 + 1, y0 + 1), ax), ay)
            };
            match tint { Some(t) => scale_px(t, (p >> 24) + (p >> 31)), None => p }
        });
    }
    pub fn draw(&mut self, r: &Rect, i: &Img, tint: Option<Color>, rad: f32) { self.image(r, &[rad; 8], r, (false, false), i, tint); }
    pub fn frame(&mut self, r: &Rect, w: f32, c: Color, rad: f32) { self.border(r, &[w; 4], &[c; 4], &[BorderStyle::Solid; 4], &[rad; 8]); }
    pub fn drop_shadow(&mut self, r: &Rect, rad: f32) { self.shadow(r, &[rad; 8], &Shadow { x: 0.0, y: 6.0, blur: 24.0, spread: 0.0, color: Color(10, 40, 36, 70), inset: false }); }
    pub fn clip_in(&mut self, r: &Rect) { self.push_clip(r, &[0.0; 8]); }
    pub fn clip_out(&mut self) { if self.clip.len() > 1 { self.clip.pop(); } }
    /// Salin bitmap jadi (koordinat piksel) ke kanvas.
    pub fn blit(&mut self, x0: i32, y0: i32, w: i32, h: i32, px: &[u32]) { let c = self.cur(); for y in 0..h { let yy = y0 + y; if yy < c.y0 || yy >= c.y1 { continue; } let (a, z) = (c.x0.max(x0), c.x1.min(x0 + w)); if a >= z { continue; } let o = (yy * self.cv.w) as usize; let s = (y * w) as usize; self.cv.px[o + a as usize..o + z as usize].copy_from_slice(&px[s + (a - x0) as usize..s + (z - x0) as usize]); } }
    pub fn text(&mut self, x: f32, y: f32, size: f32, g: &[Glyph], c: Color) {
        let k = self.scale; let (bx, by) = ((x + self.dx) * k, ((y + self.dy) * k).round()); let cl = self.cur(); let sz = size * k;
        if by + sz < cl.y0 as f32 || by - sz * 1.5 > cl.y1 as f32 || c.3 == 0 { return; }
        let clips = self.rounded(); let p = pm(c);
        for gl in g {
            let gx = bx + gl.x * k; if gx > cl.x1 as f32 + sz || gx + sz * 3.0 < cl.x0 as f32 { continue; }
            let ix = gx.floor(); let Some(b) = self.ras.get(gl, sz, gx - ix) else { continue };
            let (x0, y0) = (ix as i32 + b.left, by as i32 - b.top); let r = IR { x0, y0, x1: x0 + b.w as i32, y1: y0 + b.h as i32 }.inter(cl); if r.empty() { continue; }
            for yy in r.y0..r.y1 {
                let o = ((yy - y0) * b.w as i32) as usize; let row = (yy * self.cv.w) as usize;
                for xx in r.x0..r.x1 {
                    let i = o + (xx - x0) as usize;
                    let mut s = if b.color { let q = &b.data[i * 4..i * 4 + 4]; pm(Color(q[0], q[1], q[2], q[3])) } else { let a = b.data[i] as u32; if a == 0 { continue; } scale_px(p, a + (a >> 7)) };
                    for c in &clips { let a = c.cov(xx as f32 + 0.5, yy as f32 + 0.5); if a < 1.0 { s = scale_px(s, (a * 256.0) as u32); } }
                    let d = &mut self.cv.px[row + xx as usize]; *d = over(*d, s);
                }
            }
        }
    }
    fn push_clip(&mut self, r: &Rect, rad: &Rad) { let rr = self.rr(r, rad); let b = Self::bounds(&rr).inter(self.cur()); self.clip.push((b, if rad.iter().any(|r| *r > 0.0) { Some(rr) } else { None })); }
    /// Kosongkan area supaya halaman di bawahnya terlihat.
    pub fn erase(&mut self, r: &Rect) { let b = Self::bounds(&self.rr(r, &[0.0; 8])).inter(self.cur()); if b.empty() { return; } for y in b.y0..b.y1 { let o = (y * self.cv.w) as usize; self.cv.px[o + b.x0 as usize..o + b.x1 as usize].fill(0); } }
}

fn erf(x: f32) -> f32 { let s = x.signum(); let x = x.abs(); let t = 1.0 + (0.278393 + (0.230389 + 0.078108 * x * x) * x) * x; s - s / (t * t * t * t) }
/// Persegi (membulat) yang dikaburkan Gauss.
fn soft(b: &RR, x: f32, y: f32, s: f32) -> f32 {
    if s < 0.3 { return b.cov(x, y); }
    let r = b.r.iter().cloned().fold(0.0, f32::max); let k = 1.0 / (s * std::f32::consts::SQRT_2);
    if r > s * 0.8 { // jari-jari besar: pakai jarak bertanda
        let (dx, dy) = ((b.x0 - x).max(x - b.x1) + r, (b.y0 - y).max(y - b.y1) + r); let d = dx.max(dy).min(0.0) + dx.max(0.0).hypot(dy.max(0.0)) - r; return 0.5 - 0.5 * erf(d * k);
    }
    (0.5 * (erf((x - b.x0) * k) - erf((x - b.x1) * k))).max(0.0) * (0.5 * (erf((y - b.y0) * k) - erf((y - b.y1) * k))).max(0.0)
}
