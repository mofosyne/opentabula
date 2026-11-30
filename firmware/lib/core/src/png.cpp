#include "png.h"

#include "canvas.h"

namespace ot {

namespace {

void put32(std::string& out, uint32_t v) {
    for (int shift = 24; shift >= 0; shift -= 8) out += static_cast<char>(v >> shift);
}

uint32_t crc32(const char* data, size_t len) {
    uint32_t crc = 0xFFFFFFFFu;
    for (size_t i = 0; i < len; i++) {
        crc ^= static_cast<uint8_t>(data[i]);
        for (int bit = 0; bit < 8; bit++) crc = (crc >> 1) ^ (0xEDB88320u & (0u - (crc & 1)));
    }
    return ~crc;
}

void chunk(std::string& out, const char* type, const std::string& data) {
    put32(out, data.size());
    const size_t start = out.size();
    out += type;
    out += data;
    put32(out, crc32(out.data() + start, out.size() - start));
}

}  // namespace

std::string encodePng(const uint8_t* frame) {
    constexpr size_t ROW = WIDTH / 8;
    // Each scanline is a filter byte (0: none) followed by the frame's own row;
    // 1 = white in both.
    std::string raw;
    raw.reserve((ROW + 1) * HEIGHT);
    for (int y = 0; y < HEIGHT; y++) {
        raw += '\0';
        raw.append(reinterpret_cast<const char*>(frame + y * ROW), ROW);
    }

    // A zlib stream of stored blocks.
    std::string zlib = "\x78\x01";
    for (size_t at = 0; at < raw.size();) {
        const size_t n = raw.size() - at < 0xFFFF ? raw.size() - at : 0xFFFF;
        zlib += static_cast<char>(at + n == raw.size() ? 1 : 0);  // last block?
        zlib += static_cast<char>(n);
        zlib += static_cast<char>(n >> 8);
        zlib += static_cast<char>(~n);
        zlib += static_cast<char>(~n >> 8);
        zlib.append(raw, at, n);
        at += n;
    }
    uint32_t a = 1, b = 0;  // Adler-32
    for (char c : raw) {
        a = (a + static_cast<uint8_t>(c)) % 65521;
        b = (b + a) % 65521;
    }
    put32(zlib, b << 16 | a);

    std::string header;
    put32(header, WIDTH);
    put32(header, HEIGHT);
    header.append("\x01\x00\x00\x00\x00", 5);  // 1 bit, greyscale, default methods

    std::string out = "\x89PNG\r\n\x1a\n";
    chunk(out, "IHDR", header);
    chunk(out, "IDAT", zlib);
    chunk(out, "IEND", std::string());
    return out;
}

}  // namespace ot
