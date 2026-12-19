//! The browser's gamepads, over its [Gamepad API].
//!
//! `navigator.getGamepads()` is a snapshot of every pad's buttons and axes, and there is no event for a press or a
//! stick's motion. So each poll takes a snapshot, and [`crate::pads`] says what changed since the last. (The
//! browser's `gamepadconnected` says nothing a pad's coming into the snapshot doesn't.)
//!
//! A pad is hidden from a page until something is pressed on it.
//!
//! The browser puts many pads' buttons in the places of its "standard gamepad". [`reading`] has what is made of those and
//! of the rest.
//!
//! [Gamepad API]: https://developer.mozilla.org/en-US/docs/Web/API/Gamepad_API

#[cfg(all(test, target_os = "macos"))]
mod against_sdl;
#[rustfmt::skip]
mod mappings;
mod reading;

use super::Backend;
use crate::gamepad::{Ask, Gamepad};
use crate::pads::Pads;
use crate::{Error, Event, Id};
use reading::{About, Held, Os, Reading, Told};
use std::collections::HashMap;
use wasm_bindgen::{JsCast as _, JsValue};

pub struct Gamepads {
    os: Option<Os>,
    /// The pads, by index in the browser's list.
    pads: Pads<u32>,
    /// How each is read.
    readings: HashMap<u32, Reading>,
}

/// Start reading gamepads.
pub fn open() -> Result<Gamepads, Error> {
    let navigator = navigator().ok_or_else(|| Error("there is no window here to read gamepads through".into()))?;
    let os = navigator.user_agent().ok().and_then(|agent| Os::of(&agent));
    Ok(Gamepads { os, pads: Pads::default(), readings: HashMap::new() })
}

impl Backend for Gamepads {
    fn poll(&mut self) -> Vec<Event> {
        let Some(Ok(list)) = navigator().map(|n| n.get_gamepads()) else { return Vec::new() };
        // (A slot whose pad is gone is null.)
        let pads: Vec<web_sys::Gamepad> = list.iter().filter_map(|pad| pad.dyn_into().ok()).filter(web_sys::Gamepad::connected).collect();
        let Gamepads { os, pads: known, readings } = self;
        let is_there = |index: &u32| pads.iter().any(|pad| pad.index() == *index);
        known.retain(is_there);
        readings.retain(|index, _| is_there(index));
        for pad in &pads {
            let held = held(pad);
            let reading = readings.entry(pad.index()).or_insert_with(|| {
                let standard = pad.mapping() == web_sys::GamepadMappingType::Standard;
                let told = Told { id: pad.id(), standard, trigger_rumble: has_effect(pad, "trigger-rumble") };
                let (reading, info) = Reading::new(&told, *os, &About::of(&told, *os), &[], &held);
                known.connect(&pad.index(), info);
                reading
            });
            known.update(&pad.index(), reading.read(&held));
        }
        self.pads.take()
    }

    fn gamepads(&self) -> impl Iterator<Item = &Gamepad> {
        self.pads.iter()
    }

    fn ask(&mut self, pad: Id, what: Ask) {
        if let Ask::Player(player) = what {
            self.pads.set_player(pad, player);
        }
    }
}

fn navigator() -> Option<web_sys::Navigator> {
    Some(web_sys::window()?.navigator())
}

/// What a pad holds now.
fn held(pad: &web_sys::Gamepad) -> Held {
    let button = |button: JsValue| button.dyn_into::<web_sys::GamepadButton>().map(|button| (button.pressed(), button.value())).unwrap_or_default();
    Held { buttons: pad.buttons().iter().map(button).collect(), axes: pad.axes().iter().map(|axis| axis.as_f64().unwrap_or(0.0)).collect() }
}

/// Whether it has an effect, where the browser says which it has.
fn has_effect(pad: &web_sys::Gamepad, effect: &str) -> bool {
    let get = |of: &JsValue, name: &str| js_sys::Reflect::get(of, &name.into()).ok();
    let effects = get(pad, "vibrationActuator").and_then(|actuator| get(&actuator, "effects"));
    effects.and_then(|effects| effects.dyn_into::<js_sys::Array>().ok()).is_some_and(|effects| effects.includes(&effect.into(), 0))
}
