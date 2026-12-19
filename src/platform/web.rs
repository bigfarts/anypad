//! The browser's gamepads, over its [Gamepad API].
//!
//! `navigator.getGamepads()` is a snapshot of every pad's buttons and axes, and there is no event for a press or a
//! stick's motion. So each poll takes a snapshot, and [`crate::pads`] says what changed since the last. (The
//! browser's `gamepadconnected` says nothing a pad's coming into the snapshot doesn't.)
//!
//! A pad is hidden from a page until something is pressed on it.
//!
//! [Gamepad API]: https://developer.mozilla.org/en-US/docs/Web/API/Gamepad_API

use super::Backend;
use crate::pads::{Pad, Pads};
use crate::{Axis, Button, Error, Event};
use wasm_bindgen::JsCast as _;

/// The buttons of the browser's ["standard gamepad"] mapping, by index. (6 and 7 are the triggers, [`TRIGGERS`].)
///
/// ["standard gamepad"]: https://w3c.github.io/gamepad/#remapping
const BUTTONS: [(u32, Button); 15] = [
    (0, Button::South),
    (1, Button::East),
    (2, Button::West),
    (3, Button::North),
    (4, Button::LeftShoulder),
    (5, Button::RightShoulder),
    (8, Button::Back),
    (9, Button::Start),
    (10, Button::LeftStick),
    (11, Button::RightStick),
    (12, Button::DPadUp),
    (13, Button::DPadDown),
    (14, Button::DPadLeft),
    (15, Button::DPadRight),
    (16, Button::Guide),
];

/// The triggers: buttons with a value there, axes here.
const TRIGGERS: [(u32, Axis); 2] = [(6, Axis::TriggerLeft), (7, Axis::TriggerRight)];

/// The sticks, whose up and left are negative there too.
const STICKS: [(u32, Axis); 4] = [(0, Axis::LeftX), (1, Axis::LeftY), (2, Axis::RightX), (3, Axis::RightY)];

pub struct Gamepads {
    /// The pads, by index in the browser's list.
    pads: Pads<u32>,
    listed: Vec<u32>,
    /// Whether the log has been told of a pad the browser has no mapping for.
    told: bool,
}

/// Start reading gamepads.
pub fn open() -> Result<Gamepads, Error> {
    navigator().ok_or_else(|| Error("there is no window here to read gamepads through".into()))?;
    Ok(Gamepads { pads: Pads::default(), listed: Vec::new(), told: false })
}

impl Backend for Gamepads {
    fn poll(&mut self) -> Vec<Event> {
        let Some(Ok(list)) = navigator().map(|n| n.get_gamepads()) else { return Vec::new() };
        // (A slot whose pad is gone is null.)
        let pads: Vec<web_sys::Gamepad> = list.iter().filter_map(|pad| pad.dyn_into().ok()).filter(web_sys::Gamepad::connected).collect();
        let listed: Vec<u32> = pads.iter().map(web_sys::Gamepad::index).collect();
        for gone in self.listed.iter().filter(|index| !listed.contains(index)) {
            self.pads.disconnect(gone);
        }
        self.listed = listed;
        for pad in &pads {
            if pad.mapping() != web_sys::GamepadMappingType::Standard && !self.told {
                self.told = true;
                log::warn!("gamepad: the browser has no mapping for {}: its buttons are read as a standard pad's, and may be wrong", pad.id());
            }
            self.pads.update(&pad.index(), read(pad));
        }
        self.pads.take()
    }
}

fn navigator() -> Option<web_sys::Navigator> {
    Some(web_sys::window()?.navigator())
}

/// What a pad holds now.
fn read(pad: &web_sys::Gamepad) -> Pad {
    let (buttons, axes) = (pad.buttons(), pad.axes());
    let button = |index| buttons.get(index).dyn_into::<web_sys::GamepadButton>().ok();
    let mut now = Pad::default();
    for (index, which) in BUTTONS {
        now.set(which, button(index).is_some_and(|b| b.pressed()));
    }
    for (index, axis) in TRIGGERS {
        now.set_axis(axis, button(index).map_or(0.0, |b| b.value() as f32));
    }
    for (index, axis) in STICKS {
        now.set_axis(axis, axes.get(index).as_f64().unwrap_or(0.0) as f32);
    }
    now
}
