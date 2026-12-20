//! SDL itself, for the tests to ask what it makes of the same controllers. `tools/against-sdl` makes the programs.

use crate::Button;
#[cfg(target_os = "macos")]
use crate::devices::UsbId;
use crate::gamepad::{Battery, Connection, Finger, Info, Label, Light, Power, Sensed, Sensor};
use crate::mapping::guid::{Guid, crc16};
use crate::mapping::{Input, Mapping};
use crate::pads::{AXES, Pad};
use std::io::{BufRead, BufReader, Lines, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::Duration;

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
pub struct Dice {
    state: u64,
    /// How many reports were made with them.
    pub reports: u32,
}

impl Dice {
    pub const NEW: Dice = Dice { state: 0x9e37_79b9_7f4a_7c15, reports: 0 };

    pub fn roll(&mut self) -> u64 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        self.state >> 8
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

/// What a gamepad holds, if there is one.
pub type State = Option<Held>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Held {
    /// In SDL's order.
    pub buttons: Vec<Button>,
    pub axes: [i32; 6],
    pub battery: Battery,
    /// The fingers on its touchpads, by which touchpad's and which of its own each is.
    pub fingers: Vec<(u8, u8, Finger)>,
    /// What its sensors have felt since the last.
    pub felt: Vec<Sensed>,
}

/// SDL's sensors, by their numbers from 1.
const SENSORS: [Sensor; 6] = [
    Sensor::Accelerometer,
    Sensor::Gyroscope,
    Sensor::LeftAccelerometer,
    Sensor::LeftGyroscope,
    Sensor::RightAccelerometer,
    Sensor::RightGyroscope,
];

pub fn state(pad: &Pad) -> Held {
    let fingers = (0..2).flat_map(|touchpad| (0..2).map(move |finger| (touchpad, finger)));
    Held {
        buttons: BUTTONS.into_iter().filter(|button| pad.held(*button)).collect(),
        axes: AXES.map(|axis| (pad.axis(axis) * 32767.0).round() as i32),
        battery: pad.battery(),
        fingers: fingers.filter_map(|(touchpad, finger)| Some((touchpad, finger, pad.finger(touchpad, finger)?))).collect(),
        felt: Vec::new(),
    }
}

/// Whether two are the same, but for what SDL cuts off and this rounds.
pub fn same(sdl: &State, ours: &State) -> bool {
    match (sdl, ours) {
        (Some(sdl), Some(ours)) => {
            sdl.buttons == ours.buttons && sdl.axes.iter().zip(&ours.axes).all(|(sdl, ours)| sdl.abs_diff(*ours) <= 1) && sdl.same_besides(ours)
        }
        (None, None) => true,
        _ => false,
    }
}

impl Held {
    /// Whether the batteries and the fingers are the same.
    pub fn same_besides(&self, ours: &Held) -> bool {
        let fingers = |held: &Held| held.fingers.iter().map(|(touchpad, finger, _)| (*touchpad, *finger)).collect::<Vec<_>>();
        self.battery == ours.battery
            && fingers(self) == fingers(ours)
            && self.fingers.iter().zip(&ours.fingers).all(|((.., sdl), (.., ours))| near([sdl.x, sdl.y, sdl.pressure], [ours.x, ours.y, ours.pressure]))
    }

    /// What SDL's words for one say.
    fn read(line: &str) -> State {
        let mut words = line.split(' ');
        let held = u32::from_str_radix(words.next().filter(|held| *held != "-")?, 16).unwrap();
        let buttons = BUTTONS.into_iter().enumerate().filter(|(bit, _)| held >> bit & 1 != 0).map(|(_, button)| button).collect();
        let mut state = Held { buttons, axes: std::array::from_fn(|_| words.next().unwrap().parse().unwrap()), ..Held::default() };
        for word in words {
            let (kind, numbers) = word.split_at(1);
            let numbers: Vec<f64> = numbers.split(',').map(|number| number.parse().unwrap()).collect();
            let [a, b, c] = std::array::from_fn(|at| numbers.get(at + 1).copied().unwrap_or_default() as f32);
            match kind {
                "b" => {
                    let power = [Power::Unknown, Power::Battery, Power::Wired, Power::Charging, Power::Charged][numbers[0] as usize];
                    // (It says something of one that isn't there too.)
                    let percent = matches!(power, Power::Battery | Power::Charging | Power::Charged).then(|| numbers[1].min(100.0) as u8);
                    state.battery = Battery { power, percent };
                }
                "f" => state.fingers.push((numbers[0] as u8, numbers[1] as u8, Finger { x: b, y: c, pressure: numbers[4] as f32 })),
                "s" => {
                    let at = word.rsplit(',').next().unwrap().parse().unwrap();
                    state.felt.push(Sensed { sensor: SENSORS[numbers[0] as usize - 1], felt: [a, b, c], at: Duration::from_nanos(at) });
                }
                _ => panic!("{line}"),
            }
        }
        Some(state)
    }
}

/// Whether numbers are the same, but for the last digits.
pub fn near(sdl: [f32; 3], ours: [f32; 3]) -> bool {
    sdl.into_iter().zip(ours).all(|(sdl, ours)| (sdl - ours).abs() <= 1e-4 + sdl.abs() * 1e-4)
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

/// A line with a player's own mapping for a device with so many axes, buttons and hats: any of a gamepad's things is any
/// of the device's, each once.
pub fn players(id: Guid, [axes, buttons, hats]: [usize; 3], dice: &mut Dice) -> String {
    let buttons = (0..buttons).map(|button| format!("b{button}"));
    let hats = (0..hats).flat_map(|hat| [1, 2, 4, 8].map(|direction| format!("h{hat}.{direction}")));
    players_of(id, 0..axes, buttons.chain(hats).collect(), dice)
}

/// The same for one with these axes, and these buttons and directions of hats.
pub fn players_of(id: Guid, axes: impl IntoIterator<Item = usize>, mut has: Vec<String>, dice: &mut Dice) -> String {
    for axis in axes {
        match dice.below(4) {
            0 => has.extend([format!("+a{axis}"), format!("-a{axis}")]),
            1 => has.push(format!("a{axis}~")),
            _ => has.push(format!("a{axis}")),
        }
    }
    let mut gives: Vec<&str> = "a b x y back guide start leftstick rightstick leftshoulder rightshoulder dpup dpdown dpleft dpright misc1 misc2 misc3 \
        misc4 misc5 misc6 paddle1 paddle2 paddle3 paddle4 touchpad lefttrigger righttrigger"
        .split_whitespace()
        .collect();
    // (An axis is given whole, or one half of it.)
    gives.extend([["leftx", "+leftx"], ["lefty", "-lefty"], ["rightx", "-rightx"], ["righty", "+righty"]].map(|either| either[usize::from(dice.below(4) == 0)]));
    (1..gives.len()).rev().for_each(|at| gives.swap(at, dice.below(at + 1)));
    (1..has.len()).rev().for_each(|at| has.swap(at, dice.below(at + 1)));
    let binds: String = gives.into_iter().zip(has).map(|(gives, has)| format!("{gives}:{has},")).collect();
    let more = dice.one(&["", "", "type:ps4,", "face:bayx,", "type:switchpro,face:sony,", "hint:SDL_GAMECONTROLLER_USE_BUTTON_LABELS:=1,"]);
    format!("{},{},{binds}{more}", hex(id), dice.one(&["Mine", "*", "My, Pad"]).replace(',', ""))
}

fn hex(id: Guid) -> String {
    id.0.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What Steam says is behind its own gamepads, the first four of them.
pub const STEAMS: &str = "[slot 0]\nname=A Pad\nVID=0x054c\nPID=0x0ce6\ntype=ps5\n[slot 1]\nname=Another\nVID=1406\nPID=8201\ntype=switchpro\nhandle=0x1234567890\n\
    [slot 2]\nname=The Third\nVID=0x045e\nPID=0x02ea\ntype=xboxone\nhandle=7\n[slot 3]\nname=Two Halves\nVID=0x057e\nPID=0x2008\ntype=joyconpair\n";

/// The same in a file, for `SteamVirtualGamepadInfo`.
pub fn steams_file() -> PathBuf {
    let file = std::env::temp_dir().join(format!("anypad-steams-{}", std::process::id()));
    std::fs::write(&file, STEAMS).unwrap();
    file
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

    /// Whether something else is the same, which isn't a state.
    pub fn also<T: PartialEq + std::fmt::Debug>(&mut self, when: impl FnOnce() -> String, sdl: T, ours: T) -> bool {
        let same = sdl == ours;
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
        About { guid: info.guid, id: (info.vendor, info.product), pad_type: info.pad_type.name().into(), name: info.name.clone() }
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
    pub fn given() -> Oracle {
        Oracle::new(&mut Command::new(std::env::var("ANYPAD_ORACLE").expect("ANYPAD_ORACLE is the program with SDL")))
    }

    /// The same, with a player's own mappings in its environment.
    #[cfg(not(target_os = "linux"))]
    pub fn with(mappings: &str) -> Oracle {
        Oracle::new(Command::new(std::env::var("ANYPAD_ORACLE").unwrap()).env("SDL_GAMECONTROLLERCONFIG", mappings))
    }

    pub fn new(program: &mut Command) -> Oracle {
        // (SDL has one against twelve buttons, which it reads all the same.)
        let mut child = program.env("SDL_ASSERT", "ignore").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (ask, answers) = (child.stdin.take(), child.stdout.take().unwrap());
        Oracle { child, ask, answers: BufReader::new(answers).lines() }
    }

    pub fn answer(&mut self) -> State {
        Held::read(&self.line())
    }

    fn line(&mut self) -> String {
        self.answers.next().expect("the oracle has stopped").unwrap()
    }

    pub fn ask(&mut self, line: &str) -> State {
        Held::read(&self.say(line))
    }

    /// Tell it something, and have its answer as it is.
    pub fn say(&mut self, line: &str) -> String {
        writeln!(self.ask.as_ref().unwrap(), "{line}").unwrap();
        self.line()
    }

    /// What SDL says the gamepad is: its id for mappings, its vendor and product, its type and its name.
    #[cfg(target_os = "macos")]
    pub fn about(&mut self) -> About {
        let line = self.say("about");
        let fields: Vec<&str> = line.split('\t').collect();
        let [guid, vendor, product, pad_type, name] = fields[..] else { panic!("{line}") };
        let number = |text| u16::from_str_radix(text, 16).unwrap();
        About { guid: Guid::parse(guid), id: (number(vendor), number(product)), pad_type: pad_type.into(), name: name.into() }
    }

}

/// All that SDL says a gamepad is, as it says it (tools/against-sdl/state.h).
pub fn in_words(info: &Info) -> String {
    let bit = |has: bool| if has { '1' } else { '0' };
    let can = [info.rumble, info.trigger_rumble, info.light == Light::White, info.light == Light::Color, info.player_light].map(bit);
    let connection = match info.connection {
        Connection::Unknown => 0,
        Connection::Wired => 1,
        Connection::Wireless => 2,
    };
    let sensors = SENSORS.into_iter().zip(1..).filter_map(|(sensor, number)| {
        let rate = info.sensors.iter().find(|has| has.sensor == sensor)?.rate;
        Some(format!("{number}:{rate:.1} "))
    });
    let bits = |has: &mut dyn Iterator<Item = bool>| has.enumerate().fold(0, |all, (at, has)| all | u32::from(has) << at);
    let labels = [Button::South, Button::East, Button::West, Button::North].map(|button| match info.label(button).unwrap() {
        Label::A => "1 ",
        Label::B => "2 ",
        Label::X => "3 ",
        Label::Y => "4 ",
        Label::Cross => "5 ",
        Label::Circle => "6 ",
        Label::Square => "7 ",
        Label::Triangle => "8 ",
    });
    [
        info.name.clone(),
        info.pad_type.name().into(),
        format!("{:x}\t{:x}\t{:x}\t{:x}", info.vendor, info.product, info.version, info.firmware),
        hex(info.guid),
        info.serial.clone().unwrap_or_default(),
        connection.to_string(),
        can.into_iter().collect(),
        info.touchpads.iter().map(|fingers| format!("{fingers} ")).collect(),
        sensors.collect(),
        format!("{:x}", bits(&mut BUTTONS.iter().map(|button| info.buttons.contains(button)))),
        format!("{:x}", bits(&mut AXES.iter().map(|axis| info.axes.contains(axis)))),
        labels.concat(),
        format!("{:x}", info.steam_handle.unwrap_or_default()),
        // (It is the only one there.)
        info.player.unwrap_or_default().to_string(),
    ]
    .join("\t")
}

/// It stops when nothing more is asked.
impl Drop for Oracle {
    fn drop(&mut self) {
        self.ask = None;
        let _ = self.child.wait();
    }
}
