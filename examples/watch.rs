//! Print what the gamepads attached do: `cargo run --example watch`

use std::time::Duration;

fn main() -> Result<(), anypad::Error> {
    let mut gamepads = anypad::Gamepads::new()?;
    println!("Press something on a gamepad. (Ctrl-C ends this.)");
    loop {
        for event in gamepads.poll() {
            println!("{:?}: {:?}", event.pad, event.kind);
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}
