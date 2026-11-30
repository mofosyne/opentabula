#include "webapi.h"

#include "script.h"

namespace ot {

std::string apiDocument() {
    std::string out =
        "# HTTP API\n\nGenerated from the route table in `webapi.h`. Do not edit.\n\n"
        "Reading is open to anyone on the same network, except what is marked private below.\n\n"
        "| GET | Returns |\n|---|---|\n";
    for (const Route& r : ROUTES)
        if (!r.post) out += std::string("| `") + r.path + "` | " + r.doc + " |\n";
    out +=
        "\n## Changing settings\n\nOnly while the settings page is open on the device (middle button, or its access "
        "point page: top button there, or hold the middle one). Send the "
        "code shown there in an `X-Code` header, and the fields as `application/x-www-form-urlencoded`. The reply "
        "is plain text: 202 accepted, 400 bad field, 401 wrong code, 403 settings page closed or not allowed over this "
        "link, 429 too many wrong codes. Traffic is not encrypted.\n\n| POST | What it does |\n|---|---|\n";
    for (const Route& r : ROUTES)
        if (r.post) out += std::string("| `") + r.path + "` | " + r.doc + " |\n";
    out += "\n" + apiMarkdown();
    return out;
}

}  // namespace ot
