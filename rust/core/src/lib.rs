//! The portable parts of OpenTabula, shared by the firmware and the PC tools:
//! drawing, data slots, the web rules and the connectors' parsers.
//!
//! No hardware, no dependencies and no `unsafe`.
#![forbid(unsafe_code)]

pub mod address;
pub mod approval;
pub mod canvas;
pub mod clock;
pub mod dailylog;
pub mod dates;
pub mod encoding;
pub mod fetchplan;
pub mod firmware;
pub mod font;
mod fonts_data;
pub mod i2cscan;
pub mod ical;
pub mod json;
pub mod lifetime;
pub mod mdns;
pub mod menu;
pub mod pages;
pub mod password;
pub mod png;
pub mod power;
pub mod powerpin;
pub mod press;
pub mod qr;
pub mod redraw;
pub mod relayout;
pub mod romfs;
pub mod room;
pub mod scenesched;
pub mod schedule;
pub mod sensorlog;
pub mod servermode;
pub mod settings;
pub mod sha256;
pub mod sleep;
pub mod slots;
pub mod text;
pub mod tunnel;
pub mod usbprobe;
pub mod webapi;
pub mod xml;
pub mod zip;
