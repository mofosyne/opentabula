# WAMR from .tools, with the two options its ESP-IDF build does not offer.
set(WAMR_BUILD_EXCE_HANDLING 1)       # Lua needs it (classic interpreter only)
set(WAMR_BUILD_INSTRUCTION_METERING 1)
include("${CMAKE_CURRENT_LIST_DIR}/../../.tools/wamr/wasm-micro-runtime-WAMR-2.4.6/build-scripts/esp-idf/wamr/CMakeLists.txt")
