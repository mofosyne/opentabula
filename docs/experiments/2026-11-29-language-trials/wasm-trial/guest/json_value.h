// Just enough JSON to turn a slot from the host into the script's data. Shared
// by the WebAssembly engine and the native build it is compared with.
#pragma once

#include <stdlib.h>

#include <string>

#include "slots.h"

namespace trial {

struct JsonReader {
    const char* at;
    const char* end;

    void space() {
        while (at < end && (*at == ' ' || *at == '\n' || *at == '\r' || *at == '\t')) at++;
    }
    bool take(char c) {
        space();
        if (at >= end || *at != c) return false;
        at++;
        return true;
    }
    std::string text() {
        std::string out;
        while (at < end && *at != '"') {
            if (*at == '\\' && at + 1 < end) {
                at++;
                if (*at == 'u' && at + 4 < end) {
                    const unsigned c = strtoul(std::string(at + 1, 4).c_str(), nullptr, 16);
                    if (c < 0x80) {
                        out += static_cast<char>(c);
                    } else if (c < 0x800) {
                        out += static_cast<char>(0xC0 | c >> 6);
                        out += static_cast<char>(0x80 | (c & 63));
                    } else {
                        out += static_cast<char>(0xE0 | c >> 12);
                        out += static_cast<char>(0x80 | (c >> 6 & 63));
                        out += static_cast<char>(0x80 | (c & 63));
                    }
                    at += 5;
                    continue;
                }
            }
            out += *at++;
        }
        take('"');
        return out;
    }
    ot::Value value(int depth = 0) {
        space();
        if (at >= end || depth > 16) return {};
        if (take('"')) return ot::Value(text());
        if (take('{')) {
            ot::Value map = ot::Value::map();
            while (take('"')) {
                const std::string key = text();
                if (!take(':')) break;
                map.set(key.c_str(), value(depth + 1));
                if (!take(',')) break;
            }
            take('}');
            return map;
        }
        if (take('[')) {
            ot::Value list = ot::Value::list();
            while (space(), at < end && *at != ']') {
                list.push(value(depth + 1));
                if (!take(',')) break;
            }
            take(']');
            return list;
        }
        const char* from = at;
        while (at < end && *at != ',' && *at != '}' && *at != ']') at++;
        const std::string word(from, at);
        if (word == "true") return ot::Value(true);
        if (word == "false") return ot::Value(false);
        if (word == "null" || word.empty()) return {};
        if (word.find_first_of(".eE") != std::string::npos) return ot::Value(strtod(word.c_str(), nullptr));
        return ot::Value(strtoll(word.c_str(), nullptr, 10));
    }
};

inline ot::Value fromJson(const std::string& json) {
    JsonReader reader{json.data(), json.data() + json.size()};
    return reader.value();
}

}  // namespace trial
