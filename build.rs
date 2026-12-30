fn main() {
    #[cfg(windows)]
    { let mut r = winresource::WindowsResource::new(); r.set_icon("assets/rasi.ico").set("ProductName", "Rasi").set("FileDescription", "Rasi").set("OriginalFilename", "Rasi.exe"); r.compile().expect("sumber daya Windows"); }
    println!("cargo:rerun-if-changed=assets");
}
