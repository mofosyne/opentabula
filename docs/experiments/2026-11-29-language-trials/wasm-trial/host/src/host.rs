//! The host side of the module's imports: drawing with the Rust core's canvas,
//! and handing over the script and data.

use core::ffi::{c_char, c_void, CStr};

use opentabula_core::canvas::{text_width, Align, Black, Canvas, Color, White, FRAME_BYTES};
use opentabula_core::font::FONTS;

#[repr(C)]
struct HostCalls {
    ctx: *mut c_void,
    clear: unsafe extern "C" fn(*mut c_void, i32),
    rect: unsafe extern "C" fn(*mut c_void, i32, i32, i32, i32, i32, i32),
    line: unsafe extern "C" fn(*mut c_void, i32, i32, i32, i32, i32, i32),
    circle: unsafe extern "C" fn(*mut c_void, i32, i32, i32, i32, i32),
    polygon: unsafe extern "C" fn(*mut c_void, *const i32, i32, i32),
    text: unsafe extern "C" fn(*mut c_void, i32, i32, *const u8, i32, i32, i32, i32, i32) -> i32,
    text_width: unsafe extern "C" fn(*mut c_void, *const u8, i32, i32) -> i32,
    file: unsafe extern "C" fn(*mut c_void, *const u8, i32, *mut u8, i32) -> i32,
    slot: unsafe extern "C" fn(*mut c_void, *const u8, i32, *mut u8, i32) -> i32,
    log: unsafe extern "C" fn(*mut c_void, *const u8, i32),
    local_time: unsafe extern "C" fn(*mut c_void) -> i64,
    battery_percent: unsafe extern "C" fn(*mut c_void) -> i32,
    battery_mv: unsafe extern "C" fn(*mut c_void) -> i32,
}

extern "C" {
    fn trial_init() -> i32;
    fn trial_load(wasm: *mut u8, len: u32, error: *mut c_char, error_len: u32) -> *mut c_void;
    fn trial_instantiate(module: *mut c_void, calls: *const HostCalls, error: *mut c_char, len: u32) -> *mut c_void;
    fn trial_call(
        instance: *mut c_void,
        limit: i32,
        result: *mut i32,
        memory: *mut u32,
        error: *mut c_char,
        len: u32,
    ) -> i32;
    fn trial_destroy(instance: *mut c_void);
    fn trial_unload(module: *mut c_void);
}

/// What one run is given, and what it produces.
pub struct State {
    pub frame: Vec<u8>,
    pub script: Vec<u8>,
    pub weather: String,
    pub local_time: i64,
    pub battery: (i32, i32),
    pub log: String,
}

unsafe fn state<'a>(ctx: *mut c_void) -> &'a mut State {
    &mut *(ctx as *mut State)
}

unsafe fn bytes<'a>(s: *const u8, len: i32) -> &'a [u8] {
    if s.is_null() || len <= 0 {
        &[]
    } else {
        core::slice::from_raw_parts(s, len as usize)
    }
}

fn color(c: i32) -> Color {
    if c == 0 {
        Black
    } else {
        White
    }
}

