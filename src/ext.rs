//! Ekstensi Chrome: manifest, pola pencocokan, declarativeNetRequest, dan bus pesan.
use crate::net::{self, Kind};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use url::Url;

#[derive(Clone, Debug)]
pub struct Script { pub id: Option<String>, pub matches: Vec<String>, pub exclude: Vec<String>, pub js: Vec<String>, pub css: Vec<String>, pub run_at: u8, pub main_world: bool, pub frames: bool } // run_at: 0 start, 1 end, 2 idle

pub struct Extension {
    pub id: String, pub dir: PathBuf, pub name: String, pub version: String, pub desc: String, pub man: Value, pub mv: u64, pub scripts: Vec<Script>, pub bg: Vec<String>, pub bg_module: bool, pub bg_page: Option<String>,
    pub popup: Option<String>, pub options: Option<String>, pub icon: Option<String>, pub perms: Vec<String>, pub hosts: Vec<String>, pub msgs: Value, pub enabled: bool, pub unpacked: bool,
    pub dyn_scripts: Mutex<Vec<Script>>, pub badge: Mutex<HashMap<i64, (String, String)>>, pub dyn_popup: Mutex<Option<String>>, pub grants: Mutex<Vec<i64>>, pub title: Mutex<Option<String>>, pub menus: Mutex<Vec<(String, String, Vec<String>)>>,
}

pub fn reg() -> &'static RwLock<Vec<Arc<Extension>>> { static R: OnceLock<RwLock<Vec<Arc<Extension>>>> = OnceLock::new(); R.get_or_init(Default::default) }
pub fn list() -> Vec<Arc<Extension>> { reg().read().unwrap().clone() }
pub fn get(id: &str) -> Option<Arc<Extension>> { reg().read().unwrap().iter().find(|e| e.id == id && e.enabled).cloned() }

fn strs(v: &Value) -> Vec<String> { v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default() }
fn mkid(d: &[u8]) -> String { Sha256::digest(d).iter().take(16).flat_map(|b| [b >> 4, b & 15]).map(|n| (b'a' + n) as char).collect() }

