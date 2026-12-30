//! Also builds `builtin.rs`: every widget, library and scene in `layouts/`,
//! embedded in the firmware by name. And the web pages, gzipped: the browser unpacks them.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Through Python, which the ESP-IDF build needs anyway, so this takes no other crate.
fn gzip(text: &str) -> Vec<u8> {
    const SCRIPT: &str =
        "import gzip, sys; sys.stdout.buffer.write(gzip.compress(sys.stdin.buffer.read(), 9, mtime=0))";
    let mut python = Command::new("python3")
        .args(["-I", "-c", SCRIPT])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("python3 is needed to gzip the web pages");
    // Python reads all of it before it writes anything.
    python.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    let done = python.wait_with_output().unwrap();
    assert!(done.status.success() && done.stdout.starts_with(&[0x1F, 0x8B]), "python3 did not gzip a web page");
    done.stdout
}

fn pages(out: &Path) {
    let read = |path: &str| {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path);
        println!("cargo:rerun-if-changed={}", path.display());
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    };
    let index = read("firmware/web/index.html");
    // The same editors the emulator serves, with the device page's header.
    let with_header = |path: &str, current: &str| opentabula_core::webapi::with_header(&read(path), &index, current);
    for (name, html) in [
        ("editor", with_header("rust/emulator/src/editor.html", "/editor")),
        ("code", with_header("rust/emulator/src/code.html", "/code")),
        ("welcome", read("firmware/web/welcome.html")),
        ("index", index.clone()),
    ] {
        std::fs::write(out.join(format!("{name}.html.gz")), gzip(&html)).unwrap();
    }
    for name in ["zones.json", "bins.js"] {
        std::fs::write(out.join(format!("{name}.gz")), gzip(&read(&format!("firmware/web/{name}")))).unwrap();
    }
}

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
    let folder = std::env::var("OUT_DIR").unwrap();
    std::fs::write(Path::new(&folder).join("builtin.rs"), out).unwrap();
    pages(Path::new(&folder));
}