unsafe extern "C" fn clear(ctx: *mut c_void, c: i32) {
    Canvas::new(&mut state(ctx).frame).clear(color(c));
}
unsafe extern "C" fn rect(ctx: *mut c_void, x: i32, y: i32, w: i32, h: i32, c: i32, fill: i32) {
    let mut canvas = Canvas::new(&mut state(ctx).frame);
    if fill != 0 {
        canvas.fill_rect(x, y, w, h, color(c));
    } else {
        canvas.rect(x, y, w, h, color(c));
    }
}
unsafe extern "C" fn line(ctx: *mut c_void, x0: i32, y0: i32, x1: i32, y1: i32, width: i32, c: i32) {
    Canvas::new(&mut state(ctx).frame).line(x0, y0, x1, y1, width, color(c));
}
unsafe extern "C" fn circle(ctx: *mut c_void, x: i32, y: i32, r: i32, c: i32, fill: i32) {
    let mut canvas = Canvas::new(&mut state(ctx).frame);
    if fill != 0 {
        canvas.fill_circle(x, y, r, color(c));
    } else {
        canvas.circle(x, y, r, color(c));
    }
}
unsafe extern "C" fn polygon(ctx: *mut c_void, points: *const i32, pairs: i32, c: i32) {
    if points.is_null() || !(3..=32).contains(&pairs) {
        return;
    }
    // The module's pointer may not be aligned.
    let list: Vec<(i32, i32)> = (0..pairs as usize)
        .map(|i| (points.add(2 * i).read_unaligned(), points.add(2 * i + 1).read_unaligned()))
        .collect();
    Canvas::new(&mut state(ctx).frame).fill_polygon(&list, color(c));
}
unsafe extern "C" fn text(
    ctx: *mut c_void,
    x: i32,
    y: i32,
    s: *const u8,
    len: i32,
    font: i32,
    align: i32,
    max_w: i32,
    c: i32,
) -> i32 {
    let Some(font) = FONTS.get(font as usize) else { return -3 };
    let align = match align {
        1 => Align::Center,
        2 => Align::Right,
        _ => Align::Left,
    };
    let text = String::from_utf8_lossy(bytes(s, len.min(1024)));
    Canvas::new(&mut state(ctx).frame).text(font, x, y, &text, color(c), align, max_w)
}
unsafe extern "C" fn width(_: *mut c_void, s: *const u8, len: i32, font: i32) -> i32 {
    let Some(font) = FONTS.get(font as usize) else { return -3 };
    text_width(font, &String::from_utf8_lossy(bytes(s, len.min(1024))))
}
unsafe fn give(data: &[u8], buf: *mut u8, cap: i32) -> i32 {
    if !buf.is_null() && cap >= 0 && data.len() <= cap as usize {
        core::ptr::copy_nonoverlapping(data.as_ptr(), buf, data.len());
    }
    data.len() as i32
}
unsafe extern "C" fn file(ctx: *mut c_void, name: *const u8, n: i32, buf: *mut u8, cap: i32) -> i32 {
    if bytes(name, n) != b"main.lua" {
        return -1;
    }
    give(&state(ctx).script, buf, cap)
}
unsafe extern "C" fn slot(ctx: *mut c_void, name: *const u8, n: i32, buf: *mut u8, cap: i32) -> i32 {
    if bytes(name, n) != b"weather" {
        return -1;
    }
    give(state(ctx).weather.as_bytes(), buf, cap)
}
unsafe extern "C" fn log(ctx: *mut c_void, s: *const u8, len: i32) {
    let state = state(ctx);
    if state.log.len() < 4096 {
        state.log.push_str(&String::from_utf8_lossy(bytes(s, len.min(512))));
    }
}
unsafe extern "C" fn local_time(ctx: *mut c_void) -> i64 {
    state(ctx).local_time
}
unsafe extern "C" fn battery_percent(ctx: *mut c_void) -> i32 {
    state(ctx).battery.0
}
unsafe extern "C" fn battery_mv(ctx: *mut c_void) -> i32 {
    state(ctx).battery.1
}

fn reason(buffer: &[c_char]) -> String {
    // Always terminated: the C side writes with snprintf or the runtime does.
    unsafe { CStr::from_ptr(buffer.as_ptr()) }.to_string_lossy().into_owned()
}

pub fn init() -> bool {
    unsafe { trial_init() == 0 }
}

/// A loaded module. Its bytes belong to the runtime for as long as it lives.
pub struct Module {
    raw: *mut c_void,
    _wasm: Vec<u8>,
}

impl Module {
    pub fn load(wasm: &[u8]) -> Result<Module, String> {
        let mut copy = wasm.to_vec();
        let mut error = [0 as c_char; 128];
        let raw = unsafe { trial_load(copy.as_mut_ptr(), copy.len() as u32, error.as_mut_ptr(), 127) };
        if raw.is_null() {
            return Err(reason(&error));
        }
        Ok(Module { raw, _wasm: copy })
    }

    /// One run in a fresh instance. `Ok` holds `ot_draw`'s result and the bytes
    /// of module memory; `Err` the runtime's reason for stopping it.
    pub fn run(&self, state: &mut State, instruction_limit: i32) -> Result<(i32, u32), String> {
        state.frame.clear();
        state.frame.resize(FRAME_BYTES, 0xFF);
        state.log.clear();
        let calls = HostCalls {
            ctx: state as *mut State as *mut c_void,
            clear,
            rect,
            line,
            circle,
            polygon,
            text,
            text_width: width,
            file,
            slot,
            log,
            local_time,
            battery_percent,
            battery_mv,
        };
        let mut error = [0 as c_char; 160];
        unsafe {
            let instance = trial_instantiate(self.raw, &calls, error.as_mut_ptr(), 159);
            if instance.is_null() {
                return Err(reason(&error));
            }
            let (mut result, mut memory) = (0, 0);
            let status =
                trial_call(instance, instruction_limit, &mut result, &mut memory, error.as_mut_ptr(), 159);
            trial_destroy(instance);
            if status != 0 {
                return Err(reason(&error));
            }
            Ok((result, memory))
        }
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        unsafe { trial_unload(self.raw) }
    }
}
