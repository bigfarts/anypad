//! SDL itself, for the tests to ask what it makes of the same controllers. `tools/against-sdl` makes the programs.

use crate::Button;
#[cfg(target_os = "macos")]
use crate::devices::{PadType, UsbId};
#[cfg(target_os = "macos")]
use crate::gamepad::Info;
#[cfg(target_os = "macos")]
use crate::mapping::guid::Guid;
use crate::mapping::guid::crc16;
use crate::mapping::{Input, Mapping};
use crate::pads::{AXES, Pad};
use std::io::{BufRead, BufReader, Lines, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// SDL's buttons, in its order.
const BUTTONS: [Button; 26] = [
    Button::South,
    Button::East,
    Button::West,
    Button::North,
    Button::Back,
    Button::Guide,
    Button::Start,
    Button::LeftStick,
    Button::RightStick,
    Button::LeftShoulder,
    Button::RightShoulder,
    Button::DPadUp,
    Button::DPadDown,
    Button::DPadLeft,
    Button::DPadRight,
    Button::Misc1,
    Button::RightPaddle1,
    Button::LeftPaddle1,
    Button::RightPaddle2,
    Button::LeftPaddle2,
    Button::Touchpad,
    Button::Misc2,
    Button::Misc3,
    Button::Misc4,
    Button::Misc5,
    Button::Misc6,
];

/// Numbers that are the same every time (xorshift).
#[derive(PartialEq)]
pub struct Dice(u64);

impl Dice {
    pub const NEW: Dice = Dice(0x9e37_79b9_7f4a_7c15);

    pub fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 >> 8
    }

    pub fn below(&mut self, end: usize) -> usize {
        (self.roll() % end as u64) as usize
    }

    pub fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }

    pub fn bytes(&mut self, length: usize) -> Vec<u8> {
        (0..length).map(|_| self.roll() as u8).collect()
    }
}

/// What a gamepad holds, if there is one: its buttons in SDL's order, and its axes.
pub type State = Option<(Vec<Button>, [i32; 6])>;

pub fn state(pad: &Pad) -> (Vec<Button>, [i32; 6]) {
    (BUTTONS.into_iter().filter(|button| pad.held(*button)).collect(), AXES.map(|axis| (pad.axis(axis) * 32767.0).round() as i32))
}

/// Whether two are the same, but for what SDL cuts off and this rounds.
pub fn same(sdl: &State, ours: &State) -> bool {
    match (sdl, ours) {
        (Some((held, axes)), Some((our_held, our_axes))) => held == our_held && axes.iter().zip(our_axes).all(|(sdl, ours)| sdl.abs_diff(*ours) <= 1),
        (None, None) => true,
        _ => false,
    }
}

/// How many buttons, axes and hats a device has at least that a mapping is for.
pub fn needs(mapping: &Mapping) -> [usize; 3] {
    let mut counts = [0; 3];
    for (_, input) in mapping.binds.iter() {
        let (kind, number) = match input {
            Input::Button(button) => (0, *button),
            Input::Axis(axis, _) | Input::Flipped(axis, _) => (1, *axis),
            Input::Hat(hat, _) => (2, *hat),
        };
        counts[kind] = counts[kind].max(usize::from(number) + 1);
    }
    counts
}

/// A name that has this CRC.
pub fn named(crc: u16) -> String {
    (0..u32::MAX).map(|number| format!("A Pad {number:x}")).find(|name| crc16(0, name.as_bytes()) == crc).unwrap()
}

/// What differs of one kind of devices.
#[cfg(any(windows, target_os = "macos"))]
pub struct Differ {
    what: &'static str,
    pub devices: usize,
    pub there: usize,
    states: usize,
    found: Vec<String>,
}

#[cfg(any(windows, target_os = "macos"))]
impl Differ {
    pub fn new(what: &'static str) -> Differ {
        Differ { what, devices: 0, there: 0, states: 0, found: Vec::new() }
    }

    pub fn same(&mut self, when: impl FnOnce() -> String, sdl: State, ours: State) -> bool {
        self.states += 1;
        let same = same(&sdl, &ours);
        if !same {
            self.found.push(format!("  {}\n    SDL  {sdl:?}\n    ours {ours:?}", when()));
        }
        same
    }

