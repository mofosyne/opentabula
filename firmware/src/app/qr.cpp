#include "qr.h"

#include <qrcode.h>

namespace app {

namespace {

ot::QrCode* target = nullptr;  // the encoder's callback takes no context

void collect(esp_qrcode_handle_t code) {
    const int n = esp_qrcode_get_size(code);
    target->size = n;
    target->modules.resize(n * n);
    for (int y = 0; y < n; y++)
        for (int x = 0; x < n; x++) target->modules[y * n + x] = esp_qrcode_get_module(code, x, y);
}

}  // namespace

ot::QrCode makeQr(const char* text) {
    esp_qrcode_config_t config = ESP_QRCODE_CONFIG_DEFAULT();
    config.display_func = collect;
    config.max_qrcode_version = 6;
    config.qrcode_ecc_level = ESP_QRCODE_ECC_MED;
    ot::QrCode result;
    target = &result;
    if (esp_qrcode_generate(&config, text) != ESP_OK) result = ot::QrCode();
    target = nullptr;
    return result;
}

}  // namespace app
