//! How a page's gamepads are read, apart from the browser's own types so that it is tested anywhere. (Ported from SDL's
//! joystick driver for Emscripten: LICENSE-SDL.txt.)

use super::mappings::STANDARD;
use crate::devices::ids::*;
use crate::devices::{self, UsbId};
use crate::gamepad::{Ask, Info};
use crate::mapping::guid::{self, Guid, bus};
use crate::mapping::numbered::{LOW, Numbered};
use crate::mapping::own::Own;
use crate::mapping::{DOWN, LEFT, RIGHT, UP};
use crate::pads::Pad;

/// What the browser runs on, by its `userAgent`, in the order SDL looks for them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Os {
    Android = 1,
    Linux,
    Iphone,
    Macintosh,
    Windows,
}

impl Os {
    pub fn of(user_agent: &str) -> Option<Os> {
        let all = [("Android", Os::Android), ("Linux", Os::Linux), ("iPhone", Os::Iphone), ("Macintosh", Os::Macintosh), ("Windows", Os::Windows)];
        all.into_iter().find(|(name, _)| user_agent.contains(name)).map(|(_, os)| os)
    }
}

/// What a page is told once of a gamepad.
#[derive(Clone, Debug)]
pub struct Told {
    pub id: String,
    /// Whether the browser has put its buttons and axes in the places of the "standard gamepad".
    pub standard: bool,
    /// Whether it can be shaken, and its triggers too.
    pub rumble: bool,
    pub trigger_rumble: bool,
}

/// What a gamepad holds: whether each button is pressed, and its value, and where each axis is.
#[derive(Clone, Debug, Default)]
pub struct Held {
    pub buttons: Vec<(bool, f64)>,
    pub axes: Vec<f64>,
}

/// What a gamepad is, as far as its id says.
#[derive(Debug, PartialEq)]
pub struct About {
    /// (None, if only one of the two is known.)
    pub id: UsbId,
    pub name: String,
    pub guid: Guid,
}

impl About {
    pub fn of(told: &Told, os: Option<Os>) -> About {
        let name = name(&told.id);
        let mut id = [number(&told.id, "Vendor: ", 0), number(&told.id, "Product: ", 1)];
        // (Phones have theirs over Bluetooth. That is a guess, but it has to be the same one.)
        let bus = match os {
            None => 0,
            Some(Os::Android | Os::Iphone) => bus::BLUETOOTH,
            Some(_) => bus::USB,
        };
        if id == [0, 0] && told.id.to_lowercase().contains("xinput") {
            let product = match (told.trigger_rumble, bus) {
                (false, _) => PRODUCT_XBOX360_XUSB_CONTROLLER,
                (true, bus::BLUETOOTH) => PRODUCT_XBOX_ONE_S_REV1_BLUETOOTH,
                (true, _) => PRODUCT_XBOX_ONE_S,
            };
            id = [VENDOR_MICROSOFT, product];
        }
        // The browser's own mappings are told from none.
        let how = os.map_or(0, |os| os as u8) + if told.standard { 0x80 } else { 0 };
        let [vendor, product] = id;
        let better = devices::full_name((vendor, product), "", &name);
        let guid = if vendor != 0 && product != 0 {
            Guid::new(bus, (vendor, product, 0), None, Some(&name), 0, how)
        } else {
            let mut guid = Guid::new(0, (0, 0, 0), None, Some(&better), 0, 0);
            guid.0[15] = how;
            guid
        };
        let guid::Info { vendor, product, .. } = guid.info();
        About { id: (vendor, product), name: better, guid }
    }
}

/// The vendor or the product in an id: `A Pad (STANDARD GAMEPAD Vendor: 054c Product: 09cc)` in Chrome, and
/// `54c-9cc-A Pad` in Firefox and Safari.
fn number(id: &str, label: &str, place: usize) -> u16 {
    if let Some(at) = id.find(label).filter(|at| *at > 0) {
        return hex(&id[at + label.len()..].chars().take(4).collect::<String>()).unwrap_or(0);
    }
    let mut parts = id.split('-');
    if id.contains('-') { parts.nth(place).and_then(hex).unwrap_or(0) } else { 0 }
}

