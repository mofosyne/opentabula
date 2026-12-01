//! Prints QR codes as rows of 0 and 1, for checking against other encoders:
//! each stdin line is `ecc version mask hex-data` (version and mask 0 = auto).
use std::io::BufRead;

use opentabula_core::qr::{encode_with, Ecc};

fn main() {
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let f: Vec<&str> = line.split_whitespace().collect();
        let ecc = match f[0] {
            "L" => Ecc::Low,
            "M" => Ecc::Medium,
            "Q" => Ecc::Quartile,
            _ => Ecc::High,
        };
        let pick = |s: &str| s.parse::<u8>().ok().filter(|&n| n > 0);
        let version = pick(f[1]);
        let mask = f[2].parse::<u8>().ok().filter(|&m| m < 8);
        let hex = f.get(3).copied().unwrap_or("");
        let data: Vec<u8> =
            (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect();
        match encode_with(&data, ecc, version, mask) {
            Some(code) => {
                let rows: Vec<String> = code
                    .modules
                    .chunks(code.size)
                    .map(|r| r.iter().map(|&d| if d { '1' } else { '0' }).collect())
                    .collect();
                println!("{}", rows.join(","));
            }
            None => println!("none"),
        }
    }
}
