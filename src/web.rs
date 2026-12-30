//! Penghubung ke Servo: delegasi kejadian, protokol halaman sendiri, skrip pengguna, dan jembatan pesan.
use crate::ext::{self, Extension};
use crate::net::{self, Kind};
use crate::internal;
use net_traits::request::{Destination, Origin};
use serde_json::{json, Value};
use servo::protocol_handler::{DoneChannel, FetchContext, NetworkError, ProtocolHandler, ProtocolRegistry, Request, ResourceFetchTiming, Response, ResponseBody};
use servo::*;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::future::{ready, Future};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};
use url::Url;

pub type Lanjut = Box<dyn FnOnce(&mut crate::ui::App)>;
/// Kejadian dari Servo. Diantrekan oleh delegasi, lalu diolah App setelah `spin_event_loop`.
pub enum Ev {
    Url(WebViewId, String), Judul(WebViewId, String), Muat(WebViewId, LoadStatus), Riwayat(WebViewId, bool, bool), Kursor(WebViewId, Cursor), Ikon(WebViewId), Bingkai(WebViewId), Status(WebViewId, String), Penuh(WebViewId, bool), Rusak(WebViewId, String), Tutup(WebViewId),
    Kontrol(WebViewId, EmbedderControl), Lenyap(EmbedderControlId), Baru(WebViewId, CreateNewWebViewRequest), Izin(WebViewId, PermissionRequest), Masuk(AuthenticationRequest), Navigasi(WebViewId, NavigationRequest), Log(WebViewId, u8, String), Notif(String, String), Unduh(WebViewId, String, String), Lanjut(Lanjut),
}
pub type Antre = Rc<RefCell<VecDeque<Ev>>>;
pub struct Delegasi(pub Antre);
impl Delegasi { fn p(&self, e: Ev) { self.0.borrow_mut().push_back(e); } }
impl WebViewDelegate for Delegasi {
    fn notify_url_changed(&self, w: WebView, u: Url) { self.p(Ev::Url(w.id(), u.into())); }
    fn notify_page_title_changed(&self, w: WebView, t: Option<String>) { self.p(Ev::Judul(w.id(), t.unwrap_or_default())); }
    fn notify_status_text_changed(&self, w: WebView, s: Option<String>) { self.p(Ev::Status(w.id(), s.unwrap_or_default())); }
    fn notify_load_status_changed(&self, w: WebView, s: LoadStatus) { self.p(Ev::Muat(w.id(), s)); }
    fn notify_cursor_changed(&self, w: WebView, c: Cursor) { self.p(Ev::Kursor(w.id(), c)); }
    fn notify_favicon_changed(&self, w: WebView) { self.p(Ev::Ikon(w.id())); }
    fn notify_new_frame_ready(&self, w: WebView) { self.p(Ev::Bingkai(w.id())); }
    fn notify_history_changed(&self, w: WebView, l: Vec<Url>, i: usize) { self.p(Ev::Riwayat(w.id(), i > 0, i + 1 < l.len())); }
    fn notify_closed(&self, w: WebView) { self.p(Ev::Tutup(w.id())); }
    fn notify_crashed(&self, w: WebView, r: String, _: Option<String>) { self.p(Ev::Rusak(w.id(), r)); }
    fn notify_fullscreen_state_changed(&self, w: WebView, f: bool) { self.p(Ev::Penuh(w.id(), f)); }
    fn request_navigation(&self, w: WebView, r: NavigationRequest) { self.p(Ev::Navigasi(w.id(), r)); }
    fn request_create_new(&self, w: WebView, r: CreateNewWebViewRequest) { self.p(Ev::Baru(w.id(), r)); }
    fn request_permission(&self, w: WebView, r: PermissionRequest) { self.p(Ev::Izin(w.id(), r)); }
    fn request_authentication(&self, _: WebView, r: AuthenticationRequest) { self.p(Ev::Masuk(r)); }
    fn show_embedder_control(&self, w: WebView, c: EmbedderControl) { self.p(Ev::Kontrol(w.id(), c)); }
    fn hide_embedder_control(&self, _: WebView, c: EmbedderControlId) { self.p(Ev::Lenyap(c)); }
    fn show_notification(&self, _: WebView, n: Notification) { self.p(Ev::Notif(n.title, n.body)); }
    fn show_console_message(&self, w: WebView, l: ConsoleLogLevel, s: String) { self.p(Ev::Log(w.id(), match l { ConsoleLogLevel::Error => 3, ConsoleLogLevel::Warn => 2, _ => 1 }, s)); }
    /// Aturan pemblokir (declarativeNetRequest) diperiksa di sini untuk setiap permintaan jaringan.
    fn load_web_resource(&self, w: WebView, l: WebResourceLoad) {
        let r = l.request(); let u = r.url.clone().into_url();
        if u.scheme() == "rasi-unduh" { // dikirim tambalan Servo saat server meminta berkas disimpan
            let q: HashMap<String, String> = u.query_pairs().into_owned().collect(); self.p(Ev::Unduh(w.id(), q.get("u").cloned().unwrap_or_default(), q.get("n").cloned().unwrap_or_default())); return;
        }
        let k = match r.destination { Destination::Document => Kind::Doc, Destination::Style | Destination::Xslt => Kind::Style, Destination::Script | Destination::ServiceWorker | Destination::Worker | Destination::SharedWorker => Kind::Script, Destination::Image => Kind::Image, Destination::Font => Kind::Font, Destination::None => Kind::Xhr, _ => Kind::Other };
        let init = if r.is_for_main_frame { None } else { r.referrer_url.as_ref().map(|x| x.clone().into_url()).filter(|x| x.scheme() == "chrome-extension").or_else(|| w.url()) };
        match ext::filter(&u, init.as_ref(), k, r.method.as_str()) {
            ext::Verdict::Block(_) => l.intercept(WebResourceResponse::new(u)).cancel(),
            ext::Verdict::Redirect(to) => { let Ok(v) = http::HeaderValue::from_str(&to) else { return }; let mut h = http::HeaderMap::new(); h.insert(http::header::LOCATION, v); h.insert(http::header::ACCESS_CONTROL_ALLOW_ORIGIN, http::HeaderValue::from_static("*")); l.intercept(WebResourceResponse::new(u).status_code(http::StatusCode::TEMPORARY_REDIRECT).headers(h)).finish(); }
            _ => {}
        }
    }
}

