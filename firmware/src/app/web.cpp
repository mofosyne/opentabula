#include "web.h"

#include <Arduino.h>
#include <WebServer.h>

#include "json.h"
#include "webapi.h"

extern const char INDEX_HTML[] asm("_binary_web_index_html_start");

namespace app {

namespace {

// A custom header: another site's page cannot send it without a CORS preflight,
// which this server does not answer.
const char* CODE_HEADER = "X-Code";

WebServer server(80);
WebSources sources;
bool running = false;

void reply(int status, const ot::Route& route, const char* body, size_t len) {
    server.sendHeader("Cache-Control", "no-store");
    server.sendHeader("X-Content-Type-Options", "nosniff");
    server.send_P(status, route.content_type, body, len);
}

void reply(const ot::Route& route, const std::string& body, int status = 200) {
    reply(status, route, body.data(), body.size());
}

std::string field(const char* name) {
    const String value = server.arg(name);
    return std::string(value.c_str(), value.length());
}

std::string requestCode() {
    const String code = server.header(CODE_HEADER);
    return std::string(code.c_str(), code.length());
}

// `body` when allowed, otherwise the reason as plain text.
void guarded(const ot::Route& route, const ot::Reply& verdict, const std::string& body) {
    if (verdict.status == 200) return reply(route, body);
    server.sendHeader("Cache-Control", "no-store");
    server.sendHeader("X-Content-Type-Options", "nosniff");
    server.send(verdict.status, "text/plain; charset=utf-8", (verdict.message + "\n").c_str());
}

void serve(const ot::Route& route) {
    switch (route.endpoint) {
        case ot::Endpoint::Page: reply(200, route, INDEX_HTML, strlen(INDEX_HTML)); break;
        case ot::Endpoint::Screen: {
            std::string png;
            guarded(route, sources.screen(requestCode(), png), png);
            break;
        }
        case ot::Endpoint::Status: reply(route, ot::toJson(sources.status())); break;
        case ot::Endpoint::SlotData: {
            std::string json;
            guarded(route, sources.slots(requestCode(), json), json);
            break;
        }
        case ot::Endpoint::Api: reply(route, ot::apiDocument()); break;
        case ot::Endpoint::Location:
        case ot::Endpoint::Wifi:
        case ot::Endpoint::Calendar: {
            const ot::Form form{field("latitude"), field("longitude"), field("place"), field("ssid"),
                                field("password"), field("url"),       field("remove")};
            const ot::Reply answer = sources.change(route.endpoint, requestCode(), form);
            reply(route, answer.message + "\n", answer.status);
            break;
        }
    }
}

}  // namespace

void beginWeb(const WebSources& from) {
    if (running) return;
    sources = from;
    for (const ot::Route& route : ot::ROUTES)
        server.on(route.path, route.post ? HTTP_POST : HTTP_GET, [&route] { serve(route); });
    server.onNotFound([] { server.send(404, "text/plain", "Not found. See /api.md\n"); });
    const char* headers[] = {CODE_HEADER};
    server.collectHeaders(headers, 1);
    server.begin();
    running = true;
}

void pollWeb() {
    if (running) server.handleClient();
}

}  // namespace app
