//! Unduhan berkas ke folder Downloads.
use crate::net;
use crate::ui::{UiEvent, UiTx};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};
/// Alamat yang jelas berupa berkas, bukan halaman.
pub fn berkas(p: &str) -> bool { let e = p.rsplit('/').next().unwrap_or("").rsplit_once('.').map(|x| x.1.to_ascii_lowercase()).unwrap_or_default(); matches!(&*e, "zip" | "7z" | "rar" | "gz" | "tgz" | "xz" | "bz2" | "tar" | "exe" | "msi" | "msix" | "dmg" | "pkg" | "deb" | "rpm" | "appimage" | "iso" | "img" | "apk" | "jar" | "crx" | "pdf" | "docx" | "xlsx" | "pptx" | "doc" | "xls" | "ppt" | "epub" | "torrent") }
fn folder() -> PathBuf { let d = std::env::var_os("USERPROFILE").or(std::env::var_os("HOME")).map(|h| PathBuf::from(h).join("Downloads")).unwrap_or_else(|| ".".into()); let _ = std::fs::create_dir_all(&d); d }
fn jalur(nama: &str) -> PathBuf {
    let mut n = nama.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect::<String>().trim_matches(['.', ' ']).chars().take(180).collect::<String>(); if n.is_empty() { n = "unduhan".into(); }
    let d = folder(); let (a, b) = n.rsplit_once('.').map_or((n.clone(), String::new()), |(a, b)| (a.into(), format!(".{b}"))); let mut p = d.join(&n); let mut k = 1; while p.exists() || p.with_extension("sebagian").exists() { p = d.join(format!("{a} ({k}){b}")); k += 1; } p
}
fn nama_dari(p: &std::path::Path) -> String { p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() }
pub fn simpan(nama: &str, b: &[u8]) -> String { let p = jalur(nama); match std::fs::write(&p, b) { Ok(_) => format!("Tersimpan di Downloads: {}", nama_dari(&p)), Err(e) => format!("Gagal menyimpan unduhan: {e}") } }
pub fn dari_header(cd: &str) -> Option<String> { let l = cd.to_ascii_lowercase(); if let Some(i) = l.find("filename*=") { let v = cd[i + 10..].split(';').next()?.trim(); let v = v.rsplit('\'').next()?; return Some(String::from_utf8_lossy(&net::unpct(v)).into_owned()); } let i = l.find("filename=")?; let v = cd[i + 9..].trim_start(); Some(if let Some(r) = v.strip_prefix('"') { r.split('"').next()?.into() } else { v.split(';').next()?.trim().into() }) }
pub fn mulai(url: String, nama: String, cookie: String, asal: Option<String>, ua: String, ui: UiTx) {
    std::thread::spawn(move || {
        let r = (|| -> Result<String, String> {
            let a: ureq::Agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(20))).user_agent(&ua).tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build()).build().into(); let mut q = a.get(&url); if !cookie.is_empty() { q = q.header("Cookie", &cookie); } if let Some(r) = &asal { q = q.header("Referer", r); }
            let mut r = q.call().map_err(|e| e.to_string())?; let h = |n: &str| r.headers().get(n).and_then(|v| v.to_str().ok()).map(|s| s.to_string()); let tot = h("content-length").and_then(|s| s.parse::<u64>().ok()); let n = if !nama.is_empty() { nama.clone() } else { h("content-disposition").and_then(|c| dari_header(&c)).unwrap_or_else(|| String::from_utf8_lossy(&net::unpct(url.split(['?', '#']).next().unwrap().rsplit('/').next().unwrap_or(""))).into_owned()) };
            let p = jalur(&n); let sem = p.with_extension("sebagian"); let mut f = std::fs::File::create(&sem).map_err(|e| e.to_string())?; let mut rd = r.body_mut().with_config().limit(u64::MAX).reader(); let mut b = vec![0u8; 1 << 17]; let mut s = 0u64; let mut t = Instant::now(); let nm = nama_dari(&p);
            let hasil = loop { match rd.read(&mut b) { Ok(0) => break Ok(()), Ok(k) => { if let Err(e) = f.write_all(&b[..k]) { break Err(e.to_string()); } s += k as u64; if t.elapsed() > Duration::from_millis(900) { t = Instant::now(); ui(UiEvent::Toast(match tot { Some(x) if x > 0 => format!("Mengunduh {nm}: {}%", s * 100 / x), _ => format!("Mengunduh {nm}: {} MB", s >> 20) })); } } Err(e) => break Err(e.to_string()) } }; drop(f);
            if let Err(e) = hasil.and_then(|_| if tot.map_or(true, |x| x == s) { Ok(()) } else { Err("koneksi terputus".into()) }) { let _ = std::fs::remove_file(&sem); return Err(e); } std::fs::rename(&sem, &p).map_err(|e| e.to_string())?; Ok(nm)
        })();
        ui(UiEvent::Toast(match r { Ok(n) => format!("Tersimpan di Downloads: {n}"), Err(e) => format!("Unduhan gagal: {e}") }));
    });
}
#[cfg(test)]
mod tests { use super::*; #[test] fn nama() { assert_eq!(dari_header("attachment; filename=\"a b.zip\"; x=1").unwrap(), "a b.zip"); assert_eq!(dari_header("attachment; filename=x.txt; filename*=UTF-8''caf%C3%A9.txt").unwrap(), "café.txt"); assert!(berkas("/a/b.ZIP")); assert!(!berkas("/a.zip/b")); } }
