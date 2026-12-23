//! A sandboxed run of the C Lua library, called from Rust.
//!
//! Lua raises errors with `longjmp`, which skips the Rust frames in between. So
//! no function here that Lua calls may hold anything that needs dropping across
//! a call that can raise.

use core::ffi::{c_char, c_int, c_void, CStr};
use core::ptr;

use esp_idf_svc::sys;
use esp_idf_svc::sys::lua as ffi;

use crate::frame::Frame;

const HOOK_STEP: c_int = 1000;

pub struct Limits {
    pub memory: usize,
    pub instructions: u32,
}

struct Run<'a> {
    frame: &'a mut Frame,
    limits: Limits,
    memory: usize,
    peak: usize,
    instructions: u32,
}

pub struct Report {
    pub error: Option<String>,
    pub peak_memory: usize,
}

unsafe extern "C" fn allocate(ud: *mut c_void, old: *mut c_void, old_size: usize, new_size: usize) -> *mut c_void {
    let run = &mut *(ud as *mut Run);
    let old_size = if old.is_null() { 0 } else { old_size };
    if new_size == 0 {
        run.memory -= old_size;
        sys::heap_caps_free(old);
        return ptr::null_mut();
    }
    if new_size > old_size && run.memory - old_size + new_size > run.limits.memory {
        return ptr::null_mut();
    }
    let new = sys::heap_caps_realloc(old, new_size, sys::MALLOC_CAP_SPIRAM);
    if !new.is_null() {
        run.memory = run.memory - old_size + new_size;
        run.peak = run.peak.max(run.memory);
    }
    new
}

// The allocator's user data is the Run, so no globals are needed.
unsafe fn run_of<'a>(state: *mut ffi::lua_State) -> &'a mut Run<'a> {
    let mut ud: *mut c_void = ptr::null_mut();
    ffi::lua_getallocf(state, &mut ud);
    &mut *(ud as *mut Run)
}

unsafe fn raise(state: *mut ffi::lua_State, message: &CStr) -> c_int {
    ffi::luaL_error(state, c"%s".as_ptr(), message.as_ptr())
}

unsafe extern "C" fn hook(state: *mut ffi::lua_State, _: *mut ffi::lua_Debug) {
    let run = run_of(state);
    run.instructions = run.instructions.saturating_add(HOOK_STEP as u32);
    if run.instructions > run.limits.instructions {
        // From now on fail on every instruction, so `pcall` cannot carry on.
        ffi::lua_sethook(state, Some(hook), ffi::LUA_MASKCOUNT as c_int, 1);
        raise(state, c"instruction limit exceeded");
    }
}

unsafe fn integer(state: *mut ffi::lua_State, arg: c_int) -> i32 {
    ffi::luaL_checkinteger(state, arg).clamp(-4000, 4000) as i32
}

/// rect(x, y, w, h [, color]): filled; color 0 is black.
unsafe extern "C" fn rect(state: *mut ffi::lua_State) -> c_int {
    let (x, y, w, h) = (integer(state, 1), integer(state, 2), integer(state, 3), integer(state, 4));
    let white = ffi::luaL_optinteger(state, 5, 0) != 0;
    run_of(state).frame.fill_rect(x, y, w, h, white);
    0
}

/// Everything that can raise runs in here, under lua_pcall.
unsafe extern "C" fn protected(state: *mut ffi::lua_State) -> c_int {
    let script = ffi::lua_touserdata(state, 1) as *const &str;
    let script: &str = *script;
    let libraries: [(&CStr, ffi::lua_CFunction); 3] = [
        (c"_G", Some(ffi::luaopen_base)),
        (c"string", Some(ffi::luaopen_string)),
        (c"math", Some(ffi::luaopen_math)),
    ];
    for (name, open) in libraries {
        ffi::luaL_requiref(state, name.as_ptr(), open, 1);
        ffi::lua_settop(state, -2);
    }
    ffi::lua_pushcclosure(state, Some(rect), 0);
    ffi::lua_setglobal(state, c"rect".as_ptr());
    ffi::lua_sethook(state, Some(hook), ffi::LUA_MASKCOUNT as c_int, HOOK_STEP);
    let loaded = ffi::luaL_loadbufferx(
        state,
        script.as_ptr() as *const c_char,
        script.len(),
        c"=trial".as_ptr(),
        c"t".as_ptr(),
    );
    if loaded != ffi::LUA_OK as c_int {
        return ffi::lua_error(state);
    }
    ffi::lua_callk(state, 0, 0, 0, None);
    0
}

pub fn run(script: &str, frame: &mut Frame, limits: Limits) -> Report {
    let mut run = Run { frame, limits, memory: 0, peak: 0, instructions: 0 };
    let mut error = None;
    unsafe {
        let state = ffi::lua_newstate(Some(allocate), &mut run as *mut Run as *mut c_void);
        if state.is_null() {
            return Report { error: Some("not enough memory".into()), peak_memory: 0 };
        }
        ffi::lua_pushcclosure(state, Some(protected), 0);
        ffi::lua_pushlightuserdata(state, &script as *const &str as *mut c_void);
        if ffi::lua_pcallk(state, 1, 0, 0, 0, None) != ffi::LUA_OK as c_int {
            let mut len = 0;
            let text = ffi::lua_tolstring(state, -1, &mut len);
            error = Some(if text.is_null() {
                "error without a message".into()
            } else {
                String::from_utf8_lossy(core::slice::from_raw_parts(text as *const u8, len)).into_owned()
            });
        }
        ffi::lua_sethook(state, None, 0, 0);
        ffi::lua_close(state);
    }
    Report { error, peak_memory: run.peak }
}
