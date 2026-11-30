#include "pages.h"

#include <stdio.h>

namespace ot {

namespace {

constexpr int MARGIN = 32;
constexpr int VALUE_X = 230;

constexpr int QR_MAX = 200;  // pixels per side

void put(Canvas& canvas, const char* font, int x, int y, const std::string& str, int right = WIDTH - MARGIN) {
    canvas.text(*findFont(font), x, y, str.data(), str.size(), BLACK, Align::Left, right - x);
}

void row(Canvas& canvas, int y, const char* label, const std::string& value, int right) {
    put(canvas, "sans24", MARGIN, y, label);
    put(canvas, "sans24", VALUE_X, y, value, right);
}

// Everything secret is drawn inside this rectangle, and nothing else is.
constexpr int SECRET_LEFT = 548, SECRET_TOP = 90, SECRET_HEIGHT = 334;
constexpr int SECRET_CENTER = 664;

void centredAt(Canvas& canvas, const char* font, int x, int y, const std::string& str, int max_width) {
    canvas.text(*findFont(font), x, y, str.data(), str.size(), BLACK, Align::Center, max_width);
}

void centred(Canvas& canvas, const char* font, int y, const std::string& str) {
    centredAt(canvas, font, SECRET_CENTER, y, str, 2 * (SECRET_CENTER - SECRET_LEFT));  // never leaves the rectangle
}

// Draws a code centred on x, at most QR_MAX pixels wide. Returns its height.
int drawQr(Canvas& canvas, const QrCode& qr, int x, int top) {
    const int n = qr.size;
    if (n <= 0 || n > QR_MAX || qr.modules.size() < static_cast<size_t>(n) * n) return 0;
    const int scale = QR_MAX / n;
    const int left = x - n * scale / 2;
    for (int row = 0; row < n; row++)
        for (int column = 0; column < n; column++)
            if (qr.modules[row * n + column])
                canvas.fillRect(left + column * scale, top + row * scale, scale, scale, BLACK);
    return n * scale;
}

// Draws the QR code and access code, and returns where other text must end.
int drawSecrets(Canvas& canvas, const SettingsInfo& info) {
    const int height = drawQr(canvas, info.qr, SECRET_CENTER, 96);
    if (height == 0 && info.code.empty()) return WIDTH - MARGIN;
    if (height) centred(canvas, "sans18", 96 + height + 10, "Scan to open");
    if (!info.code.empty()) {
        centred(canvas, "sans18", 344, "Code for changes");
        centred(canvas, "bold24", 374, info.code);  // the widest code fits whole
    }
    return SECRET_LEFT - 8;  // keeps the QR code's quiet zone clear
}

// The access point page: everything secret lies between these rows.
constexpr int AP_TOP = 122, AP_BOTTOM = 400;
constexpr int AP_COLUMN[2] = {208, 592};
constexpr int AP_COLUMN_WIDTH = 360;

}  // namespace

void drawSettings(Canvas& canvas, const SettingsInfo& info) {
    canvas.clear(WHITE);
    put(canvas, "bold32", MARGIN, 20, "Settings");
    canvas.fillRect(MARGIN, 70, WIDTH - 2 * MARGIN, 2, BLACK);

    const int right = drawSecrets(canvas, info);
    put(canvas, "sans18", MARGIN, 88, "IP address");
    if (!info.ip.empty()) {
        put(canvas, "bold48", MARGIN, 116, info.ip, right);
        put(canvas, "sans24", MARGIN, 180, "http://" + info.hostname + ".local/", right);
    } else {
        put(canvas, "bold48", MARGIN, 116, "Not connected");
        put(canvas, "sans24", MARGIN, 180,
            info.ssid.empty() ? "Press the top button to set up Wi-Fi" : "Press the top button to change Wi-Fi");
    }

    char buffer[48];
    row(canvas, 230, "Wi-Fi", info.ssid.empty() ? "not set up" : info.ssid, right);
    if (!info.ip.empty())
        snprintf(buffer, sizeof buffer, "%d dBm", info.rssi);
    else
        snprintf(buffer, sizeof buffer, "-");
    row(canvas, 266, "Signal", buffer, right);
    row(canvas, 302, "Location", info.place, right);
    row(canvas, 338, "Last update", info.last_update, right);
    if (info.battery_percent >= 0)
        snprintf(buffer, sizeof buffer, "%d%%  (%.2f V)", info.battery_percent, static_cast<double>(info.battery_volts));
    else
        snprintf(buffer, sizeof buffer, "unknown");
    row(canvas, 374, "Battery", buffer, right);

    canvas.fillRect(MARGIN, HEIGHT - 52, WIDTH - 2 * MARGIN, 1, BLACK);
    put(canvas, "sans18", MARGIN, HEIGHT - 40, "Middle button: back          Top button: start access point");
}

void hideSettingsSecrets(Canvas& canvas) {
    canvas.fillRect(SECRET_LEFT, SECRET_TOP, WIDTH - SECRET_LEFT, SECRET_HEIGHT, WHITE);
    canvas.rect(SECRET_CENTER - 100, 100, 200, 200, BLACK);
    centred(canvas, "sans18", 176, "QR and code");
    centred(canvas, "sans18", 202, "hidden on the web");
}

void drawAccessPoint(Canvas& canvas, const AccessPointInfo& info) {
    canvas.clear(WHITE);
    put(canvas, "bold32", MARGIN, 20, "Access point");
    canvas.fillRect(MARGIN, 70, WIDTH - 2 * MARGIN, 2, BLACK);
    centredAt(canvas, "bold24", AP_COLUMN[0], 86, "1. Join this Wi-Fi", AP_COLUMN_WIDTH);
    centredAt(canvas, "bold24", AP_COLUMN[1], 86, "2. Then open the page", AP_COLUMN_WIDTH);

    drawQr(canvas, info.join, AP_COLUMN[0], 128);
    drawQr(canvas, info.open, AP_COLUMN[1], 128);
    centredAt(canvas, "sans18", AP_COLUMN[0], 338, info.ssid, AP_COLUMN_WIDTH);
    centredAt(canvas, "bold24", AP_COLUMN[0], 364, info.password, AP_COLUMN_WIDTH);
    centredAt(canvas, "sans18", AP_COLUMN[1], 338, info.address, AP_COLUMN_WIDTH);
    centredAt(canvas, "bold24", AP_COLUMN[1], 364, "Code " + info.code, AP_COLUMN_WIDTH);

    centredAt(canvas, "sans18", WIDTH / 2, 404, info.message, WIDTH - 2 * MARGIN);
    canvas.fillRect(MARGIN, HEIGHT - 52, WIDTH - 2 * MARGIN, 1, BLACK);
    char footer[96];
    snprintf(footer, sizeof footer, "Middle button: close. Closes by itself after %d minutes without changes.",
             info.closes_after_min);
    put(canvas, "sans18", MARGIN, HEIGHT - 40, footer);
}

void hideAccessPointSecrets(Canvas& canvas) {
    canvas.fillRect(0, AP_TOP, WIDTH, AP_BOTTOM - AP_TOP, WHITE);
    centredAt(canvas, "sans24", WIDTH / 2, 240, "Codes and password hidden on the web", WIDTH - 2 * MARGIN);
}

}  // namespace ot
