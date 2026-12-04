//! An optional admin password: stored as PBKDF2-HMAC-SHA-256 with a random salt, never the
//! password itself. The rounds are few on purpose: the device asks for the password on every
//! request (it has no sessions), and someone who can dump its flash already has what the
//! password guards. What it stops is a guess over the network, which the lockout in
//! `settings::AccessCode` slows down. On plain HTTP the password can be read in transit; see
//! docs/app-contract.md.

use crate::sha256::Sha256;

pub const SALT_LENGTH: usize = 16;
/// Per check; a request with it took about 0.1 s on the board, 0.04 s without (2026-12-04).
pub const ROUNDS: u32 = 1000;
pub const MIN_LENGTH: usize = 8;
pub const MAX_LENGTH: usize = 64;

/// HMAC-SHA-256 with the key's pads hashed once, so each use costs two compressions.
struct Hmac {
    inner: Sha256,
    outer: Sha256,
}

impl Hmac {
    fn new(key: &[u8]) -> Hmac {
        let mut block = [0u8; 64];
        if key.len() > 64 {
            block[..32].copy_from_slice(&crate::sha256::sha256(key));
        } else {
            block[..key.len()].copy_from_slice(key);
        }
        let (mut inner, mut outer) = (Sha256::new(), Sha256::new());
        inner.update(&block.map(|b| b ^ 0x36));
        outer.update(&block.map(|b| b ^ 0x5c));
        Hmac { inner, outer }
    }

    fn mac(&self, parts: &[&[u8]]) -> [u8; 32] {
        let mut inner = self.inner.clone();
        for part in parts {
            inner.update(part);
        }
        let mut outer = self.outer.clone();
        outer.update(&inner.finish());
        outer.finish()
    }
}

/// PBKDF2-HMAC-SHA-256 for a 32-byte result (one block).
pub fn pbkdf2(password: &[u8], salt: &[u8], rounds: u32) -> [u8; 32] {
    let hmac = Hmac::new(password);
    let mut u = hmac.mac(&[salt, &1u32.to_be_bytes()]);
    let mut out = u;
    for _ in 1..rounds.max(1) {
        u = hmac.mac(&[&u]);
        for (o, b) in out.iter_mut().zip(u) {
            *o ^= b;
        }
    }
    out
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Lower-case hex of exactly `N` bytes.
fn from_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    if text.len() != 2 * N || !text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return None;
    }
    let mut out = [0u8; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// What the device keeps of a password.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasswordRecord {
    rounds: u32,
    salt: [u8; SALT_LENGTH],
    hash: [u8; 32],
}

/// Whether `password` may be chosen: 8 to 64 characters, no control characters.
pub fn acceptable(password: &str) -> Result<(), &'static str> {
    let n = password.chars().count();
    if !(MIN_LENGTH..=MAX_LENGTH).contains(&n)
        || password.len() > MAX_LENGTH * 4
        || password.chars().any(char::is_control)
    {
        return Err("A password is 8 to 64 characters, with no control characters.");
    }
    Ok(())
}

impl PasswordRecord {
    /// `salt` must be unpredictable and different for each password.
    pub fn new(password: &str, salt: [u8; SALT_LENGTH]) -> Result<PasswordRecord, String> {
        acceptable(password).map_err(String::from)?;
        Ok(PasswordRecord { rounds: ROUNDS, salt, hash: pbkdf2(password.as_bytes(), &salt, ROUNDS) })
    }

    /// Whether `given` is the password. Every byte of the hash is compared.
    pub fn matches(&self, given: &str) -> bool {
        if given.is_empty() || given.len() > MAX_LENGTH * 4 {
            return false;
        }
        let hash = pbkdf2(given.as_bytes(), &self.salt, self.rounds);
        hash.iter().zip(&self.hash).fold(0u8, |d, (a, b)| d | (a ^ b)) == 0
    }