/// A hexadecimal number at the start of a text, as JavaScript's `parseInt` has it.
fn hex(text: &str) -> Option<u16> {
    let text = text.trim_start();
    let (negative, text) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let text = text.strip_prefix("0x").or(text.strip_prefix("0X")).unwrap_or(text);
    let mut digits = text.chars().map_while(|digit| digit.to_digit(16)).peekable();
    digits.peek()?;
    let number = digits.fold(0u16, |number, digit| number.wrapping_mul(16).wrapping_add(digit as u16));
    Some(if negative { number.wrapping_neg() } else { number })
}

/// A gamepad's name, without the rest of its id.
fn name(id: &str) -> String {
    let before = |what: &str| id.find(what).filter(|at| *at > 0).map(|at| &id[..at]);
    let mut name = before(" (STANDARD GAMEPAD").or_else(|| before(" (Vendor:")).or_else(|| before(" (XInput")).unwrap_or(id);
    if id.split_once('-').is_some_and(|(vendor, _)| hex(vendor).is_some()) {
        name = id.splitn(3, '-').nth(2).unwrap_or(id);
    }
    // (SDL has no room for more.)
    let name = name.trim();
    name[..name.floor_char_boundary(127)].to_string()
}

/// Where the d-pad is.
#[derive(Clone, Copy, PartialEq)]
enum Hat {
    None,
    /// The standard gamepad's, from its thirteenth button on.
    Buttons,
    /// The tenth axis, where browsers on Windows have the hat of what they have no mapping for.
    Axis,
}

/// A gamepad as it is read.
pub struct Reading {
    numbered: Numbered,
    hat: Hat,
    /// Whether the triggers are buttons with a value, as in Chrome. Firefox has them as two more axes.
    triggers: bool,
    /// Whether it can be shaken, and its triggers, and how it is.
    shakes: [bool; 2],
    effect: Effect,
}

/// How a gamepad shakes, by the names that the browser has for it: each number is from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Effect {
    pub strong: f64,
    pub weak: f64,
    pub left: f64,
    pub right: f64,
}

impl Reading {
    /// One that has just come, and what it is.
    pub fn new(told: &Told, os: Option<Os>, about: &About, own: &Own, held: &Held) -> (Reading, Info) {
        let (buttons, axes) = (held.buttons.len(), held.axes.len());
        let hat = match told.standard {
            true if buttons >= 16 => Hat::Buttons,
            false if axes >= 10 && os == Some(Os::Windows) => Hat::Axis,
            _ => Hat::None,
        };
        let (laid_out, triggers) = (hat == Hat::Buttons, hat == Hat::Buttons && axes == 4);
        let counts = [if triggers { 6 } else { axes }, if laid_out { buttons - 6 } else { buttons }, usize::from(hat != Hat::None)];
        // (The browser says where all of these are, so one that is held already counts.)
        let rests: &[i32] = if laid_out { &[0, 0, 0, 0, LOW, LOW] } else { &[] };
        let mapping = own.find(&[], about.guid).or(own.any()).unwrap_or(&STANDARD[0]);
        let mut info = Info::mapped(&about.name, about.guid, mapping);
        // (SDL says every gamepad it has no mapping for is a "Standard Gamepad".)
        if std::ptr::eq(mapping, &STANDARD[0]) {
            info.name.clone_from(&about.name);
        }
        (info.rumble, info.trigger_rumble) = (told.rumble, told.trigger_rumble);
        let shakes = [told.rumble, told.trigger_rumble];
        (Reading { numbered: Numbered::new(mapping, counts, rests), hat, triggers, shakes, effect: Effect::default() }, info)
    }

    /// How it shakes once it is asked this, if that changes it. (The browser has one effect for all its motors.)
    pub fn shake(&mut self, ask: &Ask) -> Option<Effect> {
        let part = |strength: u16| f64::from(strength) / f64::from(u16::MAX);
        match *ask {
            Ask::Rumble([low, high], _) if self.shakes[0] => (self.effect.strong, self.effect.weak) = (part(low), part(high)),
            Ask::RumbleTriggers([left, right], _) if self.shakes[1] => (self.effect.left, self.effect.right) = (part(left), part(right)),
            _ => return None,
        }
        Some(self.effect)
    }

