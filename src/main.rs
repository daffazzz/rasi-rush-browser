#![cfg_attr(windows, windows_subsystem = "windows")]
#![allow(clippy::all, mismatched_lifetime_syntaxes)]
mod ext; mod gfx; mod gl; mod internal; mod media; mod net; mod prim; mod text; mod ui; mod unduh; mod web;
use std::collections::VecDeque;
use ui::Uji;

const BANTU: &str = "rasi [--profil FOLDER] [ALAMAT]\n\nMode uji, langkah dijalankan berurutan lalu program selesai:\n  --ekstensi FOLDER   pasang ekstensi\n  --tunggu MS         diam sebentar\n  --js KODE           jalankan di halaman\n  --latar KODE        jalankan di latar belakang ekstensi\n  --popup ID          buka popup ekstensi (* untuk yang pertama)\n  --pergi ALAMAT      buka alamat lain\n  --potret BERKAS     simpan gambar halaman";
fn main() {
    let mut a = std::env::args().skip(1); let mut start = None; let mut uji = VecDeque::new(); let mut pasang = vec![];
    while let Some(x) = a.next() { let mut n = || a.next().unwrap_or_default(); match &*x { "--profil" => net::set_profile(n().into()), "--ekstensi" => pasang.push(n()), "--tunggu" => uji.push_back(Uji::Tunggu(n().parse().unwrap_or(1000))), "--js" => uji.push_back(Uji::Js(n())), "--latar" => uji.push_back(Uji::Latar(n())), "--popup" => uji.push_back(Uji::Popup(n())), "--pergi" => uji.push_back(Uji::Pergi(n())), "--potret" => uji.push_back(Uji::Potret(n())), "--bantuan" | "--help" => { println!("{BANTU}"); return; } _ => start = Some(x) } }
    if !uji.is_empty() { uji.push_back(Uji::Selesai); }
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    // Di Windows tidak ada konsol, jadi galat dicatat ke berkas di folder profil.
    let old = std::panic::take_hook(); std::panic::set_hook(Box::new(move |i| { use std::io::Write; if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(net::profile().join("galat.log")) { let _ = writeln!(f, "[{}] {i}", net::now()); } old(i); }));
    text::preload(); ext::load_all(); for p in pasang { match ext::prepare(std::path::Path::new(&p)) { Ok(e) => { println!("ekstensi: {} ({})", e.name, e.id); ext::install(e); } Err(m) => println!("GAGAL memasang {p}: {m}") } }
    ui::run(start, uji);
}
