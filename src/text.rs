//! Font: pemilihan, pengukuran, dan rasterisasi glyph.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};
use swash::{scale::*, zeno, CacheKey, FontRef, NormalizedCoord};

#[derive(Clone)]
pub struct Face { data: &'static [u8], offset: u32, key: CacheKey, coords: &'static [NormalizedCoord], pub weight: u16, pub italic: bool }
impl Face {
    fn font(&self) -> FontRef<'static> { FontRef { data: self.data, offset: self.offset, key: self.key } }
    fn load(data: &'static [u8], index: usize, weight: u16, italic: bool) -> Option<Face> {
        let f = FontRef::from_index(data, index)?;
        Some(Face { data, offset: f.offset, key: f.key, coords: &[], weight, italic })
    }
    /// Pilih instance bobot untuk font variabel.
    fn vary(mut self, w: u16) -> Face {
        let f = self.font(); let v = f.variations();
        if let Some(ax) = v.find_by_tag(swash::tag_from_bytes(b"wght")) {
            let c: Vec<NormalizedCoord> = v.normalized_coords([("wght", w as f32)]).collect();
            self.coords = Box::leak(c.into_boxed_slice()); self.weight = (w as f32).clamp(ax.min_value(), ax.max_value()) as u16;
        }
        self
    }
}

type FaceId = u32;
#[derive(Default)]
struct Store { faces: Vec<Face>, by_db: HashMap<(fontdb::ID, u16), Option<FaceId>>, data: HashMap<std::path::PathBuf, &'static [u8]>, web: HashMap<String, Vec<(u16, u16, bool, &'static [u8])>>, web_faces: HashMap<(usize, u16), FaceId>, epoch: u64 }

fn db() -> &'static fontdb::Database {
    static DB: OnceLock<fontdb::Database> = OnceLock::new();
    DB.get_or_init(|| { let mut d = fontdb::Database::new(); d.load_font_data(include_bytes!("../assets/LiberationSans-Regular.ttf").to_vec()); d.load_system_fonts(); d })
}
/// Muat daftar font lebih awal di latar belakang.
pub fn preload() { std::thread::spawn(|| { db(); }); }
fn store() -> &'static Mutex<Store> { static S: OnceLock<Mutex<Store>> = OnceLock::new(); S.get_or_init(Default::default) }

