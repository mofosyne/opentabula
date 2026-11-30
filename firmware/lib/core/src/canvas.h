// 800x480 1 bpp drawing, shared by the firmware and the host renderer.
// Frame format: row-major, MSB leftmost, 1 = white. All drawing is clipped.
#pragma once

#include <stddef.h>
#include <stdint.h>

#include "font.h"

namespace ot {

constexpr int WIDTH = 800;
constexpr int HEIGHT = 480;
constexpr size_t FRAME_BYTES = WIDTH / 8 * HEIGHT;

enum Color : uint8_t { BLACK = 0, WHITE = 1 };

enum class Align : uint8_t { Left, Center, Right };

class Canvas {
public:
    explicit Canvas(uint8_t* frame) : frame_(frame) {}

    void clear(Color c);
    void fillRect(int x, int y, int w, int h, Color c);
    void rect(int x, int y, int w, int h, Color c);
    void line(int x0, int y0, int x1, int y1, int width, Color c);
    void fillCircle(int cx, int cy, int r, Color c);
    void circle(int cx, int cy, int r, Color c);
    void fillPolygon(const int* xs, const int* ys, int n, Color c);

    // Draws UTF-8 text with (x, y) at the top of the line, anchored by `align`.
    // max_width > 0 cuts the text with an ellipsis. Returns the width drawn.
    int text(const Font& font, int x, int y, const char* str, size_t len, Color c,
             Align align = Align::Left, int max_width = 0);
    static int textWidth(const Font& font, const char* str, size_t len);

private:
    void pixel(int x, int y, Color c);
    void span(int x0, int x1, int y, Color c);  // x1 exclusive
    uint8_t* frame_;
};

}  // namespace ot
