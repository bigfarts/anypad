//! SDL itself, for the tests to ask what it makes of the same controllers. `tools/against-sdl` makes the programs.

use crate::platform::pads::{AXES, Pad};
use crate::Button;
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

    pub fn bytes(&mut self, length: usize) -> Vec<u8> {
        (0..length).map(|_| self.roll() as u8).collect()
    }
}

/// What a gamepad holds, if there is one: its buttons in SDL's order, and its axes.
pub type State = Option<(Vec<Button>, [i32; 6])>;

pub fn state(pad: &Pad) -> (Vec<Button>, [i32; 6]) {
    (BUTTONS.into_iter().filter(|button| pad.held(*button)).collect(), AXES.map(|axis| (pad.axis(axis) * 32767.0).round() as i32))
}

/// A program with SDL in it. It says what SDL's gamepad holds after everything it is told.
pub struct Oracle {
    child: Child,
    ask: Option<ChildStdin>,
    answers: Lines<BufReader<ChildStdout>>,
}

impl Oracle {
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
}

/// It stops when nothing more is asked.
impl Drop for Oracle {
    fn drop(&mut self) {
        self.ask = None;
        let _ = self.child.wait();
    }
}
