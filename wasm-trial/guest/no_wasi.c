// The host offers no WASI. The C library still refers to a few calls (through
// stdio, which no script can reach), so each is answered here: nothing exists.
#include <wasi/api.h>

#define NONE return __WASI_ERRNO_NOSYS

__wasi_errno_t __wasi_clock_time_get(__wasi_clockid_t id, __wasi_timestamp_t precision, __wasi_timestamp_t *out) {
    (void)id, (void)precision, (void)out;
    NONE;
}
__wasi_errno_t __wasi_fd_close(__wasi_fd_t fd) { (void)fd; NONE; }
__wasi_errno_t __wasi_fd_fdstat_get(__wasi_fd_t fd, __wasi_fdstat_t *out) { (void)fd, (void)out; NONE; }
__wasi_errno_t __wasi_fd_fdstat_set_flags(__wasi_fd_t fd, __wasi_fdflags_t flags) { (void)fd, (void)flags; NONE; }
// "Bad file" ends the library's search for pre-opened directories.
__wasi_errno_t __wasi_fd_prestat_get(__wasi_fd_t fd, __wasi_prestat_t *out) {
    (void)fd, (void)out;
    return __WASI_ERRNO_BADF;
}
__wasi_errno_t __wasi_fd_prestat_dir_name(__wasi_fd_t fd, uint8_t *path, __wasi_size_t len) {
    (void)fd, (void)path, (void)len;
    NONE;
}
__wasi_errno_t __wasi_fd_read(__wasi_fd_t fd, const __wasi_iovec_t *iovs, size_t n, __wasi_size_t *read) {
    (void)fd, (void)iovs, (void)n, (void)read;
    NONE;
}
__wasi_errno_t __wasi_fd_renumber(__wasi_fd_t fd, __wasi_fd_t to) { (void)fd, (void)to; NONE; }
__wasi_errno_t __wasi_fd_seek(__wasi_fd_t fd, __wasi_filedelta_t offset, __wasi_whence_t whence,
                              __wasi_filesize_t *out) {
    (void)fd, (void)offset, (void)whence, (void)out;
    NONE;
}
__wasi_errno_t __wasi_fd_write(__wasi_fd_t fd, const __wasi_ciovec_t *iovs, size_t n, __wasi_size_t *written) {
    (void)fd, (void)iovs, (void)n, (void)written;
    NONE;
}
__wasi_errno_t __wasi_path_open(__wasi_fd_t fd, __wasi_lookupflags_t dirflags, const char *path,
                                __wasi_oflags_t oflags, __wasi_rights_t base, __wasi_rights_t inheriting,
                                __wasi_fdflags_t fdflags, __wasi_fd_t *out) {
    (void)fd, (void)dirflags, (void)path, (void)oflags, (void)base, (void)inheriting, (void)fdflags, (void)out;
    NONE;
}
_Noreturn void __wasi_proc_exit(__wasi_exitcode_t code) {
    (void)code;
    __builtin_trap();
}
