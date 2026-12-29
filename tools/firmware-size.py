#!/usr/bin/env python3
"""What the firmware image is made of, from the linker's map file.

Usage: tools/firmware-size.py MAP [HOW_MANY]
Lists the bytes that go into flash by part (Wi-Fi, TLS, our Rust, ...), then by library, then the
HOW_MANY largest single pieces (40). `rust/firmware/README.md` ("Size") says how to make the map.
"""
import collections, re, sys

PARTS = [  # the first that matches the library's name
    ("Our Rust: device", r"^opentabula$"),
    ("Our Rust: core (fonts, drawing, ...)", r"^opentabula_core$"),
    ("Our Rust: Lua host", r"^opentabula_script$"),
    ("Lua", r"^lua_host$"),
    ("Rust library", r"^(std|core|alloc|compiler_builtins|panic_|unwind|hashbrown|rustc_|addr2line|gimli|object|miniz|memchr|cfg_if|adler)"),
    ("Rust crates for ESP-IDF", r"^(esp_idf_|embedded_|embassy|log$|enumset|heapless|num_|uncased|critical|atomic|futures|serde|strum)"),
    ("Wi-Fi and radio", r"^(net80211|pp|phy|coexist|wpa_supplicant|mesh|smartconfig|espnow|esp_wifi|esp_phy|esp_coex|core_|wapi|rtc|btbb|btdm)"),
    ("TLS and certificates", r"^(mbed|everest|p256|esp-tls|x509_crt_bundle|esp_crt)"),
    ("Network and web server", r"^(lwip|esp_netif|esp_http|http_parser|esp_https|mdns|esp_eth|tcp_transport|esp_event|esp_local_ctrl|protocomm)"),
    ("C library", r"^(c|m|gcc|stdc\+\+|newlib|cxx|supc|nosys|g|c_nano)$"),
]
FLASH = re.compile(r"^\.(flash|iram0|dram0|rtc)\S*")
NOT_STORED = re.compile(r"bss|noinit|noload|dummy|heap|_end|tbss|force_slow|rtc_reserved")


def library(path):
    inner = re.search(r"([^/]+)\.(?:a|rlib)\((.*)\)$", path)
    name = inner.group(1) if inner else path.rsplit("/", 1)[-1]
    name = re.sub(r"^lib", "", name) if inner else name
    name = re.split(r"-[0-9a-f]{16}|\.rcgu|\.o(?:bj)?$", name)[0]
    return name if inner else name.split(".")[0]


def pieces(lines):
    """(output section, input section, size, file) of all that the linker placed."""
    out, name, started = None, None, False
    for line in lines:
        line = line.rstrip("\n")
        if not started:
            started = line.startswith("Linker script and memory map")
            continue
        if line and not line[0].isspace():
            out, name = line.split()[0], None
            continue
        alone = re.match(r"^ (\S+)$", line)
        if alone:
            name = alone.group(1)
            continue
        found = re.match(r"^ (\S*)\s+0x[0-9a-f]+\s+0x([0-9a-f]+)(?: (.+))?$", line)
        if found:
            section = found.group(1) or name
            if section == "*fill*":
                yield out, section, int(found.group(2), 16), "(padding)"
            elif section and found.group(3):
                yield out, section, int(found.group(2), 16), found.group(3)
        name = None


def main():
    many = int(sys.argv[2]) if len(sys.argv) > 2 else 40
    parts, libraries, single, sections = (collections.Counter() for _ in range(4))
    with open(sys.argv[1], errors="replace") as lines:
        for out, section, size, path in pieces(lines):
            if not size or not out or not FLASH.match(out) or NOT_STORED.search(out):
                continue
            name = library(path)
            kind = "data" if "rodata" in section or "rodata" in out else "code"
            parts[next((p for p, rule in PARTS if re.search(rule, name)), "Other ESP-IDF")] += size
            libraries[name, kind] += size
            single[section, name] += size
            sections[out] += size
    total = sum(parts.values())
    print(f"In flash: {total} bytes")
    for title, counter, most in [("By part", parts, 99), ("By section", sections, 99), ("By library", libraries, 60), ("Largest pieces", single, many)]:
        print(f"\n{title}")
        for key, size in counter.most_common(most):
            text = key if isinstance(key, str) else "  ".join(key)
            print(f"{size:9} {100 * size / total:5.1f}%  {text}")


main()
