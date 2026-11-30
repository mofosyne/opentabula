// Slots: named, read-only data that connectors fill and scripts read.
#pragma once

#include <string>
#include <utility>
#include <vector>

namespace ot {

struct Value {
    enum class Type { Nil, Bool, Int, Number, String, List, Map };

    Type type = Type::Nil;
    bool boolean = false;
    long long integer = 0;
    double number = 0;
    std::string string;
    std::vector<std::string> keys;  // Map: keys[i] names items[i]
    std::vector<Value> items;       // List and Map

    Value() = default;
    Value(bool v) : type(Type::Bool), boolean(v) {}
    Value(int v) : type(Type::Int), integer(v) {}
    Value(long long v) : type(Type::Int), integer(v) {}
    Value(double v) : type(Type::Number), number(v) {}
    Value(const char* v) : type(Type::String), string(v) {}
    Value(std::string v) : type(Type::String), string(std::move(v)) {}

    static Value list() { return ofType(Type::List); }
    static Value map() { return ofType(Type::Map); }

    Value& push(Value v) {
        items.push_back(std::move(v));
        return *this;
    }
    // Adds a Map entry, or replaces the one already under `key`.
    Value& set(const char* key, Value v) {
        if (Value* old = get(key)) {
            *old = std::move(v);
            return *this;
        }
        keys.emplace_back(key);
        return push(std::move(v));
    }
    // The Map entry under `key`, or nullptr.
    Value* get(const char* key) {
        for (size_t i = 0; i < keys.size(); i++)
            if (keys[i] == key) return &items[i];
        return nullptr;
    }

private:
    static Value ofType(Type t) {
        Value v;
        v.type = t;
        return v;
    }
};

// A Map from slot name to its data. A slot with no data is simply absent.
using Slots = Value;

}  // namespace ot
