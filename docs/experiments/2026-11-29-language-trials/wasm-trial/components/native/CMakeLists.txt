set(core "${CMAKE_CURRENT_LIST_DIR}/../../../../../../firmware/lib/core/src")
idf_component_register(SRCS "native.cpp" "${core}/script.cpp" "${core}/canvas.cpp" "${core}/fonts_data.cpp"
                       INCLUDE_DIRS "${core}" REQUIRES lua esp_timer)
target_compile_options(${COMPONENT_LIB} PRIVATE -w)
