//! Each system's gamepads, all behind one [`Backend`]: the module for the target is the one built, as [`Gamepads`].

use crate::{Error, Event};

/// A system's gamepads.
pub(crate) trait Backend: Sized {
    fn open() -> Result<Self, Error>;

    /// What changed since the last poll, in order.
    fn poll(&mut self) -> Vec<Event>;
}

#[cfg(desktop)]
mod desktop;
#[cfg(web)]
mod web;
// (On the desktop these are for their tests: Android's map of keys and axes, iOS's framework, which is macOS's too,
// and what they share.)
#[cfg(any(android, test))]
#[cfg_attr(not(android), allow(dead_code))]
mod android;
#[cfg(any(ios, all(test, target_os = "macos")))]
mod ios;
#[cfg(any(web, phone, test))]
#[cfg_attr(desktop, allow(dead_code))]
mod pads;

#[cfg(android)]
pub(crate) use android::Gamepads;
#[cfg(desktop)]
pub(crate) use desktop::Gamepads;
#[cfg(ios)]
pub(crate) use ios::Gamepads;
#[cfg(web)]
pub(crate) use web::Gamepads;
