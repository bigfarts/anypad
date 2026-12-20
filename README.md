# anypad

Gamepads in pure Rust, with one API on Windows, macOS, Linux, iOS, Android and in browsers.

```rust
use anypad::{EventKind, Gamepads};
use std::time::Duration;

let mut gamepads = Gamepads::new()?;
loop {
    for event in gamepads.poll() {
        if let EventKind::Pressed(button) = event.kind {
            println!("{button:?} on {:?}", event.pad);
            if let Some(gamepad) = gamepads.get_mut(event.pad) {
                gamepad.rumble(1.0, 0.5, Duration::from_millis(300));
            }
        }
    }
    // ... and the rest of the frame.
}
```

`cargo run --example watch` prints what the gamepads attached do. The south button shakes one.

Buttons are named by where they are, not by what is printed on them: `Button::South` is an Xbox controller's A, a
PlayStation's cross and a Switch's B. There are no callbacks and no global state, and nothing to link but the system's own
libraries.

## What it reads

It is a port of the joystick layer of SDL 3.4.14, and is meant to find the same gamepads with the same buttons and axes.

| system | read through |
| --- | --- |
| Windows | HID, raw USB (WinUSB), XInput, DirectInput |
| macOS | HID, raw USB, GameController, IOKit |
| Linux | HID (`/dev/hidraw*`), raw USB, evdev |
| iOS | GameController |
| Android | the activity's key and motion events, which `android/anypad/Gamepads.kt` hands over |
| browsers | the Gamepad API |

The desktops share one driver for each kind of controller that says more over HID or USB than the system passes on:

- Sony's DualShock 3 and 4, DualSense and DualSense Edge, and other makers' for the PlayStation 3, 4 and 5
- Nintendo's Switch and Switch 2 controllers, Joy-Cons (a left and a right one are one gamepad) and GameCube adapter
- Microsoft's Xbox 360, Xbox One and Series X|S controllers, and other makers'
- Valve's two Steam Controllers and the Steam Deck's own
- 8BitDo's, Flydigi's, HORI's and ZUIKI's, Google's Stadia, Amazon's Luna, NVIDIA's SHIELD, and those that speak SInput

Any other joystick is a gamepad if one of the mappings SDL has for that system is for it (about 800 in all), or if the
system says which button is which.

A game can bring more mappings with `Gamepads::with_mappings`, such as the
[list that many games share](https://github.com/mdqinc/SDL_GameControllerDB), and is told what in them can't be read.
Players can have some of their own, in the environment as SDL has them (`SDL_GAMECONTROLLERCONFIG`), which is also how
Steam hands them to a game. Those may be for the controllers above too.

Where Steam puts gamepads of its own in front of a player's, `Info` is about the controller behind each, and they have the
players' numbers that Steam gives them.

A gamepad also says what it is, how full its battery is, where fingers are on its touchpads, and how it is moved. It can
rumble, show a color and which player's it is, and be sent reports of its own kind. `Info` says which of these it has:

| | rumble | triggers' rumble | light | sensors | touchpads | battery |
| --- | --- | --- | --- | --- | --- | --- |
| HID drivers (Windows, macOS, Linux) | yes | yes | yes | yes | yes | yes |
| XInput | yes | | | | | yes |
| DirectInput, IOKit | yes | | | | | |
| evdev | yes | | | yes | | |
| GameController (macOS, iOS) | yes | yes | yes | yes | yes | yes |
| Android, from 12 on | yes | | yes | yes | | |
| browsers | yes | yes | | | | |

### What it doesn't do

Joysticks that no mapping makes a gamepad are left out, and so is what SDL only does if it is told to by a hint.

It has been compared with SDL on made-up controllers, and hardly tried with real ones.

### What each system needs

- **macOS** 11 or later. The controllers only the system can read, such as some of Xbox's over USB, are there while the
  main thread runs its run loop. A program with a window does that anyway.
- **Linux**: the user must be allowed to read `/dev/hidraw*` and `/dev/bus/usb`, for which most distributions have a package
  with Steam's udev rules. A controller this may not open is read through evdev.
- **iOS** 14 or later. Make and poll `Gamepads` on the main thread.
- **Android**: the activity hands its events to `Gamepads.take`, which `Gamepads.kt` explains. An app that R8 shortens the
  names of needs `-keep class anypad.Gamepads { *; }`, and one that rumbles `android.permission.VIBRATE`.

## How it is laid out

- `platform` has a module for each system, and nothing else. The target's is the one built.
- `drivers` is what Windows, macOS and Linux share: a driver for each kind of controller in `hid`, and raw USB in `usb`.
  Each controller has a thread that reads it, and `poll` takes what they have told.
- `devices` is what is known of controllers by their ids, and `mapping` is how one whose buttons only have numbers is read.
- `pads` has what each gamepad holds, and makes events of what changes.

The tables of devices and mappings are Rust sources made from SDL's, with its comments:

```sh
tools/import-sdl.py <an SDL source folder>
```

## Tests

`cargo test` needs nothing else. The drivers and each system's own part are also compared with SDL itself: the programs in
`tools/against-sdl` have SDL read the same made-up controllers, and the tests compare every state, what each gamepad is said
to be, and what its controller is sent. Those for browsers and Android run SDL's own JavaScript and Java with stand-ins for
the browser and for Android. `build.sh` and `build-systems.sh` there say how to run them, and `tools/in-linux.sh` and
`tools/in-wine.sh` run the tests for Linux and Windows on another system.

The main differences from SDL, all on purpose:

- Buttons and sticks that are already held when a controller comes are reported at once.
- Where a mapping has SDL's events and its functions say different things of an axis, it is where the events have it.
- A mapping that names no system is for every one. SDL leaves those out of a file.
- A press of the guide button ends when it is let go. SDL makes it a quarter of a second long at least.
- A DualSense that comes over Bluetooth is sent its lights again once it has shown that it is connected, as it doesn't
  listen till then.
- Where the owner of a Switch controller has set only one of its sticks, that one goes as they say. SDL goes by what its
  maker says for both.
- On Linux, where a controller has no mapping and its d-pad is two axes, each half of an axis is one direction.
- When Linux has lost some events, the rest of that batch is left out and what is held is asked again.
- On macOS, an axis that goes past the end it says it has stays at that end. SDL has it wrap around.
- On Windows, joysticks that say they are for simulations are not read.
- On Android, a keyboard is no gamepad, though Android says its arrows are a d-pad. SDL makes one of it.
- On Android, SDL reads some controllers itself over USB and Bluetooth. Here all are read through the system. It also looks
  for a file of mappings among the app's own, which a game does here.

## License

anypad is under the [MPL 2.0](LICENSE). It is ported from SDL, which is under the
[zlib license](LICENSE-SDL.txt).
