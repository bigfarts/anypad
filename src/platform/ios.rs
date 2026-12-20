//! The iOS backend, over Apple's GameController framework, which macOS reads some controllers through too
//! ([`super::apple`]).
//!
//! `GCController.controllers` lists the controllers connected, each of which holds its current state. So, as the browser
//! backend does, this reads a snapshot of each, and the shared differ ([`crate::pads`]) emits what changed. One is known by
//! its object, which is held while it is listed (so no other takes its address).
//!
//! The framework's objects are read on the thread that polls: the main thread, as UIKit's are.

use super::Backend;
use super::apple::Reading;
use crate::gamepad::{Ask, Gamepad};
use crate::mapping::own::Own;
use crate::pads::Pads;
use crate::rumbles::Rumbles;
use crate::{Error, Event, Id};
use objc2::rc::Retained;
use objc2_game_controller::GCController;
use std::time::Instant;

pub struct Gamepads {
    pads: Pads<usize>,
    /// The controllers listed at the last poll, and the reading of those that are gamepads.
    controllers: Vec<(Retained<GCController>, Option<Reading>)>,
    rumbles: Rumbles<usize>,
    start: Instant,
    /// The game's own mappings.
    own: Own,
}

/// Start reading gamepads.
pub fn open(mappings: &str) -> Result<Gamepads, Error> {
    Ok(Gamepads { own: Own::here(mappings, None), pads: Pads::default(), controllers: Vec::new(), rumbles: Rumbles::default(), start: Instant::now() })
}

impl Backend for Gamepads {
    fn poll(&mut self) -> Vec<Event> {
        // SAFETY: the framework's class property, read on the thread that polls.
        let listed = unsafe { GCController::controllers() }.to_vec();
        for (gone, _) in self.controllers.extract_if(.., |(known, _)| !listed.contains(known)) {
            self.pads.disconnect(&key(&gone));
            self.rumbles.forget(&key(&gone));
        }
        for controller in listed {
            if !self.controllers.iter().any(|(known, _)| *known == controller) {
                let reading = Reading::of(&controller, &self.own).map(|(reading, layout)| {
                    self.pads.connect(&key(&controller), reading.info(&layout));
                    reading
                });
                self.controllers.push((controller, reading));
            }
        }
        let now = self.start.elapsed();
        while let Some((key, ask)) = self.rumbles.next(now) {
            self.does(key, ask);
        }
        self.show_players();
        for (controller, reading) in &mut self.controllers {
            if let Some(reading) = reading {
                reading.felt(now).for_each(|sensed| self.pads.sense(&key(controller), sensed));
                self.pads.update(&key(controller), reading.pad());
            }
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
            self.show_players();
        } else if let Some(key) = self.pads.key(pad).copied()
            && let Some(ask) = self.rumbles.ask(key, what, self.start.elapsed())
        {
            self.does(key, ask);
        }
    }
}

impl Gamepads {
    /// Have the controllers with lights show whose they are.
    fn show_players(&mut self) {
        for (pad, player) in self.pads.new_players() {
            self.does(pad, Ask::Player(player));
        }
    }

    fn does(&mut self, pad: usize, ask: Ask) {
        if let Some((_, Some(reading))) = self.controllers.iter_mut().find(|(controller, _)| key(controller) == pad) {
            reading.does(ask);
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
        let events = super::open("").unwrap().poll();
        if let Some(first) = events.first() {
            assert!(matches!(first.kind, crate::EventKind::Connected));
        }
    }
}
