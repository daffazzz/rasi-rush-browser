# Rasi

Browser web untuk Windows yang ditulis dengan Rust. Mesin halamannya [Servo](https://servo.org), bukan Chromium. Rasi memutar video lewat Media Source (cara YouTube mengirim video) dan bisa menjalankan ekstensi Chrome Manifest V2 dan V3.

## Mendapatkan pemasangnya

GitHub yang merakit, jadi komputer Anda tidak terbebani.

1. Buat repositori baru di github.com. Pilih **Public**: menit Actions gratis dan mesin perakitnya lebih besar.
2. Di halaman repositori, klik **uploading an existing file**, lalu seret semua isi folder ini, termasuk folder `.github`. Klik **Commit changes**.
3. Buka tab **Actions**. Perakitan berjalan sendiri. Yang pertama paling lama karena seluruh mesin Servo dirakit; berikutnya memakai hasil yang tersimpan.
4. Setelah bertanda hijau, buka halaman **Releases** di repositori Anda dan unduh **Rasi-Setup.exe**.
5. Jalankan. Rasi terpasang untuk akun Windows Anda tanpa izin administrator, dengan pintasan di menu Start dan desktop.

`Rasi-Setup.exe` bisa dibagikan ke komputer Windows 10 atau 11 (64-bit) lain. Untuk memperbarui, jalankan pemasang yang baru; bookmark dan ekstensi tetap ada. Untuk menghapus, buka Setelan Windows, lalu Aplikasi.

Windows mungkin menampilkan peringatan SmartScreen karena aplikasinya belum bertanda tangan digital. Pilih **More info**, lalu **Run anyway**.

Di tab Actions, bagian Artifacts, ada **Hasil-uji** yang berisi tangkapan layar dan catatan saat Rasi mencoba memutar video uji dan YouTube di mesin GitHub.

## Memasang ekstensi

Buka menu, pilih **Ekstensi**, lalu:

- klik **Pilih folder…** untuk ekstensi yang sudah diekstrak (folder berisi `manifest.json`), atau
- tempel jalur berkas `.crx` atau `.zip`, lalu klik **Pasang**.

Tombol "Add to Chrome" di Chrome Web Store tidak berfungsi. Untuk uBlock Origin Lite, unduh zip `chromium` dari halaman rilis GitHub proyeknya. Contoh ekstensi ada di `contoh-ekstensi/sorot-kata`.

## Pintasan

| Tombol | Fungsi |
|---|---|
| Ctrl+T, Ctrl+W, Ctrl+Shift+T | Tab baru, tutup, buka lagi |
| Ctrl+Tab, Ctrl+1 sampai 9 | Pindah tab |
| Ctrl+L | Kolom alamat |
| Ctrl+F | Cari di halaman |
| Ctrl++, Ctrl+-, Ctrl+0 | Zoom |
| Ctrl+D, Ctrl+H | Bookmark, riwayat |
| F5, Alt+Panah | Muat ulang, mundur/maju |
| F11, F12 | Layar penuh, konsol |

## Batasan

- Servo belum selengkap Chrome. Sebagian situs tampil berantakan atau tidak berjalan.
- Video: H.264 dan AAC. VP9 dan AV1 tidak didukung lewat Media Source, jadi YouTube umumnya terbatas sampai 1080p.
- Tidak ada DRM: Netflix, Disney+, dan Spotify tidak bisa memutar isi yang dilindungi.
- Skrip ekstensi berjalan di dunia JavaScript yang sama dengan halaman. Pasang hanya ekstensi yang Anda percayai.
- Ekstensi yang bergantung pada `webRequest` untuk memblokir (uBlock Origin versi lama) tidak didukung. Pakai uBlock Origin Lite.
- Tidak ada pembaruan otomatis dan belum ada audit keamanan. Pakai browser utama Anda untuk perbankan.

## Isi repositori

- `src/`: jendela, tab, ekstensi, unduhan, dan jembatan ke Servo.
- `servo/`: commit Servo yang dipakai, `Cargo.lock`, dan tambalan. Tambalan 0001 sampai 0003 berasal dari proyek [Vapr](https://github.com/sivko2/Vapr); 0004 milik Rasi.
- `.github/workflows/rakit-windows.yml`: perakitan otomatis.
- `pemasang/`: skrip pembuat `Rasi-Setup.exe` (NSIS).
- `uji/`: halaman uji video.

Galat dicatat di `%APPDATA%\Rasi\galat.log`.

## Lisensi

Kode Rasi berlisensi MIT. `src/media.rs` dan semua tambalan di `servo/tambalan` mengikuti lisensi Servo, MPL-2.0. Hasil rakitan juga memuat GStreamer dan FFmpeg (LGPL) serta ANGLE (BSD).
