fn main() {
    // The icon resource only exists on Windows; the engine tests build anywhere.
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        println!("cargo:rerun-if-changed=app.rc");
        println!("cargo:rerun-if-changed=app.ico");
        println!("cargo:rerun-if-changed=../../app.ico");
        if !std::path::Path::new("app.ico").exists() {
            std::fs::copy("../../app.ico", "app.ico").unwrap();
        }
        embed_resource::compile("app.rc", embed_resource::NONE).manifest_optional().unwrap();
    }
}
