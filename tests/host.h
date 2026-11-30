// Host implementation of the script platform, shared by the tools and tests.
#pragma once

#include <stdio.h>
#include <stdlib.h>

#include <chrono>
#include <fstream>
#include <sstream>
#include <string>

#include "script.h"

namespace host {

inline void* reallocate(void* p, size_t n) {
    if (n) return realloc(p, n);
    free(p);
    return nullptr;
}
inline uint32_t millis() {
    using namespace std::chrono;
    return static_cast<uint32_t>(duration_cast<milliseconds>(steady_clock::now().time_since_epoch()).count());
}
inline void log(const char* line) { fprintf(stderr, "lua: %s\n", line); }

inline const ot::Platform platform{reallocate, millis, log};

inline std::string readFile(const char* path) {
    std::ifstream in(path, std::ios::binary);
    if (!in) {
        fprintf(stderr, "cannot read %s\n", path);
        exit(2);
    }
    std::ostringstream out;
    out << in.rdbuf();
    return out.str();
}

}  // namespace host
