//! Print what the gamepads attached do: `cargo run --example watch`
//!
//! The button in the south shakes a gamepad, and the one in the north has its sensors say what they feel.

use anypad::{Button, EventKind};
use std::time::Duration;

fn main() -> Result<(), anypad::Error> {
    let mut gamepads = anypad::Gamepads::new()?;
    println!("Press something on a gamepad. (Ctrl-C ends this.)");
    loop {
        for event in gamepads.poll() {
            println!("{:?}: {:?}", event.pad, event.kind);
            let Some(gamepad) = gamepads.get_mut(event.pad) else { continue };
            match event.kind {
                EventKind::Connected => println!("{:#?}", gamepad.info()),
                EventKind::Pressed(Button::South) => gamepad.rumble(1.0, 0.5, Duration::from_millis(300)),
                EventKind::Pressed(Button::North) => gamepad.set_sensors(true),
                EventKind::Released(Button::North) => gamepad.set_sensors(false),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}
