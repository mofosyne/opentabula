//! Also builds `builtin.rs`: every widget, library and scene in `layouts/`,
//! embedded in the firmware by name.

use std::path::Path;

fn table(dir: &Path, extension: &str, name: &str, out: &mut String) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut entries: Vec<(String, String)> = std::fs::read_dir(dir)
        .map(|d| d.flatten().collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| {
            let path = e.path();
            let stem = path.file_stem()?.to_str()?.to_string();
            if path.extension()?.to_str()? != extension {
                return None;
            }
            Some((stem, path.canonicalize().ok()?.display().to_string()))
        })
        .collect();
    entries.sort();
    out.push_str(&format!("pub const {name}: &[(&str, &str)] = &[\n"));
    for (stem, path) in entries {
        println!("cargo:rerun-if-changed={path}");
        out.push_str(&format!("    ({stem:?}, include_str!({path:?})),\n"));
    }
    out.push_str("];\n");
}

fn main() {
    embuild::espidf::sysenv::output();
    let layouts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../layouts");
    let mut out = String::new();
    table(&layouts.join("widgets"), "lua", "WIDGETS", &mut out);
    table(&layouts.join("widgets"), "json", "MANIFESTS", &mut out);
    table(&layouts.join("sources"), "lua", "SOURCES", &mut out);
    table(&layouts.join("sources"), "json", "SOURCE_MANIFESTS", &mut out);
    table(&layouts.join("lib"), "lua", "LIBRARIES", &mut out);
    table(&layouts.join("scenes"), "json", "SCENES", &mut out);
    let file = Path::new(&std::env::var("OUT_DIR").unwrap()).join("builtin.rs");
    std::fs::write(file, out).unwrap();
}