fn face_of(id: fontdb::ID, w: u16) -> Option<FaceId> {
    let mut s = store().lock().unwrap();
    if let Some(f) = s.by_db.get(&(id, w)) { return *f; }
    let info = db().face(id)?;
    let data: Option<&'static [u8]> = match &info.source {
        fontdb::Source::File(p) | fontdb::Source::SharedFile(p, _) => match s.data.get(p) { Some(d) => Some(*d), None => std::fs::read(p).ok().map(|v| { let l: &'static [u8] = Box::leak(v.into_boxed_slice()); s.data.insert(p.clone(), l); l }) },
        fontdb::Source::Binary(b) => { let b: &'static _ = Box::leak(Box::new(b.clone())); Some((**b).as_ref()) }
    };
    let r = data.and_then(|d| Face::load(d, info.index as usize, info.weight.0, info.style != fontdb::Style::Normal)).map(|f| { s.faces.push(f.vary(w)); s.faces.len() as u32 - 1 });
    s.by_db.insert((id, w), r);
    r
}

pub fn epoch() -> u64 { store().lock().unwrap().epoch }


fn system(name: &str, w: u16, it: bool) -> Option<FaceId> {
    let l = name.to_ascii_lowercase();
    let names: &[&str] = match &*l {
        "serif" | "ui-serif" => &["Times New Roman", "Liberation Serif", "DejaVu Serif", "Noto Serif"],
        "sans-serif" => &["Arial", "Liberation Sans", "DejaVu Sans"],
        "system-ui" | "ui-sans-serif" | "-apple-system" | "blinkmacsystemfont" => &["Segoe UI", "SF Pro Text", "Roboto", "Noto Sans", "Liberation Sans"],
        "monospace" | "ui-monospace" => &["Consolas", "Liberation Mono", "DejaVu Sans Mono", "Courier New"],
        "cursive" => &["Comic Sans MS"], "fantasy" => &["Impact"], "emoji" => &["Segoe UI Emoji", "Noto Color Emoji"],
        "helvetica" | "helvetica neue" | "arial" => &["Arial", "Liberation Sans"], "times" | "times new roman" => &["Times New Roman", "Liberation Serif"], "courier" | "courier new" => &["Courier New", "Liberation Mono"],
        _ => &[],
    };
    let one = [name]; let names = if names.is_empty() { &one[..] } else { names };
    for n in names {
        let q = fontdb::Query { families: &[fontdb::Family::Name(n)], weight: fontdb::Weight(w), stretch: fontdb::Stretch::Normal, style: if it { fontdb::Style::Italic } else { fontdb::Style::Normal } };
        if let Some(id) = db().query(&q) { if let Some(f) = face_of(id, w) { return Some(f); } }
    }
    None
}

pub struct Sel { pub faces: Vec<FaceId>, pub weight: u16, pub italic: bool }
#[derive(Clone, Copy, Debug)]
pub struct Metrics { pub asc: f32, pub desc: f32 }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph { pub face: FaceId, pub gid: u16, pub x: f32, pub bold: bool, pub skew: bool }

#[derive(Default)]
struct Cache {
    sels: HashMap<(usize, u16, bool), (Rc<Vec<String>>, Rc<Sel>)>, epoch: u64,
    glyphs: HashMap<(usize, char), (FaceId, u16, f32)>, // advance per em
    faces: Vec<Face>, fallback: HashMap<(char, bool), Option<FaceId>>, metrics: HashMap<FaceId, (f32, f32)>,
}
thread_local!(static C: RefCell<Cache> = RefCell::new(Cache::default()));

fn face(c: &mut Cache, id: FaceId) -> Face { if id as usize >= c.faces.len() { c.faces = store().lock().unwrap().faces.clone(); } c.faces[id as usize].clone() }

pub fn select(fam: &Rc<Vec<String>>, weight: u16, italic: bool) -> Rc<Sel> {
    C.with(|c| {
        let mut c = c.borrow_mut();
        let key = (Rc::as_ptr(fam) as usize, weight, italic);
        if let Some(s) = c.sels.get(&key) { return s.1.clone(); }
        let mut faces = vec![];
        for f in fam.iter() { if let Some(x) = system(f, weight, italic) { if !faces.contains(&x) { faces.push(x); } } }
        for f in ["serif", "sans-serif", "Liberation Sans"] { if faces.is_empty() { if let Some(x) = system(f, weight, italic) { faces.push(x); } } }
        let s = Rc::new(Sel { faces, weight, italic });
        c.sels.insert(key, (fam.clone(), s.clone()));
        s
    })
}
/// Buang cache bila font web baru datang.
pub fn sync() { let e = epoch(); C.with(|c| { let mut c = c.borrow_mut(); if c.epoch != e { c.epoch = e; c.sels.clear(); c.glyphs.clear(); } }) }

fn find_fallback(c: &mut Cache, ch: char, bold: bool) -> Option<FaceId> {
    if let Some(f) = c.fallback.get(&(ch, bold)) { return *f; }
    let w = if bold { 700 } else { 400 };
    let pref = ["Segoe UI", "Segoe UI Emoji", "Segoe UI Symbol", "Microsoft YaHei UI", "Yu Gothic UI", "Malgun Gothic", "Leelawadee UI", "Nirmala UI", "Arial Unicode MS", "Noto Sans", "Noto Color Emoji", "DejaVu Sans", "Noto Sans CJK SC", "WenQuanYi Zen Hei", "Noto Sans Symbols2", "Noto Sans Symbols"];
    let emoji = matches!(ch as u32, 0x1f000..=0x1faff | 0x2600..=0x27bf | 0x2b00..=0x2bff);
    let mut order: Vec<&str> = pref.to_vec(); if emoji { order.sort_by_key(|n| !n.contains("Emoji")); }
    let mut r = None;
    for n in order { if let Some(f) = system(n, w, false) { if face(c, f).font().charmap().map(ch) != 0 { r = Some(f); break; } } }
    if r.is_none() {
        let mut seen = 0;
        for i in db().faces() { if i.weight.0 != 400 { continue; } seen += 1; if seen > 400 { break; } if let Some(f) = face_of(i.id, 400) { if face(c, f).font().charmap().map(ch) != 0 { r = Some(f); break; } } }
    }
    c.fallback.insert((ch, bold), r);
    r
}

fn glyph(c: &mut Cache, sel: &Rc<Sel>, ch: char) -> (FaceId, u16, f32) {
    let k = (Rc::as_ptr(sel) as usize, ch);
    if let Some(g) = c.glyphs.get(&k) { return *g; }
    let mut hit = None;
    for f in &sel.faces { let g = face(c, *f).font().charmap().map(ch); if g != 0 { hit = Some((*f, g)); break; } }
    if hit.is_none() && !ch.is_whitespace() { if let Some(f) = find_fallback(c, ch, sel.weight >= 600) { let g = face(c, f).font().charmap().map(ch); hit = Some((f, g)); } }
    let (f, g) = hit.unwrap_or((sel.faces.first().copied().unwrap_or(0), 0));
    let fc = face(c, f);
    let adv = if ch == '\u{ad}' || ch == '\u{200b}' || ch == '\u{200d}' || ch == '\u{fe0f}' || ch == '\u{feff}' { 0.0 } else { fc.font().glyph_metrics(fc.coords).scale(1.0).advance_width(g) };
    c.glyphs.insert(k, (f, g, adv));
    (f, g, adv)
}

pub fn metrics(sel: &Rc<Sel>, size: f32) -> Metrics {
    C.with(|c| {
        let mut c = c.borrow_mut(); let f = sel.faces.first().copied().unwrap_or(0);
        let (a, d) = match c.metrics.get(&f) { Some(m) => *m, None => { let fc = face(&mut c, f); let m = fc.font().metrics(fc.coords).scale(1.0); let v = (m.ascent + m.leading / 2.0, m.descent.abs() + m.leading / 2.0); c.metrics.insert(f, v); v } };
        Metrics { asc: a * size, desc: d * size }
    })
}

pub struct TextFmt { pub sel: Rc<Sel>, pub size: f32, pub ls: f32, pub ws: f32 }

impl TextFmt {
    pub fn measure(&self, t: &str) -> f32 {
        C.with(|c| { let mut c = c.borrow_mut(); let mut w = 0.0; for ch in t.chars() { w += glyph(&mut c, &self.sel, ch).2 * self.size + self.ls; if ch == ' ' || ch == '\u{a0}' { w += self.ws; } } w })
    }
    pub fn shape(&self, t: &str) -> Vec<Glyph> { self.shape_ex(t, 0.0) }
    /// `extra` ditambahkan ke setiap spasi (perataan justify).
    pub fn shape_ex(&self, t: &str, extra: f32) -> Vec<Glyph> {
        C.with(|c| {
            let mut c = c.borrow_mut(); let mut x = 0.0; let mut o = Vec::with_capacity(t.len());
            for ch in t.chars() {
                let (f, g, a) = glyph(&mut c, &self.sel, ch);
                if !ch.is_whitespace() && a > 0.0 { let fc = face(&mut c, f); o.push(Glyph { face: f, gid: g, x, bold: self.sel.weight >= 600 && fc.weight < 550, skew: self.sel.italic && !fc.italic }); }
                x += a * self.size + self.ls; if ch == ' ' || ch == '\u{a0}' { x += self.ws + extra; }
            }
            o
        })
    }
    /// Indeks karakter terdekat pada posisi x.
    pub fn index_at(&self, t: &str, x: f32) -> usize { let mut w = 0.0; let mut n = 0; for ch in t.chars() { let a = self.measure(ch.encode_utf8(&mut [0; 4])); if x < w + a / 2.0 { return n; } w += a; n += 1; } n }
}

pub struct Bitmap { pub left: i32, pub top: i32, pub w: u32, pub h: u32, pub color: bool, pub data: Vec<u8> }

pub struct Raster { ctx: ScaleContext, cache: HashMap<(FaceId, u16, u32, u8, bool, bool), Option<Rc<Bitmap>>>, bytes: usize }
impl Raster {
    pub fn new() -> Self { Raster { ctx: ScaleContext::new(), cache: HashMap::new(), bytes: 0 } }
    pub fn get(&mut self, g: &Glyph, size: f32, frac: f32) -> Option<Rc<Bitmap>> {
        let q = ((frac * 4.0) as u8).min(3);
        let k = (g.face, g.gid, (size * 16.0) as u32, q, g.bold, g.skew);
        if let Some(b) = self.cache.get(&k) { return b.clone(); }
        if self.bytes > 48 << 20 { self.cache.clear(); self.bytes = 0; }
        let f = C.with(|c| face(&mut c.borrow_mut(), g.face));
        let mut sc = self.ctx.builder(f.font()).size(size).hint(size < 40.0).normalized_coords(f.coords).build();
        let src = [Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit), Source::Outline];
        let mut r = Render::new(&src);
        r.format(zeno::Format::Alpha).offset(zeno::Vector::new(q as f32 / 4.0, 0.0));
        if g.bold { r.embolden(size / 28.0); }
        if g.skew { r.transform(Some(zeno::Transform::skew(zeno::Angle::from_degrees(12.0), zeno::Angle::ZERO))); }
        let b = r.render(&mut sc, g.gid).map(|i| { let color = matches!(i.content, image::Content::Color); Rc::new(Bitmap { left: i.placement.left, top: i.placement.top, w: i.placement.width, h: i.placement.height, color, data: i.data }) });
        if let Some(b) = &b { self.bytes += b.data.len(); }
        self.cache.insert(k, b.clone());
        b
    }
}
