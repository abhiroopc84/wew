use std::io::Write;

fn main() {
    println!("cargo:rerun-if-changed=../assets/wew-rounded.ico");
    println!("cargo:rerun-if-changed=../target/release/wew.exe");

    // Compress the embedded wew.exe at build time so the installer carries ~18 MB instead
    // of ~45 MB; it is inflated again while installing.
    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.parent().expect("installer lives inside the wew repo");
    let exe = root.join("target").join("release").join("wew.exe");
    let data = std::fs::read(&exe).unwrap_or_else(|e| panic!("read {}: {e}", exe.display()));
    println!("cargo:rustc-env=WEW_EXE_RAW_SIZE={}", data.len());
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(9));
    encoder.write_all(&data).expect("compress wew.exe");
    let compressed = encoder.finish().expect("finish compressing wew.exe");
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::write(out_dir.join("wew.exe.zlib"), compressed).expect("write compressed wew.exe");

    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../assets/wew-rounded.ico");
        res.set("ProductName", "Wew Setup");
        res.set("FileDescription", "Wew Setup");
        res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        res.compile().expect("compile Windows resources");
    }
}
