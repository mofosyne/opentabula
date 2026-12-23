# The firmware's own copy of Lua, without the libraries a script may not use.
set(lua "${CMAKE_CURRENT_LIST_DIR}/../../../../../../firmware/lib/lua/src")
file(GLOB sources "${lua}/*.c")
foreach(name liolib loslib loadlib linit ldblib lcorolib)
    list(REMOVE_ITEM sources "${lua}/${name}.c")
endforeach()
idf_component_register(SRCS ${sources} INCLUDE_DIRS "${lua}")
target_compile_definitions(${COMPONENT_LIB} PRIVATE LUAI_MAXCCALLS=100)
target_compile_options(${COMPONENT_LIB} PRIVATE -w)