impl Extension {
    pub fn load(dir: &Path, enabled: bool, unpacked: bool) -> Result<Extension, String> {
        let raw = std::fs::read_to_string(dir.join("manifest.json")).map_err(|_| "manifest.json tidak ditemukan di folder itu".to_string())?;
        let man: Value = serde_json::from_str(&strip(&raw)).map_err(|e| format!("manifest.json tidak valid: {e}"))?;
        let id = match man["key"].as_str().and_then(net::b64) { Some(k) => mkid(&k), None => mkid(dir.canonicalize().unwrap_or(dir.into()).to_string_lossy().as_bytes()) };
        let loc = man["default_locale"].as_str().unwrap_or("en"); let rd = |l: &str| std::fs::read_to_string(dir.join("_locales").join(l).join("messages.json")).ok().and_then(|s| serde_json::from_str::<Value>(&strip(&s)).ok());
        let mut msgs = rd(loc).unwrap_or(json!({})); if let Some(Value::Object(o)) = rd("id") { for (k, v) in o { msgs[k] = v; } }
        let tr = |v: &Value| i18n(&msgs, v.as_str().unwrap_or(""), &[]); let mv = man["manifest_version"].as_u64().unwrap_or(2);
        if mv != 2 && mv != 3 { return Err(format!("manifest_version {mv} tidak didukung")); }
        let scripts = man["content_scripts"].as_array().map(|a| a.iter().map(script).collect()).unwrap_or_default();
        let b = &man["background"]; let mut bg = strs(&b["scripts"]); if let Some(s) = b["service_worker"].as_str() { bg = vec![s.into()]; }
        let act = if man["action"].is_object() { &man["action"] } else if man["browser_action"].is_object() { &man["browser_action"] } else { &man["page_action"] };
        let ic = |v: &Value| -> Option<String> { if let Some(s) = v.as_str() { return Some(s.into()); } let o = v.as_object()?; let mut k: Vec<(u32, String)> = o.iter().filter_map(|(k, v)| Some((k.parse().ok()?, v.as_str()?.to_string()))).collect(); k.sort(); k.iter().find(|x| x.0 >= 32).or(k.last()).map(|x| x.1.clone()) };
        let (mut perms, mut hosts) = (vec![], strs(&man["host_permissions"])); for p in strs(&man["permissions"]) { if p.contains("://") || p == "<all_urls>" { hosts.push(p) } else { perms.push(p) } }
        Ok(Extension { id, name: tr(&man["name"]), version: man["version"].as_str().unwrap_or("0").into(), desc: tr(&man["description"]), mv, scripts, bg_module: b["type"].as_str() == Some("module"), bg, bg_page: b["page"].as_str().map(|s| s.into()), popup: act["default_popup"].as_str().filter(|s| !s.is_empty()).map(|s| s.into()), options: man["options_ui"]["page"].as_str().or(man["options_page"].as_str()).map(|s| s.into()), icon: ic(&act["default_icon"]).or(ic(&man["icons"])), perms, hosts, msgs, enabled, unpacked, dir: dir.into(), man, dyn_scripts: Default::default(), badge: Default::default(), dyn_popup: Default::default(), grants: Default::default(), title: Default::default(), menus: Default::default() })
    }
    pub fn has(&self, p: &str) -> bool { self.perms.iter().any(|x| x == p) }
    pub fn host_ok(&self, url: &str) -> bool { self.hosts.iter().any(|h| url_match(h, url)) }
    /// Kalimat izin yang ditampilkan sebelum pemasangan.
    pub fn warnings(&self) -> Vec<String> {
        let mut o = vec![]; let mut h = self.hosts.clone(); for s in &self.scripts { h.extend(s.matches.clone()); } h.sort(); h.dedup();
        if h.iter().any(|x| x == "<all_urls>" || x.contains("://*/")) { o.push("Membaca dan mengubah semua data Anda di semua situs web".into()); } else if !h.is_empty() { let mut n: Vec<String> = h.iter().filter_map(|x| x.split("://").nth(1)).map(|x| x.split('/').next().unwrap_or("").trim_start_matches("*.").to_string()).collect(); n.sort(); n.dedup(); let more = n.len().saturating_sub(4); n.truncate(4); o.push(format!("Membaca dan mengubah data Anda di {}{}", n.join(", "), if more > 0 { format!(" dan {more} situs lain") } else { String::new() })); }
        for p in &self.perms { o.push(match &**p { "tabs" => "Melihat alamat dan judul tab yang terbuka", "history" => "Membaca riwayat penelusuran", "cookies" => "Membaca cookie", "bookmarks" => "Membaca bookmark", "downloads" => "Mengelola unduhan", "clipboardRead" => "Membaca papan klip", "declarativeNetRequest" | "declarativeNetRequestWithHostAccess" | "webRequest" => "Memblokir atau mengubah permintaan jaringan", _ => continue }.into()); }
        o.dedup(); if o.is_empty() { o.push("Tidak meminta izin khusus".into()); } o
    }
}
pub fn script(c: &Value) -> Script { Script { id: c["id"].as_str().map(|s| s.into()), matches: strs(&c["matches"]), exclude: { let mut e = strs(&c["exclude_matches"]); e.extend(strs(&c["excludeMatches"])); e }, js: strs(&c["js"]), css: strs(&c["css"]), run_at: match c["run_at"].as_str().or(c["runAt"].as_str()) { Some("document_start") => 0, Some("document_end") => 1, _ => 2 }, main_world: c["world"].as_str() == Some("MAIN"), frames: c["all_frames"] == true || c["allFrames"] == true } }
/// Manifest kadang memuat komentar // dan BOM.
fn strip(s: &str) -> String { let s = s.trim_start_matches('\u{feff}'); let mut o = String::with_capacity(s.len()); let mut q = false; let mut it = s.chars().peekable(); while let Some(c) = it.next() { if q { o.push(c); if c == '\\' { if let Some(n) = it.next() { o.push(n); } } else if c == '"' { q = false; } } else if c == '"' { q = true; o.push(c); } else if c == '/' && it.peek() == Some(&'/') { while it.peek().map_or(false, |c| *c != '\n') { it.next(); } } else if c == '/' && it.peek() == Some(&'*') { it.next(); let mut p = ' '; for c in it.by_ref() { if p == '*' && c == '/' { break; } p = c; } } else { o.push(c); } } o }

pub fn i18n(m: &Value, s: &str, subs: &[String]) -> String {
    let look = |k: &str| -> Option<String> { let o = m.as_object()?; let e = o.get(k).or_else(|| o.iter().find(|x| x.0.eq_ignore_ascii_case(k)).map(|x| x.1))?; let mut t = e["message"].as_str()?.to_string(); if let Some(p) = e["placeholders"].as_object() { for (n, v) in p { let c = v["content"].as_str().unwrap_or(""); for tag in [format!("${}$", n), format!("${}$", n.to_uppercase()), format!("${}$", n.to_lowercase())] { t = t.replace(&tag, c); } } } for (i, s) in subs.iter().enumerate() { t = t.replace(&format!("${}", i + 1), s); } Some(t.replace("$$", "$")) };
    if let Some(k) = s.strip_prefix("__MSG_").and_then(|x| x.strip_suffix("__")) { return look(k).unwrap_or_default(); } s.to_string()
}
pub fn message(e: &Extension, k: &str, subs: &[String]) -> String { if k == "@@extension_id" { return e.id.clone(); } if k == "@@ui_locale" { return "id".into(); } if k == "@@bidi_dir" { return "ltr".into(); } i18n(&e.msgs, &format!("__MSG_{k}__"), subs) }

