//! `package build DIR [--romfs] [-o FILE]` makes a package from a folder (a ZIP, or a ROMFS image with `--romfs`); `package check FILE.zip`
//! reads one the way the device would and says what approving it would show. Nothing is run.

use std::path::{Path, PathBuf};

use opentabula_core::{romfs, zip};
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
            let mut romfs = false;
            let mut out = None;
            let mut rest = args[2..].iter();
            while let Some(a) = rest.next() {
                match a.as_str() {
                    "-o" => out = Some(PathBuf::from(rest.next().ok_or("-o needs a file name")?)),
                    "--romfs" => romfs = true,
                    other => return Err(format!("unknown option {other}")),
                }
            }
            let out = out.unwrap_or_else(|| dir.with_extension(if romfs { "romfs" } else { "zip" }));
            let mut files = Vec::new();
            files_under(&dir, "", &mut files)?;
            // The manifest first, the rest by name: the same folder always makes the same bytes.
            files.sort_by_key(|(n, _)| (n != "manifest.json", n.clone()));
            let list: Vec<(&str, &[u8])> = files.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
            let bytes = if romfs { romfs::write(&list)? } else { zip::write(&list)? };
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
                    if p.approval(None, false, &[], false).is_none() {
                        println!("refused: it asks for more than the device's screen can show");
                        return Ok(false);
                    }
                    Ok(true)
                }
                Err(e) => {
                    println!("refused: {e}");
                    Ok(false)
                }
            }
        }
        _ => Err("package build DIR [--romfs] [-o FILE] | package check FILE".into()),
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

    #[test]
    fn a_romfs_package_reads_as_the_same_package_as_the_zip() {
        let dir = std::env::temp_dir().join(format!("opentabula-romfs-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (zip_file, rom_file) = (dir.join("hello.zip"), dir.join("hello.romfs"));
        let src = format!("{ROOT}/layouts/packages/hello");
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(run(&args(&["build", &src, "-o", zip_file.to_str().unwrap()])).unwrap());
        assert!(run(&args(&["build", &src, "--romfs", "-o", rom_file.to_str().unwrap()])).unwrap());
        assert!(run(&args(&["check", rom_file.to_str().unwrap()])).unwrap());
        let (z, r) = (std::fs::read(&zip_file).unwrap(), std::fs::read(&rom_file).unwrap());
        assert!(romfs::is_romfs(&r) && !romfs::is_romfs(&z));
        let (pz, pr) = (package::parse(&z).unwrap(), package::parse(&r).unwrap());
        assert_eq!((&pz.id, &pz.name, &pz.version), (&pr.id, &pr.name, &pr.version));
        assert_eq!(pz.permissions(), pr.permissions());
        let sorted = |p: &package::Package| {
            let mut f = p.files.clone();
            f.sort();
            f
        };
        assert_eq!(sorted(&pz), sorted(&pr), "the same files");
        assert_ne!(pz.hash, pr.hash, "the hash is of the image, so the two differ");
        // A cut-off image is refused. A changed byte inside a file is not something ROMFS can
        // tell: it shows only as another package hash.
        let mut changed = r.clone();
        let at = changed.windows(8).position(|w| w == b"function").unwrap() - 2;
        changed[at] ^= 1;
        assert_ne!(package::parse(&changed).unwrap().hash, pr.hash);
        std::fs::write(&rom_file, &r[..r.len() - 2]).unwrap();
        assert!(!run(&args(&["check", rom_file.to_str().unwrap()])).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
