//! Windows, macOS and Linux, one backend for the three. (Ported from SDL's joystick layer: LICENSE-SDL.txt.)
//!
//! What a controller says over HID is the same on all of them, so each kind's driver is here once. A system's own
//! part is how its HID devices are listed and opened, and the interfaces of its own it has for joysticks.
//! (No driver is in yet: it finds no gamepads.)

mod devices;
mod guid;
#[rustfmt::skip]
mod ids;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod mapping;
mod steam;
#[cfg(windows)]
mod windows;

use super::Backend;
use crate::{Error, Event};
use steam::Steam;

pub struct Gamepads {
    steam: Steam,
}

impl Backend for Gamepads {
    fn open() -> Result<Self, Error> {
        Ok(Gamepads { steam: Steam::here() })
    }

    fn poll(&mut self) -> Vec<Event> {
        Vec::new()
    }
}