// ---------- protokol rasi:// dan chrome-extension:// ----------
type Masa<'a> = Pin<Box<dyn Future<Output = Response> + Send + 'a>>;
fn balas(r: &Request, mime: &str, b: Vec<u8>) -> Response {
    let mut o = Response::new(r.current_url(), ResourceFetchTiming::new(r.timing_type())); if let Ok(v) = http::HeaderValue::from_str(mime) { o.headers.insert(http::header::CONTENT_TYPE, v); } o.headers.insert(http::header::ACCESS_CONTROL_ALLOW_ORIGIN, http::HeaderValue::from_static("*")); *o.body.lock() = ResponseBody::Done(b); o
}
fn tolak(s: &str) -> Response { Response::network_error(NetworkError::ResourceLoadError(s.into())) }
struct PRasi; struct PExt;
impl ProtocolHandler for PRasi {
    fn load<'a>(&'a self, r: &'a mut Request, _: &mut DoneChannel, _: &FetchContext) -> Masa<'a> {
        let u = r.current_url().into_url(); Box::pin(ready(if r.destination == Destination::Document { balas(r, "text/html; charset=utf-8", internal::page(&u).into_bytes()) } else { tolak("Halaman internal tidak bisa dimuat dari sini") }))
    }
    fn is_fetchable(&self) -> bool { false } fn is_secure(&self) -> bool { true }
}
impl ProtocolHandler for PExt {
    fn load<'a>(&'a self, r: &'a mut Request, _: &mut DoneChannel, _: &FetchContext) -> Masa<'a> {
        let u = r.current_url().into_url(); let asal = match &r.origin { Origin::Origin(o) => Url::parse(&format!("{}/", o.ascii_serialization())).ok(), _ => None };
        let dari = r.referrer.to_url().map(|x| x.clone().into_url()).or(asal); let dari = if r.destination == Destination::Document && !dari.as_ref().map_or(false, |d| d.scheme().starts_with("http")) { None } else { dari };
        Box::pin(ready(match ext::read_url(&u, dari.as_ref()) { Some(b) => { let m = if u.path() == "/_generated_background_page.html" { "text/html; charset=utf-8" } else { net::mime_for(u.path()) }; balas(r, m, b) } None => tolak("Berkas ekstensi tidak ditemukan") }))
    }
    fn is_fetchable(&self) -> bool { true } fn is_secure(&self) -> bool { true }
}
pub fn protokol() -> ProtocolRegistry {
    // ekstensi dengan izin host boleh membaca situs itu tanpa CORS, seperti di Chrome
    let _ = ::net::protocols::CORS_EXEMPTION.set(|asal, url| asal.strip_prefix("chrome-extension://").map_or(false, |id| ext::can_access(id, url)));
    let mut p = ProtocolRegistry::default(); let _ = p.register("rasi", PRasi); let _ = p.register("chrome-extension", PExt); p }

