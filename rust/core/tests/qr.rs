use opentabula_core::pages::QrCode;
use opentabula_core::qr::{capacity, encode, encode_with, Ecc};

/// Rows of 0 and 1 joined by commas, hashed with 64-bit FNV-1a.
fn fingerprint(code: &QrCode) -> u64 {
    let text: Vec<String> =
        code.modules.chunks(code.size).map(|r| r.iter().map(|&d| if d { '1' } else { '0' }).collect()).collect();
    text.join(",").bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// Expected values from another encoder (Python's `qrcode` 7.4.2, byte mode,
/// automatic version and mask). A wider comparison, every version, level and
/// mask against it, plus decoding with OpenCV, was run by hand on 2026-12-01.
/// Encoders score masks a little differently, and any mask is valid, so where
/// the two chose differently the case pins the other encoder's mask.
#[test]
fn matches_another_encoder() {
    let bytes: Vec<u8> = (0..100).collect();
    type Case<'a> = (Ecc, &'a [u8], usize, Option<u8>, u64);
    let cases: [Case; 5] = [
        (Ecc::Medium, b"http://192.168.1.50/#ABCDEFGH", 3, None, 0x3936_d3cf_f26b_370b),
        (Ecc::Medium, b"WIFI:T:WPA;S:OpenTabula-AX84;P:K7M2PQ9XRT;;", 4, None, 0x34bb_4ada_f213_88bc),
        (Ecc::Low, &[b'x'; 150], 7, None, 0xea9c_dad9_c375_7bfb),
        (Ecc::High, &bytes, 10, Some(4), 0x51b9_4536_bde3_9835),
        (Ecc::Quartile, "Grüße, 東京".as_bytes(), 2, Some(5), 0xe990_56fe_ef76_c45e),
    ];
    for (ecc, data, version, mask, expected) in cases {
        let code = encode_with(data, ecc, None, mask).expect("fits");
        assert_eq!(code.size, version * 4 + 17, "version for {ecc:?}");
        assert_eq!(fingerprint(&code), expected, "{ecc:?} version {version}");
    }
}

#[test]
fn picks_the_smallest_version() {
    assert_eq!(encode(b"", Ecc::Low).unwrap().size, 21);
    assert_eq!(encode(&[b'a'; 17], Ecc::Low).unwrap().size, 21, "17 bytes fill version 1-L");
    assert_eq!(encode(&[b'a'; 18], Ecc::Low).unwrap().size, 25);
    assert_eq!(encode(&[b'a'; 14], Ecc::Medium).unwrap().size, 21);
    assert_eq!(encode(&[b'a'; 15], Ecc::Medium).unwrap().size, 25);
}

#[test]
fn refuses_what_does_not_fit() {
    assert_eq!(capacity(Ecc::Low), 2953);
    assert_eq!(capacity(Ecc::High), 1273);
    assert!(encode(&vec![0; 2953], Ecc::Low).is_some());
    assert!(encode(&vec![0; 2954], Ecc::Low).is_none());
    assert!(encode_with(b"too long for version 1", Ecc::High, Some(1), None).is_none());
    assert!(encode_with(b"a", Ecc::Low, Some(41), None).is_none());
    assert!(encode_with(b"a", Ecc::Low, Some(1), Some(8)).is_none());
}

#[test]
fn has_the_fixed_patterns() {
    for version in [1u8, 7, 40] {
        let code = encode_with(b"pattern", Ecc::Medium, Some(version), None).unwrap();
        let n = code.size;
        let at = |x: usize, y: usize| code.modules[y * n + x];
        // Finder corners: dark ring, light ring, dark centre.
        for (cx, cy) in [(3, 3), (n - 4, 3), (3, n - 4)] {
            assert!(at(cx, cy) && at(cx - 3, cy) && !at(cx - 2, cy) && at(cx - 1, cy));
        }
        // Timing lines alternate; the one module that is always dark.
        for i in 8..n - 8 {
            assert_eq!(at(i, 6), i % 2 == 0);
            assert_eq!(at(6, i), i % 2 == 0);
        }
        assert!(at(8, n - 8));
    }
}

#[test]
fn every_mask_gives_a_different_code() {
    let codes: Vec<u64> =
        (0..8).map(|m| fingerprint(&encode_with(b"mask", Ecc::Low, Some(2), Some(m)).unwrap())).collect();
    for i in 0..8 {
        for j in i + 1..8 {
            assert_ne!(codes[i], codes[j]);
        }
    }
}
