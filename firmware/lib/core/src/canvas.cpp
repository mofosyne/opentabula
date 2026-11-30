#include "canvas.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

namespace ot {
namespace {

constexpr uint32_t ELLIPSIS = 0x2026;

int clampi(int v, int lo, int hi) { return v < lo ? lo : v > hi ? hi : v; }

// Next code point of a UTF-8 string; malformed bytes become '?'.
uint32_t nextCodepoint(const char* s, size_t len, size_t& i) {
    const uint8_t c = s[i++];
    if (c < 0x80) return c;
    int extra = (c & 0xE0) == 0xC0 ? 1 : (c & 0xF0) == 0xE0 ? 2 : (c & 0xF8) == 0xF0 ? 3 : 0;
    if (extra == 0) return '?';
    uint32_t cp = c & (0x3F >> extra);
    while (extra--) {
        if (i >= len || (static_cast<uint8_t>(s[i]) & 0xC0) != 0x80) return '?';
        cp = (cp << 6) | (static_cast<uint8_t>(s[i++]) & 0x3F);
    }
    return cp;
}

const Glyph* findGlyph(const Font& font, uint32_t cp) {
    int lo = 0, hi = font.count - 1;
    while (lo <= hi) {
        const int mid = (lo + hi) / 2;
        if (font.glyphs[mid].codepoint == cp) return &font.glyphs[mid];
        if (font.glyphs[mid].codepoint < cp)
            lo = mid + 1;
        else
            hi = mid - 1;
    }
    return nullptr;
}

const Glyph* glyphOrFallback(const Font& font, uint32_t cp) {
    const Glyph* g = findGlyph(font, cp);
    return g ? g : findGlyph(font, '?');
}

}  // namespace

void Canvas::pixel(int x, int y, Color c) {
    if (x < 0 || y < 0 || x >= WIDTH || y >= HEIGHT) return;
    uint8_t& byte = frame_[y * (WIDTH / 8) + x / 8];
    const uint8_t mask = 0x80 >> (x % 8);
    byte = c == WHITE ? byte | mask : byte & ~mask;
}

void Canvas::span(int x0, int x1, int y, Color c) {
    if (y < 0 || y >= HEIGHT) return;
    x0 = clampi(x0, 0, WIDTH);
    x1 = clampi(x1, 0, WIDTH);
    while (x0 < x1 && x0 % 8) pixel(x0++, y, c);
    if (x1 - x0 >= 8) {
        const int bytes = (x1 - x0) / 8;
        memset(frame_ + y * (WIDTH / 8) + x0 / 8, c == WHITE ? 0xFF : 0x00, bytes);
        x0 += bytes * 8;
    }
    while (x0 < x1) pixel(x0++, y, c);
}

void Canvas::clear(Color c) { memset(frame_, c == WHITE ? 0xFF : 0x00, FRAME_BYTES); }

void Canvas::fillRect(int x, int y, int w, int h, Color c) {
    if (w <= 0 || h <= 0) return;
    const int y1 = clampi(y + h, 0, HEIGHT);
    for (int row = clampi(y, 0, HEIGHT); row < y1; row++) span(x, x + w, row, c);
}

void Canvas::rect(int x, int y, int w, int h, Color c) {
    if (w <= 0 || h <= 0) return;
    fillRect(x, y, w, 1, c);
    fillRect(x, y + h - 1, w, 1, c);
    fillRect(x, y, 1, h, c);
    fillRect(x + w - 1, y, 1, h, c);
}

void Canvas::line(int x0, int y0, int x1, int y1, int width, Color c) {
    width = clampi(width, 1, 32);
    const int dx = abs(x1 - x0), dy = -abs(y1 - y0);
    const int sx = x0 < x1 ? 1 : -1, sy = y0 < y1 ? 1 : -1;
    int err = dx + dy;
    for (;;) {
        if (width == 1)
            pixel(x0, y0, c);
        else
            fillRect(x0 - width / 2, y0 - width / 2, width, width, c);
        if (x0 == x1 && y0 == y1) break;
        const int e2 = 2 * err;
        if (e2 >= dy) err += dy, x0 += sx;
        if (e2 <= dx) err += dx, y0 += sy;
    }
}

void Canvas::fillCircle(int cx, int cy, int r, Color c) {
    if (r < 0) return;
    const int from = clampi(cy - r, 0, HEIGHT), to = clampi(cy + r + 1, 0, HEIGHT);
    for (int y = from; y < to; y++) {
        const float dy = static_cast<float>(y - cy);
        const int w = static_cast<int>(sqrtf(static_cast<float>(r) * r - dy * dy));
        span(cx - w, cx + w + 1, y, c);
    }
}

void Canvas::circle(int cx, int cy, int r, Color c) {
    if (r < 0) return;
    int x = r, y = 0, err = 1 - r;
    while (x >= y) {
        const int px[] = {x, y, -y, -x, -x, -y, y, x};
        const int py[] = {y, x, x, y, -y, -x, -x, -y};
        for (int i = 0; i < 8; i++) pixel(cx + px[i], cy + py[i], c);
        y++;
        if (err < 0) {
            err += 2 * y + 1;
        } else {
            x--;
            err += 2 * (y - x) + 1;
        }
    }
}

// Even-odd scanline fill, sampled at pixel centres.
void Canvas::fillPolygon(const int* xs, const int* ys, int n, Color c) {
    constexpr int MAX = 32;
    if (n < 3 || n > MAX) return;
    for (int y = 0; y < HEIGHT; y++) {
        const float sample = y + 0.5f;
        float cross[MAX];
        int count = 0;
        for (int i = 0, j = n - 1; i < n; j = i++) {
            if ((ys[i] <= sample) == (ys[j] <= sample)) continue;
            const float x = xs[i] + (sample - ys[i]) * (xs[j] - xs[i]) / (ys[j] - ys[i]);
            int k = count++;
            while (k > 0 && cross[k - 1] > x) cross[k] = cross[k - 1], k--;
            cross[k] = x;
        }
        for (int i = 0; i + 1 < count; i += 2)
            span(static_cast<int>(ceilf(cross[i] - 0.5f)), static_cast<int>(ceilf(cross[i + 1] - 0.5f)), y, c);
    }
}

int Canvas::textWidth(const Font& font, const char* str, size_t len) {
    int w = 0;
    for (size_t i = 0; i < len;)
        if (const Glyph* g = glyphOrFallback(font, nextCodepoint(str, len, i))) w += g->advance;
    return w;
}

int Canvas::text(const Font& font, int x, int y, const char* str, size_t len, Color c, Align align,
                 int max_width) {
    int width = textWidth(font, str, len);
    size_t end = len;
    const Glyph* tail = nullptr;
    if (max_width > 0 && width > max_width) {
        tail = findGlyph(font, ELLIPSIS);
        const int room = max_width - (tail ? tail->advance : 0);
        width = 0;
        end = 0;
        for (size_t i = 0; i < len;) {
            const Glyph* g = glyphOrFallback(font, nextCodepoint(str, len, i));
            const int a = g ? g->advance : 0;
            if (width + a > room) break;
            width += a;
            end = i;
        }
        if (tail) width += tail->advance;
    }
    if (align == Align::Center) x -= width / 2;
    if (align == Align::Right) x -= width;

    auto draw = [&](const Glyph& g) {
        const uint8_t* bits = font.bits + g.offset;
        const int stride = (g.width + 7) / 8;
        for (int row = 0; row < g.height; row++)
            for (int col = 0; col < g.width; col++)
                if (bits[row * stride + col / 8] & (0x80 >> (col % 8)))
                    pixel(x + g.x_offset + col, y + g.y_offset + row, c);
        x += g.advance;
    };
    for (size_t i = 0; i < end && x < WIDTH;)
        if (const Glyph* g = glyphOrFallback(font, nextCodepoint(str, end, i))) draw(*g);
    if (tail) draw(*tail);
    return width;
}

}  // namespace ot