// ---------- token dan skrip pengguna ----------
fn acak() -> String { let mut b = [0u8; 16]; getrandom::fill(&mut b).expect("sumber acak"); b.iter().map(|x| format!("{x:02x}")).collect() }
pub struct Token { pub intern: String, pub halaman: String, pub web: String, ext: Mutex<HashMap<String, (String, String)>> }
/// Token rahasia sesi ini. Hanya tertulis di dalam closure skrip pengguna, jadi halaman web tidak bisa membacanya.
pub fn token() -> &'static Token { static T: OnceLock<Token> = OnceLock::new(); T.get_or_init(|| Token { intern: acak(), halaman: acak(), web: acak(), ext: Default::default() }) }
impl Token {
    pub fn untuk(&self, id: &str) -> (String, String) { self.ext.lock().unwrap().entry(id.into()).or_insert_with(|| (acak(), acak())).clone() }
    /// Ekstensi pemilik token skrip konten.
    pub fn milik(&self, t: &str) -> Option<String> { self.ext.lock().unwrap().iter().find(|x| x.1 .0 == t).map(|x| x.0.clone()) }
}
fn isi(t: &str, m: &[(&str, &str)]) -> String { let mut o = String::with_capacity(t.len() * 4); let mut s = t; 'a: while let Some(i) = s.find('@') { let r = &s[i + 1..]; for (k, v) in m { if r.starts_with(k) && r.as_bytes().get(k.len()) == Some(&b'@') { o.push_str(&s[..i]); o.push_str(v); s = &r[k.len() + 1..]; continue 'a; } } o.push_str(&s[..=i]); s = r; } o.push_str(s); o }
fn inti(s: &'static str) -> &'static str { s[s.find("(function").unwrap()..].trim_end() }
const JEM: &str = include_str!("js/jembatan.js"); const RT: &str = include_str!("js/ext.js");
pub fn skrip_umum() -> String { let t = token(); isi(include_str!("js/halaman.js"), &[("JEMBATAN", inti(JEM)), ("RUNTIME", inti(RT)), ("INTERN", &t.intern), ("HALAMAN", &t.halaman), ("WEB", &t.web)]) }
pub fn skrip_ekstensi(e: &Extension) -> Option<String> {
    let dy = e.dyn_scripts.lock().unwrap().clone(); let selalu = ["scripting", "tabs", "activeTab"].iter().any(|p| e.has(p)); if e.scripts.is_empty() && dy.is_empty() && !selalu { return None; }
    let baca = |l: &[String]| l.iter().filter_map(|f| ext::read(e, f)).map(|b| String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_string()).collect::<Vec<_>>();
    let l: Vec<String> = e.scripts.iter().chain(dy.iter()).map(|s| { let js = baca(&s.js); let css = baca(&s.css).join("\n").replace("__MSG_@@extension_id__", &e.id); format!("{{m:{},x:{},at:{},semua:{},main:{},css:{},f:{}}}", json!(s.matches), json!(s.exclude), s.run_at, s.frames, s.main_world, json!(css), if js.is_empty() { "null".into() } else { format!("function({}){{\n;{}\n}}", if s.main_world { "" } else { "chrome,browser" }, js.join("\n;\n")) }) }).collect();
    let (t, j) = token().untuk(&e.id); Some(isi(include_str!("js/konten.js"), &[("JEMBATAN", inti(JEM)), ("RUNTIME", inti(RT)), ("DAFTAR", &l.join(",\n")), ("SELALU", if selalu { "true" } else { "false" }), ("TOKEN", &t), ("JALAN", &j), ("ID", &e.id)]))
}

/// Satu konteks JavaScript yang memakai API ekstensi.
pub struct Titik { pub ext: String, pub konten: bool, pub vid: i64, pub doc: String, pub atas: bool, pub q: std::sync::Arc<Mutex<VecDeque<String>>> }
pub fn info(e: &Extension) -> Value { json!({"id": e.id, "name": e.name, "mv": e.mv, "manifest": e.man}) }

pub fn setelan() -> Preferences {
    let mut p = Preferences::default();
    for k in ["dom_async_clipboard_enabled", "dom_exec_command_enabled", "dom_fontface_enabled", "dom_indexeddb_enabled", "dom_intersection_observer_enabled", "dom_media_source_enabled", "dom_adoptedstylesheet_enabled", "dom_notification_enabled", "dom_offscreen_canvas_enabled", "dom_permissions_enabled", "dom_sanitizer_enabled", "dom_storage_manager_api_enabled", "dom_webgl2_enabled", "layout_css_aspect_ratio_enabled", "layout_css_backdrop_filter_enabled", "layout_css_columns_enabled", "layout_css_container_queries_enabled", "layout_css_ellipse_corners_enabled", "layout_css_font_variations_enabled", "layout_css_writing_mode_enabled"] { p.set_value(k, PrefValue::Bool(true)); }
    p
}
