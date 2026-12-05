//! The device's list of packages and their approvals (docs/app-contract.md, "Library and
//! loading" and "Approval"). Pure logic: the host keeps the list in flash and the files in
//! its storage, and may run a package only through [`Library::open`], which checks that the
//! bytes are the ones approved. Approving takes the button held, which the host reports.

use opentabula_core::json::{from_json, to_json};
use opentabula_core::sha256::{hex, sha256};
use opentabula_core::slots::Value;

use crate::package::{self, Package, PackageKind};

pub const MAX_PACKAGES: usize = 16;
const MAX_URL: usize = 200;
/// Where a package written on the device "came from". It looks like an address, so that older
/// firmware still reads the list, but the name `.invalid` never resolves (RFC 2606).
pub const LOCAL_URL: &str = "https://on-device.invalid/";

/// Whether a package was written on the device: its stored file is the only copy.
pub fn is_local(url: &str) -> bool {
    url.starts_with(LOCAL_URL)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub id: String,
    pub kind: PackageKind,
    pub version: String,
    pub url: String,
    /// `sha256:...` of the file the entry names now.
    pub hash: String,
    /// Whether the file is on the device.
    pub loaded: bool,
    /// The hash a person approved with the button; a different file runs only after another approval.
    pub approved: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub records: Vec<Record>,
}

fn url_ok(url: &str) -> bool {
    url.starts_with("https://") && url.len() <= MAX_URL && !url.bytes().any(|b| b <= b' ' || b == 0x7F)
}

fn hash_of(bytes: &[u8]) -> String {
    format!("sha256:{}", hex(&sha256(bytes)))
}

impl Library {
    fn find(&mut self, id: &str) -> Result<&mut Record, String> {
        self.records.iter_mut().find(|r| r.id == id).ok_or_else(|| format!("{id} is not in the library"))
    }

    /// Adds a package downloaded from `url`. It is stored but not approved, so it cannot
    /// run yet. Returns what the approval screen shows.
    pub fn add(&mut self, url: &str, bytes: &[u8]) -> Result<Package, String> {
        if !url_ok(url) || is_local(url) {
            return Err("a package comes from an https:// address".into());
        }
        let package = package::parse(bytes)?;
        if self.records.iter().any(|r| r.id == package.id) {
            return Err(format!("{} is already in the library; update it instead", package.id));
        }
        if self.records.len() >= MAX_PACKAGES {
            return Err(format!("the library holds at most {MAX_PACKAGES} packages"));
        }
        self.records.push(Record {
            id: package.id.clone(),
            kind: package.kind,
            version: package.version.clone(),
            url: url.to_string(),
            hash: package.hash.clone(),
            loaded: true,
            approved: None,
        });
        Ok(package)
    }

    /// Adds or replaces a package written on the device. Like any other, it cannot run
    /// until approved. It never replaces a package that came from an address. The flag
    /// says whether it replaces an earlier one.
    pub fn install_local(&mut self, bytes: &[u8]) -> Result<(Package, bool), String> {
        let package = package::parse(bytes)?;
        let url = format!("{LOCAL_URL}{}", package.id);
        let known = self.records.iter().find(|r| r.id == package.id).map(|r| is_local(&r.url));
        match known {
            Some(false) => Err(format!("{} was added from an address; give yours another \"id\"", package.id)),
            Some(true) => Ok((self.update(&package.id, bytes)?, true)),
            None if self.records.len() >= MAX_PACKAGES => {
                Err(format!("the library holds at most {MAX_PACKAGES} packages"))
            }
            None => {
                self.records.push(Record {
                    id: package.id.clone(),
                    kind: package.kind,
                    version: package.version.clone(),
                    url,
                    hash: package.hash.clone(),
                    loaded: true,
                    approved: None,
                });
                Ok((package, false))
            }
        }
    }

    /// The address to download a package from again; refused for one written on the device.
    pub fn download_url(&self, id: &str) -> Result<String, String> {
        let record = self.records.iter().find(|r| r.id == id).ok_or_else(|| format!("{id} is not in the library"))?;
        if is_local(&record.url) {
            return Err(format!("{id} was written on this device: change it in the editor"));
        }
        Ok(record.url.clone())
    }

