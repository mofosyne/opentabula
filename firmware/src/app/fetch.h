#pragma once

#include <functional>
#include <string>

namespace app {

// HTTPS GET, with the server checked against the built-in certificate bundle.
// Redirects are followed only to other https addresses. The body goes to `sink`
// as it arrives. False with a reason in `error` unless the whole 200 answer
// arrived. The address may be a secret: it never appears in `error`.
bool httpsRead(const std::string& url, size_t max_bytes, const std::function<void(const char*, size_t)>& sink,
               std::string& error);

// The same, collected into `body`.
bool httpsGet(const std::string& url, size_t max_bytes, std::string& body, std::string& error);

}  // namespace app
