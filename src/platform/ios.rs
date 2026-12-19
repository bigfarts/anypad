//! The iOS backend, over Apple's GameController framework.
//!
//! `GCController.controllers` lists the pads connected, and each one with the extended gamepad profile (every MFi,
//! Xbox, PlayStation and Switch Pro pad has it) holds its current state. So, as the browser backend does, this reads
//! a snapshot of each pad, and the shared differ ([`super::pads`]) emits what changed. A pad
//! is known by its controller object, which is held while it is listed (so no other takes its address); one gone
//! from the list is disconnected. A controller without the profile (the Siri Remote's micro gamepad) is passed over.
//!
//! The framework's objects are read on the thread that polls: the main thread, as UIKit's are.

use super::Backend;
use super::pads::{Pad, Pads};
use crate::{Axis, Button, Error, Event};
use objc2::rc::Retained;
use objc2_game_controller::{GCController, GCControllerPlayerIndex, GCExtendedGamepad};

pub struct Gamepads {
    pads: Pads<usize>,
    /// The controllers listed at the last poll.
    held: Vec<Retained<GCController>>,
}

impl Backend for Gamepads {
    fn open() -> Result<Self, Error> {
        Ok(Gamepads { pads: Pads::default(), held: Vec::new() })
    }

    /// The controllers listed now: the ones gone disconnected, each with the profile read and diffed.
    fn poll(&mut self) -> Vec<Event> {
        // SAFETY: the framework's class property, read on the thread that polls.
        let listed = unsafe { GCController::controllers() }.to_vec();
        for gone in self.held.iter().filter(|c| !listed.iter().any(|l| key(l) == key(c))) {
            self.pads.disconnect(&key(gone));
        }
        self.held = listed;
        for controller in &self.held {
            // SAFETY: a property of a controller the framework listed, read on the thread that polls.
            if let Some(gamepad) = unsafe { controller.extendedGamepad() } {
                self.pads.update(&key(controller), read(&gamepad));
            }
        }
        // Those with lights show whose they are. (The framework has no more than four players.)
        for (pad, player) in self.pads.players() {
            let player = if player < 4 { GCControllerPlayerIndex(player.into()) } else { GCControllerPlayerIndex::IndexUnset };
            for controller in self.held.iter().filter(|controller| key(controller) == *pad) {
                // SAFETY: a property of a controller the framework listed, on the thread that polls.
                unsafe {
                    if controller.playerIndex() != player {
                        controller.setPlayerIndex(player);
                    }
                }
            }
        }
        self.pads.take()
    }
}

/// A pad's key: its controller object's address, while it is held.
fn key(controller: &Retained<GCController>) -> usize {
    Retained::as_ptr(controller) as usize
}

/// What a pad holds now. Its stick's up is GameController's positive and this crate's negative.
fn read(gamepad: &GCExtendedGamepad) -> Pad {
    let mut pad = Pad::default();
    // SAFETY: the profile's elements and their values, read on the thread that polls; each getter returns an object
    // the profile holds.
    unsafe {
        pad.set(Button::South, gamepad.buttonA().isPressed());
        pad.set(Button::East, gamepad.buttonB().isPressed());
        pad.set(Button::West, gamepad.buttonX().isPressed());
        pad.set(Button::North, gamepad.buttonY().isPressed());
        pad.set(Button::LeftShoulder, gamepad.leftShoulder().isPressed());
        pad.set(Button::RightShoulder, gamepad.rightShoulder().isPressed());
        pad.set(Button::Start, gamepad.buttonMenu().isPressed());
        let optional = [
            (Button::Back, gamepad.buttonOptions()),
            (Button::Guide, gamepad.buttonHome()),
            (Button::LeftStick, gamepad.leftThumbstickButton()),
            (Button::RightStick, gamepad.rightThumbstickButton()),
        ];
        for (button, input) in optional {
            pad.set(button, input.is_some_and(|i| i.isPressed()));
        }
        let dpad = gamepad.dpad();
        pad.set(Button::DPadUp, dpad.up().isPressed());
        pad.set(Button::DPadDown, dpad.down().isPressed());
        pad.set(Button::DPadLeft, dpad.left().isPressed());
        pad.set(Button::DPadRight, dpad.right().isPressed());
        let (left, right) = (gamepad.leftThumbstick(), gamepad.rightThumbstick());
        pad.set_axis(Axis::LeftX, left.xAxis().value());
        pad.set_axis(Axis::LeftY, -left.yAxis().value());
        pad.set_axis(Axis::RightX, right.xAxis().value());
        pad.set_axis(Axis::RightY, -right.yAxis().value());
        pad.set_axis(Axis::TriggerLeft, gamepad.leftTrigger().value());
        pad.set_axis(Axis::TriggerRight, gamepad.rightTrigger().value());
    }
    pad
}

#[cfg(test)]
mod tests {
    /// The framework is asked for its controllers and each one read, through the calls iOS makes (on macOS, whose
    /// GameController is the same): every pad attached says `Connected` first.
    #[test]
    fn the_controllers_are_read() {
        use super::Backend;
        let events = super::Gamepads::open().unwrap().poll();
        if let Some(first) = events.first() {
            assert!(matches!(first.kind, crate::EventKind::Connected));
        }
    }
}