    /// Approves what the screen showed: `hash` must be the record's current hash, and the
    /// button must have been held. Anything else changes nothing.
    pub fn approve(&mut self, id: &str, hash: &str, button_held: bool) -> Result<(), String> {
        if !button_held {
            return Err("approving needs the top button held on the device".into());
        }
        let record = self.find(id)?;
        if record.hash != hash {
            return Err("the package changed since it was shown; look at it again".into());
        }
        record.approved = Some(hash.to_string());
        Ok(())
    }

    /// Removes the file but keeps the entry, the approval and anything using it.
    pub fn unload(&mut self, id: &str) -> Result<(), String> {
        let record = self.find(id)?;
        if is_local(&record.url) {
            return Err(format!("{id} was written on this device and cannot be downloaded again: remove it instead"));
        }
        record.loaded = false;
        Ok(())
    }

    /// Puts an unloaded package's file back, downloaded again: it must be the very file.
    pub fn load(&mut self, id: &str, bytes: &[u8]) -> Result<(), String> {
        let record = self.find(id)?;
        if hash_of(bytes) != record.hash {
            return Err("the file is not the one that was added (its hash differs)".into());
        }
        record.loaded = true;
        Ok(())
    }

    /// Replaces a package with a new file when asked. It is the same package (id and kind)
    /// with a different hash, and needs approval before it runs; until then the old
    /// approval does not cover it.
    pub fn update(&mut self, id: &str, bytes: &[u8]) -> Result<Package, String> {
        let package = package::parse(bytes)?;
        let record = self.find(id)?;
        if package.id != record.id || package.kind != record.kind {
            return Err("that file is a different package".into());
        }
        if package.hash == record.hash {
            return Err("that is the file already in the library".into());
        }
        record.version = package.version.clone();
        record.hash = package.hash.clone();
        record.loaded = true;
        Ok(package)
    }