// ---------- pola pencocokan ----------
fn glob(p: &[u8], s: &[u8]) -> bool { let (mut i, mut j, mut star, mut m) = (0, 0, None, 0); while j < s.len() { if i < p.len() && p[i] == b'*' { star = Some(i); m = j; i += 1; } else if i < p.len() && p[i] == s[j] { i += 1; j += 1; } else if let Some(k) = star { i = k + 1; m += 1; j = m; } else { return false; } } while i < p.len() && p[i] == b'*' { i += 1; } i == p.len() }
pub fn url_match(pat: &str, url: &str) -> bool {
    let Ok(u) = Url::parse(url) else { return false }; if pat == "<all_urls>" { return matches!(u.scheme(), "http" | "https" | "file"); }
    let Some((sc, rest)) = pat.split_once("://") else { return false }; if !(sc == u.scheme() || (sc == "*" && matches!(u.scheme(), "http" | "https"))) { return false; }
    let (h, p) = match rest.find('/') { Some(i) => (&rest[..i], &rest[i..]), None => (rest, "/*") }; let host = u.host_str().unwrap_or(""); let h = h.split(':').next().unwrap_or(h);
    let ok = h == "*" || h == host || h.strip_prefix("*.").map_or(false, |b| host == b || host.ends_with(&format!(".{b}"))) || (sc == "file" && h.is_empty());
    let mut path = u.path().to_string(); if let Some(q) = u.query() { path.push('?'); path.push_str(q); } ok && (glob(p.as_bytes(), path.as_bytes()) || glob(p.as_bytes(), u.path().as_bytes()))
}
pub fn scripts_for(url: &str) -> Vec<(Arc<Extension>, Script)> {
    if !url.starts_with("http") && !url.starts_with("file") { return vec![]; } let mut o = vec![];
    for e in list() { if !e.enabled { continue; } let d = e.dyn_scripts.lock().unwrap().clone(); for s in e.scripts.iter().cloned().chain(d) { if s.matches.iter().any(|m| url_match(m, url)) && !s.exclude.iter().any(|m| url_match(m, url)) { o.push((e.clone(), s)); } } } o
}
pub fn can_access(id: &str, url: &str) -> bool { get(id).map_or(false, |e| e.host_ok(url)) }

fn safe_join(dir: &Path, p: &str) -> Option<PathBuf> { let p = String::from_utf8_lossy(&net::unpct(p.trim_start_matches('/'))).into_owned(); let mut o = dir.to_path_buf(); for c in Path::new(&p).components() { match c { std::path::Component::Normal(x) => o.push(x), std::path::Component::CurDir => {} _ => return None } } Some(o) }
pub fn read(e: &Extension, p: &str) -> Option<Vec<u8>> { std::fs::read(safe_join(&e.dir, p.split(['?', '#']).next().unwrap())?).ok() }
pub fn read_url(u: &Url, from: Option<&Url>) -> Option<Vec<u8>> {
    let e = get(u.host_str()?)?; let own = from.map_or(true, |f| f.scheme() == "chrome-extension" && f.host_str() == u.host_str());
    if !own { // halaman web hanya boleh membaca web_accessible_resources
        let p = u.path().trim_start_matches('/'); let page = from.map(|f| f.to_string()).unwrap_or_default();
        let ok = e.man["web_accessible_resources"].as_array().map_or(false, |a| a.iter().any(|w| if let Some(s) = w.as_str() { glob(s.trim_start_matches('/').as_bytes(), p.as_bytes()) } else { strs(&w["resources"]).iter().any(|s| glob(s.trim_start_matches('/').as_bytes(), p.as_bytes())) && strs(&w["matches"]).iter().any(|m| url_match(m, &page)) })); if !ok { return None; }
    }
    if u.path() == "/_generated_background_page.html" { let s: String = e.bg.iter().map(|b| format!("<script src=\"/{}\"{}></script>", net::esc(b.trim_start_matches('/')), if e.bg_module { " type=module" } else { "" })).collect(); return Some(format!("<!DOCTYPE html><meta charset=utf-8>{s}").into_bytes()); }
    let mut b = read(&e, u.path())?; if u.path().ends_with(".css") { if let Ok(s) = String::from_utf8(b.clone()) { if s.contains("__MSG_") { let r = s.replace("__MSG_@@extension_id__", &e.id).replace("__MSG_@@bidi_dir__", "ltr"); b = r.into_bytes(); } } } Some(b)
}

// ---------- pemasangan ----------
pub fn load_all() {
    let v = net::load_json("extensions.json"); let mut o = vec![];
    for x in v.as_array().into_iter().flatten() { if let Some(p) = x["path"].as_str() { match Extension::load(Path::new(p), x["enabled"].as_bool().unwrap_or(true), x["unpacked"].as_bool().unwrap_or(true)) { Ok(e) => { restore(&e); o.push(Arc::new(e)) } Err(m) => eprintln!("ekstensi {p}: {m}") } } }
    *reg().write().unwrap() = o; rebuild_rules();
}
/// Menu konteks dan skrip dinamis bertahan antar-sesi seperti di Chrome.
pub fn script_json(s: &Script) -> Value { json!({"id": s.id, "matches": s.matches, "excludeMatches": s.exclude, "js": s.js, "css": s.css, "runAt": (["document_start", "document_end", "document_idle"][s.run_at as usize]), "world": if s.main_world { "MAIN" } else { "ISOLATED" }, "allFrames": s.frames}) }
pub fn save_state(e: &Extension) { let v = json!({"menus": *e.menus.lock().unwrap(), "scripts": e.dyn_scripts.lock().unwrap().iter().map(script_json).collect::<Vec<_>>()}); net::save_json(&format!("ext-storage/{}.state.json", e.id), &v); }
fn restore(e: &Extension) { let v = net::load_json(&format!("ext-storage/{}.state.json", e.id)); *e.menus.lock().unwrap() = v["menus"].as_array().into_iter().flatten().map(|m| (m[0].as_str().unwrap_or("").into(), m[1].as_str().unwrap_or("").into(), strs(&m[2]))).collect(); *e.dyn_scripts.lock().unwrap() = v["scripts"].as_array().into_iter().flatten().map(script).collect(); }
fn save() { net::save_json("extensions.json", &Value::Array(list().iter().map(|e| json!({"path": e.dir.to_string_lossy(), "enabled": e.enabled, "unpacked": e.unpacked})).collect())); }

