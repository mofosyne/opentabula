#include "json.h"

#include <math.h>
#include <stdint.h>
#include <stdio.h>

namespace ot {

namespace {

// Length of the UTF-8 sequence starting at s[i], or 0 if it is not valid.
size_t utf8Length(const std::string& s, size_t i) {
    const uint8_t lead = s[i];
    const size_t n = lead < 0x80 ? 1 : lead >= 0xC2 && lead <= 0xDF ? 2 : (lead & 0xF0) == 0xE0 ? 3
                     : lead >= 0xF0 && lead <= 0xF4                 ? 4
                                                                    : 0;
    if (n == 0 || i + n > s.size()) return 0;
    for (size_t k = 1; k < n; k++)
        if ((static_cast<uint8_t>(s[i + k]) & 0xC0) != 0x80) return 0;
    if (n < 3) return n;
    const uint8_t second = s[i + 1];
    // Overlong forms, surrogates and values past U+10FFFF.
    if ((lead == 0xE0 && second < 0xA0) || (lead == 0xED && second > 0x9F) || (lead == 0xF0 && second < 0x90) ||
        (lead == 0xF4 && second > 0x8F))
        return 0;
    return n;
}

void writeString(std::string& out, const std::string& s) {
    out += '"';
    for (size_t i = 0; i < s.size();) {
        const uint8_t c = s[i];
        if (c == '"' || c == '\\') {
            out += '\\';
            out += static_cast<char>(c);
            i++;
        } else if (c < 0x20) {
            char escape[8];
            snprintf(escape, sizeof escape, "\\u%04x", c);
            out += escape;
            i++;
        } else if (const size_t n = utf8Length(s, i)) {
            out.append(s, i, n);
            i += n;
        } else {
            out += "\xEF\xBF\xBD";
            i++;
        }
    }
    out += '"';
}

void write(std::string& out, const Value& v) {
    char number[32];
    switch (v.type) {
        case Value::Type::Nil: out += "null"; break;
        case Value::Type::Bool: out += v.boolean ? "true" : "false"; break;
        case Value::Type::Int:
            snprintf(number, sizeof number, "%lld", v.integer);
            out += number;
            break;
        case Value::Type::Number:
            if (!isfinite(v.number)) {
                out += "null";
                break;
            }
            snprintf(number, sizeof number, "%.10g", v.number);
            out += number;
            break;
        case Value::Type::String: writeString(out, v.string); break;
        case Value::Type::List:
        case Value::Type::Map: {
            const bool map = v.type == Value::Type::Map;
            out += map ? '{' : '[';
            for (size_t i = 0; i < v.items.size(); i++) {
                if (i) out += ',';
                if (map) {
                    writeString(out, v.keys[i]);
                    out += ':';
                }
                write(out, v.items[i]);
            }
            out += map ? '}' : ']';
            break;
        }
    }
}

}  // namespace

std::string toJson(const Value& value) {
    std::string out;
    write(out, value);
    return out;
}

}  // namespace ot