    pub fn done(self) {
        println!("{} {}, {} of them gamepads: {} states compared, {} differ", self.devices, self.what, self.there, self.states, self.found.len());
        self.found.iter().take(8).for_each(|how| println!("{how}"));
        assert!(self.found.is_empty() && self.there > 0, "this differs from SDL");
    }
}

/// What a gamepad is.
#[cfg(target_os = "macos")]
#[derive(Debug, PartialEq)]
pub struct About {
    pub guid: Guid,
    pub id: UsbId,
    pub pad_type: String,
    pub name: String,
}

#[cfg(target_os = "macos")]
impl About {
    pub fn of(info: &Info) -> About {
        About { guid: info.guid, id: (info.vendor, info.product), pad_type: type_name(info.pad_type), name: info.name.clone() }
    }
}

/// SDL's word for a type.
#[cfg(target_os = "macos")]
pub fn type_name(pad_type: PadType) -> String {
    match pad_type {
        PadType::JoyConLeft => "joyconleft".into(),
        PadType::JoyConRight => "joyconright".into(),
        PadType::JoyConPair => "joyconpair".into(),
        _ => format!("{pad_type:?}").to_lowercase(),
    }
}

/// A program with SDL in it. It says what SDL's gamepad holds after everything it is told.
pub struct Oracle {
    child: Child,
    ask: Option<ChildStdin>,
    answers: Lines<BufReader<ChildStdout>>,
}

impl Oracle {
    /// The one whose path is given, for a system's own devices.
    #[cfg(any(windows, target_os = "macos"))]
    pub fn given() -> Oracle {
        Oracle::new(&mut Command::new(std::env::var("ANYPAD_ORACLE").expect("ANYPAD_ORACLE is the program with SDL")))
    }

    pub fn new(program: &mut Command) -> Oracle {
        // (SDL has one against twelve buttons, which it reads all the same.)
        let mut child = program.env("SDL_ASSERT", "ignore").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (ask, answers) = (child.stdin.take(), child.stdout.take().unwrap());
        Oracle { child, ask, answers: BufReader::new(answers).lines() }
    }

    pub fn answer(&mut self) -> State {
        let line = self.answers.next().expect("the oracle has stopped").unwrap();
        let mut words = line.split(' ');
        let held = u32::from_str_radix(words.next().filter(|held| *held != "-")?, 16).unwrap();
        let held = BUTTONS.into_iter().enumerate().filter(|(bit, _)| held >> bit & 1 != 0).map(|(_, button)| button).collect();
        Some((held, std::array::from_fn(|_| words.next().unwrap().parse().unwrap())))
    }

    pub fn ask(&mut self, line: &str) -> State {
        writeln!(self.ask.as_ref().unwrap(), "{line}").unwrap();
        self.answer()
    }

    /// What SDL says the gamepad is: its id for mappings, its vendor and product, its type and its name.
    #[cfg(target_os = "macos")]
    pub fn about(&mut self) -> About {
        writeln!(self.ask.as_ref().unwrap(), "about").unwrap();
        let line = self.answers.next().expect("the oracle has stopped").unwrap();
        let fields: Vec<&str> = line.split('\t').collect();
        let [guid, vendor, product, pad_type, name] = fields[..] else { panic!("{line}") };
        let number = |text| u16::from_str_radix(text, 16).unwrap();
        About { guid: Guid::parse(guid), id: (number(vendor), number(product)), pad_type: pad_type.into(), name: name.into() }
    }

    /// What SDL has sent the controller since this was last asked.
    pub fn sent(&mut self) -> Vec<Vec<u8>> {
        writeln!(self.ask.as_ref().unwrap(), "l").unwrap();
        let line = self.answers.next().expect("the oracle has stopped").unwrap();
        let bytes = |word: &str| word.as_bytes().chunks(2).map(|two| u8::from_str_radix(std::str::from_utf8(two).unwrap(), 16).unwrap()).collect();
        line.split_whitespace().map(bytes).collect()
    }
}

/// It stops when nothing more is asked.
impl Drop for Oracle {
    fn drop(&mut self) {
        self.ask = None;
        let _ = self.child.wait();
    }
}
