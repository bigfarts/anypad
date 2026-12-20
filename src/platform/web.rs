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
use crate::mapping::own::Own;
use crate::pads::Pads;
use crate::rumbles::Rumbles;
use crate::{Error, Event, Id};
use reading::{About, Effect, Held, Os, Reading, Told};
use std::collections::HashMap;
use std::time::Duration;
use wasm_bindgen::{JsCast as _, JsValue};

pub struct Gamepads {
    /// The game's own mappings.
    own: Own,
    os: Option<Os>,
    /// The pads, by index in the browser's list.
    pads: Pads<u32>,
    /// How each is read.
    readings: HashMap<u32, Reading>,
    rumbles: Rumbles<u32>,
}

/// Start reading gamepads.
pub fn open(mappings: &str) -> Result<Gamepads, Error> {
    let navigator = navigator().ok_or_else(|| Error("there is no window here to read gamepads through".into()))?;
    let os = navigator.user_agent().ok().and_then(|agent| Os::of(&agent));
    Ok(Gamepads { own: Own::here(mappings, None), os, pads: Pads::default(), readings: HashMap::new(), rumbles: Rumbles::default() })
}

impl Backend for Gamepads {
    fn poll(&mut self) -> Vec<Event> {
        let Some(Ok(list)) = navigator().map(|n| n.get_gamepads()) else { return Vec::new() };
        let pads = there(&list);
        let Gamepads { own, os, pads: known, readings, rumbles } = self;
        let is_there = |index: &u32| pads.iter().any(|pad| pad.index() == *index);
        known.retain(is_there);
        for (gone, _) in readings.extract_if(|index, _| !is_there(index)) {
            rumbles.forget(&gone);
        }
        for pad in &pads {
            let held = held(pad);
            let reading = readings.entry(pad.index()).or_insert_with(|| {
                let standard = pad.mapping() == web_sys::GamepadMappingType::Standard;
                let told = Told { id: pad.id(), standard, rumble: actuator(pad).is_some(), trigger_rumble: has_effect(pad, "trigger-rumble") };
                let (reading, info) = Reading::new(&told, *os, &About::of(&told, *os), own, &held);
                known.connect(&pad.index(), info);
                reading
            });
            known.update(&pad.index(), reading.read(&held));
        }
        while let Some((index, ask)) = rumbles.next(now()) {
            shake(&pads, readings, index, &ask);
        }
        self.pads.take()
    }

    fn gamepads(&self) -> impl Iterator<Item = &Gamepad> {
        self.pads.iter()
    }

    fn gamepads_mut(&mut self) -> impl Iterator<Item = &mut Gamepad> {
        self.pads.iter_mut()
    }

    fn ask(&mut self, pad: Id, what: Ask) {
        if let Ask::Player(player) = what {
            self.pads.set_player(pad, player);
        } else if let Some(index) = self.pads.key(pad).copied()
            && let Some(ask) = self.rumbles.ask(index, what, now())
            && let Some(Ok(list)) = navigator().map(|n| n.get_gamepads())
        {
            shake(&there(&list), &mut self.readings, index, &ask);
        }
    }
}

/// They shake no more.
impl Drop for Gamepads {
    fn drop(&mut self) {
        if let Some(Ok(list)) = navigator().map(|n| n.get_gamepads()) {
            while let Some((index, ask)) = self.rumbles.stop_one() {
                shake(&there(&list), &mut self.readings, index, &ask);
            }
        }
    }
}

/// The gamepads of the browser's list. (A slot whose pad is gone is null.)
fn there(list: &js_sys::Array) -> Vec<web_sys::Gamepad> {
    list.iter().filter_map(|pad| pad.dyn_into().ok()).filter(web_sys::Gamepad::connected).collect()
}

/// How long the page has been there.
fn now() -> Duration {
    let performance = web_sys::window().and_then(|window| window.performance());
    Duration::from_secs_f64(performance.map_or(0.0, |performance| performance.now()) / 1000.0)
}

/// Have a gamepad do what is asked of its motors.
fn shake(pads: &[web_sys::Gamepad], readings: &mut HashMap<u32, Reading>, index: u32, ask: &Ask) {
    if let Some(effect) = readings.get_mut(&index).and_then(|reading| reading.shake(ask))
        && let Some(actuator) = pads.iter().find(|pad| pad.index() == index).and_then(actuator)
        && let Ok(play) = js_sys::Reflect::get(&actuator, &"playEffect".into())
        && let Ok(play) = play.dyn_into::<js_sys::Function>()
    {
        let how = js_sys::Object::new();
        let Effect { strong, weak, left, right } = effect;
        // (It is over after a while by itself, and is asked for again before that.)
        for (name, number) in
            [("startDelay", 0.0), ("duration", 3000.0), ("weakMagnitude", weak), ("strongMagnitude", strong), ("leftTrigger", left), ("rightTrigger", right)]
        {
            let _ = js_sys::Reflect::set(&how, &name.into(), &number.into());
        }
        // (What it says of how that went is of no use here.)
        let _ = play.call2(&actuator, &"dual-rumble".into(), &how);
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

/// What shakes it, if anything does.
fn actuator(pad: &web_sys::Gamepad) -> Option<JsValue> {
    js_sys::Reflect::get(pad, &"vibrationActuator".into()).ok().filter(JsValue::is_truthy)
}

/// Whether it has an effect, where the browser says which it has.
fn has_effect(pad: &web_sys::Gamepad, effect: &str) -> bool {
    let effects = actuator(pad).and_then(|actuator| js_sys::Reflect::get(&actuator, &"effects".into()).ok());
    effects.and_then(|effects| effects.dyn_into::<js_sys::Array>().ok()).is_some_and(|effects| effects.includes(&effect.into(), 0))
}
