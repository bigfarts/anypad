//! Each system's gamepads, all behind one [`Backend`]: the module for the target is the one built, and [`open`] gives its
//! [`Gamepads`]. What systems share is beside this: the desktops read through [`crate::drivers`].

use crate::Event;

/// A system's gamepads.
pub(crate) trait Backend {
    /// What changed since the last poll, in order.
    fn poll(&mut self) -> Vec<Event>;
}

// (Android's, iOS's and the browser's are built for the tests of a desktop too.)
#[cfg(any(android, test))]
#[cfg_attr(not(android), allow(dead_code))]
mod android;
#[cfg(any(ios, target_os = "macos"))]
mod apple;
#[cfg(any(ios, all(test, target_os = "macos")))]
#[cfg_attr(not(ios), allow(dead_code))]
mod ios;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(web, all(test, target_os = "macos")))]
#[cfg_attr(not(web), allow(dead_code))]
mod web;
#[cfg(windows)]
mod windows;

#[cfg(android)]
pub(crate) use android::{Gamepads, open};
#[cfg(ios)]
pub(crate) use ios::{Gamepads, open};
#[cfg(target_os = "linux")]
pub(crate) use linux::{Gamepads, open};
#[cfg(target_os = "macos")]
pub(crate) use macos::{Gamepads, open};
#[cfg(web)]
pub(crate) use web::{Gamepads, open};
#[cfg(windows)]
pub(crate) use windows::{Gamepads, open};
