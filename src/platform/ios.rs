//! The iOS backend, over Apple's GameController framework, which macOS reads some controllers through too
//! ([`super::apple`]).
//!
//! `GCController.controllers` lists the controllers connected, each of which holds its current state. So, as the browser
//! backend does, this reads a snapshot of each, and the shared differ ([`crate::pads`]) emits what changed. One is known by
//! its object, which is held while it is listed (so no other takes its address).
//!
//! The framework's objects are read on the thread that polls: the main thread, as UIKit's are.

use super::Backend;
use super::apple::{self, Reading};
use crate::gamepad::{Ask, Gamepad};
use crate::pads::Pads;
use crate::{Error, Event, Id};
use objc2::rc::Retained;
use objc2_game_controller::GCController;

pub struct Gamepads {
    pads: Pads<usize>,
    /// The controllers listed at the last poll, and the reading of those that are gamepads.
    controllers: Vec<(Retained<GCController>, Option<Reading>)>,
}

/// Start reading gamepads.
pub fn open() -> Result<Gamepads, Error> {
    if !apple::is_here() {
        return Err(Error("this version of the system is too old to read gamepads: it needs iOS 14".into()));
    }
    Ok(Gamepads { pads: Pads::default(), controllers: Vec::new() })
}

impl Backend for Gamepads {
    fn poll(&mut self) -> Vec<Event> {
        // SAFETY: the framework's class property, read on the thread that polls.
        let listed = unsafe { GCController::controllers() }.to_vec();
        for (gone, _) in self.controllers.extract_if(.., |(known, _)| !listed.contains(known)) {
            self.pads.disconnect(&key(&gone));
        }
        for controller in listed {
            if !self.controllers.iter().any(|(known, _)| *known == controller) {
                let reading = Reading::of(&controller, &[]).map(|(reading, layout)| {
                    self.pads.connect(&key(&controller), layout.info());
                    reading
                });
                self.controllers.push((controller, reading));
            }
        }
        for (controller, reading) in &mut self.controllers {
            if let Some(reading) = reading {
                self.pads.update(&key(controller), reading.pad());
            }
        }
        self.show_players();
        self.pads.take()
    }

    fn gamepads(&self) -> impl Iterator<Item = &Gamepad> {
        self.pads.iter()
    }

    fn ask(&mut self, pad: Id, what: Ask) {
        if let Ask::Player(player) = what {
            self.pads.set_player(pad, player);
            self.show_players();
        }
    }
}

impl Gamepads {
    /// Have the controllers with lights show whose they are.
    fn show_players(&mut self) {
        for (pad, player) in self.pads.new_players() {
            if let Some((controller, Some(reading))) = self.controllers.iter().find(|(controller, _)| key(controller) == pad) {
                reading.show(controller, player);
            }
        }
    }
}

/// A pad's key: its controller object's address, while it is held.
fn key(controller: &Retained<GCController>) -> usize {
    Retained::as_ptr(controller) as usize
}

#[cfg(test)]
mod tests {
    /// The framework is asked for its controllers and each one read, through the calls iOS makes (on macOS, whose
    /// GameController is the same): every pad attached says `Connected` first.
    #[test]
    fn the_controllers_are_read() {
        use super::Backend;
        let events = super::open().unwrap().poll();
        if let Some(first) = events.first() {
            assert!(matches!(first.kind, crate::EventKind::Connected));
        }
    }
}