    /// `pbkdf2-sha256$ROUNDS$SALT$HASH`, the salt and hash in hex.
    pub fn to_text(&self) -> String {
        format!("pbkdf2-sha256${}${}${}", self.rounds, to_hex(&self.salt), to_hex(&self.hash))
    }

    pub fn from_text(text: &str) -> Option<PasswordRecord> {
        let mut parts = text.split('$');
        let (scheme, rounds, salt, hash) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        if scheme != "pbkdf2-sha256" || parts.next().is_some() {
            return None;
        }
        let rounds: u32 = rounds.parse().ok().filter(|r| (1..=100_000).contains(r))?;
        Some(PasswordRecord { rounds, salt: from_hex(salt)?, hash: from_hex(hash)? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(bytes: [u8; 32]) -> String {
        to_hex(&bytes)
    }

    #[test]
    fn hmac_and_pbkdf2_match_published_and_python_values() {
        // RFC 4231 test case 2.
        assert_eq!(
            h(Hmac::new(b"Jefe").mac(&[b"what do ya want ", b"for nothing?"])),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // A key longer than a block (hashed first); the value is Python's hmac.
        assert_eq!(
            h(Hmac::new(&[b'k'; 100]).mac(&[b"hello"])),
            "3fd578d761a4f6703009e92d2e8a0aea22ab9ab50d4ad250dc95d8c369dec3f5"
        );
        // RFC 7914 section 11 / RFC 6070 style vectors, as hashlib.pbkdf2_hmac gives them.
        assert_eq!(
            h(pbkdf2(b"password", b"salt", 1)),
            "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"
        );
        assert_eq!(
            h(pbkdf2(b"password", b"salt", 2)),
            "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"
        );
        assert_eq!(
            h(pbkdf2(b"password", b"salt", 4096)),
            "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a"
        );
        assert_eq!(
            h(pbkdf2(b"passwordPASSWORDpassword", b"saltSALTsaltSALTsaltSALTsaltSALTsalt", 1000)),
            "4610df202292270a7613e4723f6e8d1e513fb62caba8fb8a0168293411f2896c"
        );
    }

    #[test]
    fn a_record_checks_the_password_and_round_trips_as_text() {
        let record = PasswordRecord::new("correct horse", [7; SALT_LENGTH]).unwrap();
        assert!(record.matches("correct horse"));
        for wrong in ["", "correct hors", "correct horse ", "Correct horse", "x", &"a".repeat(300)] {
            assert!(!record.matches(wrong), "{wrong:?}");
        }
        let text = record.to_text();
        assert!(text.starts_with("pbkdf2-sha256$1000$07070707070707070707070707070707$"), "{text}");
        assert!(!text.contains("correct"));
        assert_eq!(PasswordRecord::from_text(&text), Some(record.clone()));
        assert!(PasswordRecord::from_text(&text).unwrap().matches("correct horse"));
        // Another salt gives another hash for the same password.
        assert_ne!(PasswordRecord::new("correct horse", [8; SALT_LENGTH]).unwrap().to_text(), text);
        // Damaged or odd text is not a record.
        for bad in [
            "",
            "plain",
            "pbkdf2-sha256$1000$00$00",
            &text.replace("pbkdf2-sha256", "md5"),
            &text.replace("$1000$", "$0$"),
            &text.replace("$1000$", "$999999999$"),
            &format!("{text}$extra"),
            &text[..text.len() - 2],
        ] {
            assert_eq!(PasswordRecord::from_text(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_password_is_8_to_64_characters_with_no_controls() {
        for ok in ["12345678", "a password with spaces", &"é".repeat(64), &"a".repeat(64)] {
            assert!(acceptable(ok).is_ok(), "{ok:?}");
        }
        for bad in ["", "1234567", &"a".repeat(65), "tab\there1", "new\nline12", "nul\0byte12"] {
            assert!(acceptable(bad).is_err(), "{bad:?}");
        }
        assert!(PasswordRecord::new("short", [0; SALT_LENGTH]).is_err());
    }
}
