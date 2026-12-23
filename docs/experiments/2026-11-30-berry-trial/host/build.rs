fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("espidf") {
        embuild::espidf::sysenv::output();
    } else {
        let build = format!("{}/../build/pc", std::env::var("CARGO_MANIFEST_DIR").unwrap());
        println!("cargo:rerun-if-changed={build}/libberry_host.a");
        println!("cargo:rustc-link-search=native={build}");
        println!("cargo:rustc-link-lib=static=berry_host");
        println!("cargo:rustc-link-lib=dylib=m");
    }
}
