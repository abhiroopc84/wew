fn main() {
    println!("cargo:rerun-if-changed=assets/wew-rounded.ico");
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/wew-rounded.ico");
        res.set("ProductName", "Wew");
        res.set("FileDescription", "Wew Screenshot and Annotation");
        res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        res.compile().expect("compile Windows resources");
    }
}
