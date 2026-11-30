fn main() {
    println!("cargo:rerun-if-changed=csrc");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("espidf") {
        return; // built as an ESP-IDF component by the firmware
    }
    #[cfg(not(target_os = "espidf"))]
    {
        let lua = "../../firmware/lib/lua/src";
        let skip = ["lua.c", "luac.c", "liolib.c", "loslib.c", "loadlib.c", "linit.c", "ldblib.c", "lcorolib.c"];
        let mut build = cc::Build::new();
        for entry in std::fs::read_dir(lua).expect("Lua source") {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if name.ends_with(".c") && !skip.contains(&name.as_str()) {
                build.file(&path);
            }
        }
        build
            .file("csrc/host.c")
            .include(lua)
            .include("csrc")
            .define("LUAI_MAXCCALLS", "100")
            .define("_DEFAULT_SOURCE", None)
            .warnings(false)
            .compile("ot_lua");
    }
}
