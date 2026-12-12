// Links the prebuilt Windows icon resource (assets/app.res.o) into the exe.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").map(|t| t == "windows").unwrap_or(false) {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bins={dir}/assets/app.res.o");
        println!("cargo:rerun-if-changed=assets/app.res.o");
    }
}
