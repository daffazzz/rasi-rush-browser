//! Alat bantu: folder profil, JSON, alamat, dan enkode.
use serde_json::Value;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};
use url::Url;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Doc, Style, Script, Image, Font, Xhr, Other }
impl Kind { pub fn dnr(self) -> &'static str { match self { Kind::Doc => "main_frame", Kind::Style => "stylesheet", Kind::Script => "script", Kind::Image => "image", Kind::Font => "font", Kind::Xhr => "xmlhttprequest", Kind::Other => "other" } } }
static PROFILE: OnceLock<PathBuf> = OnceLock::new();
pub fn set_profile(p: PathBuf) { let _ = PROFILE.set(p); }
pub fn profile() -> PathBuf {
    let p = PROFILE.get_or_init(|| { let b = std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))).unwrap_or_else(|| PathBuf::from(".")); b.join("Rasi") }).clone();
    let _ = std::fs::create_dir_all(&p); p
}
pub fn load_json(name: &str) -> Value { std::fs::read(profile().join(name)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null) }
pub fn save_json(name: &str, v: &Value) { let p = profile().join(name); if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); } let t = p.with_extension("tmp"); if std::fs::write(&t, serde_json::to_vec(v).unwrap_or_default()).is_ok() { let _ = std::fs::rename(&t, &p); } }
pub fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }
pub fn site(host: &str) -> String {
    if host.parse::<std::net::IpAddr>().is_ok() { return host.into(); }
    let p: Vec<&str> = host.split('.').collect(); let n = p.len(); if n <= 2 { return host.into(); }
    let sl = p[n - 2]; let multi = (p[n - 1].len() == 2 && (sl.len() <= 3 || matches!(sl, "info" | "gouv" | "desa"))) || matches!(&*format!("{}.{}", sl, p[n - 1]), "github.io" | "gitlab.io" | "pages.dev" | "workers.dev" | "vercel.app" | "netlify.app" | "herokuapp.com" | "web.app" | "firebaseapp.com" | "blogspot.com" | "appspot.com" | "cloudfront.net" | "azurewebsites.net" | "fly.dev" | "onrender.com");
    p[n - if multi { 3 } else { 2 }..].join(".")
}
pub fn origin(u: &Url) -> String { match u.scheme() { "http" | "https" => u.origin().ascii_serialization(), "chrome-extension" => format!("chrome-extension://{}", u.host_str().unwrap_or("")), _ => "null".into() } }
pub fn mime_for(p: &str) -> &'static str { match p.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() { "html" | "htm" | "xhtml" => "text/html; charset=utf-8", "css" => "text/css", "js" | "mjs" => "text/javascript", "json" => "application/json", "svg" => "image/svg+xml", "png" => "image/png", "jpg" | "jpeg" => "image/jpeg", "gif" => "image/gif", "webp" => "image/webp", "ico" => "image/x-icon", "woff2" => "font/woff2", "woff" => "font/woff", "ttf" => "font/ttf", "txt" | "md" | "log" | "rs" | "toml" | "lua" | "luau" | "py" | "xml" | "csv" => "text/plain; charset=utf-8", "pdf" => "application/pdf", _ => "application/octet-stream" } }
pub fn b64(s: &str) -> Option<Vec<u8>> {
    let mut o = Vec::with_capacity(s.len() * 3 / 4); let (mut a, mut n) = (0u32, 0);
    for c in s.bytes() { let v = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' | b'-' => 62, b'/' | b'_' => 63, b'=' => break, c if c.is_ascii_whitespace() => continue, _ => return None }; a = a << 6 | v as u32; n += 6; if n >= 8 { n -= 8; o.push((a >> n) as u8); a &= (1 << n) - 1; } } Some(o)
}
pub fn to_b64(d: &[u8]) -> String { const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"; let mut o = String::with_capacity(d.len() * 4 / 3 + 4); for c in d.chunks(3) { let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32; for i in 0..4 { if i <= c.len() { o.push(T[(v >> (18 - 6 * i) & 63) as usize] as char) } else { o.push('=') } } } o }
pub fn unpct(s: &str) -> Vec<u8> { let b = s.as_bytes(); let mut o = vec![]; let mut i = 0; while i < b.len() { if b[i] == b'%' && i + 2 < b.len() { if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) { o.push(v); i += 3; continue; } } o.push(b[i]); i += 1; } o }
pub fn esc(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }
