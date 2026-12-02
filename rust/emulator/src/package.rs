//! `package build DIR [-o FILE.zip]` makes a package from a folder; `package check FILE.zip`
//! reads one the way the device would and says what approving it would show. Nothing is run.

use std::path::{Path, PathBuf};

use opentabula_core::zip;
use opentabula_script::package;

fn files_under(dir: &Path, prefix: &str, out: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort();
    for name in names {
        let path = dir.join(&name);
        let full = format!("{prefix}{name}");
        if path.is_dir() {
            files_under(&path, &format!("{full}/"), out)?;
        } else {
            out.push((full, std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?));
        }
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<bool, String> {
    match args.first().map(String::as_str) {
        Some("build") => {
            let dir = PathBuf::from(args.get(1).ok_or("package build needs a folder")?);
            let out = match args.get(2).map(String::as_str) {
                Some("-o") => PathBuf::from(args.get(3).ok_or("-o needs a file name")?),
                None => dir.with_extension("zip"),
                Some(other) => return Err(format!("unknown option {other}")),
            };
            let mut files = Vec::new();
            files_under(&dir, "", &mut files)?;
            // The manifest first, the rest by name: the same folder always makes the same bytes.
            files.sort_by_key(|(n, _)| (n != "manifest.json", n.clone()));
            let list: Vec<(&str, &[u8])> = files.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
            let bytes = zip::write(&list)?;
            // Refuse to write a package the device would refuse.
            let parsed = package::parse(&bytes)?;
            std::fs::write(&out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
            println!("wrote {} ({} bytes)\n{}", out.display(), bytes.len(), parsed.hash);
            Ok(true)
        }
        Some("check") => {
            let path = args.get(1).ok_or("package check needs a file")?;
            let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
            match package::parse(&bytes) {
                Ok(p) => {
                    println!("{} {} {}\n{}", p.name, p.version, p.id, p.hash);
                    println!("Approving it allows:");
                    for line in p.permissions() {
                        println!("  - {line}");
                    }
                    if !p.uses.is_empty() {
                        println!("It uses libraries: {}", p.uses.join(", "));
                    }
                    println!("{} files", p.files.len());
                    Ok(true)
                }
                Err(e) => {
                    println!("refused: {e}");
                    Ok(false)
                }
            }
        }
        _ => Err("package build DIR [-o FILE.zip] | package check FILE.zip".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

    #[test]
    fn builds_and_checks_the_sample_package() {
        let dir = std::env::temp_dir().join(format!("opentabula-package-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("hello.zip");
        let src = format!("{ROOT}/layouts/packages/hello");
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(run(&args(&["build", &src, "-o", out.to_str().unwrap()])).unwrap());
        let first = std::fs::read(&out).unwrap();
        assert!(run(&args(&["build", &src, "-o", out.to_str().unwrap()])).unwrap());
        assert_eq!(std::fs::read(&out).unwrap(), first, "the same folder makes the same bytes");
        assert!(run(&args(&["check", out.to_str().unwrap()])).unwrap());
        let parsed = package::parse(&first).unwrap();
        assert_eq!((parsed.id.as_str(), parsed.widget.unwrap().manifest.min_size), ("hello", (1, 1)));
        // A damaged file is refused, not an error of the tool.
        let mut bad = first.clone();
        bad[40] ^= 1;
        std::fs::write(&out, bad).unwrap();
        assert!(!run(&args(&["check", out.to_str().unwrap()])).unwrap());
        assert!(run(&args(&["build"])).is_err() && run(&args(&["nope"])).is_err());
        assert!(run(&args(&["build", "/nonexistent-folder"])).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
