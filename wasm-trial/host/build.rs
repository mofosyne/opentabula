fn main() {
    println!("cargo:rerun-if-changed=../build/engine.wasm");
    println!("cargo:rerun-if-changed=../build/native.pbm");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("espidf") {
        embuild::espidf::sysenv::output();
    } else {
        let build = format!("{}/../build/pc", std::env::var("CARGO_MANIFEST_DIR").unwrap());
        println!("cargo:rerun-if-changed={build}/libwamr_host.a");
        println!("cargo:rustc-link-search=native={build}");
        println!("cargo:rustc-link-lib=static=wamr_host");
        println!("cargo:rustc-link-lib=dylib=m");
    }
}
