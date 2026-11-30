// Headless renderer: the same C++ the firmware runs, writing a PBM image.
//   render --api
//   render SCRIPT.lua OUT.pbm [OPEN_METEO.json [PLACE [stale]]]
//   render --settings OUT.pbm [IP]
//   render --ap OUT.pbm
// An OUT ending in .png is written with the device's own PNG encoder.
#include <string.h>

#include "host.h"
#include "pages.h"
#include "png.h"
#include "weather.h"
#include "webapi.h"

namespace {

int writeImage(const char* path, const uint8_t* frame) {
    FILE* out = fopen(path, "wb");
    if (!out) return 2;
    if (strstr(path, ".png")) {
        const std::string png = ot::encodePng(frame);
        const bool ok = fwrite(png.data(), 1, png.size(), out) == png.size();
        return fclose(out) == 0 && ok ? 0 : 2;
    }
    fprintf(out, "P4\n%d %d\n", ot::WIDTH, ot::HEIGHT);
    for (size_t i = 0; i < ot::FRAME_BYTES; i++) fputc(static_cast<uint8_t>(~frame[i]), out);  // PBM: 1 = black
    fclose(out);
    return 0;
}

// A pattern in place of a QR code: only the device encodes real ones.
ot::QrCode placeholderQr() {
    ot::QrCode qr;
    qr.size = 25;
    for (int i = 0; i < 25 * 25; i++) qr.modules.push_back((i * 7 + i / 25 * 3) % 5 < 2);
    return qr;
}

}  // namespace

int main(int argc, char** argv) {
    static uint8_t frame[ot::FRAME_BYTES];
    ot::Canvas canvas(frame);
    if (argc == 2 && strcmp(argv[1], "--api") == 0) {
        fputs(ot::apiDocument().c_str(), stdout);
        return 0;
    }
    if (argc >= 3 && strcmp(argv[1], "--settings") == 0) {  // sample data
        ot::SettingsInfo info;
        info.hostname = "opentabula";
        info.place = "Melbourne";
        info.battery_percent = 87;
        info.battery_volts = 4.05f;
        info.last_update = "Wi-Fi not set";
        if (argc > 3) {
            info.ssid = "Example network";
            info.ip = argv[3];
            info.rssi = -58;
            info.last_update = "ok";
            info.code = "ABCD-EFGH";
            info.qr = placeholderQr();
        }
        ot::drawSettings(canvas, info);
        return writeImage(argv[2], frame);
    }
    if (argc >= 3 && strcmp(argv[1], "--ap") == 0) {  // sample data
        ot::AccessPointInfo info;
        info.ssid = "OpenTabula-ABCD";
        info.password = "ABCDEFGHJK";
        info.address = "http://192.168.4.1/";
        info.code = "ABCD-EFGH";
        info.join = info.open = placeholderQr();
        info.message = "Could not join \"Example\". Check the name and password.";
        info.closes_after_min = 10;
        ot::drawAccessPoint(canvas, info);
        return writeImage(argv[2], frame);
    }
    if (argc < 3) {
        fprintf(stderr, "usage: render --api | render SCRIPT.lua OUT.pbm [OPEN_METEO.json [PLACE]]\n");
        return 2;
    }
    ot::Slots slots = ot::Value::map();
    ot::Context context;
    context.slots = &slots;
    context.local_time = 1795856400;  // 2026-11-28 09:00, fixed so output is repeatable
    context.battery_percent = 87;
    context.battery_volts = 4.05f;
    if (argc > 3) {
        ot::Value weather;
        long offset = 0;
        if (!ot::parseOpenMeteo(host::readFile(argv[3]), argc > 4 ? argv[4] : "Melbourne", weather, offset)) {
            fprintf(stderr, "no forecast in %s\n", argv[3]);
            return 1;
        }
        weather.set("updated", "09:00").set("updated_day", "Sat 28 Nov");
        weather.set("stale", argc > 5 && strcmp(argv[5], "stale") == 0);
        slots.set("weather", weather);
    }

    const std::string script = host::readFile(argv[1]);
    const ot::Result result = ot::runScript(script.data(), script.size(), "=script", canvas, context, ot::Limits{},
                                            host::platform);
    if (!result.ok) {
        fprintf(stderr, "script error: %s\n", result.error.c_str());
        return 1;
    }
    fprintf(stderr, "ok: %zu bytes peak, %u ms\n", result.peak_memory, result.milliseconds);
    return writeImage(argv[2], frame);
}
