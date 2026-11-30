// Native screens that must work even when the layout script is broken.
#pragma once

#include <string>
#include <vector>

#include "canvas.h"

namespace ot {

struct QrCode {
    int size = 0;                 // modules per side; 0 draws no code
    std::vector<uint8_t> modules;  // size * size, row by row, 1 = dark
};

struct SettingsInfo {
    std::string ssid;       // empty when Wi-Fi is not set up
    std::string ip;         // empty when not connected
    std::string hostname;   // without ".local"
    int rssi = 0;           // dBm, meaningful when connected
    std::string place;
    std::string last_update;
    int battery_percent = -1;
    float battery_volts = 0;
    QrCode qr;
    std::string code;  // access code for changes; empty shows none
};

void drawSettings(Canvas& canvas, const SettingsInfo& info);

// Paints over the QR code and access code of a drawn settings page, for copies
// that leave the device.
void hideSettingsSecrets(Canvas& canvas);

struct AccessPointInfo {
    std::string ssid, password;
    QrCode join;          // joins the network
    std::string address;  // "http://192.168.4.1/"
    QrCode open;          // opens the page, with the access code
    std::string code;
    std::string message;  // for example why the last network was not joined
    int closes_after_min = 0;
};

void drawAccessPoint(Canvas& canvas, const AccessPointInfo& info);
// Paints over both QR codes, the password and the access code.
void hideAccessPointSecrets(Canvas& canvas);

}  // namespace ot
