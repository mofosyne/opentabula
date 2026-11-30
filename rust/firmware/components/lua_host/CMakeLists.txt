# The firmware's copy of Lua, without the libraries a script may not use, and
# the C side of the layout host (rust/script/csrc).
set(lua "${CMAKE_CURRENT_LIST_DIR}/../../../../firmware/lib/lua/src")
set(host "${CMAKE_CURRENT_LIST_DIR}/../../../script/csrc")
file(GLOB sources "${lua}/*.c")
foreach(name lua luac liolib loslib loadlib linit ldblib lcorolib)
    list(REMOVE_ITEM sources "${lua}/${name}.c")
endforeach()
idf_component_register(SRCS ${sources} "${host}/host.c" INCLUDE_DIRS "${lua}" "${host}")
target_compile_definitions(${COMPONENT_LIB} PRIVATE LUAI_MAXCCALLS=100)
target_compile_options(${COMPONENT_LIB} PRIVATE -w)
