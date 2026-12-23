# Berry plus the trial binding, for the board.
set(trial "${CMAKE_CURRENT_LIST_DIR}/../..")
set(berry "${trial}/.tools/berry")
file(GLOB berry_srcs "${berry}/src/*.c")
idf_component_register(SRCS ${berry_srcs} "${berry}/default/be_modtab.c" "${trial}/port/ot_port.c"
                            "${trial}/port/ot_berry.c"
                       INCLUDE_DIRS "${trial}/port" "${berry}/src" "${trial}/build/generate"
                       REQUIRES heap)
target_compile_options(${COMPONENT_LIB} PRIVATE -w)
