#include "fetch.h"

#include <Arduino.h>
#include <esp_crt_bundle.h>
#include <esp_http_client.h>
#include <string.h>

namespace app {

namespace {

constexpr int MAX_REDIRECTS = 5;
constexpr uint32_t TOTAL_TIMEOUT_MS = 90000;

bool isRedirect(int status) {
    return status == 301 || status == 302 || status == 303 || status == 307 || status == 308;
}

}  // namespace

bool httpsRead(const std::string& url, size_t max_bytes, const std::function<void(const char*, size_t)>& sink,
               std::string& error) {
    if (url.compare(0, 8, "https://") != 0) {
        error = "not an https address";
        return false;
    }
    esp_http_client_config_t config = {};
    config.url = url.c_str();
    config.crt_bundle_attach = esp_crt_bundle_attach;
    config.timeout_ms = 15000;
    config.buffer_size = 4096;     // some servers send long headers
    config.buffer_size_tx = 2048;  // and calendar addresses can be long
    esp_http_client_handle_t client = esp_http_client_init(&config);
    if (!client) {
        error = "cannot create HTTP client";
        return false;
    }
    const uint32_t start = millis();
    bool ok = false;
    for (int redirects = 0;;) {
        const esp_err_t opened = esp_http_client_open(client, 0);
        if (opened != ESP_OK) {
            error = std::string("connect failed: ") + esp_err_to_name(opened);
            break;
        }
        if (esp_http_client_fetch_headers(client) < 0) {
            error = "no response headers";
            break;
        }
        const int status = esp_http_client_get_status_code(client);
        if (isRedirect(status)) {
            static char next[2048];
            if (++redirects > MAX_REDIRECTS || esp_http_client_set_redirection(client) != ESP_OK ||
                esp_http_client_get_url(client, next, sizeof next) != ESP_OK || strncmp(next, "https://", 8) != 0) {
                error = "cannot follow the redirect";
                break;
            }
            esp_http_client_close(client);
            continue;
        }
        if (status != 200) {
            error = "HTTP status " + std::to_string(status);
            break;
        }
        char chunk[1024];
        size_t total = 0;
        int n = 0;
        while ((n = esp_http_client_read(client, chunk, sizeof chunk)) > 0) {
            total += n;
            if (total > max_bytes || millis() - start > TOTAL_TIMEOUT_MS) break;
            sink(chunk, n);
        }
        if (n > 0)
            error = total > max_bytes ? "response too large" : "response too slow";
        else if (n < 0 || !esp_http_client_is_complete_data_received(client))
            error = "response cut short";
        else
            ok = true;
        break;
    }
    esp_http_client_cleanup(client);
    return ok;
}

bool httpsGet(const std::string& url, size_t max_bytes, std::string& body, std::string& error) {
    body.clear();
    return httpsRead(url, max_bytes, [&body](const char* data, size_t len) { body.append(data, len); }, error);
}

}  // namespace app
