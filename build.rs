fn main() {
    println!("cargo:rerun-if-changed=assets/tactrix-res.obj");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
    {
        let resources = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("tactrix-res.obj");
        println!("cargo:rustc-link-arg-bin=tactrix={}", resources.display());
    }
}
