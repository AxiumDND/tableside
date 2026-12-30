fn main() {
    println!("cargo:rerun-if-changed=../../resources/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../resources/icon.ico");
    res.compile()
        .expect("embed native/resources/icon.ico in Tableside-Player.exe");
}