/// Siapkan paket: folder dipakai langsung, .crx/.zip diekstrak ke profil.
pub fn prepare(p: &Path) -> Result<Extension, String> {
    if p.is_dir() { return Extension::load(p, true, true); } if p.file_name().map_or(false, |n| n == "manifest.json") { return Extension::load(p.parent().unwrap(), true, true); }
    let d = std::fs::read(p).map_err(|e| format!("Tidak bisa membaca berkas: {e}"))?; let mut off = 0;
    if d.starts_with(b"Cr24") { let g = |i: usize| d.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).ok_or("CRX rusak"); off = match g(4)? { 3 => 12 + g(8)?, 2 => 16 + g(8)? + g(12)?, v => return Err(format!("CRX versi {v} tidak didukung")) }; }
    let z = d.get(off..).ok_or("CRX rusak")?; let mut a = zip::ZipArchive::new(std::io::Cursor::new(z)).map_err(|_| "Bukan berkas .crx atau .zip yang valid".to_string())?;
    let out = net::profile().join("extensions").join(mkid(&d)); let _ = std::fs::remove_dir_all(&out); let mut total = 0u64;
    for i in 0..a.len() { let mut f = a.by_index(i).map_err(|e| e.to_string())?; let Some(n) = f.enclosed_name() else { return Err("Arsip berisi jalur yang tidak aman".into()) }; let t = out.join(n); if f.is_dir() { let _ = std::fs::create_dir_all(&t); continue; } total += f.size(); if total > 1 << 30 { return Err("Arsip terlalu besar".into()); } if let Some(p) = t.parent() { std::fs::create_dir_all(p).map_err(|e| e.to_string())?; } let mut w = std::fs::File::create(&t).map_err(|e| e.to_string())?; std::io::copy(&mut std::io::Read::take(&mut f, 1 << 30), &mut w).map_err(|e| e.to_string())?; }
    // arsip dari GitHub sering membungkus isi dalam satu folder
    let mut root = out.clone(); if !root.join("manifest.json").exists() { if let Some(s) = std::fs::read_dir(&out).ok().and_then(|mut d| d.find_map(|e| { let p = e.ok()?.path(); if p.join("manifest.json").exists() { Some(p) } else { None } })) { root = s; } }
    Extension::load(&root, true, false)
}
pub fn install(e: Extension) -> Arc<Extension> { let e = Arc::new(e); { let mut r = reg().write().unwrap(); r.retain(|x| x.id != e.id); r.push(e.clone()); } save(); rebuild_rules(); e }
pub fn remove(id: &str) { let mut dir = None; reg().write().unwrap().retain(|x| { if x.id == id { if !x.unpacked { dir = Some(x.dir.clone()); } false } else { true } }); if let Some(d) = dir { if d.starts_with(net::profile()) { let _ = std::fs::remove_dir_all(d); } } for s in ["", ".state"] { let _ = std::fs::remove_file(net::profile().join(format!("ext-storage/{id}{s}.json"))); } store().lock().unwrap().remove(id); save(); rebuild_rules(); }
pub fn set_enabled(id: &str, on: bool) { { let mut r = reg().write().unwrap(); if let Some(i) = r.iter().position(|x| x.id == id) { if let Ok(e) = Extension::load(&r[i].dir.clone(), on, r[i].unpacked) { restore(&e); r[i] = Arc::new(e); } } } save(); rebuild_rules(); }

// ---------- declarativeNetRequest ----------
#[derive(Clone)]
struct Dnr { ext: String, id: i64, prio: i64, act: u8, filter: Option<String>, re: Option<regex::Regex>, types: Vec<String>, xtypes: Vec<String>, init: Vec<String>, xinit: Vec<String>, req: Vec<String>, xreq: Vec<String>, methods: Vec<String>, third: Option<bool>, action: Value, cs: bool }
#[derive(Default)]
struct Rules { all: Vec<Dnr>, tok: HashMap<u64, Vec<u32>>, dom: HashMap<String, Vec<u32>>, rest: Vec<u32> }
fn rules() -> &'static RwLock<Arc<Rules>> { static R: OnceLock<RwLock<Arc<Rules>>> = OnceLock::new(); R.get_or_init(|| RwLock::new(Arc::new(Rules::default()))) }
type DynRules = HashMap<String, (Vec<Value>, Vec<Value>, Option<Vec<String>>)>; // dinamis, sesi, ruleset aktif
fn dynr() -> &'static Mutex<DynRules> { static D: OnceLock<Mutex<DynRules>> = OnceLock::new(); D.get_or_init(|| { let v = net::load_json("dnr.json"); let mut m = HashMap::new(); if let Some(o) = v.as_object() { for (k, x) in o { m.insert(k.clone(), (x["dyn"].as_array().cloned().unwrap_or_default(), vec![], x["sets"].as_array().map(|_| strs(&x["sets"])))); } } Mutex::new(m) }) }
fn hash(b: &[u8]) -> u64 { b.iter().fold(0xcbf29ce484222325, |h, c| (h ^ c.to_ascii_lowercase() as u64).wrapping_mul(0x100000001b3)) }
fn tokens(s: &str) -> Vec<(usize, usize)> { let b = s.as_bytes(); let mut o = vec![]; let mut i = 0; while i < b.len() { if b[i].is_ascii_alphanumeric() { let st = i; while i < b.len() && b[i].is_ascii_alphanumeric() { i += 1; } o.push((st, i)); } else { i += 1; } } o }

