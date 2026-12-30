//! Jendela browser: tab, bilah alat, bilah alamat, menu, dialog, popup ekstensi, dan konsol.
use crate::ext::{self, Ep};
use crate::gfx::{self, Img, Painter};
use crate::gl::Lapis;
use crate::internal;
use crate::net;
use crate::prim::{Color, Rect};
use crate::text::{self, Raster, TextFmt};
use crate::web::{self, *};
use serde_json::{json, Value};
use servo::{ContextMenuAction, Cursor, EmbedderControl, JSValue, LoadStatus, OffscreenRenderingContext, RenderingContext, Servo, SimpleDialog, WebView, WebViewBuilder, WebViewId, WebViewPoint, WindowRenderingContext};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use url::Url;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::*;
use winit::event_loop::*;
use winit::keyboard::{Key, ModifiersState, NamedKey, PhysicalKey};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{CursorIcon, Fullscreen, Icon, Window, WindowId};

/// Pesan antar-thread menuju jendela.
pub enum UiEvent { Bangun, Toast(String), ExtChanged, ExtUi(String, Value), Settings, Sinyal(i64), PilihEkstensi(i64), Folder(i64, Option<std::path::PathBuf>), Berkas(u64, Option<Vec<std::path::PathBuf>>), HapusCookie }
pub type UiTx = Arc<dyn Fn(UiEvent) + Send + Sync>;

const INK: Color = Color(29, 43, 42, 255); const DIM: Color = Color(92, 109, 106, 255); const LINE: Color = Color(205, 217, 214, 255); const STRIP: Color = Color(214, 226, 223, 255); const BAR: Color = Color(246, 248, 247, 255); const WHITE: Color = Color(255, 255, 255, 255); const ACC: Color = Color(15, 125, 117, 255); const HOV: Color = Color(20, 70, 64, 22); const RED: Color = Color(166, 60, 43, 255);
pub const TABH: f32 = 38.0; const TOOLH: f32 = 46.0; const TOP: f32 = TABH + TOOLH;

/// Kolom teks sederhana untuk bilah alamat, pencarian, konsol, dan prompt.
#[derive(Default, Clone)]
struct Field { t: Vec<char>, c: usize, a: usize, sx: f32 }
impl Field {
    fn set(&mut self, s: &str) { self.t = s.chars().collect(); self.c = self.t.len(); self.a = self.c; self.sx = 0.0; } fn str(&self) -> String { self.t.iter().collect() } fn all(&mut self) { self.a = 0; self.c = self.t.len(); }
    fn sel(&self) -> (usize, usize) { (self.a.min(self.c), self.a.max(self.c)) } fn sel_str(&self) -> String { let (a, z) = self.sel(); self.t[a..z].iter().collect() }
    fn put(&mut self, s: &str) { let (a, z) = self.sel(); let n: Vec<char> = s.chars().filter(|c| !c.is_control()).collect(); let k = n.len(); self.t.splice(a..z, n); self.c = a + k; self.a = self.c; }
    fn key(&mut self, k: &str, ctrl: bool, shift: bool) -> bool {
        let n = self.t.len(); let w = |t: &Vec<char>, mut i: usize, f: bool| { if f { while i < t.len() && !t[i].is_alphanumeric() { i += 1; } while i < t.len() && t[i].is_alphanumeric() { i += 1; } } else { while i > 0 && !t[i - 1].is_alphanumeric() { i -= 1; } while i > 0 && t[i - 1].is_alphanumeric() { i -= 1; } } i };
        let mv = match k { "ArrowLeft" => Some(if ctrl { w(&self.t, self.c, false) } else if !shift && self.a != self.c { self.sel().0 } else { self.c.saturating_sub(1) }), "ArrowRight" => Some(if ctrl { w(&self.t, self.c, true) } else if !shift && self.a != self.c { self.sel().1 } else { (self.c + 1).min(n) }), "Home" => Some(0), "End" => Some(n), _ => None };
        if let Some(p) = mv { self.c = p; if !shift { self.a = p; } return true; }
        match k { "Backspace" => { if self.a == self.c { self.a = if ctrl { w(&self.t, self.c, false) } else { self.c.saturating_sub(1) }; } self.put(""); true } "Delete" => { if self.a == self.c { self.a = if ctrl { w(&self.t, self.c, true) } else { (self.c + 1).min(n) }; } self.put(""); true } _ => false }
    }
}

struct Tab { id: i64, web: WebView, url: String, title: String, icon: Option<Arc<Img>>, loading: bool, back: bool, fwd: bool, zoom: f32, status: String, logs: Vec<(u8, String)>, cursor: Cursor, addr: Option<String>, from: i64, gulir: (f32, f32, f32), doc: String, pernah: bool }
struct Popup { ext: String, id: i64, web: WebView, cx: Rc<OffscreenRenderingContext>, w: f32, ht: f32, ax: f32, shown: bool }
struct Latar { id: i64, web: WebView }
#[derive(Clone, PartialEq, Debug)]
enum Z { Tab(usize), Close(usize), New, Back, Fwd, Reload, Addr, Star, Ext(String), Puzzle, Menu, Item(usize), Sug(usize), Ok, Cancel, DlgField, FindField, FindPrev, FindNext, FindClose, Con, ConClose, ConField, Page, PopupPage, VBar }
#[derive(Clone)]
enum Do { New, Open(String), Reopen, Find, Zoom(i32), Console, Source, Copy(String), OpenBg(String), Save(String), Back, Reload, ExtMenu(String, String, String, String), Kelola(ContextMenuAction), Pilih(usize), Ext(String), Full, Quit, None }
struct Menu { x: f32, y: f32, w: f32, items: Vec<(String, String, Do)>, max: f32, scroll: f32, cur: Option<usize> }
/// Apa yang menunggu jawaban sebuah dialog.
enum Balas { Situs(SimpleDialog), Izin(servo::PermissionRequest), Masuk(servo::AuthenticationRequest, Option<String>), Berkas(u64) }
struct Dialog { vid: i64, kind: &'static str, msg: String, r: Balas, f: Field }
#[derive(PartialEq, Clone, Copy, Debug)]
enum Foc { Page, Addr, Find, Con, Dlg }
/// Langkah untuk mode uji (`--js`, `--latar`, `--potret`, dan seterusnya).
pub enum Uji { Tunggu(u64), Js(String), Latar(String), Popup(String), Potret(String), Pergi(String), Selesai }

struct Gambar { win_cx: Rc<WindowRenderingContext>, page_cx: Rc<OffscreenRenderingContext>, bg_cx: Rc<OffscreenRenderingContext>, gl: Arc<glow::Context>, lapis: Lapis }
pub struct App {
    px: EventLoopProxy<UiEvent>, ui: UiTx, tabs: Vec<Tab>, cur: usize, popup: Option<Popup>, bgs: HashMap<String, Latar>, offs: HashMap<String, Latar>, ctl: Option<EmbedderControl>, servo: Option<Servo>, man: Option<Rc<servo::UserContentManager>>, skrip: HashMap<String, Rc<servo::UserScript>>, g: Option<Gambar>, win: Option<Rc<Window>>, q: Antre, dele: Rc<Delegasi>, titik: HashMap<u64, Titik>, titik_n: u64, vid_n: i64,
    ras: Raster, sf: f32, size: (u32, u32), closed: Vec<String>, zones: Vec<(Rect, Z)>, mouse: (f32, f32), hot: Option<Z>, down: Option<Z>, mods: ModifiersState, foc: Foc, addr: Field, sugs: Vec<(String, String)>, sug: Option<usize>, menu: Option<Menu>, dlg: Option<Dialog>, tunggu: VecDeque<Dialog>, find: Option<Field>, find_msg: String, con: bool, conf: Field, con_scroll: f32, toast: Option<(String, Instant)>, icons: HashMap<(String, u32), Option<Arc<Img>>>, clicks: (Instant, (f32, f32), u8), blink: Instant, clip: Option<arboard::Clipboard>, last_flush: Instant, start: Option<String>, bar_drag: Option<f32>, page_down: bool, full: bool, last_draw: Instant, kotor: bool, gerak: Instant, ukur: Instant, boleh: HashSet<String>, klik_baru: Option<Instant>, berkas: HashMap<u64, servo::FilePicker>, unduhan: HashMap<i64, (String, Vec<u8>)>, pub uji: VecDeque<Uji>, uji_t: Instant, pub kode: i32,
}

fn svg_icon(n: &str) -> &'static str {
    match n { "back" => "<path d='M14.5 5 8 12l6.5 7'/>", "fwd" => "<path d='M9.5 5 16 12l-6.5 7'/>", "reload" => "<path d='M19 12a7 7 0 1 1-2.2-5.1M19 4v4.5h-4.5'/>", "stop" | "x" => "<path d='M6.5 6.5l11 11M17.5 6.5l-11 11'/>", "plus" => "<path d='M12 5.5v13M5.5 12h13'/>", "menu" => "<path d='M5 7.5h14M5 12h14M5 16.5h14'/>", "star" => "<path d='M12 4.2l2.4 5 5.4.7-4 3.8 1 5.4-4.8-2.6-4.8 2.6 1-5.4-4-3.8 5.4-.7z'/>", "starf" => "<path fill='#000' d='M12 4.2l2.4 5 5.4.7-4 3.8 1 5.4-4.8-2.6-4.8 2.6 1-5.4-4-3.8 5.4-.7z'/>", "ext" => "<path d='M9.5 5.5a2 2 0 0 1 4 0V7H17a1 1 0 0 1 1 1v3.2h-1.3a2 2 0 0 0 0 4H18V18a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1v-3h1a2 2 0 0 0 0-4H6V8a1 1 0 0 1 1-1h2.5z'/>", "lock" => "<path d='M7 11h10v8H7zM9 11V8.5a3 3 0 0 1 6 0V11'/>", "info" => "<circle cx='12' cy='12' r='7.5'/><path d='M12 11.2V16M12 8v.4'/>", "find" => "<circle cx='10.5' cy='10.5' r='5.5'/><path d='M15 15l4.5 4.5'/>", "up" => "<path d='M6 14.5 12 8.5l6 6'/>", "down" => "<path d='M6 9.5l6 6 6-6'/>", "page" => "<path d='M7 4.5h7l4 4V19.5H7zM14 4.5v4h4'/>", _ => "" }
}
fn icon(n: &str, px: u32) -> Option<Arc<Img>> { thread_local!(static C: std::cell::RefCell<HashMap<(String, u32), Option<Arc<Img>>>> = Default::default()); C.with(|c| c.borrow_mut().entry((n.into(), px)).or_insert_with(|| gfx::svg(&format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='#000' stroke-width='1.7' stroke-linecap='round' stroke-linejoin='round'>{}</svg>", svg_icon(n)), (px as f32, px as f32)).map(Arc::new)).clone()) }
fn fmt(size: f32, bold: bool) -> TextFmt { thread_local!(static F: Rc<Vec<String>> = Rc::new(vec!["system-ui".into()])); TextFmt { sel: F.with(|f| text::select(f, if bold { 600 } else { 400 }, false)), size, ls: 0.0, ws: 0.0 } }
fn mono(size: f32) -> TextFmt { thread_local!(static F: Rc<Vec<String>> = Rc::new(vec!["monospace".into()])); TextFmt { sel: F.with(|f| text::select(f, 400, false)), size, ls: 0.0, ws: 0.0 } }
fn elide(f: &TextFmt, s: &str, w: f32) -> String { if f.measure(s) <= w { return s.into(); } let e = f.measure("…"); let mut o = String::new(); let mut x = 0.0; for c in s.chars() { let a = f.measure(c.encode_utf8(&mut [0; 4])); if x + a + e > w { break; } x += a; o.push(c); } o.trim_end().to_string() + "…" }
fn label(p: &mut Painter, f: &TextFmt, s: &str, x: f32, mid: f32, c: Color) { p.text(x, mid + f.size * 0.36, f.size, &f.shape(s), c); }
fn ic(p: &mut Painter, n: &str, r: &Rect, s: f32, c: Color, sf: f32) { if let Some(i) = icon(n, (s * sf).round() as u32) { let q = Rect::new(r.x + (r.w - s) / 2.0, r.y + (r.h - s) / 2.0, s, s); p.draw(&q, &i, Some(c), 0.0); } }
fn wrap(f: &TextFmt, s: &str, w: f32) -> Vec<String> { let mut o = vec![]; for l in s.split('\n') { let mut cur = String::new(); for wd in l.split_inclusive(' ') { if !cur.is_empty() && f.measure(&cur) + f.measure(wd.trim_end()) > w { o.push(std::mem::take(&mut cur)); } let mut wd = wd.to_string(); while f.measure(&wd) > w && wd.chars().count() > 1 { let n = f.index_at(&wd, w).max(1); o.push(wd.chars().take(n).collect()); wd = wd.chars().skip(n).collect(); } cur.push_str(&wd); } o.push(cur); } o }

/// Alamat yang ringkas dan mudah dibaca untuk bilah alamat.
fn pretty(u: &str) -> String { if u == "rasi://tab-baru" || u.starts_with("rasi://tab-baru?") { return String::new(); } let s = u.strip_prefix("https://").unwrap_or(u); let s = if s.matches('/').count() == 1 { s.trim_end_matches('/') } else { s }; if s.contains('%') { let d = String::from_utf8_lossy(&net::unpct(s)).into_owned(); if !d.contains(char::is_whitespace) && !d.contains('\u{fffd}') && !d.chars().any(|c| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) { return d; } } s.into() }

/// Warna badge: #rgb, #rrggbb, atau nama dasar.
fn warna(s: &str) -> Color { let h = s.trim().trim_start_matches('#'); let v = |i: usize, n: usize| u8::from_str_radix(&h[i..i + n], 16).ok(); if h.is_ascii() && s.starts_with('#') { if h.len() >= 6 { if let (Some(r), Some(g), Some(b)) = (v(0, 2), v(2, 2), v(4, 2)) { return Color(r, g, b, 255); } } else if h.len() >= 3 { if let (Some(r), Some(g), Some(b)) = (v(0, 1), v(1, 1), v(2, 1)) { return Color(r * 17, g * 17, b * 17, 255); } } } match h { "red" => Color(220, 38, 38, 255), "green" => Color(22, 130, 60, 255), "blue" => Color(37, 99, 235, 255), "orange" => Color(217, 119, 6, 255), "gray" | "grey" => Color(107, 114, 128, 255), "black" => Color(0, 0, 0, 255), _ => ACC } }

impl App {
    pub fn new(px: EventLoopProxy<UiEvent>, start: Option<String>, uji: VecDeque<Uji>) -> App {
        let ui: UiTx = { let p = Mutex::new(px.clone()); Arc::new(move |e| { let _ = p.lock().unwrap().send_event(e); }) }; let q: Antre = Default::default(); let dele = Rc::new(Delegasi(q.clone())); let n = Instant::now();
        App { px, ui, servo: None, man: None, skrip: HashMap::new(), g: None, win: None, q, dele, titik: HashMap::new(), titik_n: 0, vid_n: 0, ras: Raster::new(), sf: 1.0, size: (1200, 800), tabs: vec![], cur: 0, closed: vec![], zones: vec![], mouse: (-1.0, -1.0), hot: None, down: None, mods: ModifiersState::empty(), foc: Foc::Page, addr: Field::default(), sugs: vec![], sug: None, menu: None, dlg: None, tunggu: VecDeque::new(), find: None, find_msg: String::new(), con: false, conf: Field::default(), con_scroll: 0.0, toast: None, popup: None, bgs: HashMap::new(), offs: HashMap::new(), icons: HashMap::new(), clicks: (n, (0.0, 0.0), 0), blink: n, clip: None, last_flush: n, start, bar_drag: None, page_down: false, full: false, last_draw: n, kotor: true, gerak: n, ukur: n, boleh: HashSet::new(), klik_baru: None, ctl: None, berkas: HashMap::new(), unduhan: HashMap::new(), uji, uji_t: n, kode: 0 }
    }
    fn w(&self) -> f32 { self.size.0 as f32 / self.sf } fn h(&self) -> f32 { self.size.1 as f32 / self.sf } fn redraw(&self) { if let Some(w) = &self.win { w.request_redraw(); } } fn dirty(&mut self) { self.kotor = true; self.redraw(); }
    fn top(&self) -> f32 { if self.full { 0.0 } else { TOP } }
    fn area(&self) -> Rect { let t = self.top(); let c = if self.con { 240.0f32.min(self.h() * 0.5) } else { 0.0 }; Rect::new(0.0, t, self.w(), (self.h() - t - c).max(1.0)) }
    fn page_px(&self) -> PhysicalSize<u32> { let a = self.area(); PhysicalSize::new(((a.w * self.sf).round() as u32).max(1), ((a.h * self.sf).round() as u32).max(1)) }
    fn at(&self, id: i64) -> Option<usize> { self.tabs.iter().position(|t| t.id == id) }
    fn vid(&self, w: WebViewId) -> Option<i64> { self.tabs.iter().find(|t| t.web.id() == w).map(|t| t.id).or(self.popup.as_ref().filter(|p| p.web.id() == w).map(|p| p.id)).or(self.bgs.values().chain(self.offs.values()).find(|b| b.web.id() == w).map(|b| b.id)) }
    fn view(&self, v: i64) -> Option<WebView> { self.at(v).map(|i| self.tabs[i].web.clone()).or(self.popup.as_ref().filter(|p| p.id == v).map(|p| p.web.clone())).or(self.bgs.values().chain(self.offs.values()).find(|b| b.id == v).map(|b| b.web.clone())) }
    fn web(&self) -> Option<WebView> { self.tabs.get(self.cur).map(|t| t.web.clone()) }
    /// Halaman yang menerima input: popup ekstensi kalau terbuka, selain itu tab aktif.
    fn fokus(&self) -> Option<WebView> { self.popup.as_ref().map(|p| p.web.clone()).or(self.web()) }
    fn new_vid(&mut self) -> i64 { self.vid_n += 1; self.vid_n }
    fn js(&self, w: &WebView, code: impl ToString, f: impl FnOnce(&mut App, Result<JSValue, String>) + 'static) { let q = self.q.clone(); let ui = self.ui.clone(); w.evaluate_javascript(code, move |r| { q.borrow_mut().push_back(Ev::Lanjut(Box::new(move |a| f(a, r.map_err(|e| format!("{e:?}")))))); ui(UiEvent::Bangun); }); }
    fn bangun(&self, cx: Rc<dyn RenderingContext>, sf: f32) -> WebViewBuilder { WebViewBuilder::new(self.servo.as_ref().unwrap(), cx).hidpi_scale_factor(euclid::Scale::new(sf)).user_content_manager(self.man.clone().unwrap()).delegate(self.dele.clone()) }

    // ---------- tab ----------
    fn sisip(&mut self, id: i64, web: WebView, url: &str, active: bool, from: i64) {
        let t = Tab { id, web, url: url.into(), title: "Memuat…".into(), icon: None, loading: true, back: false, fwd: false, zoom: 1.0, status: String::new(), logs: vec![], cursor: Cursor::default(), addr: None, from, gulir: (0.0, 0.0, 0.0), doc: String::new(), pernah: false };
        let at = if from > 0 { let mut i = self.at(from).map_or(self.tabs.len(), |i| i + 1); while i < self.tabs.len() && self.tabs[i].from == from { i += 1; } i } else { self.tabs.len() }; self.tabs.insert(at, t); if at <= self.cur && self.tabs.len() > 1 && !active { self.cur += 1; } self.sync(); if let Some(t) = self.info(at) { ext::browser_event("tabs.onCreated", json!([t])); }
        if active { self.switch(at); if url.starts_with("rasi://tab-baru") { self.focus_addr(); } else { self.foc = Foc::Page; } } else { self.tabs[at].web.hide(); } self.dirty();
    }
    fn open(&mut self, url: &str, active: bool, from: i64) -> i64 {
        let id = self.new_vid(); let Ok(u) = Url::parse(url) else { return -1 }; self.boleh.insert(u.to_string()); let cx = self.g.as_ref().unwrap().page_cx.clone(); let web = self.bangun(cx, self.sf).url(u).build(); self.sisip(id, web, url, active, from); id
    }
    fn info(&self, i: usize) -> Option<Value> { ext::tabs().read().unwrap().get(i).map(ext::tab_json) }
    fn sync(&self) { *ext::tabs().write().unwrap() = self.tabs.iter().enumerate().map(|(i, t)| ext::TabInfo { id: t.id, url: t.url.clone(), title: t.title.clone(), active: i == self.cur, index: i, loading: t.loading, icon: String::new() }).collect(); }
    fn switch(&mut self, i: usize) {
        if i >= self.tabs.len() { return; } for (k, t) in self.tabs.iter().enumerate() { if k != i { t.web.set_focused(false); t.web.hide(); } } self.cur = i; self.close_popup(); self.tutup_menu(); self.sugs.clear(); self.find = None; let s = self.page_px(); let t = &self.tabs[i]; t.web.resize(s); t.web.show(); t.web.set_focused(true);
        self.foc = Foc::Page; self.show_addr(); self.win_title(); self.sync(); ext::browser_event("tabs.onActivated", json!([{"tabId": self.tabs[i].id, "windowId": 1}])); self.gerak = Instant::now(); self.dirty();
    }
    fn close(&mut self, i: usize) {
        if i >= self.tabs.len() { return; } let t = self.tabs.remove(i); self.lepas(t.id, None); if !t.url.starts_with("rasi://tab-baru") { self.closed.push(t.url.clone()); } if self.dlg.as_ref().map_or(false, |d| d.vid == t.id) { self.dlg = self.tunggu.pop_front(); } ext::browser_event("tabs.onRemoved", json!([t.id, {"windowId": 1, "isWindowClosing": self.tabs.is_empty()}]));
        if self.tabs.is_empty() { self.quit(); return; } let n = if i < self.cur { self.cur - 1 } else if i == self.cur { self.at(t.from).unwrap_or(self.cur.min(self.tabs.len() - 1)) } else { self.cur }; if i == self.cur || n != self.cur { self.switch(n.min(self.tabs.len() - 1)); } self.sync(); self.dirty();
    }
    /// Lepaskan semua titik pesan milik sebuah tampilan, kecuali yang berasal dari dokumen `kecuali`.
    fn lepas(&mut self, vid: i64, kecuali: Option<&str>) {
        let l: Vec<u64> = self.titik.iter().filter(|(_, t)| t.vid == vid && kecuali != Some(&t.doc)).map(|(k, _)| *k).collect(); for k in l { if let Some(t) = self.titik.remove(&k) { ext::detach(k); ext::broadcast(&t.ext, None, &json!({"t": "epgone", "ep": k})); for tab in self.tabs.iter().map(|x| x.id) { ext::to_tab(tab, &t.ext, &json!({"t": "epgone", "ep": k})); } } }
    }
    fn quit(&mut self) { self.flush(); if let Some(w) = &self.win { w.set_visible(false); } self.popup = None; self.bgs.clear(); self.offs.clear(); self.tabs.clear(); self.ctl = None; self.menu = None; self.dlg = None; self.tunggu.clear(); self.berkas.clear(); self.q.borrow_mut().clear(); self.skrip.clear(); self.man = None; if let Some(s) = &self.servo { s.network_manager().store_http_cache_to_disk(); } /* pemilik terakhir dilepas: Servo menyimpan cookie lalu berhenti */ self.servo = None; use std::io::Write; let _ = std::io::stdout().flush(); keluar(self.kode) }
    fn flush(&mut self) { internal::flush(); self.last_flush = Instant::now(); }
    fn go(&mut self, url: &str) { let Ok(u) = Url::parse(url) else { return }; self.boleh.insert(u.to_string()); if let Some(t) = self.tabs.get_mut(self.cur) { t.loading = true; t.addr = None; t.web.load(u); t.web.set_focused(true); } self.foc = Foc::Page; self.sugs.clear(); self.dirty(); }
    fn reload(&mut self) { if let Some(t) = self.tabs.get(self.cur) { self.boleh.insert(t.url.clone()); t.web.reload(); } }
    fn back(&mut self) { if let Some(t) = self.tabs.get(self.cur) { if t.back { t.web.go_back(1); } } } fn fwd(&mut self) { if let Some(t) = self.tabs.get(self.cur) { if t.fwd { t.web.go_forward(1); } } }
    fn show_addr(&mut self) { if self.foc == Foc::Addr { return; } let u = self.tabs.get(self.cur).map(|t| t.addr.clone().unwrap_or_else(|| pretty(&t.url))).unwrap_or_default(); self.addr.set(&u); self.addr.c = 0; self.addr.a = 0; }
    fn focus_addr(&mut self) { let u = self.tabs.get(self.cur).map(|t| if pretty(&t.url).is_empty() { String::new() } else { t.url.clone() }).unwrap_or_default(); self.addr.set(&u); self.addr.all(); self.foc = Foc::Addr; if let Some(w) = self.web() { w.set_focused(false); } self.blink = Instant::now(); self.sugs.clear(); self.sug = None; self.close_popup(); self.dirty(); }
    fn win_title(&self) { if let (Some(w), Some(t)) = (&self.win, self.tabs.get(self.cur)) { w.set_title(&if t.url.starts_with("rasi://tab-baru") { "Rasi".to_string() } else { format!("{} - Rasi", t.title) }); } }
    fn resize_all(&mut self) { let s = self.page_px(); if let Some(g) = &self.g { g.win_cx.resize(PhysicalSize::new(self.size.0, self.size.1)); } if let Some(t) = self.tabs.get(self.cur) { t.web.resize(s); } self.gerak = Instant::now(); self.dirty(); }
    fn zoom(&mut self, d: i32) { const S: [f32; 13] = [0.3, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 3.0]; let Some(t) = self.tabs.get_mut(self.cur) else { return }; let i = S.iter().position(|z| (*z - t.zoom).abs() < 0.01).unwrap_or(6) as i32; t.zoom = if d == 0 { 1.0 } else { S[(i + d).clamp(0, 12) as usize] }; let z = t.zoom; t.web.set_page_zoom(z); self.gerak = Instant::now(); self.say(format!("Zoom {}%", (z * 100.0).round())); }
    fn say(&mut self, s: impl Into<String>) { self.toast = Some((s.into(), Instant::now())); self.dirty(); }
    fn cb(&mut self) -> Option<&mut arboard::Clipboard> { if self.clip.is_none() { self.clip = arboard::Clipboard::new().ok(); } self.clip.as_mut() }
    fn copy(&mut self, s: String) { if let Some(c) = self.cb() { let _ = c.set_text(s); } } fn paste(&mut self) -> String { self.cb().and_then(|c| c.get_text().ok()).unwrap_or_default() }

    // ---------- unduhan ----------
    fn unduh(&mut self, url: &str, nama: &str) {
        if !url.starts_with("http") { return; } let Ok(u) = Url::parse(url) else { return }; let ck = self.servo.as_ref().map(|s| s.site_data_manager().cookies_for_url(u.clone(), servo::CookieSource::HTTP).iter().map(|c| format!("{}={}", c.name(), c.value())).collect::<Vec<_>>().join("; ")).unwrap_or_default();
        let ref_ = self.tabs.get(self.cur).map(|t| t.url.clone()).filter(|r| r.starts_with("http") && Url::parse(r).map_or(false, |r| net::site(r.host_str().unwrap_or("")) == net::site(u.host_str().unwrap_or("")))); crate::unduh::mulai(url.into(), nama.into(), ck, ref_, servo::prefs::get().user_agent.clone(), self.ui.clone()); self.say("Mengunduh…");
    }

    // ---------- ekstensi ----------
    /// Samakan skrip pengguna Servo dengan daftar ekstensi yang aktif.
    fn pasang_skrip(&mut self, id: &str) {
        let Some(m) = self.man.clone() else { return }; if let Some(s) = self.skrip.remove(id) { m.remove_script(s); } let kode = if id.is_empty() { Some(web::skrip_umum()) } else { ext::get(id).and_then(|e| web::skrip_ekstensi(&e)) };
        if let Some(k) = kode { let s = Rc::new(servo::UserScript::new(k, Some(format!("rasi-{}.js", if id.is_empty() { "umum" } else { id }).into()))); m.add_script(s.clone()); self.skrip.insert(id.into(), s); }
    }
    fn latar(&mut self, url: &str) -> Option<Latar> { let id = self.new_vid(); let cx = self.g.as_ref()?.bg_cx.clone(); let u = Url::parse(url).ok()?; self.boleh.insert(u.to_string()); let web = self.bangun(cx, 1.0).url(u).build(); Some(Latar { id, web }) }
    fn sync_ext(&mut self) {
        let l = ext::list(); let mati: Vec<String> = self.skrip.keys().filter(|k| !k.is_empty() && !l.iter().any(|e| e.enabled && e.id == **k)).cloned().collect(); for d in mati { self.pasang_skrip(&d); }
        let dead: Vec<String> = self.bgs.keys().filter(|k| !l.iter().any(|e| e.enabled && e.id == **k)).cloned().collect(); for d in dead { self.matikan(&d); }
        for e in l { if !e.enabled { continue; } if !self.skrip.contains_key(&e.id) { self.pasang_skrip(&e.id); } if !self.bgs.contains_key(&e.id) { let p = if let Some(p) = &e.bg_page { p.trim_start_matches('/').to_string() } else if !e.bg.is_empty() { "_generated_background_page.html".into() } else { continue }; if let Some(b) = self.latar(&format!("chrome-extension://{}/{p}", e.id)) { self.bgs.insert(e.id.clone(), b); } } } self.dirty();
    }
    fn matikan(&mut self, id: &str) { for b in [self.bgs.remove(id), self.offs.remove(id)].into_iter().flatten() { self.lepas(b.id, None); } }
    fn close_popup(&mut self) { if let Some(p) = self.popup.take() { self.lepas(p.id, None); if let Some(w) = self.web() { w.set_focused(true); } self.dirty(); } }
    fn action(&mut self, id: &str, x: f32) {
        if self.popup.as_ref().map_or(false, |p| p.ext == id) { self.close_popup(); return; } self.close_popup(); let Some(e) = ext::get(id) else { return }; let Some(t) = self.tabs.get(self.cur) else { return }; if e.has("activeTab") { e.grants.lock().unwrap().push(t.id); }
        let pop = e.dyn_popup.lock().unwrap().clone().or(e.popup.clone()).filter(|p| !p.is_empty());
        match pop {
            Some(p) => { let Ok(u) = Url::parse(&format!("chrome-extension://{id}/{}", p.trim_start_matches('/'))) else { return }; self.boleh.insert(u.to_string()); let tid = self.new_vid(); let s = PhysicalSize::new((360.0 * self.sf) as u32, (480.0 * self.sf) as u32); let cx = Rc::new(self.g.as_ref().unwrap().win_cx.offscreen_context(s)); let web = self.bangun(cx.clone(), self.sf).url(u).build(); web.show(); web.set_focused(true); self.popup = Some(Popup { ext: id.into(), id: tid, web, cx, w: 360.0, ht: 480.0, ax: x, shown: false }); self.foc = Foc::Page; }
            None => { if let Some(i) = self.info(self.cur) { ext::broadcast(id, None, &json!({"t": "event", "name": "action.onClicked", "args": [i]})); } }
        }
    }
    /// Sesuaikan ukuran popup dengan isinya.
    fn ukur_popup(&mut self) {
        let Some(p) = &self.popup else { return }; let id = p.id; let w = p.web.clone();
        self.js(&w, "(()=>{const d=document.documentElement,b=document.body;if(!b||document.readyState==='loading')return null;const o=d.style.cssText;d.style.width='max-content';d.style.height='auto';const r=b.getBoundingClientRect(),c=getComputedStyle(b),w=Math.ceil(r.right+(parseFloat(c.marginRight)||0)),h=Math.ceil(r.bottom+(parseFloat(c.marginBottom)||0));d.style.cssText=o;return [w,h]})()", move |a, r| {
            let Ok(JSValue::Array(l)) = r else { return }; let n = |i: usize| if let Some(JSValue::Number(x)) = l.get(i) { *x as f32 } else { 0.0 }; let (w, h) = (n(0).clamp(120.0, 800.0), n(1).clamp(40.0, 600.0)); let sf = a.sf; let Some(p) = &mut a.popup else { return }; if p.id != id { return; }
            if (w - p.w).abs() > 0.5 || (h - p.ht).abs() > 0.5 || !p.shown { p.w = w; p.ht = h; p.shown = true; let s = PhysicalSize::new((w * sf).round() as u32, (h * sf).round() as u32); p.web.resize(s); a.dirty(); }
        });
    }
    fn ext_icon(&mut self, e: &ext::Extension, s: u32) -> Option<Arc<Img>> { self.icons.entry((e.id.clone(), s)).or_insert_with(|| e.icon.as_ref().and_then(|p| ext::read(e, p)).and_then(|b| Img::decode(&b, (s as f32, s as f32))).map(Arc::new)).clone() }
    fn pasca(&self, id: &str, nama: &'static str, arg: Value) { let i = id.to_string(); std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(1200)); ext::broadcast(&i, None, &json!({"t": "event", "name": nama, "args": [arg]})); }); }

    // ---------- jembatan pesan dari JavaScript ----------
    fn jembatan(&mut self, vid: i64, m: &str) -> String {
        let mut it = m.splitn(6, '\u{1}').skip(2); let (Some(tok), Some(ep), Some(op), Some(v)) = (it.next(), it.next(), it.next(), it.next()) else { return "null".into() }; let v: Value = serde_json::from_str(v).unwrap_or(Value::Null); let T = web::token(); let ep: u64 = ep.parse().unwrap_or(0); let _ = &T;
        if tok == T.web { match op { "unduh" => { let (u, n) = (v["u"].as_str().unwrap_or("").to_string(), v["n"].as_str().unwrap_or("").to_string()); self.unduh(&u, &n); } "simpan" => { let e = self.unduhan.entry(vid).or_default(); if v["mulai"] == true { *e = (v["n"].as_str().unwrap_or("").into(), vec![]); } if e.1.len() < 1 << 30 { if let Some(b) = v["d"].as_str().and_then(net::b64) { e.1.extend(b); } } if v["akhir"] == true { if let Some((n, b)) = self.unduhan.remove(&vid) { let s = crate::unduh::simpan(&n, &b); self.say(s); } } } _ => {} } return "null".into(); }
        if tok == T.intern { let aman = self.view(vid).and_then(|w| w.url()).map_or(false, |u| u.scheme() == "rasi"); return if let (Some(o), true) = (op.strip_prefix("int:"), aman) { let ui = self.ui.clone(); internal::call(o, &v, &ui, vid).to_string() } else { "null".into() }; }
        let konten = tok != T.halaman; let milik = if konten { match T.milik(tok) { Some(e) => Some(e), None => return "null".into() } } else { None };
        if op == "boot" {
            let id = milik.unwrap_or_else(|| v["id"].as_str().unwrap_or("").into()); let Some(e) = ext::get(&id) else { return "null".into() }; self.titik_n += 1; let n = self.titik_n; let doc = v["doc"].as_str().unwrap_or("").to_string(); let atas = v["top"] == true;
            if atas { self.lepas(vid, Some(&doc)); if let Some(i) = self.at(vid) { self.tabs[i].doc = doc.clone(); } }
            let peran = if konten { Ep::Tab(vid) } else if self.bgs.values().chain(self.offs.values()).any(|b| b.id == vid) { Ep::Bg(id.clone()) } else { Ep::Page(id.clone(), vid) };
            let q: Arc<Mutex<VecDeque<String>>> = Default::default(); let (q2, ui) = (q.clone(), self.ui.clone()); ext::attach(n, peran, Arc::new(move |s| { let mut q = q2.lock().unwrap(); q.push_back(s); if q.len() > 20000 { q.pop_front(); } drop(q); ui(UiEvent::Sinyal(vid)); true }), vec![id.clone()]);
            self.titik.insert(n, Titik { ext: id, konten, vid, doc, atas, q }); return json!({"ep": n, "info": web::info(&e)}).to_string();
        }
        let Some(t) = self.titik.get(&ep) else { return "null".into() }; if t.konten != konten || t.vid != vid || milik.map_or(false, |m| m != t.ext) { return "null".into(); }
        if op == "pull" { let l: Vec<String> = t.q.lock().unwrap().drain(..).collect(); return format!("[{}]", l.join(",")); }
        let id = t.ext.clone(); self.ext_call(&id, konten, op, &v, ep, vid).to_string()
    }
    fn ext_call(&mut self, e: &str, konten: bool, op: &str, v: &Value, ep: u64, vid: i64) -> Value {
        let Some(x) = ext::get(e) else { return json!({"error": "Extension context invalidated."}) }; let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        if konten && !matches!(op, "ep" | "send" | "sender" | "i18n" | "storage") { return if op == "ui" { Value::Null } else { json!({"error": "API ini tidak tersedia untuk content script"}) }; }
        let akar = format!("chrome-extension://{e}/"); let boleh = |t: i64| -> bool { let l = ext::tabs().read().unwrap(); l.iter().any(|y| y.id == t && (x.host_ok(&y.url) || y.url.starts_with(&akar) || (x.grants.lock().unwrap().contains(&t) && y.url.starts_with("http")))) }; let tolak = || json!({"error": "Cannot access contents of the page. Extension manifest must request permission to access the respective host."});
        let tab = |t: i64| ext::tabs().read().unwrap().iter().find(|y| y.id == t).map(|y| { let mut j = ext::tab_json(y); ext::redact(&x, &mut j); j });
        match op {
            "ep" => json!(ep), "self" => json!(vid), "i18n" => json!(ext::message(&x, &s("k"), &v["s"].as_array().map(|a| a.iter().map(|s| s.as_str().unwrap_or("").to_string()).collect::<Vec<_>>()).unwrap_or_default())),
            "sender" => { let u = v.as_str().unwrap_or(""); let mut o = json!({"id": e, "url": u, "origin": Url::parse(u).map(|u| net::origin(&u)).unwrap_or_default()}); if let Some(t) = ext::tabs().read().unwrap().iter().find(|t| t.id == vid) { o["tab"] = ext::tab_json(t); o["frameId"] = json!(if self.titik.get(&ep).map_or(true, |t| t.atas) { 0 } else { ep as i64 }); o["documentId"] = json!("d"); } o }
            "send" => { let m = &v["v"]; match &v["to"] { Value::String(_) => json!(ext::broadcast(e, Some(ep), m)), Value::Number(n) if !konten => json!(ext::to_tab(n.as_i64().unwrap_or(-1), e, m) as i32), Value::Object(o) => json!(ext::to_ep(o["ep"].as_u64().unwrap_or(0), e, m) as i32), _ => json!(0) } }
            "storage" => ext::storage(e, v["area"].as_str().unwrap_or("local"), &s("op"), &v["arg"]), "tabs" => Value::Array(ext::tabs().read().unwrap().iter().map(|t| { let mut j = ext::tab_json(t); ext::redact(&x, &mut j); j }).collect()), "match" => json!(ext::url_match(&s("p"), &s("u"))),
            "tab" => {
                let id = v["id"].as_i64().unwrap_or(-1); let url = s("url"); let buruk = url.starts_with("javascript:") || url.starts_with("file:") || url.starts_with("rasi:") || (url.starts_with("chrome-extension:") && !url.starts_with(&akar)); if buruk { return json!({"error": "URL tidak diizinkan"}); }
                match v["op"].as_str() {
                    Some("create") => { let u = if url.is_empty() || url.starts_with("chrome:") { "rasi://tab-baru".to_string() } else { url }; let aktif = v["active"] == true; if aktif && self.popup.as_ref().map_or(false, |p| p.id == vid) { self.q.borrow_mut().push_back(Ev::Lanjut(Box::new(|a| a.close_popup()))); } let dari = self.at(vid).map(|_| vid).or(self.tabs.get(self.cur).map(|t| t.id)).unwrap_or(0); let n = self.open(&u, aktif, dari); tab(n).unwrap_or(Value::Null) }
                    Some(o) => { if let Some(i) = self.at(id) { match o { "update" => { if !url.is_empty() { if let Ok(u) = Url::parse(&url) { self.boleh.insert(u.to_string()); self.tabs[i].web.load(u); } } if v["active"] == true { self.switch(i); } } "remove" => self.q.borrow_mut().push_back(Ev::Lanjut(Box::new(move |a| if let Some(i) = a.at(id) { a.close(i) }))), "reload" => self.tabs[i].web.reload(), "back" => { if self.tabs[i].back { self.tabs[i].web.go_back(1); } } "fwd" => { if self.tabs[i].fwd { self.tabs[i].web.go_forward(1); } } _ => {} } } tab(id).unwrap_or(Value::Null) } _ => Value::Null,
                }
            }
            "exec" => {
                let t = v["tab"].as_i64().unwrap_or(-1); if !boleh(t) { return tolak(); } let Some(w) = self.view(t) else { return tolak() }; let (kode, ekspresi) = if let Some(c) = v["code"].as_str() { (c.to_string(), true) } else { let mut o = String::new(); for f in v["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()) { match ext::read(&x, f) { Some(b) => { o += &String::from_utf8_lossy(&b); o.push_str("\n;\n"); } None => return json!({"error": format!("Could not load file: '{f}'.")}) } } (o, false) };
                let main = v["world"] == "MAIN"; let bungkus = { let (id, x) = (v["id"].clone(), web::token().untuk(e).1); move |k: &str, eks: bool| format!("window.dispatchEvent(new CustomEvent('rasi-jalan-{x}',{{detail:[{id},{ep},function({}){{{}}},{main}]}}));", if main { "" } else { "chrome,browser" }, if eks { format!("return (\n{k}\n)") } else { format!("\n;{k}\n") }) };
                let (id, ex, k2, vw) = (v["id"].clone(), e.to_string(), kode.clone(), w.clone()); let gagal = move |a: &mut App, m: String| { a.catat(t, 3, format!("Skrip ekstensi gagal: {m}")); ext::to_ep(ep, &ex, &json!({"t": "reply", "id": id, "data": [{"frameId": 0, "documentId": "d", "result": null}]})); };
                let b1 = bungkus(&kode, ekspresi); self.js(&w, b1, move |a, r| if let Err(m) = r { if ekspresi { let b2 = bungkus(&k2, false); a.js(&vw, b2, move |a, r| if let Err(m) = r { gagal(a, m) }); } else { gagal(a, m) } }); json!(1)
            }
            "css" => { let t = v["tab"].as_i64().unwrap_or(-1); if !boleh(t) { return tolak(); } let mut c = s("css"); for f in v["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()) { if let Some(b) = ext::read(&x, f) { c.push('\n'); c.push_str(&String::from_utf8_lossy(&b)); } } if let Some(w) = self.view(t) { self.js(&w, format!("(()=>{{const M=(window[Symbol.for('rasi-css')]||=new Map()),c={},o=M.get(c);if(o){{document.adoptedStyleSheets=[...document.adoptedStyleSheets].filter(x=>x!==o);M.delete(c)}}if({}){{const s=new CSSStyleSheet();s.replaceSync(c);M.set(c,s);document.adoptedStyleSheets=[...document.adoptedStyleSheets,s]}}}})()", json!(c), v["add"] == true), |_, _| {}); } Value::Null }
            "regcs" => { { let mut d = x.dyn_scripts.lock().unwrap(); match v["op"].as_str() { Some("add" | "update") => for s in v["list"].as_array().into_iter().flatten() { let s = ext::script(s); d.retain(|y| y.id != s.id); d.push(s); }, Some("remove") => match v["ids"].as_array() { Some(l) => d.retain(|y| !l.iter().any(|i| i.as_str() == y.id.as_deref())), None => d.clear() }, _ => return Value::Array(d.iter().map(ext::script_json).collect()) } } ext::save_state(&x); self.pasang_skrip(e); Value::Null }
            "offscreen" => match v["op"].as_str() { Some("create") => { if self.offs.contains_key(e) { return json!({"error": "Only a single offscreen document may be created."}); } let u = s("url"); if !u.starts_with(&akar) { return json!({"error": "URL tidak diizinkan"}); } if let Some(b) = self.latar(&u) { self.offs.insert(e.into(), b); } Value::Null } Some("close") => { if let Some(b) = self.offs.remove(e) { self.lepas(b.id, None); } Value::Null } _ => json!(self.offs.contains_key(e)) },
            "cookies" if x.has("cookies") => self.cookies(v, |u| x.host_ok(u)),
            "download" if x.has("downloads") => { let (u, n) = (s("url"), s("name")); let n = n.rsplit(['/', '\\']).next().unwrap_or("").to_string(); if let Some(d) = u.strip_prefix("data:") { let (h, b) = d.split_once(',').unwrap_or(("", "")); let b = if h.ends_with(";base64") { net::b64(&String::from_utf8_lossy(&net::unpct(b))).unwrap_or_default() } else { net::unpct(b) }; let m = crate::unduh::simpan(&n, &b); self.say(m); } else if u.starts_with(&akar) { match Url::parse(&u).ok().and_then(|p| ext::read(&x, p.path())) { Some(b) => { let m = crate::unduh::simpan(if n.is_empty() { u.rsplit('/').next().unwrap_or("") } else { &n }, &b); self.say(m); } None => return json!({"error": "Invalid URL"}) } } else if u.starts_with("http") { self.unduh(&u, &n); } else { return json!({"error": "Invalid URL"}); } Value::Null }
            "dnr" => ext::dnr_call(&x, &s("f"), &v["a"]), "history" if x.has("history") || x.has("topSites") => internal::history_search(v), "bookmarks" if x.has("bookmarks") => json!([{"id": "0", "title": "", "children": [{"id": "1", "title": "Bilah bookmark", "children": internal::bookmarks().iter().enumerate().map(|(i, b)| json!({"id": (i + 10).to_string(), "title": b.0, "url": b.1})).collect::<Vec<_>>()}]}]),
            "ui" => { let o = s("op"); match &*o { "badge" => x.badge.lock().unwrap().entry(v["tab"].as_i64().unwrap_or(-1)).or_default().0 = s("text"), "badgeColor" => x.badge.lock().unwrap().entry(-1).or_default().1 = s("color"), "title" => *x.title.lock().unwrap() = v["text"].as_str().map(|s| s.into()), "popup" => *x.dyn_popup.lock().unwrap() = Some(s("path")), "menuAdd" => { let mut m = x.menus.lock().unwrap(); let id = s("id"); m.retain(|y| y.0 != id); m.push((id, s("title"), v["contexts"].as_array().map(|a| a.iter().filter_map(|c| c.as_str().map(|s| s.into())).collect()).unwrap_or_default())); } "menuDel" => x.menus.lock().unwrap().retain(|y| y.0 != s("id")), "menuClear" => x.menus.lock().unwrap().clear(), "tutup" => { self.q.borrow_mut().push_back(Ev::Lanjut(Box::new(move |a| if a.popup.as_ref().map_or(false, |p| p.id == vid) { a.close_popup() } else if let Some(i) = a.at(vid) { a.close(i) }))); } _ => (self.ui)(UiEvent::ExtUi(e.into(), v.clone())) } if o.starts_with("menu") { ext::save_state(&x); } self.dirty(); Value::Null }
            _ => json!({"error": format!("{op} tidak didukung")}),
        }
    }
    fn cookies(&self, v: &Value, ok: impl Fn(&str) -> bool) -> Value {
        let Some(m) = self.servo.as_ref().map(|s| s.site_data_manager()) else { return Value::Null }; let url = v["url"].as_str().map(|s| s.to_string()).or(v["domain"].as_str().map(|d| format!("https://{}/", d.trim_start_matches('.')))); let Some(u) = url.and_then(|u| Url::parse(&u).ok()) else { return json!([]) }; if !ok(u.as_str()) { return json!({"error": "No host permissions for cookies at url"}); } let t = |k: &str| v[k].as_str().unwrap_or("").replace([';', '\r', '\n'], ""); let h = u.host_str().unwrap_or("").to_string();
        let js = |c: &cookie::Cookie| json!({"name": c.name(), "value": c.value(), "domain": c.domain().map(|d| d.to_string()).unwrap_or(h.clone()), "hostOnly": c.domain().is_none(), "path": c.path().unwrap_or("/"), "secure": c.secure().unwrap_or(false), "httpOnly": c.http_only().unwrap_or(false), "sameSite": "unspecified", "session": c.expires().is_none(), "storeId": "0"});
        match v["op"].as_str().unwrap_or("") {
            "all" => Value::Array(m.cookies_for_url(u, servo::CookieSource::HTTP).iter().filter(|c| v["name"].as_str().map_or(true, |n| n == c.name())).map(js).collect()),
            o @ ("set" | "remove") => { let mut l = format!("{}={}", t("name"), if o == "set" { t("value") } else { String::new() }); if v["domain"].is_string() { l += &format!("; Domain={}", t("domain")); } l += &format!("; Path={}", if v["path"].is_string() { t("path") } else { "/".into() }); if v["secure"] == true || o == "remove" && u.scheme() == "https" { l += "; Secure"; } if v["httpOnly"] == true { l += "; HttpOnly"; } if o == "remove" { l += "; Max-Age=0"; } else if let Some(e) = v["expirationDate"].as_f64() { l += &format!("; Max-Age={}", e as i64 - net::now() as i64); } match cookie::Cookie::parse(l) { Ok(c) => { let r = js(&c); m.set_cookie_for_url(u, c.into_owned(), None); r } Err(_) => Value::Null } }
            _ => Value::Null,
        }
    }
    fn catat(&mut self, vid: i64, l: u8, s: String) { if !self.uji.is_empty() { println!("[{}{}] {s}", match l { 3 => "GALAT", 2 => "peringatan", 4 => "hasil", _ => "log" }, if self.at(vid).is_none() { " ekstensi" } else { "" }); } let i = self.at(vid).unwrap_or(self.cur); if let Some(t) = self.tabs.get_mut(i) { t.logs.push((l, s)); if t.logs.len() > 1000 { t.logs.drain(..200); } } if self.con { self.dirty(); } }

    // ---------- kejadian dari Servo ----------
    fn putar(&mut self) { if let Some(s) = self.servo.clone() { s.spin_event_loop(); } loop { let e = self.q.borrow_mut().pop_front(); let Some(e) = e else { break }; self.ev(e); } }
    fn ev(&mut self, e: Ev) {
        match e {
            Ev::Lanjut(f) => f(self),
            Ev::Bingkai(w) => { if self.popup.as_ref().map_or(false, |p| p.web.id() == w) || self.web().map_or(false, |x| x.id() == w) { self.redraw(); } }
            Ev::Url(w, u) => { if let Some(i) = self.tabs.iter().position(|t| t.web.id() == w) { let t = &mut self.tabs[i]; if t.url == u && t.pernah { return; } t.pernah = true; t.url = u.clone(); t.addr = None; let id = t.id; for e in ext::list() { e.badge.lock().unwrap().remove(&id); } internal::visit(&u); if i == self.cur { self.show_addr(); self.win_title(); } self.sync(); if let Some(x) = self.info(i) { ext::browser_event("tabs.onUpdated", json!([id, {"url": u, "status": "loading"}, x])); } self.dirty(); } }
            Ev::Judul(w, s) => { if let Some(i) = self.tabs.iter().position(|t| t.web.id() == w) { let t = &mut self.tabs[i]; t.title = if s.is_empty() { pretty(&t.url) } else { s }; let (u, s, id) = (t.url.clone(), t.title.clone(), t.id); internal::set_title(&u, &s); if i == self.cur { self.win_title(); } self.sync(); if let Some(x) = self.info(i) { ext::browser_event("tabs.onUpdated", json!([id, {"title": s}, x])); } self.dirty(); } }
            Ev::Muat(w, s) => {
                let Some(v) = self.vid(w) else { return }; if s == LoadStatus::HeadParsed { let d = self.at(v).map(|i| std::mem::take(&mut self.tabs[i].doc)).unwrap_or_default(); if self.at(v).is_some() { self.lepas(v, Some(&d)); } }
                if let Some(i) = self.at(v) { let selesai = matches!(s, LoadStatus::Complete | LoadStatus::Stopped); let l = self.tabs[i].loading; self.tabs[i].loading = !selesai; if !selesai && !l { self.tabs[i].icon = None; self.tabs[i].logs.clear(); } self.sync(); if selesai && l { if let Some(x) = self.info(i) { ext::browser_event("tabs.onUpdated", json!([v, {"status": "complete"}, x])); } } self.gerak = Instant::now(); self.ukur = Instant::now() - Duration::from_secs(1); self.dirty(); } else if s == LoadStatus::Complete { self.ukur_popup(); }
            }
            Ev::Riwayat(w, b, f) => { if let Some(t) = self.tabs.iter_mut().find(|t| t.web.id() == w) { t.back = b; t.fwd = f; self.dirty(); } }
            Ev::Kursor(w, c) => { if let Some(t) = self.tabs.iter_mut().find(|t| t.web.id() == w) { t.cursor = c; self.set_cursor(); } }
            Ev::Status(w, s) => { if let Some(t) = self.tabs.iter_mut().find(|t| t.web.id() == w) { if t.status != s { t.status = s; self.dirty(); } } }
            Ev::Ikon(w) => { if let Some(t) = self.tabs.iter_mut().find(|t| t.web.id() == w) { let im = t.web.favicon().and_then(|i| { let d = i.data(); let n = (i.width * i.height) as usize; let mut o = Vec::with_capacity(n * 4); match i.format { servo::PixelFormat::RGBA8 => o.extend_from_slice(d), servo::PixelFormat::BGRA8 => for c in d.chunks_exact(4) { o.extend([c[2], c[1], c[0], c[3]]); }, servo::PixelFormat::RGB8 => for c in d.chunks_exact(3) { o.extend([c[0], c[1], c[2], 255]); }, servo::PixelFormat::KA8 => for c in d.chunks_exact(2) { o.extend([c[0], c[0], c[0], c[1]]); }, servo::PixelFormat::K8 => for c in d { o.extend([*c, *c, *c, 255]); } } (o.len() == n * 4 && n > 0).then(|| Img::from_rgba(i.width, i.height, &o)) }); if let Some(im) = im { t.icon = Some(Arc::new(im)); self.dirty(); } } }
            Ev::Penuh(w, f) => { if self.web().map_or(false, |x| x.id() == w) && self.full != f { self.fullscreen(); } }
            Ev::Tutup(w) => { if let Some(v) = self.vid(w) { if let Some(i) = self.at(v) { self.close(i); } else if self.popup.as_ref().map_or(false, |p| p.id == v) { self.close_popup(); } } }
            Ev::Rusak(w, r) => { if let Some(v) = self.vid(w) { self.catat(v, 3, format!("Halaman berhenti bekerja: {r}")); if self.at(v).is_some() { self.say("Halaman ini berhenti bekerja. Muat ulang untuk mencoba lagi."); } } }
            Ev::Log(w, l, s) => { let v = self.vid(w).unwrap_or(-1); self.catat(v, l, s); }
            Ev::Notif(t, b) => self.say(format!("{t}: {b}")),
            Ev::Unduh(_, u, n) => { let n = crate::unduh::dari_header(&n).unwrap_or_default(); self.unduh(&u, &n); }
            Ev::Navigasi(w, r) => {
                let u = r.url.to_string(); let dari = self.view_url(w); let tab = self.tabs.iter().position(|t| t.web.id() == w); let ku = self.boleh.remove(&u) || dari.is_empty();
                if !ku && (r.url.scheme() == "rasi" && !dari.starts_with("rasi:") || r.url.scheme() == "file" && !dari.starts_with("file:")) { r.deny(); return; }
                if let (false, Some(i)) = (ku, tab) { if self.klik_baru.take().map_or(false, |t| t.elapsed() < Duration::from_millis(700)) { r.deny(); let f = self.tabs[i].id; self.open(&u, false, f); return; } }
                if !ku && r.url.scheme().starts_with("http") && crate::unduh::berkas(r.url.path()) { r.deny(); self.unduh(&u, ""); return; } r.allow();
            }
            Ev::Baru(w, r) => { if self.gerak.elapsed() > Duration::from_secs(3) || self.g.is_none() { self.say("Popup diblokir"); return; } let from = self.vid(w).unwrap_or(0); let cx = self.g.as_ref().unwrap().page_cx.clone(); let web = r.builder(cx).hidpi_scale_factor(euclid::Scale::new(self.sf)).user_content_manager(self.man.clone().unwrap()).delegate(self.dele.clone()).build(); let id = self.new_vid(); let baru = self.klik_baru.take().map_or(false, |t| t.elapsed() < Duration::from_millis(700)); self.sisip(id, web, "about:blank", !baru, from); }
            Ev::Izin(w, r) => { use servo::PermissionFeature as P; let n = match r.feature() { P::Geolocation => "mengetahui lokasi Anda", P::Notifications | P::Push => "mengirim notifikasi", P::Camera => "memakai kamera", P::Microphone => "memakai mikrofon", P::PersistentStorage | P::ScreenWakeLock(_) => { r.allow(); return; } _ => { r.deny(); return; } }; let v = self.vid(w).unwrap_or(-1); let h = Url::parse(&self.view_url(w)).ok().and_then(|u| u.host_str().map(|s| s.to_string())).unwrap_or_default(); self.dialog(v, "confirm", format!("Izinkan {h} {n}?"), "", Balas::Izin(r)); }
            Ev::Masuk(r) => { let m = format!("{} meminta masuk.\n\nNama pengguna:", r.url().host_str().unwrap_or("Situs ini")); let v = self.tabs.get(self.cur).map_or(-1, |t| t.id); self.dialog(v, "prompt", m, "", Balas::Masuk(r, None)); }
            // Servo juga mengirim ini saat <select> yang baru diklik mendapat fokus
            Ev::Lenyap(id) => { let baru = matches!(self.ctl, Some(EmbedderControl::SelectElement(_))) && self.clicks.0.elapsed() < Duration::from_millis(500); if !baru && self.ctl.as_ref().map_or(false, |c| c.id() == id) { self.ctl = None; self.menu = None; self.dirty(); } }
            Ev::Kontrol(w, c) => self.kontrol(w, c),
        }
    }
    fn view_url(&self, w: WebViewId) -> String { self.vid(w).and_then(|v| self.view(v)).and_then(|w| w.url()).map(|u| u.to_string()).unwrap_or_default() }
    fn dialog(&mut self, vid: i64, kind: &'static str, msg: String, def: &str, r: Balas) { let mut f = Field::default(); f.set(def); f.all(); let d = Dialog { vid, kind, msg, r, f }; if self.dlg.is_some() { self.tunggu.push_back(d); } else { self.dlg = Some(d); if let Some(i) = self.at(vid) { if i != self.cur { self.switch(i); } } self.foc = Foc::Dlg; } self.dirty(); }
    fn kontrol(&mut self, w: WebViewId, c: EmbedderControl) {
        let v = self.vid(w).unwrap_or(-1); let (ox, oy) = if let Some(p) = self.popup.as_ref().filter(|p| p.id == v) { let r = self.pop_rect(p); (r.x, r.y) } else { (0.0, self.top()) }; let sf = self.sf;
        match c {
            EmbedderControl::SimpleDialog(d) => {
                if let SimpleDialog::Prompt(mut p) = d { if p.message().starts_with("\u{1}rasi\u{1}") { let m = p.message().to_string(); let r = self.jembatan(v, &m); p.set_current_value(&r); p.confirm(); return; } let (m, d) = (p.message().to_string(), p.current_value().to_string()); if self.uji.is_empty() { self.dialog(v, "prompt", m, &d, Balas::Situs(SimpleDialog::Prompt(p))); } return; }
                let k = if matches!(d, SimpleDialog::Alert(_)) { "alert" } else { "confirm" }; let m = d.message().to_string(); if !self.uji.is_empty() || (self.at(v).is_none() && self.popup.as_ref().map_or(true, |p| p.id != v)) { self.catat(v, 1, format!("dialog {k}: {m}")); d.confirm(); return; } self.dialog(v, k, m, "", Balas::Situs(d));
            }
            EmbedderControl::SelectElement(s) => {
                let r = s.position(); let (x, y, y1, w0) = (ox + r.min.x as f32 / sf, oy + r.min.y as f32 / sf, oy + r.max.y as f32 / sf, (r.max.x - r.min.x) as f32 / sf); let ada = s.selected_options(); let f = fmt(13.0, false); let mut it: Vec<(String, String, Do)> = vec![]; let mut cur = 0;
                let mut satu = |it: &mut Vec<(String, String, Do)>, o: &servo::SelectElementOption, ind: &str| { if ada.contains(&o.id) { cur = it.len(); } it.push((format!("{ind}{}", if o.label.is_empty() { " " } else { &o.label }), String::new(), if o.is_disabled { Do::None } else { Do::Pilih(o.id) })); };
                for o in s.options() { match o { servo::SelectElementOptionOrOptgroup::Option(o) => satu(&mut it, o, ""), servo::SelectElementOptionOrOptgroup::Optgroup { label, options } => { it.push((label.clone(), String::new(), Do::None)); for o in options { satu(&mut it, o, "   "); } } } }
                let w = it.iter().map(|i| f.measure(&i.0) + 34.0).fold(w0, f32::max).min(self.w() - 16.0); let n = it.len() as f32; let below = self.h() - y1 - 8.0; let hh = (n * 26.0 + 10.0).min(below.max(180.0)); self.tutup_menu();
                self.menu = Some(Menu { x: x.min(self.w() - w - 8.0), y: if below < 180.0 { (y - hh).max(4.0) } else { y1 + 2.0 }, w, items: it, max: hh, scroll: ((cur as f32 * 26.0) - hh / 2.0).max(0.0).min((n * 26.0 + 10.0 - hh).max(0.0)), cur: Some(cur) }); self.ctl = Some(EmbedderControl::SelectElement(s)); self.dirty();
            }
            EmbedderControl::ContextMenu(m) => { let Some(w) = self.view(v) else { return m.dismiss() }; self.js(&w, "String(getSelection()||'')", move |a, r| { let sel = if let Ok(JSValue::String(s)) = r { s } else { String::new() }; a.konteks(m, sel, ox, oy); }); }
            EmbedderControl::FilePicker(p) => { let id = self.new_vid() as u64; let (banyak, folder) = (p.allow_select_multiple(), p.select_directory()); let pola: Vec<String> = p.filter_patterns().iter().map(|f| f.0.clone()).collect(); self.berkas.insert(id, p); self.pilih_berkas(id, v, banyak, folder, pola); }
            EmbedderControl::ColorPicker(c) => c.submit(), EmbedderControl::InputMethod(_) => {} #[allow(unreachable_patterns)] _ => {}
        }
    }
    #[cfg(windows)]
    fn pilih_berkas(&mut self, id: u64, _: i64, banyak: bool, folder: bool, pola: Vec<String>) { let ui = self.ui.clone(); std::thread::spawn(move || { let mut d = rfd::FileDialog::new(); if !pola.is_empty() { d = d.add_filter("Berkas", &pola); } let r = if folder { d.pick_folder().map(|p| vec![p]) } else if banyak { d.pick_files() } else { d.pick_file().map(|p| vec![p]) }; ui(UiEvent::Berkas(id, r)); }); }
    #[cfg(not(windows))]
    fn pilih_berkas(&mut self, id: u64, v: i64, _: bool, _: bool, _: Vec<String>) { self.dialog(v, "prompt", "Ketik jalur berkas yang akan diunggah:".into(), "", Balas::Berkas(id)); }
    fn konteks(&mut self, m: servo::ContextMenu, sel: String, ox: f32, oy: f32) {
        use servo::ContextMenuElementInformationFlags as F; let i = m.element_info().clone(); let r = m.position(); let (mx, my) = (ox + r.min.x as f32 / self.sf, oy + r.min.y as f32 / self.sf); let link = i.link_url.as_ref().map(|u| u.to_string()); let image = i.image_url.as_ref().map(|u| u.to_string()); let edit = i.flags.contains(F::EditableText); let mut l: Vec<(String, String, Do)> = vec![]; let mut kinds = vec!["all"]; let k = |a: &str, b: &str, d: Do| (a.to_string(), b.to_string(), d);
        if let Some(u) = &link { kinds.push("link"); l.push(k("Buka tautan di tab baru", "", Do::OpenBg(u.clone()))); l.push(k("Simpan tautan", "", Do::Save(u.clone()))); l.push(k("Salin alamat tautan", "", Do::Copy(u.clone()))); }
        if let Some(u) = &image { kinds.push("image"); l.push(k("Buka gambar di tab baru", "", Do::OpenBg(u.clone()))); l.push(k("Simpan gambar", "", Do::Save(u.clone()))); l.push(k("Salin alamat gambar", "", Do::Copy(u.clone()))); }
        if edit { kinds.push("editable"); l.push(k("Potong", "Ctrl+X", Do::Kelola(ContextMenuAction::Cut))); l.push(k("Salin", "Ctrl+C", Do::Kelola(ContextMenuAction::Copy))); l.push(k("Tempel", "Ctrl+V", Do::Kelola(ContextMenuAction::Paste))); l.push(k("Pilih semua", "Ctrl+A", Do::Kelola(ContextMenuAction::SelectAll))); }
        if !sel.trim().is_empty() { kinds.push("selection"); if !edit { l.push(k("Salin", "Ctrl+C", Do::Copy(sel.clone()))); } let s: String = sel.trim().chars().take(24).collect(); l.push((format!("Cari \"{s}\""), String::new(), Do::OpenBg(internal::resolve(&format!("{} ", sel.trim().replace('\n', " ")))))); }
        if kinds.len() == 1 { kinds.push("page"); l.push(k("Kembali", "Alt+←", Do::Back)); l.push(k("Muat ulang", "Ctrl+R", Do::Reload)); l.push(k("Lihat sumber", "Ctrl+U", Do::Source)); l.push(k("Konsol", "F12", Do::Console)); }
        for e in ext::list() { if !e.enabled { continue; } for (id, t, c) in e.menus.lock().unwrap().iter() { if c.iter().any(|c| c == "all" || kinds.contains(&c.as_str())) { l.push((t.replace("%s", &sel.trim().chars().take(20).collect::<String>()), e.name.chars().take(18).collect(), Do::ExtMenu(e.id.clone(), id.clone(), sel.trim().to_string(), link.clone().or(image.clone()).unwrap_or_default()))); } } }
        self.tutup_menu(); self.ctl = Some(EmbedderControl::ContextMenu(m)); self.popmenu(mx, my, l);
    }
    fn tutup_menu(&mut self) { self.menu = None; match self.ctl.take() { Some(EmbedderControl::ContextMenu(m)) => m.dismiss(), Some(EmbedderControl::SelectElement(s)) => s.submit(), _ => {} } }

    // ---------- pesan antar-thread ----------
    fn event(&mut self, ev: UiEvent) {
        match ev {
            UiEvent::Bangun => self.putar(), UiEvent::Toast(s) => self.say(s), UiEvent::Settings => self.dirty(),
            UiEvent::Sinyal(v) => { if let Some(w) = self.view(v) { if self.titik.values().any(|t| t.vid == v && t.atas && !t.q.lock().unwrap().is_empty()) { self.js(&w, "window.dispatchEvent(new Event('rasi-sinyal'))", |_, _| {}); } } }
            UiEvent::HapusCookie => { if let Some(s) = &self.servo { s.site_data_manager().clear_cookies(None); } self.say("Semua cookie dihapus"); }
            UiEvent::ExtChanged => { self.icons.clear(); self.sync_ext(); }
            UiEvent::PilihEkstensi(v) => { #[cfg(windows)] { let ui = self.ui.clone(); std::thread::spawn(move || ui(UiEvent::Folder(v, rfd::FileDialog::new().set_title("Pilih folder ekstensi").pick_folder()))); } #[cfg(not(windows))] { let _ = v; self.say("Ketik jalur folder ekstensi di kolom"); } }
            UiEvent::Folder(v, p) => { if let (Some(w), Some(p)) = (self.view(v), p) { self.js(&w, format!("window.terpilih&&terpilih({})", json!(p.to_string_lossy())), |_, _| {}); } }
            UiEvent::Berkas(id, l) => { if let Some(mut p) = self.berkas.remove(&id) { match l { Some(l) if !l.is_empty() => { p.select(&l); p.submit(); } _ => p.dismiss() } } }
            UiEvent::ExtUi(id, v) => { let Some(e) = ext::get(&id) else { return }; match v["op"].as_str().unwrap_or("") {
                "installed" => { self.matikan(&id); self.pasang_skrip(&id); self.sync_ext(); self.pasca(&id, "runtime.onInstalled", json!({"reason": "install"})); self.say(format!("{} terpasang", e.name)); }
                "reload" => { self.matikan(&id); ext::set_enabled(&id, true); self.icons.clear(); self.pasang_skrip(&id); self.sync_ext(); self.pasca(&id, "runtime.onInstalled", json!({"reason": "update"})); } "options" => { if let Some(o) = &e.options { let u = format!("chrome-extension://{id}/{}", o.trim_start_matches('/')); self.close_popup(); self.open(&u, true, 0); } }
                "notify" => self.say(format!("{}: {}", v["title"].as_str().unwrap_or(""), v["text"].as_str().unwrap_or(""))),
                // popup yang dibuka program: tanpa klik pengguna, activeTab tidak diberikan
                "openPopup" => { let x = self.w() - 60.0; let g = e.grants.lock().unwrap().clone(); if let Some(p) = v["path"].as_str() { let old = std::mem::replace(&mut *e.dyn_popup.lock().unwrap(), Some(p.into())); self.close_popup(); self.action(&id, x); *e.dyn_popup.lock().unwrap() = old; } else { self.action(&id, x); } *e.grants.lock().unwrap() = g; } _ => self.dirty() } }
        }
    }
    fn popmenu(&mut self, x: f32, y: f32, items: Vec<(String, String, Do)>) { let f = fmt(13.5, false); let w = items.iter().map(|i| f.measure(&i.0) + if i.1.is_empty() { 0.0 } else { f.measure(&i.1) + 30.0 } + 32.0).fold(190.0, f32::max).min(420.0); let h = items.len() as f32 * 26.0 + 10.0; self.menu = Some(Menu { x: x.min(self.w() - w - 6.0).max(4.0), y: if y + h > self.h() - 4.0 { (self.h() - h - 4.0).max(4.0) } else { y }, w, items, max: h.min(self.h() - 8.0), scroll: 0.0, cur: None }); self.dirty(); }
    fn run(&mut self, d: Do) {
        let from = self.tabs.get(self.cur).map_or(0, |t| t.id);
        match d {
            Do::New => { self.open("rasi://tab-baru", true, 0); } Do::Open(u) => { self.open(&u, true, 0); } Do::OpenBg(u) => { if u.starts_with("http") || u.starts_with("file") { self.open(&u, false, from); } } Do::Save(u) => self.unduh(&u, ""), Do::Reopen => { if let Some(u) = self.closed.pop() { self.open(&u, true, 0); } }
            Do::Find => { if self.find.is_none() { self.find = Some(Field::default()); self.find_msg.clear(); } if let Some(f) = &mut self.find { f.all(); } self.foc = Foc::Find; if let Some(w) = self.web() { w.set_focused(false); } } Do::Zoom(d) => self.zoom(d), Do::Console => { self.con = !self.con; self.foc = if self.con { Foc::Con } else { Foc::Page }; self.resize_all(); }
            Do::Source => { if let Some(w) = self.web() { let u = self.tabs[self.cur].url.clone(); self.js(&w, "(document.doctype?'<!DOCTYPE '+document.doctype.name+'>\\n':'')+document.documentElement.outerHTML", move |a, r| if let Ok(JSValue::String(s)) = r { internal::set_source(&u, &s); a.open("rasi://sumber", true, from); }); } }
            Do::Copy(s) => { self.copy(s); if let Some(EmbedderControl::ContextMenu(m)) = self.ctl.take() { m.dismiss(); } } Do::Kelola(x) => { if let Some(EmbedderControl::ContextMenu(m)) = self.ctl.take() { m.select(x); } } Do::Pilih(i) => { if let Some(EmbedderControl::SelectElement(mut s)) = self.ctl.take() { if s.allow_select_multiple() { let mut l = s.selected_options(); if l.contains(&i) { l.retain(|x| *x != i); } else { l.push(i); } s.select(l); } else { s.select(vec![i]); } s.submit(); } }
            Do::Back => self.back(), Do::Reload => self.reload(), Do::ExtMenu(e, i, sel, link) => { let t = self.info(self.cur).unwrap_or(Value::Null); let mut a = json!({"menuItemId": i, "pageUrl": self.tabs[self.cur].url, "frameId": 0, "editable": false}); if !sel.is_empty() { a["selectionText"] = json!(sel); } if !link.is_empty() { a["linkUrl"] = json!(link); a["srcUrl"] = json!(link); } if let Some(x) = ext::get(&e) { if x.has("activeTab") { x.grants.lock().unwrap().push(from); } } ext::broadcast(&e, None, &json!({"t": "event", "name": "contextMenus.onClicked", "args": [a, t]})); }
            Do::Ext(e) => { let x = self.w() - 60.0; self.action(&e, x) } Do::Full => self.fullscreen(), Do::Quit => self.quit(), Do::None => {}
        }
        self.dirty();
    }
    fn fullscreen(&mut self) { self.full = !self.full; if !self.full { if let Some(w) = self.web() { w.exit_fullscreen(); } } if let Some(w) = &self.win { w.set_fullscreen(if self.full { Some(Fullscreen::Borderless(None)) } else { None }); } self.resize_all(); }
    fn pop_rect(&self, p: &Popup) -> Rect { let w = p.w.min(self.w() - 16.0); let s = |v: f32| (v * self.sf).round() / self.sf; Rect::new(s((p.ax - w + 20.0).clamp(8.0, (self.w() - w - 8.0).max(8.0))), s(TOP + 2.0), w, p.ht.min(self.h() - TOP - 14.0)) }

    // ---------- gambar ----------
    /// Gambar lapisan bilah alat. Hasilnya bitmap transparan setinggi yang diperlukan.
    fn lapisan(&mut self) -> (Vec<u32>, i32) {
        let (w, h) = (self.size.0 as i32, self.size.1 as i32); let mut ras = std::mem::replace(&mut self.ras, Raster::new()); let sf = self.sf; let (ww, hh) = (self.w(), self.h()); self.zones.clear(); let a = self.area();
        let atas = self.popup.is_some() || self.menu.is_some() || self.dlg.is_some() || self.con || self.find.is_some() || self.toast.is_some() || !self.sugs.is_empty() || self.tabs.get(self.cur).map_or(false, |t| !t.status.is_empty() || t.gulir.2 > t.gulir.1 + 1.0);
        let ch = if atas { h } else { ((self.top() * sf).round() as i32).clamp(1, h) }; let mut p = Painter::new(w, ch, 0, &mut ras, sf); self.zones.push((a, Z::Page));
        let m = self.mouse; let hov = |r: &Rect| r.has(m.0, m.1); let free = self.menu.is_none() && self.dlg.is_none();
        if let Some((y, vh, dh)) = self.tabs.get(self.cur).map(|t| t.gulir) { if dh > vh + 1.0 && !self.full { let t = (a.h * vh / dh).max(30.0); let y = a.y + (a.h - t) * (y / (dh - vh)).clamp(0.0, 1.0); let bar = Rect::new(a.w - 12.0, a.y, 12.0, a.h); let on = (hov(&bar) && free) || self.bar_drag.is_some(); let bw = if on { 9.0 } else { 6.0 }; p.rect(&Rect::new(a.w - bw - 2.0, y + 2.0, bw, t - 4.0), Color(90, 105, 102, if on { 200 } else { 130 }), &[bw / 2.0; 8]); self.zones.push((bar, Z::VBar)); } }
        if !self.full {
            // deretan tab
            p.rect(&Rect::new(0.0, 0.0, ww, TABH), STRIP, &[0.0; 8]); let n = self.tabs.len() as f32; let tw = ((ww - 56.0) / n).clamp(44.0, 216.0); let f = fmt(13.0, false);
            for i in 0..self.tabs.len() { let r = Rect::new(8.0 + i as f32 * tw, 5.0, tw - 3.0, TABH - 5.0); let act = i == self.cur; let ho = hov(&r) && free; if act { p.rect(&Rect::new(r.x, r.y, r.w, r.h), BAR, &[7.0, 7.0, 0.0, 0.0, 7.0, 7.0, 0.0, 0.0]); } else if ho { p.rect(&Rect::new(r.x, r.y, r.w, r.h - 4.0), HOV, &[7.0; 8]); }
                self.zones.push((r, Z::Tab(i))); let t = &self.tabs[i]; let ir = Rect::new(r.x + 10.0, r.y + 8.5, 16.0, 16.0); if t.loading { let ang = self.last_draw.elapsed().as_secs_f32(); let _ = ang; let k = (Instant::now().duration_since(self.blink).as_millis() / 120 % 8) as f32; for d in 0..8 { let a = d as f32 * std::f32::consts::TAU / 8.0; let al = 40 + (((d as f32 - k).rem_euclid(8.0)) * 26.0) as u8; p.rect(&Rect::new(ir.x + 6.8 + a.cos() * 5.5, ir.y + 6.8 + a.sin() * 5.5, 2.6, 2.6), Color(ACC.0, ACC.1, ACC.2, al), &[1.3; 8]); } } else if let Some(im) = &t.icon { p.draw(&ir, im, None, 2.0); } else { ic(&mut p, "page", &ir, 16.0, DIM, sf); }
                let show_x = act || ho; let room = r.w - 34.0 - if show_x { 26.0 } else { 8.0 }; if room > 12.0 { let s = elide(&f, &t.title, room); label(&mut p, &f, &s, r.x + 32.0, r.y + 16.5, if act { INK } else { DIM }); }
                if show_x && r.w > 58.0 { let c = Rect::new(r.x + r.w - 25.0, r.y + 7.0, 19.0, 19.0); if hov(&c) && free { p.rect(&c, Color(20, 70, 64, 40), &[4.0; 8]); } ic(&mut p, "x", &c, 13.0, if hov(&c) { INK } else { DIM }, sf); self.zones.push((c, Z::Close(i))); } }
            let nr = Rect::new(8.0 + n * tw + 3.0, 8.0, 26.0, 24.0); if hov(&nr) && free { p.rect(&nr, HOV, &[5.0; 8]); } ic(&mut p, "plus", &nr, 17.0, INK, sf); self.zones.push((nr, Z::New));
            // bilah alat
            p.rect(&Rect::new(0.0, TABH, ww, TOOLH), BAR, &[0.0; 8]); p.rect(&Rect::new(0.0, TOP - 1.0, ww, 1.0), LINE, &[0.0; 8]); let (bk, fw, ld, url) = self.tabs.get(self.cur).map_or((false, false, false, String::new()), |t| (t.back, t.fwd, t.loading, t.url.clone()));
            let mut x = 8.0; for (z, ico, on) in [(Z::Back, "back", bk), (Z::Fwd, "fwd", fw), (Z::Reload, if ld { "stop" } else { "reload" }, true)] { let r = Rect::new(x, TABH + 7.0, 32.0, 32.0); if on && hov(&r) && free { p.rect(&r, HOV, &[6.0; 8]); } ic(&mut p, ico, &r, 19.0, if on { INK } else { Color(170, 184, 181, 255) }, sf); if on { self.zones.push((r, z)); } x += 34.0; }
            let mut rx = ww - 8.0; let mr = Rect::new(rx - 32.0, TABH + 7.0, 32.0, 32.0); if (hov(&mr) && free) || false { p.rect(&mr, HOV, &[6.0; 8]); } ic(&mut p, "menu", &mr, 19.0, INK, sf); self.zones.push((mr, Z::Menu)); rx -= 36.0;
            let pr = Rect::new(rx - 32.0, TABH + 7.0, 32.0, 32.0); if hov(&pr) && free { p.rect(&pr, HOV, &[6.0; 8]); } ic(&mut p, "ext", &pr, 19.0, INK, sf); self.zones.push((pr, Z::Puzzle)); rx -= 34.0;
            let tid = self.tabs.get(self.cur).map_or(0, |t| t.id); let exts: Vec<_> = ext::list().into_iter().filter(|e| e.enabled && (e.popup.is_some() || e.dyn_popup.lock().unwrap().is_some() || e.man["action"].is_object() || e.man["browser_action"].is_object())).take(6).collect();
            for e in exts.iter().rev() { let r = Rect::new(rx - 32.0, TABH + 7.0, 32.0, 32.0); let open = self.popup.as_ref().map_or(false, |q| q.ext == e.id); if (hov(&r) && free) || open { p.rect(&r, HOV, &[6.0; 8]); } let q = Rect::new(r.x + 7.0, r.y + 7.0, 18.0, 18.0); match self.ext_icon(e, (32.0 * sf) as u32) { Some(i) => p.draw(&q, &i, None, 3.0), None => { p.rect(&q, ACC, &[4.0; 8]); let f = fmt(12.0, true); let c = e.name.chars().next().unwrap_or('?').to_uppercase().to_string(); label(&mut p, &f, &c, q.x + (18.0 - f.measure(&c)) / 2.0, q.y + 9.0, WHITE); } }
                let b = e.badge.lock().unwrap(); let tx = b.get(&tid).map(|x| x.0.clone()).filter(|x| !x.is_empty()).or(b.get(&-1).map(|x| x.0.clone())).unwrap_or_default(); if !tx.is_empty() { let f = fmt(9.5, true); let bw = f.measure(&tx) + 6.0; let c = b.get(&-1).map(|x| x.1.clone()).filter(|c| !c.is_empty()).map(|c| warna(&c)).unwrap_or(ACC); let br = Rect::new(r.x + r.w - bw - 1.0, r.y + r.h - 14.0, bw, 13.0); p.rect(&br, c, &[3.0; 8]); label(&mut p, &f, &tx, br.x + 3.0, br.y + 6.5, WHITE); } drop(b); self.zones.push((r, Z::Ext(e.id.clone()))); rx -= 34.0; }
            // bilah alamat
            let ar = Rect::new(x + 4.0, TABH + 6.0, (rx - x - 10.0).max(60.0), 34.0); let foc = self.foc == Foc::Addr; p.rect(&ar, WHITE, &[7.0; 8]); p.frame(&ar, if foc { 2.0 } else { 1.0 }, if foc { ACC } else { LINE }, 7.0); let sec = if url.starts_with("https:") { "lock" } else if url.starts_with("rasi:") || url.is_empty() { "find" } else if url.starts_with("chrome-extension:") { "ext" } else { "info" }; ic(&mut p, sec, &Rect::new(ar.x + 6.0, ar.y, 24.0, ar.h), 16.0, DIM, sf); self.zones.push((ar, Z::Addr));
            let sr = Rect::new(ar.x + ar.w - 32.0, ar.y + 3.0, 28.0, 28.0); let can = url.starts_with("http") || url.starts_with("file"); if can { let on = internal::is_bookmarked(&url); if hov(&sr) && free { p.rect(&sr, HOV, &[5.0; 8]); } ic(&mut p, if on { "starf" } else { "star" }, &sr, 18.0, if on { ACC } else { DIM }, sf); self.zones.push((sr, Z::Star)); }
            let fr = Rect::new(ar.x + 34.0, ar.y, ar.w - 34.0 - if can { 36.0 } else { 8.0 }, ar.h); let bl = self.blink.elapsed().as_millis() / 530 % 2 == 0;
            if !foc && !self.addr.t.is_empty() { let s = self.addr.str(); let f = fmt(14.0, false); let sch = s.find("://").map_or(0, |i| i + 3); let he = s[sch..].find('/').map_or(s.len(), |i| sch + i); let (a1, b1) = (&s[..he], &s[he..]); p.clip_in(&fr); label(&mut p, &f, a1, fr.x, fr.y + fr.h / 2.0, INK); let r = elide(&f, b1, (fr.w - f.measure(a1)).max(10.0)); label(&mut p, &f, &r, fr.x + f.measure(a1), fr.y + fr.h / 2.0, DIM); p.clip_out(); } else { field(&mut p, &mut self.addr, &fr, &fmt(14.0, false), foc, bl, "Cari atau ketik alamat"); }
            if ld { let k = (self.blink.elapsed().as_millis() % 1400) as f32 / 1400.0; let bw = ww * 0.25; p.rect(&Rect::new(-bw + (ww + bw) * k, TOP - 2.0, bw, 2.0), ACC, &[0.0; 8]); }
            if foc && !self.sugs.is_empty() { let r = Rect::new(ar.x, ar.y + ar.h + 4.0, ar.w, self.sugs.len() as f32 * 34.0 + 10.0); p.drop_shadow(&r, 8.0); p.rect(&r, WHITE, &[8.0; 8]); p.frame(&r, 1.0, LINE, 8.0); let f = fmt(13.5, false); for (i, (t, u)) in self.sugs.iter().enumerate() { let q = Rect::new(r.x + 5.0, r.y + 5.0 + i as f32 * 34.0, r.w - 10.0, 34.0); if self.sug == Some(i) || hov(&q) { p.rect(&q, HOV, &[5.0; 8]); } let t = elide(&f, t, q.w * 0.55); label(&mut p, &f, &t, q.x + 12.0, q.y + 17.0, INK); let x = q.x + 24.0 + f.measure(&t); let u = elide(&f, &pretty(u), (q.x + q.w - x - 10.0).max(0.0)); label(&mut p, &f, &u, x, q.y + 17.0, DIM); self.zones.push((q, Z::Sug(i))); } }
        }
        let bl = self.blink.elapsed().as_millis() / 530 % 2 == 0;
        // konsol
        if self.con { let y = a.y + a.h; let r = Rect::new(0.0, y, ww, hh - y); p.rect(&r, WHITE, &[0.0; 8]); p.rect(&Rect::new(0.0, y, ww, 1.0), LINE, &[0.0; 8]); self.zones.push((r, Z::Con)); let f = fmt(13.0, true); label(&mut p, &f, "Konsol", 14.0, y + 16.0, INK); let c = Rect::new(ww - 34.0, y + 4.0, 24.0, 24.0); if hov(&c) { p.rect(&c, HOV, &[4.0; 8]); } ic(&mut p, "x", &c, 15.0, DIM, sf); self.zones.push((c, Z::ConClose)); let mf = mono(12.5); let body = Rect::new(0.0, y + 32.0, ww, r.h - 66.0); p.clip_in(&body); let mut yy = body.y + body.h - 10.0 + self.con_scroll; if let Some(t) = self.tabs.get(self.cur) { for (l, s) in t.logs.iter().rev() { let ls = wrap(&mf, &s.chars().take(2000).collect::<String>(), ww - 44.0); for q in ls.iter().rev() { if yy < body.y - 20.0 { break; } if yy < body.y + body.h + 20.0 { label(&mut p, &mf, q, 26.0, yy, match l { 3 => RED, 2 => Color(150, 100, 0, 255), 4 => ACC, _ => INK }); } yy -= 18.0; } if yy < body.y - 20.0 { break; } } } p.clip_out(); let ir = Rect::new(0.0, r.y + r.h - 34.0, ww, 34.0); p.rect(&Rect::new(0.0, ir.y, ww, 1.0), LINE, &[0.0; 8]); label(&mut p, &mf, "›", 12.0, ir.y + 17.0, ACC); let foc = self.foc == Foc::Con; field(&mut p, &mut self.conf, &Rect::new(26.0, ir.y, ww - 40.0, 34.0), &mf, foc, bl, "Ketik JavaScript lalu Enter"); self.zones.push((ir, Z::ConField)); }
        // bilah cari di halaman
        if self.find.is_some() { let r = Rect::new(ww - 372.0, a.y + 8.0, 356.0, 42.0); p.drop_shadow(&r, 8.0); p.rect(&r, WHITE, &[8.0; 8]); p.frame(&r, 1.0, LINE, 8.0); self.zones.push((r, Z::FindField)); let f = fmt(12.5, false); let ms = self.find_msg.clone(); let mw = f.measure(&ms); let foc = self.foc == Foc::Find; let fr = Rect::new(r.x + 14.0, r.y, r.w - 124.0 - mw, r.h); field(&mut p, self.find.as_mut().unwrap(), &fr, &fmt(14.0, false), foc, bl, "Cari di halaman"); label(&mut p, &f, &ms, r.x + r.w - 104.0 - mw, r.y + 21.0, DIM); for (i, (z, n)) in [(Z::FindPrev, "up"), (Z::FindNext, "down"), (Z::FindClose, "x")].into_iter().enumerate() { let q = Rect::new(r.x + r.w - 96.0 + i as f32 * 30.0, r.y + 7.0, 28.0, 28.0); if hov(&q) { p.rect(&q, HOV, &[5.0; 8]); } ic(&mut p, n, &q, 16.0, INK, sf); self.zones.push((q, z)); } }
        // status tautan
        if let Some(s) = self.tabs.get(self.cur).map(|t| t.status.clone()).filter(|s| !s.is_empty() && self.menu.is_none()) { let f = fmt(12.0, false); let s = elide(&f, &s, ww * 0.6); let r = Rect::new(0.0, a.y + a.h - 24.0, f.measure(&s) + 20.0, 24.0); p.rect(&r, BAR, &[0.0, 6.0, 0.0, 0.0, 0.0, 6.0, 0.0, 0.0]); label(&mut p, &f, &s, 10.0, r.y + 12.0, DIM); }
        // popup ekstensi: isinya digambar Servo, di sini hanya bayangan dan lubangnya
        if let Some(q) = &self.popup { if q.shown { let r = self.pop_rect(q); p.drop_shadow(&r, 6.0); p.frame(&Rect::new(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0), 1.0, LINE, 0.0); p.erase(&r); self.zones.push((r, Z::PopupPage)); } }
        // menu
        if let Some(mn) = &self.menu { let r = Rect::new(mn.x, mn.y, mn.w, mn.max); p.drop_shadow(&r, 8.0); p.rect(&r, WHITE, &[8.0; 8]); p.frame(&r, 1.0, LINE, 8.0); let f = fmt(13.5, false); p.clip_in(&Rect::new(r.x, r.y + 2.0, r.w, r.h - 4.0)); for (i, (t, k, d)) in mn.items.iter().enumerate() { let q = Rect::new(r.x + 4.0, r.y + 5.0 + i as f32 * 26.0 - mn.scroll, r.w - 8.0, 26.0); if q.y + q.h < r.y || q.y > r.y + r.h { continue; } if t.is_empty() { p.rect(&Rect::new(q.x + 6.0, q.y + 12.5, q.w - 12.0, 1.0), LINE, &[0.0; 8]); continue; } let off = matches!(d, Do::None); if mn.cur == Some(i) { p.rect(&q, Color(ACC.0, ACC.1, ACC.2, 34), &[5.0; 8]); } if hov(&q) && !off { p.rect(&q, HOV, &[5.0; 8]); } let kw = if k.is_empty() { 0.0 } else { f.measure(k) + 14.0 }; let s = elide(&f, t, q.w - 20.0 - kw); label(&mut p, &f, &s, q.x + 10.0, q.y + 13.0, if off { DIM } else { INK }); if !k.is_empty() { label(&mut p, &f, k, q.x + q.w - f.measure(k) - 10.0, q.y + 13.0, DIM); } self.zones.push((q.inter(&r), Z::Item(i))); } p.clip_out(); }
        // dialog
        if let Some(d) = &mut self.dlg { p.rect(&Rect::new(0.0, 0.0, ww, hh), Color(20, 40, 38, 70), &[0.0; 8]); let f = fmt(14.0, false); let ls = wrap(&f, &d.msg, 380.0); let ls = &ls[..ls.len().min(18)]; let pr = matches!(d.kind, "prompt" | "sandi"); let bh = 104.0 + ls.len() as f32 * 21.0 + if pr { 48.0 } else { 0.0 }; let r = Rect::new((ww - 430.0) / 2.0, TOP + 40.0, 430.0, bh); p.drop_shadow(&r, 10.0); p.rect(&r, WHITE, &[10.0; 8]); self.zones.push((Rect::new(0.0, 0.0, ww, hh), Z::DlgField)); for (i, l) in ls.iter().enumerate() { label(&mut p, &f, l, r.x + 24.0, r.y + 34.0 + i as f32 * 21.0, INK); } let mut y = r.y + 34.0 + ls.len() as f32 * 21.0; if pr { let q = Rect::new(r.x + 24.0, y, r.w - 48.0, 36.0); p.frame(&q, 1.0, ACC, 6.0); if d.kind == "sandi" { let mut s = d.f.clone(); s.t = vec!['•'; s.t.len()]; field(&mut p, &mut s, &Rect::new(q.x + 10.0, q.y, q.w - 20.0, q.h), &f, true, bl, ""); } else { field(&mut p, &mut d.f, &Rect::new(q.x + 10.0, q.y, q.w - 20.0, q.h), &f, true, bl, ""); } y += 48.0; } let _ = y; let by = r.y + r.h - 52.0; let mut bx = r.x + r.w - 24.0; let mut btns = vec![(Z::Ok, if d.kind == "confirm" { "Ya" } else { "OK" })]; if d.kind != "alert" { btns.push((Z::Cancel, "Batal")); } for (z, t) in btns { let bw = f.measure(t) + 36.0; let q = Rect::new(bx - bw, by, bw, 34.0); let ok = z == Z::Ok; p.rect(&q, if ok { ACC } else { Color(227, 235, 233, 255) }, &[6.0; 8]); if hov(&q) { p.rect(&q, Color(0, 0, 0, 24), &[6.0; 8]); } label(&mut p, &f, t, q.x + 18.0, q.y + 17.0, if ok { WHITE } else { INK }); self.zones.push((q, z)); bx -= bw + 10.0; } }
        if let Some((s, t)) = &self.toast { if t.elapsed() < Duration::from_secs(4) { let f = fmt(13.5, false); let s = elide(&f, s, ww - 80.0); let w = f.measure(&s) + 36.0; let r = Rect::new((ww - w) / 2.0, hh - 62.0, w, 38.0); p.rect(&r, Color(24, 48, 45, 240), &[8.0; 8]); label(&mut p, &f, &s, r.x + 18.0, r.y + 19.0, WHITE); } else { self.toast = None; } }
        let px = p.cv.px; self.ras = ras; self.last_draw = Instant::now(); (px, ch)
    }

    /// Gabungkan halaman, popup, dan bilah alat ke jendela.
    fn draw(&mut self) {
        if self.g.is_none() || self.size.0 == 0 { return; } if let Some(w) = self.web() { w.paint(); } if let Some(p) = &self.popup { if p.shown { p.web.paint(); } }
        let lap = if self.kotor { self.kotor = false; Some(self.lapisan()) } else { None }; let (w, h) = (self.size.0 as i32, self.size.1 as i32); let a = self.area(); let sf = self.sf; let pr = self.popup.as_ref().filter(|p| p.shown).map(|p| (self.pop_rect(p), p.cx.clone())); let g = self.g.as_mut().unwrap();
        if g.win_cx.make_current().is_err() { return; } g.win_cx.prepare_for_rendering(); let gl = g.gl.clone(); let kotak = |r: &Rect| { let (x, y, rw, rh) = ((r.x * sf).round() as i32, (r.y * sf).round() as i32, (r.w * sf).round() as i32, (r.h * sf).round() as i32); euclid::default::Rect::new(euclid::default::Point2D::new(x, h - y - rh), euclid::default::Size2D::new(rw, rh)) };
        if let Some(f) = g.page_cx.render_to_parent_callback() { f(&gl, kotak(&a)); } if let Some((r, cx)) = &pr { if let Some(f) = cx.render_to_parent_callback() { f(&gl, kotak(r)); } }
        if let Some((px, ch)) = lap { g.lapis.isi(&gl, w, ch, &px); } g.lapis.gambar(&gl, w, h); g.win_cx.present();
    }

    // ---------- input ----------
    fn zone(&self, x: f32, y: f32) -> Option<Z> { self.zones.iter().rev().find(|z| z.0.has(x, y)).map(|z| z.1.clone()) }
    fn set_cursor(&self) { let Some(w) = &self.win else { return }; let c = match &self.hot { Some(Z::Addr | Z::FindField | Z::ConField) => CursorIcon::Text, Some(Z::Page) => { let c = self.tabs.get(self.cur).map(|t| t.cursor.clone()).unwrap_or_default(); if let Cursor::Named(n) = &c { if format!("{n:?}") == "None" { w.set_cursor_visible(false); return; } w.set_cursor_visible(true); } map_cursor(&c) }, _ => CursorIcon::Default }; w.set_cursor(c); }
    fn titik_web(&self, z: &Z) -> Option<(WebView, WebViewPoint)> { let (x, y) = self.mouse; let (w, x, y) = match z { Z::Page => (self.web()?, x, y - self.top()), Z::PopupPage => { let p = self.popup.as_ref()?; let r = self.pop_rect(p); (p.web.clone(), x - r.x, y - r.y) } _ => return None }; Some((w, WebViewPoint::Device(servo::DevicePoint::new(x * self.sf, y * self.sf)))) }
    fn masuk(&self, z: &Z, f: impl FnOnce(WebViewPoint) -> servo::InputEvent) { if let Some((w, p)) = self.titik_web(z) { w.notify_input_event(f(p)); } }
    fn moved(&mut self) {
        if let Some(off) = self.bar_drag { let a = self.area(); let my = self.mouse.1; if let Some(t) = self.tabs.get_mut(self.cur) { let (_, vh, dh) = t.gulir; let th = (a.h * vh / dh.max(1.0)).max(30.0); let y = ((my - a.y - off) / (a.h - th).max(1.0)).clamp(0.0, 1.0) * (dh - vh).max(0.0); t.gulir.0 = y; let w = t.web.clone(); self.js(&w, format!("scrollTo({{top:{y},behavior:'instant'}})"), |_, _| {}); } self.dirty(); return; }
        let z = if self.page_down { self.down.clone() } else { self.zone(self.mouse.0, self.mouse.1) };
        if let Some(q @ (Z::Page | Z::PopupPage)) = &z { self.masuk(q, |p| servo::InputEvent::MouseMove(servo::MouseMoveEvent::new(p))); }
        if z != self.hot { if let (Some(Z::Page), false) = (&self.hot, z == Some(Z::Page)) { if let Some(w) = self.web() { w.notify_input_event(servo::InputEvent::MouseLeftViewport(Default::default())); } } let ui = |z: &Option<Z>| !matches!(z, Some(Z::Page | Z::PopupPage) | None); let d = ui(&self.hot) || ui(&z); self.hot = z.clone(); self.set_cursor(); if d { self.dirty(); } }
        if self.down == Some(Z::Addr) && self.foc == Foc::Addr { let i = self.fidx(); self.addr.c = i; self.dirty(); }
    }
    fn fidx(&self) -> usize { let r = self.zones.iter().find(|z| z.1 == Z::Addr).map_or(0.0, |z| z.0.x + 34.0); let f = fmt(14.0, false); f.index_at(&self.addr.str(), self.mouse.0 - r + self.addr.sx) }
    fn press(&mut self, b: u8, down: bool) {
        let (x, y) = self.mouse; self.gerak = Instant::now(); let tombol = match b { 0 => servo::MouseButton::Primary, 1 => servo::MouseButton::Auxiliary, _ => servo::MouseButton::Secondary };
        if !down {
            if self.bar_drag.take().is_some() { self.dirty(); return; } let d = self.down.take(); if self.page_down { self.page_down = false; if let Some(z) = &d { self.masuk(z, |p| servo::InputEvent::MouseButton(servo::MouseButtonEvent::new(servo::MouseButtonAction::Up, tombol, p))); } self.moved(); return; }
            if d.is_some() && d == self.zone(x, y) { self.click(d.unwrap(), b); } return;
        }
        if self.clicks.0.elapsed() < Duration::from_millis(450) && (self.clicks.1 .0 - x).abs() < 5.0 && (self.clicks.1 .1 - y).abs() < 5.0 { self.clicks.2 = self.clicks.2 % 3 + 1; } else { self.clicks.2 = 1; } self.clicks.0 = Instant::now(); self.clicks.1 = (x, y);
        let z = self.zone(x, y); if self.menu.is_some() && !matches!(z, Some(Z::Item(_))) { self.tutup_menu(); self.dirty(); if b == 0 { return; } } if self.popup.is_some() && !matches!(z, Some(Z::PopupPage | Z::Item(_) | Z::Ext(_) | Z::Ok | Z::Cancel | Z::DlgField)) { self.close_popup(); } self.down = z.clone();
        match z {
            Some(Z::Page | Z::PopupPage) => {
                let q = z.unwrap(); if self.foc != Foc::Page { self.foc = Foc::Page; self.show_addr(); self.sugs.clear(); self.dirty(); } if let Some(w) = self.fokus() { w.set_focused(true); }
                if b == 1 && q == Z::Page { let (x, y, z) = (x, y - self.top(), self.tabs[self.cur].zoom); let f = self.tabs[self.cur].id; if let Some(w) = self.web() { self.js(&w, format!("(document.elementFromPoint({},{})?.closest('a[href]')||{{}}).href||''", x / z, y / z), move |a, r| if let Ok(JSValue::String(u)) = r { if u.starts_with("http") { a.open(&u, false, f); } }); } return; }
                if b == 0 && self.mods.control_key() { self.klik_baru = Some(Instant::now()); } self.page_down = true; self.masuk(&q, |p| servo::InputEvent::MouseButton(servo::MouseButtonEvent::new(servo::MouseButtonAction::Down, tombol, p)));
            }
            Some(Z::Tab(i)) if b == 0 => self.switch(i), Some(Z::VBar) if b == 0 => { let a = self.area(); if let Some(t) = self.tabs.get(self.cur) { let (sy, vh, dh) = t.gulir; let th = (a.h * vh / dh.max(1.0)).max(30.0); let ty = a.y + (a.h - th) * (sy / (dh - vh).max(1.0)); self.bar_drag = Some(if y >= ty && y <= ty + th { y - ty } else { th / 2.0 }); } self.moved(); }
            Some(Z::Addr) if b == 0 => { if self.foc != Foc::Addr { self.focus_addr(); } else { let i = self.fidx(); self.addr.c = i; if !self.mods.shift_key() { self.addr.a = i; } if self.clicks.2 > 1 { self.addr.all(); } } self.blink = Instant::now(); self.dirty(); }
            Some(Z::FindField) => { self.foc = Foc::Find; self.dirty(); } Some(Z::ConField | Z::Con) => { self.foc = Foc::Con; self.dirty(); } _ => {}
        }
    }
    fn click(&mut self, z: Z, b: u8) {
        if b == 1 { if let Z::Tab(i) = z { self.close(i); } return; } if b != 0 { return; }
        match z {
            Z::Close(i) => self.close(i), Z::New => self.run(Do::New), Z::Back => self.back(), Z::Fwd => self.fwd(), Z::Reload => if self.tabs[self.cur].loading { let w = self.tabs[self.cur].web.clone(); self.js(&w, "window.stop()", |_, _| {}); self.tabs[self.cur].loading = false; } else { self.reload() }, Z::Star => self.star(), Z::Ext(e) => { let x = self.mouse.0; self.action(&e, x) } Z::Sug(i) => if let Some(s) = self.sugs.get(i).cloned() { self.go(&s.1); self.show_addr(); },
            Z::Puzzle => { let mut m: Vec<(String, String, Do)> = ext::list().iter().filter(|e| e.enabled).map(|e| (e.name.clone(), String::new(), Do::Ext(e.id.clone()))).collect(); if m.is_empty() { m.push(("Belum ada ekstensi".into(), String::new(), Do::None)); } m.push((String::new(), String::new(), Do::None)); m.push(("Kelola ekstensi…".into(), String::new(), Do::Open("rasi://ekstensi".into()))); let w = self.w(); self.popmenu(w - 250.0, TOP - 2.0, m); }
            Z::Menu => { let i = |a: &str, k: &str, d: Do| (a.to_string(), k.to_string(), d); let s = || (String::new(), String::new(), Do::None); let m = vec![i("Tab baru", "Ctrl+T", Do::New), i("Buka lagi tab tertutup", "Ctrl+Shift+T", Do::Reopen), s(), i("Bookmark", "", Do::Open("rasi://bookmark".into())), i("Riwayat", "Ctrl+H", Do::Open("rasi://riwayat".into())), i("Ekstensi", "", Do::Open("rasi://ekstensi".into())), s(), i("Cari di halaman", "Ctrl+F", Do::Find), i("Perbesar", "Ctrl++", Do::Zoom(1)), i("Perkecil", "Ctrl+-", Do::Zoom(-1)), i("Layar penuh", "F11", Do::Full), s(), i("Konsol", "F12", Do::Console), i("Lihat sumber", "Ctrl+U", Do::Source), i("Setelan", "", Do::Open("rasi://setelan".into())), i("Keluar", "", Do::Quit)]; let w = self.w(); self.popmenu(w - 260.0, TOP - 2.0, m); }
            Z::Item(i) => { let d = self.menu.as_ref().and_then(|m| m.items.get(i)).map(|x| x.2.clone()); if let Some(d) = d { if !matches!(d, Do::None) { self.menu = None; let kel = matches!(d, Do::Kelola(_) | Do::Pilih(_) | Do::Copy(_)); if !kel { self.tutup_menu(); } self.run(d); } } } Z::Ok => self.answer(true), Z::Cancel => self.answer(false), Z::FindPrev => self.do_find(true), Z::FindNext => self.do_find(false), Z::FindClose => self.end_find(), Z::ConClose => self.run(Do::Console), _ => {}
        }
        self.dirty();
    }
    fn star(&mut self) { if let Some(t) = self.tabs.get(self.cur) { let (n, u) = (t.title.clone(), t.url.clone()); if !(u.starts_with("http") || u.starts_with("file")) { return; } let on = internal::toggle_bookmark(&n, &u); self.say(if on { "Disimpan ke bookmark" } else { "Bookmark dihapus" }); } }
    fn answer(&mut self, ok: bool) {
        if let Some(mut d) = self.dlg.take() { let s = d.f.str(); match d.r {
            Balas::Situs(SimpleDialog::Prompt(mut p)) => if ok { p.set_current_value(&s); p.confirm(); } else { p.dismiss(); }, Balas::Situs(x) => if ok { x.confirm(); } else { x.dismiss(); }, Balas::Izin(r) => if ok { r.allow(); } else { r.deny(); },
            Balas::Berkas(id) => (self.ui)(UiEvent::Berkas(id, if ok && !s.trim().is_empty() { Some(vec![s.trim().into()]) } else { None })),
            Balas::Masuk(r, n) => if ok { match n { None => { d.f.set(""); d.kind = "sandi"; d.msg = format!("Kata sandi untuk {s}:"); d.r = Balas::Masuk(r, Some(s)); self.dlg = Some(d); self.dirty(); return; } Some(n) => r.authenticate(n, s) } },
        } }
        self.dlg = self.tunggu.pop_front(); self.foc = if self.dlg.is_some() { Foc::Dlg } else { Foc::Page }; self.dirty();
    }
    fn do_find(&mut self, back: bool) { let (Some(f), Some(w)) = (&self.find, self.web()) else { return }; let q = f.str(); self.js(&w, include_str!("js/cari.js").replace("@KATA@", &json!(q).to_string()).replace("@MUNDUR@", if back { "true" } else { "false" }), |a, r| { if let Ok(JSValue::String(s)) = r { a.find_msg = s; a.gerak = Instant::now(); a.dirty(); } }); }
    fn end_find(&mut self) { self.find = None; self.foc = Foc::Page; if let Some(w) = self.web() { self.js(&w, "getSelection().removeAllRanges();delete window[Symbol.for('rasi-cari')]", |_, _| {}); w.set_focused(true); } self.dirty(); }
    fn wheel(&mut self, dx: f32, dy: f32) {
        self.gerak = Instant::now(); if self.dlg.is_some() { return; } let z = self.zone(self.mouse.0, self.mouse.1); if let Some(m) = &mut self.menu { let n = m.items.len() as f32 * 26.0 + 10.0; m.scroll = (m.scroll - dy).clamp(0.0, (n - m.max).max(0.0)); self.dirty(); return; } if self.mods.control_key() { self.zoom(if dy > 0.0 { 1 } else { -1 }); return; }
        match z { Some(Z::Con | Z::ConField) => { self.con_scroll = (self.con_scroll + dy).max(0.0); self.dirty(); }
            Some(q @ (Z::Page | Z::PopupPage | Z::VBar)) => { let q = if q == Z::VBar { Z::Page } else { q }; let (dx, dy) = if self.mods.shift_key() { (dy, 0.0) } else { (dx, dy) }; let sf = self.sf as f64; let m = self.ubah(); self.masuk(&q, |p| servo::InputEvent::Wheel(servo::WheelEvent::new(servo::WheelDelta { x: dx as f64 * sf, y: dy as f64 * sf, z: 0.0, mode: servo::WheelMode::DeltaPixel }, p, m))); } _ => {} }
    }
    fn ubah(&self) -> servo::Modifiers { let mut m = servo::Modifiers::empty(); if self.mods.control_key() { m |= servo::Modifiers::CONTROL; } if self.mods.shift_key() { m |= servo::Modifiers::SHIFT; } if self.mods.alt_key() { m |= servo::Modifiers::ALT; } if self.mods.super_key() { m |= servo::Modifiers::META; } m }
    fn key(&mut self, e: KeyEvent) {
        let down = e.state == ElementState::Pressed; let (ctrl, shift, alt) = (self.mods.control_key(), self.mods.shift_key(), self.mods.alt_key()); let k = key_name(&e.logical_key); let code = if let PhysicalKey::Code(c) = e.physical_key { let s = format!("{c:?}"); s } else { String::new() }; let kl = if ctrl && code.starts_with("Key") { code[3..].to_lowercase() } else { k.to_lowercase() };
        if down {
            if self.menu.is_some() { if k == "Escape" { self.tutup_menu(); self.dirty(); return; } if let Some(m) = &mut self.menu { if k == "ArrowDown" || k == "ArrowUp" { let n = m.items.len(); let mut i = m.cur.map_or(if k == "ArrowDown" { n - 1 } else { 0 }, |c| c); for _ in 0..n { i = if k == "ArrowDown" { (i + 1) % n } else { (i + n - 1) % n }; if !matches!(m.items[i].2, Do::None) { break; } } m.cur = Some(i); let y = i as f32 * 26.0; if y < m.scroll { m.scroll = y; } if y + 36.0 > m.scroll + m.max { m.scroll = y + 36.0 - m.max; } self.dirty(); return; } if k == "Enter" { if let Some(i) = m.cur { self.click(Z::Item(i), 0); return; } } } }
            if let Some(d) = &mut self.dlg { match &*k { "Enter" => self.answer(true), "Escape" => self.answer(false), _ => { if !d.f.key(&k, ctrl, shift) { if ctrl && kl == "v" { let s = self.paste(); if let Some(d) = &mut self.dlg { d.f.put(&s); } } else if let (Some(t), false) = (&e.text, ctrl) { d.f.put(t); } } self.blink = Instant::now(); self.dirty(); } } return; }
            // pintasan browser
            let hit = match (&*kl, ctrl, shift, alt) { ("t", true, false, _) => Some(Do::New), ("t", true, true, _) => Some(Do::Reopen), ("w", true, _, _) | ("f4", true, _, _) => { let c = self.cur; self.close(c); return; } ("l", true, _, _) | ("f6", _, _, _) | ("d", false, _, true) => { self.focus_addr(); return; } ("r", true, _, _) | ("f5", _, _, _) => Some(Do::Reload), ("f", true, _, _) => Some(Do::Find), ("d", true, _, _) => { self.star(); return; } ("h", true, _, _) => Some(Do::Open("rasi://riwayat".into())), ("u", true, _, _) => Some(Do::Source), ("n", true, _, _) => Some(Do::New), ("f12", _, _, _) | ("j", true, true, _) | ("i", true, true, _) => Some(Do::Console), ("f11", _, _, _) => Some(Do::Full), ("tab", true, s, _) => { let n = self.tabs.len(); let i = if s { (self.cur + n - 1) % n } else { (self.cur + 1) % n }; self.switch(i); return; } ("+" | "=", true, _, _) => Some(Do::Zoom(1)), ("-" | "_", true, _, _) => Some(Do::Zoom(-1)), ("0", true, _, _) => Some(Do::Zoom(0)), ("arrowleft", false, _, true) => Some(Do::Back), ("arrowright", false, _, true) => { self.fwd(); return; } ("home", false, _, true) => { let h = internal::home(); self.go(&h); return; } (d, true, _, _) if d.len() == 1 && ("1"..="9").contains(&d) => { let i = d.parse::<usize>().unwrap(); let i = if i == 9 { self.tabs.len() - 1 } else { i - 1 }; self.switch(i); return; } _ => None };
            if let Some(d) = hit { self.run(d); return; } if k == "Escape" { if self.popup.is_some() { self.close_popup(); return; } if self.find.is_some() && self.foc != Foc::Addr { self.end_find(); return; } if self.full { self.fullscreen(); return; } }
        }
        let edit = |s: &mut Self, f: fn(&mut Self) -> &mut Field| -> bool { let mut ch = true; if ctrl && kl == "a" { f(s).all(); ch = false; } else if ctrl && (kl == "c" || kl == "x") { let t = f(s).sel_str(); if !t.is_empty() { s.copy(t); if kl == "x" { f(s).put(""); } else { ch = false; } } } else if ctrl && kl == "v" { let t = s.paste(); f(s).put(&t); } else if !f(s).key(&k, ctrl, shift) { if let (Some(t), false) = (&e.text, ctrl && !alt) { f(s).put(t); } else { ch = false; } } else { ch = matches!(&*k, "Backspace" | "Delete"); } s.blink = Instant::now(); s.dirty(); ch };
        match self.foc {
            Foc::Addr if down => match &*k { "Enter" => { let u = match self.sug.and_then(|i| self.sugs.get(i)) { Some(s) => s.1.clone(), None => { let t = self.addr.str(); if t.trim().is_empty() { return; } if let Some((k, q)) = t.trim().split_once(' ') { if let Some(e) = ext::list().into_iter().find(|e| e.enabled && e.man["omnibox"]["keyword"].as_str() == Some(k)) { for (n, a) in [("omnibox.onInputStarted", json!([])), ("omnibox.onInputEntered", json!([q, "currentTab"]))] { ext::broadcast(&e.id, None, &json!({"t": "event", "name": n, "args": a})); } self.foc = Foc::Page; self.show_addr(); self.dirty(); return; } } internal::resolve(&t) } }; if alt { self.open(&u, true, 0); } else { self.go(&u); let p = pretty(&u); if let Some(t) = self.tabs.get_mut(self.cur) { t.addr = Some(p); } self.show_addr(); } } "Escape" => { if !self.sugs.is_empty() { self.sugs.clear(); } else { self.foc = Foc::Page; self.show_addr(); } self.dirty(); } "ArrowDown" | "ArrowUp" if !self.sugs.is_empty() => { let n = self.sugs.len(); self.sug = match (self.sug, &*k) { (None, "ArrowDown") => Some(0), (None, _) => Some(n - 1), (Some(i), "ArrowDown") => if i + 1 < n { Some(i + 1) } else { None }, (Some(0), _) => None, (Some(i), _) => Some(i - 1) }; self.dirty(); } _ => { if edit(self, |s| &mut s.addr) { self.sugs = internal::suggest(&self.addr.str()); self.sug = None; } } },
            Foc::Find if down => { if k == "Enter" { self.do_find(shift); } else if edit(self, |s| s.find.get_or_insert_with(Field::default)) { self.do_find(false); } }
            Foc::Con if down => { if k == "Enter" { let c = self.conf.str(); if c.trim().is_empty() { return; } self.conf.set(""); if let Some(t) = self.tabs.get_mut(self.cur) { t.logs.push((0, format!("› {c}"))); } self.con_scroll = 0.0; if let Some(w) = self.web() { self.js(&w, c, |a, r| { let v = a.tabs.get(a.cur).map_or(-1, |t| t.id); match r { Ok(x) => a.catat(v, 4, tampil(&x)), Err(e) => a.catat(v, 3, e) } }); } self.dirty(); } else { edit(self, |s| &mut s.conf); } }
            _ => {
                let Some(w) = self.fokus() else { return }; self.gerak = Instant::now(); use std::str::FromStr; let kunci = match &e.logical_key { Key::Character(c) => servo::Key::Character(c.to_string()), Key::Named(NamedKey::Space) => servo::Key::Character(" ".into()), Key::Named(_) => servo::NamedKey::from_str(&k).map(servo::Key::Named).unwrap_or(servo::Key::Named(servo::NamedKey::Unidentified)), Key::Dead(_) => servo::Key::Named(servo::NamedKey::Dead), _ => servo::Key::Named(servo::NamedKey::Unidentified) };
                let kode = servo::Code::from_str(&code.replace("Super", "Meta")).unwrap_or(servo::Code::Unidentified); let lok = match e.location { winit::keyboard::KeyLocation::Left => servo::Location::Left, winit::keyboard::KeyLocation::Right => servo::Location::Right, winit::keyboard::KeyLocation::Numpad => servo::Location::Numpad, _ => servo::Location::Standard };
                w.notify_input_event(servo::InputEvent::Keyboard(servo::KeyboardEvent::new_without_event(if down { servo::KeyState::Down } else { servo::KeyState::Up }, kunci, kode, lok, self.ubah(), e.repeat, false)));
            }
        }
    }
}

/// Perkiraan posisi gulir halaman, untuk batang gulir yang digambar sendiri.
const GULIR: &str = "(()=>{const e=document.scrollingElement;return e&&getComputedStyle(e).overflowY!=='hidden'&&getComputedStyle(document.documentElement).overflowY!=='hidden'?[scrollY,innerHeight,e.scrollHeight]:[0,1,1]})()";

fn field(p: &mut Painter, f: &mut Field, r: &Rect, ft: &TextFmt, foc: bool, blink: bool, hint: &str) {
    let mid = r.y + r.h / 2.0; if f.t.is_empty() { label(p, ft, hint, r.x, mid, Color(130, 146, 143, 255)); if foc && blink { p.rect(&Rect::new(r.x, mid - 9.0, 1.0, 18.0), INK, &[0.0; 8]); } return; }
    let s = f.str(); let w = |n: usize| ft.measure(&f.t[..n.min(f.t.len())].iter().collect::<String>()); let cx = w(f.c); if foc { if cx - f.sx > r.w - 2.0 { f.sx = cx - r.w + 2.0; } if cx < f.sx { f.sx = cx; } let tot = w(f.t.len()); f.sx = f.sx.min((tot - r.w + 2.0).max(0.0)); } else { f.sx = 0.0; }
    let w = |n: usize| ft.measure(&f.t[..n.min(f.t.len())].iter().collect::<String>()); p.clip_in(&Rect::new(r.x - 1.0, r.y, r.w + 2.0, r.h)); let (a, z) = f.sel(); if foc && a != z { p.rect(&Rect::new(r.x + w(a) - f.sx, mid - 10.0, w(z) - w(a), 20.0), Color(ACC.0, ACC.1, ACC.2, 70), &[0.0; 8]); } label(p, ft, &s, r.x - f.sx, mid, INK); if foc && blink { p.rect(&Rect::new(r.x + cx - f.sx, mid - 9.0, 1.0, 18.0), INK, &[0.0; 8]); } p.clip_out();
}
fn key_name(k: &Key) -> String { match k { Key::Character(c) => c.to_string(), Key::Named(NamedKey::Space) => " ".into(), Key::Named(n) => format!("{n:?}").replace("Super", "Meta"), _ => "Unidentified".into() } }
fn map_cursor(c: &Cursor) -> CursorIcon { let Cursor::Named(n) = c else { return CursorIcon::Default }; let mut o = String::new(); for (i, ch) in format!("{n:?}").chars().enumerate() { if ch.is_uppercase() && i > 0 { o.push('-'); } o.push(ch.to_ascii_lowercase()); } o.parse().unwrap_or(CursorIcon::Default) }

impl ApplicationHandler<UiEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.win.is_some() { return; } let _ = &self.px; let mut a = Window::default_attributes().with_title("Rasi").with_inner_size(LogicalSize::new(1240.0, 820.0)).with_min_inner_size(LogicalSize::new(420.0, 300.0));
        if let Some(i) = gfx::svg(include_str!("../assets/ikon.svg"), (64.0, 64.0)) { let b: Vec<u8> = i.px.iter().flat_map(|p| { let al = p >> 24; let u = |s: u32| if al == 0 { 0 } else { ((p >> s & 255) * 255 / al) as u8 }; [u(16), u(8), u(0), al as u8] }).collect(); a = a.with_window_icon(Icon::from_rgba(b, i.w, i.h).ok()); }
        let w = Rc::new(el.create_window(a).expect("jendela")); w.set_ime_allowed(true); self.sf = w.scale_factor() as f32; let s = w.inner_size(); self.size = (s.width.max(1), s.height.max(1)); self.win = Some(w.clone());
        let win_cx = Rc::new(WindowRenderingContext::new(el.display_handle().expect("layar"), w.window_handle().expect("jendela"), PhysicalSize::new(self.size.0, self.size.1)).expect("OpenGL tidak tersedia. Perbarui driver kartu grafis Anda.")); { let (d, c) = win_cx.surfman_details(); crate::media::siapkan(d, c); } win_cx.make_current().expect("konteks GL");
        let gl = win_cx.glow_gl_api(); let lapis = Lapis::new(&gl).expect("shader"); let page_cx = Rc::new(win_cx.offscreen_context(self.page_px())); let bg_cx = Rc::new(win_cx.offscreen_context(PhysicalSize::new(800, 600))); self.g = Some(Gambar { win_cx, page_cx, bg_cx, gl, lapis });
        #[derive(Clone)] struct Bangun(UiTx); impl servo::EventLoopWaker for Bangun { fn clone_box(&self) -> Box<dyn servo::EventLoopWaker> { Box::new(self.clone()) } fn wake(&self) { (self.0)(UiEvent::Bangun); } }
        let mut o = servo::Opts::default(); o.storage_directory = Some(net::profile().join("situs")); o.cache_directory = Some(net::profile().join("cache")); let servo = servo::ServoBuilder::default().opts(o).preferences(web::setelan()).protocol_registry(web::protokol()).event_loop_waker(Box::new(Bangun(self.ui.clone()))).build(); stylo_static_prefs::set_pref!("layout.css.has-selector.enabled", true); stylo_static_prefs::set_pref!("layout.css.nth-child-of.enabled", true); self.man = Some(Rc::new(servo::UserContentManager::new(&servo))); self.servo = Some(servo);
        self.pasang_skrip(""); self.sync_ext(); for e in ext::list() { if e.enabled { self.pasca(&e.id, "runtime.onStartup", Value::Null); } } let u = self.start.take().map(|s| internal::resolve(&s)).unwrap_or_else(internal::home); self.open(&u, true, 0); self.uji_t = Instant::now();
    }
    fn user_event(&mut self, _: &ActiveEventLoop, e: UiEvent) { self.event(e); }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        match e {
            WindowEvent::CloseRequested => self.quit(), WindowEvent::Resized(s) => { if s.width == 0 || s.height == 0 { return; } self.size = (s.width, s.height); self.tutup_menu(); self.resize_all(); } WindowEvent::ScaleFactorChanged { scale_factor, .. } => { self.sf = scale_factor as f32; for t in &self.tabs { t.web.set_hidpi_scale_factor(euclid::Scale::new(self.sf)); } self.resize_all(); }
            WindowEvent::RedrawRequested => self.draw(), WindowEvent::Focused(f) => { if let (Some(w), Foc::Page) = (self.fokus(), self.foc) { w.set_focused(f); } }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(), WindowEvent::CursorMoved { position: PhysicalPosition { x, y }, .. } => { self.mouse = (x as f32 / self.sf, y as f32 / self.sf); self.moved(); } WindowEvent::CursorLeft { .. } => if !self.page_down && self.bar_drag.is_none() { self.mouse = (-1.0, -1.0); self.moved(); },
            WindowEvent::MouseInput { state, button, .. } => { let b = match button { MouseButton::Left => 0, MouseButton::Middle => 1, MouseButton::Right => 2, MouseButton::Back => { if state.is_pressed() { self.back(); } return; } MouseButton::Forward => { if state.is_pressed() { self.fwd(); } return; } _ => return }; self.press(b, state.is_pressed()); }
            WindowEvent::MouseWheel { delta, .. } => { let (x, y) = match delta { MouseScrollDelta::LineDelta(x, y) => (x * 76.0, y * 76.0), MouseScrollDelta::PixelDelta(p) => (p.x as f32 / self.sf, p.y as f32 / self.sf) }; self.wheel(x, y); }
            WindowEvent::KeyboardInput { event, .. } => self.key(event), WindowEvent::Ime(Ime::Commit(t)) => { match self.foc { Foc::Addr => { self.addr.put(&t); self.sugs = internal::suggest(&self.addr.str()); } Foc::Find => if let Some(f) = &mut self.find { f.put(&t); }, Foc::Con => self.conf.put(&t), Foc::Dlg => if let Some(d) = &mut self.dlg { d.f.put(&t); }, Foc::Page => { if let Some(w) = self.fokus() { w.notify_input_event(servo::InputEvent::Ime(servo::ImeEvent::Commit(t))); } } } self.dirty(); }
            WindowEvent::DroppedFile(p) => { let s = p.to_string_lossy().into_owned(); let l = s.to_lowercase(); if l.ends_with(".crx") || p.join("manifest.json").exists() || (l.ends_with(".zip")) { let q: String = url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>().replace('+', "%20"); self.open(&format!("rasi://ekstensi#{q}"), true, 0); } else if let Ok(u) = url::Url::from_file_path(&p) { self.open(u.as_str(), true, 0); } }
            _ => {}
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now(); if self.last_flush.elapsed() > Duration::from_secs(20) { self.flush(); } self.uji_langkah();
        // batang gulir dan ukuran popup diperbarui selama halaman sedang dipakai
        let aktif = self.gerak.elapsed() < Duration::from_secs(3) || self.popup.is_some(); if aktif && self.ukur.elapsed() > Duration::from_millis(if self.popup.is_some() { 160 } else { 120 }) { self.ukur = now; if self.popup.is_some() { self.ukur_popup(); } else if let (Some(w), false) = (self.web(), self.full) { let id = self.tabs[self.cur].id; self.js(&w, GULIR, move |a, r| { if let (Ok(JSValue::Array(l)), Some(i)) = (r, a.at(id)) { let n = |i: usize| if let Some(JSValue::Number(x)) = l.get(i) { *x as f32 } else { 0.0 }; let g = (n(0), n(1), n(2)); if a.tabs[i].gulir != g && a.bar_drag.is_none() { a.tabs[i].gulir = g; if i == a.cur { a.dirty(); } } } }); } }
        let busy = self.tabs.iter().any(|t| t.loading); let typing = self.foc != Foc::Page; let next = if busy { 60 } else if !self.uji.is_empty() { 50 } else if aktif { 125 } else if typing { 265 } else if self.toast.is_some() { 300 } else { 20000 }; let d = if busy { 60 } else { 265 };
        if (busy || typing || self.toast.is_some()) && self.last_draw.elapsed() >= Duration::from_millis(d) { self.dirty(); } el.set_control_flow(ControlFlow::WaitUntil(now + Duration::from_millis(next)));
    }
}
impl App {
    /// Mode uji: langkah dijalankan berurutan, hasilnya dicetak, lalu program selesai.
    fn uji_langkah(&mut self) {
        let Some(u) = self.uji.front() else { return }; if let Uji::Tunggu(ms) = u { if self.uji_t.elapsed() < Duration::from_millis(*ms) { return; } } let u = self.uji.pop_front().unwrap(); self.uji_t = Instant::now(); let cetak = |_: &mut App, r: Result<JSValue, String>| match r { Ok(v) => println!("[hasil] {v:?}"), Err(e) => println!("[GALAT hasil] {e}") };
        match u { Uji::Tunggu(_) => {} Uji::Js(c) => { if let Some(w) = self.web() { self.js(&w, c, cetak); } } Uji::Latar(c) => { for b in self.bgs.values() { self.js(&b.web, &c, cetak); } } Uji::Popup(id) => { let id = if id == "*" { ext::list().iter().find(|e| e.enabled).map(|e| e.id.clone()).unwrap_or_default() } else { id }; let x = self.w() - 60.0; self.action(&id, x); } Uji::Pergi(u) => { let id = ext::list().first().map(|e| e.id.clone()).unwrap_or_default(); self.go(&u.replace("*", &id)); }
            Uji::Potret(f) => { let s = self.page_px(); let g = self.g.as_ref().unwrap(); if let Some(w) = self.web() { w.paint(); } let _ = g.page_cx.make_current(); if let Some(i) = g.page_cx.read_to_image(servo::DeviceIntRect::new(servo::DeviceIntPoint::new(0, 0), servo::DeviceIntPoint::new(s.width as i32, s.height as i32))) { let _ = i.save(f); } self.redraw(); }
            Uji::Selesai => { println!("judul: {}\nalamat: {}", self.tabs[self.cur].title, self.tabs[self.cur].url); self.quit(); } }
    }
}
/// Keluar tanpa menjalankan destruktor C++ milik mesin JavaScript, yang bisa macet saat thread-nya masih hidup.
fn keluar(k: i32) -> ! { #[cfg(unix)] { unsafe extern "C" { fn _exit(k: i32) -> !; } unsafe { _exit(k) } } #[cfg(windows)] { unsafe extern "system" { fn GetCurrentProcess() -> isize; fn TerminateProcess(h: isize, k: u32) -> i32; } unsafe { TerminateProcess(GetCurrentProcess(), k as u32); } std::process::exit(k) } }
pub fn run(start: Option<String>, uji: VecDeque<Uji>) { let el = EventLoop::<UiEvent>::with_user_event().build().expect("event loop"); let mut a = App::new(el.create_proxy(), start, uji); let _ = el.run_app(&mut a); }
/// Nilai JavaScript untuk konsol.
fn tampil(v: &JSValue) -> String { match v { JSValue::Undefined => "undefined".into(), JSValue::Null => "null".into(), JSValue::Boolean(b) => b.to_string(), JSValue::Number(n) => n.to_string(), JSValue::String(s) => format!("\"{s}\""), JSValue::Array(l) => format!("[{}]", l.iter().map(tampil).collect::<Vec<_>>().join(", ")), JSValue::Object(m) => format!("{{{}}}", m.iter().map(|(k, v)| format!("{k}: {}", tampil(v))).collect::<Vec<_>>().join(", ")), JSValue::Element(_) => "<elemen>".into(), _ => "<objek>".into() } }