    /// Removes the entry and its approval.
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        self.find(id)?;
        self.records.retain(|r| r.id != id);
        Ok(())
    }

    /// Whether the package may run: loaded, and the file in the entry is the approved one.
    pub fn approved(&self, id: &str) -> bool {
        self.records.iter().any(|r| r.id == id && r.loaded && r.approved.as_deref() == Some(r.hash.as_str()))
    }

    /// The only way to get a package to run: `bytes` are what the device stored. Refused
    /// unless the entry is approved and the bytes hash to the approved value.
    pub fn open(&self, id: &str, bytes: &[u8]) -> Result<Package, String> {
        let record = self.records.iter().find(|r| r.id == id).ok_or_else(|| format!("{id} is not in the library"))?;
        if !record.loaded {
            return Err(format!("{id} is unloaded"));
        }
        if record.approved.as_deref() != Some(record.hash.as_str()) {
            return Err(format!("{id} has not been approved"));
        }
        if hash_of(bytes) != record.hash {
            return Err(format!("{id}: the stored file does not match its approved hash"));
        }
        package::parse(bytes)
    }

    pub fn to_json(&self) -> String {
        let list = self
            .records
            .iter()
            .map(|r| {
                let mut v = Value::map();
                v.set("id", r.id.as_str())
                    .set("kind", if r.kind == PackageKind::Library { "library" } else { "widget" })
                    .set("version", r.version.as_str())
                    .set("url", r.url.as_str())
                    .set("hash", r.hash.as_str())
                    .set("loaded", r.loaded);
                if let Some(a) = &r.approved {
                    v.set("approved", a.as_str());
                }
                v
            })
            .collect();
        to_json(&Value::List(list))
    }

    /// Reads a stored list; `Err` for anything that does not look right, so the host starts
    /// with an empty library and says so rather than trusting damaged data.
    pub fn from_json(text: &str) -> Result<Library, String> {
        let Some(Value::List(items)) = from_json(text) else { return Err("the library is not a list".into()) };
        if items.len() > MAX_PACKAGES {
            return Err("the library is too long".into());
        }
        let mut records: Vec<Record> = Vec::new();
        for item in &items {
            let text = |key: &str| item.get(key).and_then(Value::as_str).map(str::to_string);
            let (Some(id), Some(version), Some(url), Some(hash)) =
                (text("id"), text("version"), text("url"), text("hash"))
            else {
                return Err("an entry is missing a field".into());
            };
            let kind = match text("kind").as_deref() {
                Some("widget") => PackageKind::Widget,
                Some("library") => PackageKind::Library,
                _ => return Err("an entry has an unknown kind".into()),
            };
            let loaded = match item.get("loaded") {
                Some(Value::Bool(b)) => *b,
                _ => return Err("an entry has no \"loaded\"".into()),
            };
            let approved = text("approved");
            let hashes_ok = opentabula_core::sha256::parse(&hash).is_some()
                && approved.as_deref().is_none_or(|a| opentabula_core::sha256::parse(a).is_some());
            if !hashes_ok || !url_ok(&url) || records.iter().any(|r| r.id == id) {
                return Err(format!("the entry {id} is not valid"));
            }
            records.push(Record { id, kind, version, url, hash, loaded, approved });
        }
        Ok(Library { records })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentabula_core::zip;

    fn package(id: &str, version: &str, kind: &str) -> Vec<u8> {
        let manifest = if kind == "library" {
            format!(r#"{{"kind":"library","id":"{id}","name":"N","version":"{version}","entry":"a.lua"}}"#)
        } else {
            format!(
                r#"{{"kind":"widget","id":"{id}","name":"N","version":"{version}","widget":{{"entry":"a.lua","sizes":[[1,1]]}}}}"#
            )
        };
        zip::write(&[("manifest.json", manifest.as_bytes()), ("a.lua", b"function render() end")]).unwrap()
    }

    const URL: &str = "https://example.com/x.zip";

    #[test]
    fn a_new_package_runs_only_after_approval_with_the_button() {
        let mut lib = Library::default();
        let bytes = package("clock", "1.0.0", "widget");
        let shown = lib.add(URL, &bytes).unwrap();
        assert!(!lib.approved("clock"));
        assert!(lib.open("clock", &bytes).unwrap_err().contains("not been approved"));
        assert!(lib.approve("clock", &shown.hash, false).unwrap_err().contains("button"));
        assert!(!lib.approved("clock"), "a refused approval changes nothing");
        assert!(lib.approve("clock", "sha256:00", true).unwrap_err().contains("changed"));
        assert!(lib.approve("nope", &shown.hash, true).is_err());
        lib.approve("clock", &shown.hash, true).unwrap();
        assert!(lib.approved("clock"));
        assert_eq!(lib.open("clock", &bytes).unwrap().id, "clock");
        // The stored bytes must be the approved ones.
        let other = package("clock", "1.0.1", "widget");
        assert!(lib.open("clock", &other).unwrap_err().contains("does not match"));
        let mut damaged = bytes.clone();
        damaged[40] ^= 1;
        assert!(lib.open("clock", &damaged).is_err());
    }

    #[test]
    fn an_update_needs_a_new_approval_and_unloading_keeps_the_approval() {
        let mut lib = Library::default();
        let v1 = package("clock", "1.0.0", "widget");
        let shown = lib.add(URL, &v1).unwrap();
        lib.approve("clock", &shown.hash, true).unwrap();

        let v2 = package("clock", "1.1.0", "widget");
        assert!(lib.update("clock", &v1).unwrap_err().contains("already"));
        assert!(lib.update("clock", &package("other", "1.1.0", "widget")).unwrap_err().contains("different package"));
        assert!(lib.update("clock", &package("clock", "1.1.0", "library")).unwrap_err().contains("different package"));
        let updated = lib.update("clock", &v2).unwrap();
        assert_eq!(lib.records[0].version, "1.1.0");
        assert!(!lib.approved("clock"), "the old approval does not cover a new hash");
        assert!(lib.open("clock", &v2).is_err() && lib.open("clock", &v1).is_err());
        assert!(lib.approve("clock", &shown.hash, true).is_err(), "the old hash is not what is waiting");
        lib.approve("clock", &updated.hash, true).unwrap();
        assert!(lib.open("clock", &v2).is_ok());

        lib.unload("clock").unwrap();
        assert!(!lib.approved("clock") && lib.open("clock", &v2).unwrap_err().contains("unloaded"));
        assert!(lib.load("clock", &v1).unwrap_err().contains("hash differs"));
        lib.load("clock", &v2).unwrap();
        assert!(lib.approved("clock"), "the approval stayed through unloading");
        lib.remove("clock").unwrap();
        assert!(lib.records.is_empty() && lib.remove("clock").is_err());
        // Added again, it is new: no approval.
        lib.add(URL, &v2).unwrap();
        assert!(!lib.approved("clock"));
    }

    #[test]
    fn a_package_written_here_needs_approval_and_never_replaces_a_downloaded_one() {
        let mut lib = Library::default();
        let v1 = package("mine", "1.0.0", "widget");
        let (shown, update) = lib.install_local(&v1).unwrap();
        assert!(!update && !lib.approved("mine"));
        lib.approve("mine", &shown.hash, true).unwrap();
        assert_eq!(Library::from_json(&lib.to_json()).unwrap(), lib, "older firmware reads the list too");
        assert!(lib.install_local(&v1).unwrap_err().contains("already"));
        let (_, update) = lib.install_local(&package("mine", "1.0.1", "widget")).unwrap();
        assert!(update && !lib.approved("mine"), "a change needs a new approval");
        assert!(lib.unload("mine").unwrap_err().contains("remove it instead"));
        assert!(lib.download_url("mine").unwrap_err().contains("editor"));
        assert!(lib.add(&format!("{LOCAL_URL}x"), &package("x", "1.0.0", "widget")).is_err());
        lib.add(URL, &package("theirs", "1.0.0", "widget")).unwrap();
        assert_eq!(lib.download_url("theirs").unwrap(), URL);
        assert!(lib.install_local(&package("theirs", "2.0.0", "widget")).unwrap_err().contains("another"));
    }

    #[test]
    fn add_refuses_what_it_should() {
        let mut lib = Library::default();
        let bytes = package("a", "1.0.0", "widget");
        for url in [
            "http://example.com/x.zip",
            "ftp://x",
            "",
            "https://exa mple.com",
            &format!("https://e.com/{}", "a".repeat(200)),
        ] {
            assert!(lib.add(url, &bytes).is_err(), "{url}");
        }
        assert!(lib.add(URL, b"not a package").is_err());
        assert!(lib.records.is_empty());
        lib.add(URL, &bytes).unwrap();
        assert!(lib.add(URL, &bytes).unwrap_err().contains("already"));
        for i in 1..MAX_PACKAGES {
            lib.add(URL, &package(&format!("p{i}"), "1.0.0", "library")).unwrap();
        }
        assert!(lib.add(URL, &package("one-more", "1.0.0", "widget")).unwrap_err().contains("at most"));
    }

    #[test]
    fn the_list_survives_storage_and_damaged_lists_are_refused() {
        let mut lib = Library::default();
        let bytes = package("clock", "1.0.0", "widget");
        let shown = lib.add(URL, &bytes).unwrap();
        lib.add(URL, &package("charts", "2.0.0", "library")).unwrap();
        assert_eq!(Library::from_json(&lib.to_json()).unwrap(), lib);
        lib.approve("clock", &shown.hash, true).unwrap();
        let stored = lib.to_json();
        assert_eq!(Library::from_json(&stored).unwrap(), lib);
        for bad in [
            "",
            "{}",
            "[1]",
            r#"[{"id":"x"}]"#,
            &stored.replace("sha256:", "sha1:"),
            &stored.replace("\"widget\"", "\"gadget\""),
            &stored.replace("https://", "http://"),
            &stored.replace("\"loaded\":true", "\"loaded\":1"),
            &format!("[{0},{0}]", &stored[1..stored.find("},").unwrap() + 1]),
        ] {
            assert!(Library::from_json(bad).is_err(), "{bad}");
        }
        assert_eq!(Library::from_json("[]").unwrap(), Library::default());
    }
}