pub fn rebuild_rules() {
    let mut r = Rules::default(); let d = dynr().lock().unwrap();
    for e in list() {
        if !e.enabled { continue; } let st = d.get(&e.id); let mut src: Vec<Value> = vec![];
        for rs in e.man["declarative_net_request"]["rule_resources"].as_array().into_iter().flatten() { let on = match st.and_then(|s| s.2.as_ref()) { Some(l) => l.iter().any(|x| Some(&**x) == rs["id"].as_str()), None => rs["enabled"].as_bool().unwrap_or(false) }; if on { if let Some(v) = rs["path"].as_str().and_then(|p| read(&e, p)).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) { if let Value::Array(a) = v { src.extend(a); } } } }
        if let Some(s) = st { src.extend(s.0.iter().cloned()); src.extend(s.1.iter().cloned()); }
        for v in src { if let Some(x) = parse_rule(&e.id, &v) { let i = r.all.len() as u32; 
            // indeks: domain permintaan, token terpanjang, atau sisanya
            if !x.req.is_empty() { for d in &x.req { r.dom.entry(d.clone()).or_default().push(i); } }
            else if let Some(f) = &x.filter { let anchored = f.trim_start_matches('|'); let best = tokens(anchored).into_iter().filter(|(a, z)| (*a > 0 && anchored.as_bytes()[a - 1] != b'*' || (*a == 0 && f.starts_with('|'))) && (*z < anchored.len() && anchored.as_bytes()[*z] != b'*')).max_by_key(|(a, z)| z - a); match best { Some((a, z)) => r.tok.entry(hash(&anchored.as_bytes()[a..z])).or_default().push(i), None => r.rest.push(i) } }
            else { r.rest.push(i); } r.all.push(x); } }
    }
    *rules().write().unwrap() = Arc::new(r);
}
fn parse_rule(ext: &str, v: &Value) -> Option<Dnr> {
    let c = &v["condition"]; let a = &v["action"]; let act = match a["type"].as_str()? { "allow" => 5, "allowAllRequests" => 4, "block" => 3, "upgradeScheme" => 2, "redirect" => 1, "modifyHeaders" => 0, _ => return None };
    let cs = c["isUrlFilterCaseSensitive"].as_bool().unwrap_or(false); let re = match c["regexFilter"].as_str() { Some(s) => Some(regex::RegexBuilder::new(s).case_insensitive(!cs).size_limit(1 << 21).build().ok()?), None => None };
    let mut init = strs(&c["initiatorDomains"]); init.extend(strs(&c["domains"])); let mut xinit = strs(&c["excludedInitiatorDomains"]); xinit.extend(strs(&c["excludedDomains"]));
    Some(Dnr { ext: ext.into(), id: v["id"].as_i64().unwrap_or(0), prio: v["priority"].as_i64().unwrap_or(1), act, filter: c["urlFilter"].as_str().map(|s| if cs { s.into() } else { s.to_ascii_lowercase() }), re, types: strs(&c["resourceTypes"]), xtypes: strs(&c["excludedResourceTypes"]), init, xinit, req: strs(&c["requestDomains"]), xreq: strs(&c["excludedRequestDomains"]), methods: strs(&c["requestMethods"]), third: c["domainType"].as_str().map(|s| s == "thirdParty"), action: a.clone(), cs })
}
fn in_dom(h: &str, l: &[String]) -> bool { l.iter().any(|d| h == d || (h.ends_with(&**d) && h.as_bytes()[h.len() - d.len() - 1] == b'.')) }
/// Pencocokan urlFilter: `||` domain, `|` jangkar, `^` pemisah, `*` bebas.
pub fn filter_match(f: &str, url: &str) -> bool {
    let sep = |c: u8| !(c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.' | b'%'));
    fn go(p: &[u8], s: &[u8], end: bool, sep: &dyn Fn(u8) -> bool) -> bool { let (mut i, mut j, mut star, mut m) = (0, 0, None, 0); loop { if i == p.len() { if !end || j == s.len() { return true; } } else if p[i] == b'*' { star = Some(i); m = j; i += 1; continue; } else if j < s.len() && (p[i] == s[j] || (p[i] == b'^' && sep(s[j]))) { i += 1; j += 1; continue; } else if j == s.len() && p[i] == b'^' && i + 1 == p.len() { return true; } match star { Some(k) if m < s.len() => { i = k + 1; m += 1; j = m; } _ => return false } } }
    let (mut p, u) = (f.as_bytes(), url.as_bytes()); let end = p.ends_with(b"|") && p.len() > 1; if end { p = &p[..p.len() - 1]; }
    if let Some(r) = p.strip_prefix(b"||") { let h0 = url.find("://").map_or(0, |i| i + 3); let h1 = url[h0..].find(['/', '?', '#']).map_or(url.len(), |i| h0 + i); if go(r, &u[h0..], end, &sep) { return true; } (h0..h1).any(|i| u[i] == b'.' && go(r, &u[i + 1..], end, &sep)) }
    else if let Some(r) = p.strip_prefix(b"|") { go(r, u, end, &sep) } else { let mut q = vec![b'*']; q.extend_from_slice(p); go(&q, u, end, &sep) }
}
pub enum Verdict { Allow, Block(String), Redirect(String), Headers(Vec<(String, String, String)>) }
static BLOCKED: OnceLock<Mutex<HashMap<String, u32>>> = OnceLock::new();
pub fn blocked_count(host: &str) -> u32 { BLOCKED.get_or_init(Default::default).lock().unwrap().get(host).copied().unwrap_or(0) }
pub fn reset_count(host: &str) { BLOCKED.get_or_init(Default::default).lock().unwrap().remove(host); }

pub fn filter(u: &Url, init: Option<&Url>, k: Kind, method: &str) -> Verdict {
    let r = rules().read().unwrap().clone(); if r.all.is_empty() || init.map_or(false, |i| i.scheme() == "chrome-extension") { return Verdict::Allow; }
    let url = u.as_str(); let low = url.to_ascii_lowercase(); let host = u.host_str().unwrap_or(""); let ih = init.and_then(|i| i.host_str()).unwrap_or(if k == Kind::Doc { host } else { "" }); let third = net::site(host) != net::site(ih); let ty = k.dnr();
    let mut cand: Vec<u32> = r.rest.clone(); for (a, z) in tokens(&low) { if let Some(v) = r.tok.get(&hash(&low.as_bytes()[a..z])) { cand.extend(v); } }
    let mut h = host; loop { if let Some(v) = r.dom.get(h) { cand.extend(v); } match h.find('.') { Some(i) => h = &h[i + 1..], None => break } } cand.sort_unstable(); cand.dedup();
    let hit = |x: &Dnr| -> bool {
        if x.types.is_empty() { if k == Kind::Doc || x.xtypes.iter().any(|t| t == ty) { return false; } } else if !x.types.iter().any(|t| t == ty) { return false; }
        if x.third.map_or(false, |t| t != third) || (!x.init.is_empty() && !in_dom(ih, &x.init)) || in_dom(ih, &x.xinit) || (!x.req.is_empty() && !in_dom(host, &x.req)) || in_dom(host, &x.xreq) || (!x.methods.is_empty() && !x.methods.iter().any(|m| m.eq_ignore_ascii_case(method))) { return false; }
        if let Some(f) = &x.filter { if !filter_match(f, if x.cs { url } else { &low }) { return false; } } if let Some(re) = &x.re { if !re.is_match(url) { return false; } } true
    };
    let hits: Vec<&Dnr> = cand.iter().map(|i| &r.all[*i as usize]).filter(|x| hit(x)).collect(); let best = hits.iter().filter(|x| x.act > 0).max_by_key(|x| (x.prio, x.act)); let _ = best.map(|b| b.id);
    match best {
        Some(b) if b.act == 3 => { *BLOCKED.get_or_init(Default::default).lock().unwrap().entry(ih.to_string()).or_insert(0) += 1; return Verdict::Block(b.ext.clone()); }
        Some(b) if b.act == 2 && u.scheme() == "http" => { let mut n = u.clone(); let _ = n.set_scheme("https"); return Verdict::Redirect(n.into()); }
        Some(b) if b.act == 1 => { let a = &b.action["redirect"]; if let Some(s) = a["url"].as_str() { return Verdict::Redirect(s.into()); } if let Some(s) = a["extensionPath"].as_str() { return Verdict::Redirect(format!("chrome-extension://{}{}", b.ext, s)); } if let (Some(s), Some(re)) = (a["regexSubstitution"].as_str(), &b.re) { let t = regex::Regex::new(r"\\(\d)").unwrap().replace_all(s, "$${$1}").into_owned(); return Verdict::Redirect(re.replace(url, &*t).into_owned()); }
            let t = &a["transform"]; if t.is_object() { let mut n = u.clone(); if let Some(h) = t["host"].as_str() { let _ = n.set_host(Some(h)); } if let Some(s) = t["scheme"].as_str() { let _ = n.set_scheme(s); } if let Some(p) = t["path"].as_str() { n.set_path(p); } if let Some(q) = t["query"].as_str() { n.set_query(Some(q.trim_start_matches('?')).filter(|s| !s.is_empty())); } let qt = &t["queryTransform"]; if qt.is_object() { let rm = strs(&qt["removeParams"]); let q: Vec<(String, String)> = n.query_pairs().filter(|(k, _)| !rm.iter().any(|r| r == k)).map(|(k, v)| (k.into_owned(), v.into_owned())).collect(); if q.is_empty() { n.set_query(None); } else { n.query_pairs_mut().clear().extend_pairs(q); } } return Verdict::Redirect(n.into()); } }
        Some(b) if b.act >= 4 => return Verdict::Allow, _ => {}
    }
    let hd: Vec<_> = hits.iter().filter(|x| x.act == 0 && can_access(&x.ext, url)).flat_map(|x| x.action["requestHeaders"].as_array().cloned().unwrap_or_default()).filter_map(|h| Some((h["operation"].as_str()?.into(), h["header"].as_str()?.into(), h["value"].as_str().unwrap_or("").into()))).collect(); if hd.is_empty() { Verdict::Allow } else { Verdict::Headers(hd) }
}
pub fn dnr_call(e: &Extension, f: &str, a: &Value) -> Value {
    let mut d = dynr().lock().unwrap(); let s = d.entry(e.id.clone()).or_default();
    let upd = |v: &mut Vec<Value>, a: &Value| { let rm: Vec<i64> = a["removeRuleIds"].as_array().map(|x| x.iter().filter_map(|i| i.as_i64()).collect()).unwrap_or_default(); v.retain(|r| !rm.contains(&r["id"].as_i64().unwrap_or(-1))); v.extend(a["addRules"].as_array().cloned().unwrap_or_default()); };
    let defaults = || -> Vec<String> { e.man["declarative_net_request"]["rule_resources"].as_array().into_iter().flatten().filter(|r| r["enabled"].as_bool() == Some(true)).filter_map(|r| r["id"].as_str().map(|s| s.into())).collect() };
    let out = match f { "getDynamicRules" => return Value::Array(s.0.clone()), "getSessionRules" => return Value::Array(s.1.clone()), "getEnabledRulesets" => return json!(s.2.clone().unwrap_or_else(defaults)), "updateDynamicRules" => { upd(&mut s.0, a); Value::Null } "updateSessionRules" => { upd(&mut s.1, a); Value::Null }
        "updateEnabledRulesets" => { let mut l = s.2.clone().unwrap_or_else(defaults); let off = strs(&a["disableRulesetIds"]); l.retain(|x| !off.contains(x)); for x in strs(&a["enableRulesetIds"]) { if !l.contains(&x) { l.push(x); } } s.2 = Some(l); Value::Null } _ => return Value::Null };
    let j: serde_json::Map<String, Value> = d.iter().map(|(k, v)| (k.clone(), json!({"dyn": v.0, "sets": v.2}))).collect(); drop(d); net::save_json("dnr.json", &Value::Object(j)); rebuild_rules(); out
}

// ---------- chrome.storage ----------
type Stores = HashMap<String, HashMap<String, serde_json::Map<String, Value>>>;
fn store() -> &'static Mutex<Stores> { static S: OnceLock<Mutex<Stores>> = OnceLock::new(); S.get_or_init(Default::default) }
pub fn storage(id: &str, area: &str, op: &str, arg: &Value) -> Value {
    let mut m = store().lock().unwrap(); let e = m.entry(id.into()).or_insert_with(|| { let v = net::load_json(&format!("ext-storage/{id}.json")); let mut h = HashMap::new(); for a in ["local", "sync"] { h.insert(a.into(), v[a].as_object().cloned().unwrap_or_default()); } h }); let s = e.entry(area.into()).or_default(); let mut ch = serde_json::Map::new();
    let out = match op {
        "get" => { let mut o = serde_json::Map::new(); match arg { Value::Null => o = s.clone(), Value::String(k) => { if let Some(v) = s.get(k) { o.insert(k.clone(), v.clone()); } } Value::Array(a) => for k in a.iter().filter_map(|k| k.as_str()) { if let Some(v) = s.get(k) { o.insert(k.into(), v.clone()); } }, Value::Object(d) => for (k, v) in d { o.insert(k.clone(), s.get(k).unwrap_or(v).clone()); }, _ => {} } return Value::Object(o); }
        "bytes" => return json!(s.iter().map(|(k, v)| k.len() + v.to_string().len()).sum::<usize>()),
        "set" => { for (k, v) in arg.as_object().into_iter().flatten() { let old = s.insert(k.clone(), v.clone()); if old.as_ref() != Some(v) { let mut c = json!({"newValue": v}); if let Some(o) = old { c["oldValue"] = o; } ch.insert(k.clone(), c); } } Value::Null }
        "remove" => { let ks = if let Some(s) = arg.as_str() { vec![s.to_string()] } else { strs(arg) }; for k in ks { if let Some(o) = s.remove(&k) { ch.insert(k, json!({"oldValue": o})); } } Value::Null }
        "clear" => { for (k, o) in std::mem::take(s) { ch.insert(k, json!({"oldValue": o})); } Value::Null } _ => Value::Null,
    };
    let snap = json!({"local": e.get("local"), "sync": e.get("sync")}); drop(m);
    if !ch.is_empty() { if area != "session" { net::save_json(&format!("ext-storage/{id}.json"), &snap); } broadcast(id, None, &json!({"t": "event", "name": "storage.onChanged", "args": [Value::Object(ch), area]})); } out
}

// ---------- bus pesan ----------
#[derive(Clone, PartialEq, Debug)]
pub enum Ep { Tab(i64), Bg(String), Page(String, i64) }
/// Penerima pesan untuk satu konteks; mengembalikan false kalau konteksnya sudah tidak ada.
pub type Sink = Arc<dyn Fn(String) -> bool + Send + Sync>;
#[derive(Clone)]
struct Slot { ep: Ep, tx: Sink, exts: Vec<String> }
fn bus() -> &'static Mutex<HashMap<u64, Slot>> { static B: OnceLock<Mutex<HashMap<u64, Slot>>> = OnceLock::new(); B.get_or_init(Default::default) }
pub fn attach(id: u64, ep: Ep, tx: Sink, exts: Vec<String>) { bus().lock().unwrap().insert(id, Slot { ep, tx, exts }); }
pub fn detach(id: u64) { bus().lock().unwrap().remove(&id); }
/// Kirim ke konteks latar dan halaman milik ekstensi (kecuali pengirim). Mengembalikan jumlah penerima.
pub fn broadcast(ext: &str, except: Option<u64>, v: &Value) -> usize { let mut n = 0; for (i, s) in bus().lock().unwrap().iter() { if Some(*i) == except { continue; } let ok = match &s.ep { Ep::Bg(e) | Ep::Page(e, _) => e == ext, Ep::Tab(_) => v["name"] == "storage.onChanged" && s.exts.iter().any(|e| e == ext) }; if ok && (s.tx)(v.to_string()) { n += 1; } } n }
pub fn to_tab(tab: i64, ext: &str, v: &Value) -> bool { bus().lock().unwrap().values().any(|s| (match &s.ep { Ep::Tab(t) => *t == tab && s.exts.iter().any(|e| e == ext), Ep::Page(e, t) => *t == tab && e == ext, _ => false }) && (s.tx)(v.to_string())) }
/// Seperti `to_tab`, tetapi tanpa syarat ekstensi sudah punya dunia di tab itu (izin diperiksa pemanggil).
pub fn to_tab_any(tab: i64, ext: &str, v: &Value) -> i32 { bus().lock().unwrap().values().any(|s| (match &s.ep { Ep::Tab(t) => *t == tab, Ep::Page(e, t) => *t == tab && e == ext, _ => false }) && (s.tx)(v.to_string())) as i32 }
pub fn to_ep(id: u64, ext: &str, v: &Value) -> bool { bus().lock().unwrap().get(&id).map_or(false, |s| (s.tx)(v.to_string())) }
/// Kejadian browser (tabs.onUpdated dsb.) untuk semua ekstensi.
pub fn browser_event(name: &str, args: Value) { for e in list() { if e.enabled { let mut a = args.clone(); if name.starts_with("tabs.") { if let Some(l) = a.as_array_mut() { for x in l.iter_mut() { if x["id"].is_i64() { redact(&e, x); } } if name == "tabs.onUpdated" && l.len() == 3 && l[2]["url"].is_null() { if let Some(c) = l[1].as_object_mut() { c.remove("url"); c.remove("title"); c.remove("favIconUrl"); } } } } broadcast(&e.id, None, &json!({"t": "event", "name": name, "args": a})); } } }

// ---------- daftar tab ----------
#[derive(Clone, Default, Debug)]
pub struct TabInfo { pub id: i64, pub url: String, pub title: String, pub active: bool, pub index: usize, pub loading: bool, pub icon: String }
pub fn tabs() -> &'static RwLock<Vec<TabInfo>> { static T: OnceLock<RwLock<Vec<TabInfo>>> = OnceLock::new(); T.get_or_init(Default::default) }
pub fn tab_json(t: &TabInfo) -> Value { json!({"id": t.id, "index": t.index, "windowId": 1, "active": t.active, "highlighted": t.active, "selected": t.active, "pinned": false, "incognito": false, "audible": false, "discarded": false, "autoDiscardable": true, "groupId": -1, "mutedInfo": {"muted": false}, "status": if t.loading { "loading" } else { "complete" }, "url": t.url, "title": t.title, "favIconUrl": t.icon, "width": 1280, "height": 720}) }
pub fn redact(e: &Extension, v: &mut Value) { let u = v["url"].as_str().unwrap_or("").to_string(); let g = v["id"].as_i64().map_or(false, |i| e.grants.lock().unwrap().contains(&i)); if !(e.has("tabs") || e.host_ok(&u) || g || u.starts_with(&format!("chrome-extension://{}", e.id))) { if let Some(o) = v.as_object_mut() { o.remove("url"); o.remove("title"); o.remove("favIconUrl"); } } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn pola() { assert!(url_match("*://*.contoh.com/*", "https://a.contoh.com/x?y")); assert!(url_match("https://contoh.com/a*", "https://contoh.com/abc")); assert!(!url_match("*://contoh.com/*", "https://jahat-contoh.com/")); assert!(url_match("<all_urls>", "http://x.y/")); assert!(!url_match("<all_urls>", "chrome-extension://abc/")); }
    #[test] fn saring() { assert!(filter_match("||iklan.com^", "https://a.iklan.com/x.js")); assert!(!filter_match("||iklan.com^", "https://bukaniklan.com/x")); assert!(filter_match("/ads/*.js|", "https://x.com/ads/a.js")); assert!(!filter_match("/ads/*.js|", "https://x.com/ads/a.js?q")); assert!(filter_match("||x.com/track^", "https://x.com/track?id")); assert!(filter_match("|https://", "https://a/")); }
}