    /// What it holds now.
    pub fn read(&mut self, held: &Held) -> Pad {
        let Reading { numbered, hat, triggers, .. } = self;
        let laid_out = *hat == Hat::Buttons;
        let pressed = |button: usize| held.buttons.get(button).is_some_and(|(pressed, _)| *pressed);
        // (The standard gamepad's sixth and seventh are its triggers, and its twelfth and on its d-pad.)
        let is_a_button = |button: &usize| !laid_out || !matches!(button, 6 | 7 | 12..=15);
        for (number, button) in (0..held.buttons.len()).filter(is_a_button).enumerate() {
            numbered.button(number, pressed(button));
        }
        for (axis, at) in held.axes.iter().enumerate() {
            if !(*hat == Hat::Axis && axis == 9) {
                numbered.axis(axis, whole(*at));
            }
        }
        if *triggers {
            for (axis, button) in [(4, 6), (5, 7)] {
                numbered.axis(axis, whole(held.buttons[button].1 * 2.0 - 1.0));
            }
        }
        match hat {
            Hat::None => {}
            Hat::Buttons => {
                let one = |[first, second]: [(usize, u8); 2]| if pressed(first.0) { first.1 } else if pressed(second.0) { second.1 } else { 0 };
                numbered.hat(0, one([(12, UP), (13, DOWN)]) | one([(14, LEFT), (15, RIGHT)]));
            }
            Hat::Axis => numbered.hat(0, held.axes.get(9).map_or(0, |at| hat_of(*at))),
        }
        numbered.pad()
    }
}

/// An axis as a whole number, as every system's are.
fn whole(at: f64) -> i32 {
    (32767.0 * at) as i32
}

/// A hat's directions where an axis says them, around from up at -1 to up and left at 1. (It is beyond that at rest.)
fn hat_of(axis: f64) -> u8 {
    const AROUND: [u8; 8] = [UP, UP | RIGHT, RIGHT, DOWN | RIGHT, DOWN, DOWN | LEFT, LEFT, UP | LEFT];
    let near = |place: &usize| (axis - (*place as f64 * 2.0 - 7.0) / 7.0).abs() < 0.00001;
    (0..AROUND.len()).find(near).map_or(0, |place| AROUND[place])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Axis, Button};

    fn standard() -> (Told, Held) {
        let told = Told { id: "Wireless Controller (STANDARD GAMEPAD Vendor: 054c Product: 09cc)".into(), standard: true, rumble: false, trigger_rumble: false };
        (told, Held { buttons: vec![(false, 0.0); 17], axes: vec![0.0; 4] })
    }

    /// A browser shows a pad when something on it is pressed, which counts then.
    #[test]
    fn what_is_held_as_it_comes_counts() {
        let (told, mut held) = standard();
        (held.buttons[0], held.buttons[6], held.buttons[12], held.axes[0]) = ((true, 1.0), (true, 1.0), (true, 1.0), -1.0);
        let pad = Reading::new(&told, None, &About::of(&told, None), &Own::default(), &held).0.read(&held);
        assert!(pad.held(Button::South) && pad.held(Button::DPadUp) && !pad.held(Button::Back));
        assert_eq!((pad.axis(Axis::LeftX), pad.axis(Axis::LeftTrigger)), (-1.0, 1.0));
    }

    #[test]
    fn ids_say_what_they_are() {
        let of = |id: &str, os| About::of(&Told { id: id.into(), ..standard().0 }, os);
        assert_eq!(of("Wireless Controller (STANDARD GAMEPAD Vendor: 054c Product: 09cc)", None).id, (0x054c, 0x09cc));
        let firefox = of("46d-c216-Logitech Dual Action", Some(Os::Linux));
        assert_eq!((firefox.id, &*firefox.name), ((0x046d, 0xc216), "Logitech Dual Action"));
        assert_eq!(of("xinput", Some(Os::Windows)).id, (VENDOR_MICROSOFT, PRODUCT_XBOX360_XUSB_CONTROLLER));
    }
}
