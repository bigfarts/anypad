//! The Switch's controllers, the old consoles' controllers made for it, and the many made like them.

use super::controller::{EVER, Heard};
use super::{Controller, Gone, Listed, Kind, STICKS, TRIGGERS, address, bytes, dpad, press, stick, sticks, trigger_buttons, twelves};
use crate::devices::{self, PadType, lists};
use crate::devices::ids::*;
use crate::gamepad::{Ask, Connection, Info, Sensed, Sensor, SensorInfo};
use crate::pads::Pad;
use crate::{Axis, Button};
use std::time::Duration;

pub(super) const SWITCH: Kind = Kind { may_be, run };

fn may_be(info: &Listed, pad_type: PadType) -> bool {
    match info.id {
        // (The Switch 2's speaks another protocol.)
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_PRO) => false,
        (
            VENDOR_NINTENDO,
            PRODUCT_NINTENDO_SWITCH_JOYCON_LEFT
            | PRODUCT_NINTENDO_SWITCH_JOYCON_RIGHT
            | PRODUCT_NINTENDO_SWITCH_JOYCON_GRIP
            | PRODUCT_NINTENDO_N64_CONTROLLER
            | PRODUCT_NINTENDO_SEGA_GENESIS_CONTROLLER
            | PRODUCT_NINTENDO_SNES_CONTROLLER,
        ) => true,
        // (Over USB it only charges, and has this name there and another over Bluetooth.)
        _ => pad_type == PadType::SwitchPro && info.name() != "HORI Wireless Switch Pad",
    }
}

/// Which Joy-Con one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    Left,
    Right,
}

impl Half {
    /// What one holds that is a gamepad by itself, held on its side.
    pub fn sideways(self, pad: &Pad) -> Pad {
        use Button::*;
        let (buttons, sticks, trigger) = match self {
            Half::Left => (
                [
                    (DPadLeft, South),
                    (DPadDown, East),
                    (DPadUp, West),
                    (DPadRight, North),
                    (Back, Start),
                    (Misc1, Guide),
                    (LeftStick, LeftStick),
                    (LeftPaddle1, LeftShoulder),
                    (LeftPaddle2, RightShoulder),
                    (LeftShoulder, LeftPaddle1),
                ],
                [pad.axis(Axis::LeftY), -pad.axis(Axis::LeftX)],
                (Axis::TriggerLeft, LeftPaddle2),
            ),
            Half::Right => (
                [
                    (East, South),
                    (North, East),
                    (South, West),
                    (West, North),
                    (Start, Start),
                    (Guide, Guide),
                    (RightStick, LeftStick),
                    (RightPaddle2, LeftShoulder),
                    (RightPaddle1, RightShoulder),
                    (RightShoulder, RightPaddle1),
                ],
                [-pad.axis(Axis::RightY), pad.axis(Axis::RightX)],
                (Axis::TriggerRight, RightPaddle2),
            ),
        };
        let mut turned = Pad::default();
        buttons.into_iter().for_each(|(upright, sideways)| turned.set(sideways, pad.held(upright)));
        turned.set(trigger.1, pad.axis(trigger.0) > 0.0);
        // (The C button of a Switch 2's right one.)
        turned.set(Misc2, pad.held(Misc2));
        turned.set_axis(Axis::LeftX, sticks[0]);
        turned.set_axis(Axis::LeftY, sticks[1]);
        turned
    }
}

/// How each half feels what it feels as a part of the pair, or held on its side.
impl Half {
    /// What one feels held on its side: it is turned as it is.
    pub fn felt_sideways(self, sensed: Sensed) -> Sensed {
        let [x, y, z] = sensed.felt;
        Sensed { felt: match self { Half::Left => [z, y, -x], Half::Right => [-z, y, x] }, ..sensed }
    }

    /// What one feels as a part of a pair, which has sensors for each half. Those of the whole are the right one's.
    pub fn felt_of_two(self, sensed: Sensed) -> Vec<Sensed> {
        let own = Sensed { sensor: self.sensor(sensed.sensor), ..sensed };
        if self == Half::Left { vec![own] } else { vec![sensed, own] }
    }

    /// Which of a pair's sensors one of its own is.
    fn sensor(self, sensor: Sensor) -> Sensor {
        match (self, sensor) {
            (Half::Left, Sensor::Accelerometer) => Sensor::LeftAccelerometer,
            (Half::Left, Sensor::Gyroscope) => Sensor::LeftGyroscope,
            (Half::Right, Sensor::Accelerometer) => Sensor::RightAccelerometer,
            (Half::Right, Sensor::Gyroscope) => Sensor::RightGyroscope,
            (_, sensor) => sensor,
        }
    }

    /// What one is that is a gamepad by itself, by what it is as a half.
    pub fn alone(self, info: &Info) -> Info {
        use Button::*;
        let own = match self {
            Half::Left => [LeftPaddle1, LeftPaddle2],
            Half::Right => [RightPaddle1, RightPaddle2],
        };
        let shared = [South, East, West, North, Guide, Start, LeftStick, LeftShoulder, RightShoulder];
        let mut buttons = [&shared[..], &own].concat();
        buttons.extend(info.buttons.iter().filter(|button| **button == Misc2));
        Info { buttons, axes: vec![Axis::LeftX, Axis::LeftY], ..info.clone() }
    }

    /// What two are together.
    pub fn both(left: &Info, right: &Info) -> Info {
        let of = |half: Half, info: &Info| info.sensors.iter().map(|about| SensorInfo { sensor: half.sensor(about.sensor), ..*about }).collect::<Vec<_>>();
        let bluetooth = [left, right].iter().any(|info| info.connection == Connection::Wireless);
        let second = matches!(left.product, PRODUCT_NINTENDO_SWITCH2_JOYCON_LEFT);
        let product = if second { PRODUCT_NINTENDO_SWITCH2_JOYCON_PAIR } else { PRODUCT_NINTENDO_SWITCH_JOYCON_PAIR };
        let listed = Listed { id: (VENDOR_NINTENDO, product), bluetooth, maker: "Nintendo".into(), product: "Switch Joy-Con (L/R)".into(), ..Listed::default() };
        let serials: Vec<&str> = [left, right].into_iter().filter_map(|info| info.serial.as_deref()).collect();
        Info {
            buttons: [&left.buttons[..], &right.buttons].concat(),
            axes: [&left.axes[..], &right.axes].concat(),
            sensors: [right.sensors.clone(), of(Half::Left, left), of(Half::Right, right)].concat(),
            serial: (!serials.is_empty()).then(|| serials.join(",")),
            rumble: left.rumble || right.rumble,
            light: right.light,
            player_light: left.player_light || right.player_light,
            ..listed.info(PadType::JoyConPair)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Model {
    Pro,
    JoyCon(Half),
    /// The Famicom's, whose second has no Start and Select.
    Famicom(Half),
    Nes,
    Snes,
    N64,
    Genesis,
    /// A GameCube controller's buttons on another maker's pad.
    GameCube,
}

impl Model {
    /// What it is by the number it says, if it says one.
    fn of(info: &Listed, said: Option<u8>) -> Model {
        match (said.unwrap_or(0), info.id) {
            // (The grip says so for a side with none in it.)
            (0, (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_GRIP)) if said.is_some() => {
                Model::JoyCon(if info.interface == Some(1) { Half::Left } else { Half::Right })
            }
            (0, (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_LEFT)) | (1, _) => Model::JoyCon(Half::Left),
            (0, (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_RIGHT)) | (2, _) => Model::JoyCon(Half::Right),
            // (Over USB it says it is a Pro Controller.)
            (3, (_, PRODUCT_NINTENDO_N64_CONTROLLER)) => Model::N64,
            (7, _) => Model::Famicom(Half::Left),
            (8, _) => Model::Famicom(Half::Right),
            (9 | 10, _) => Model::Nes,
            (11, _) => Model::Snes,
            (12, _) => Model::N64,
            (13, _) => Model::Genesis,
            _ => Model::Pro,
        }
    }

    /// What it holds, of all a report has a place for. The old consoles' have their buttons in a Pro Controller's
    /// places by their letters, so those are moved to where they are.
    fn own(self, all: &Pad) -> Pad {
        use Button::*;
        const A_AND_B: [(Button, Button); 2] = [(East, South), (South, East)];
        let mut pad = Pad::default();
        let mut own = |buttons: &[Button], moved: &[(Button, Button)], axes: &[&[Axis]]| {
            buttons.iter().for_each(|button| pad.set(*button, all.held(*button)));
            moved.iter().for_each(|(from, to)| pad.set(*to, all.held(*from)));
            axes.iter().copied().flatten().for_each(|axis| pad.set_axis(*axis, all.axis(*axis)));
        };
        if self != Model::JoyCon(Half::Right) {
            own(&[DPadUp, DPadDown, DPadLeft, DPadRight], &[], &[]);
        }
        match self {
            Model::Pro => {
                own(&[South, East, West, North, Back, Start, Guide, LeftStick, RightStick], &[], &[&STICKS, &TRIGGERS]);
                own(&[LeftShoulder, RightShoulder, Misc1], &[], &[]);
            }
            Model::JoyCon(Half::Left) => {
                own(&[Back, LeftStick, LeftShoulder, Misc1, LeftPaddle1, LeftPaddle2], &[], &[&[Axis::LeftX, Axis::LeftY, Axis::TriggerLeft]]);
            }
            Model::JoyCon(Half::Right) => {
                own(&[South, East, West, North, Start, Guide], &[], &[&[Axis::RightX, Axis::RightY, Axis::TriggerRight]]);
                own(&[RightStick, RightShoulder, RightPaddle1, RightPaddle2], &[], &[]);
            }
            Model::Famicom(Half::Left) | Model::Nes => own(&[Back, Start, LeftShoulder, RightShoulder], &A_AND_B, &[]),
            Model::Famicom(Half::Right) => own(&[LeftShoulder, RightShoulder], &A_AND_B, &[]),
            Model::Snes => own(&[South, East, West, North, Back, Start, LeftShoulder, RightShoulder], &[], &[&TRIGGERS]),
            Model::N64 => {
                own(&[North, Start, Guide, LeftShoulder, RightShoulder, Misc1], &A_AND_B, &[&[Axis::LeftX, Axis::LeftY, Axis::TriggerLeft]]);
                // (The yellow buttons: three are these, and the fourth is a Pro Controller's trigger.)
                own(&[], &[(West, Back), (Back, Misc2)], &[]);
                pad.set(West, all.axis(Axis::TriggerRight) > 0.0);
                pad.set_axis(Axis::TriggerRight, f32::from(all.held(LeftStick)));
            }
            Model::Genesis => {
                own(&[Start, Guide, LeftShoulder, RightShoulder, Misc1], &A_AND_B, &[&[Axis::TriggerRight]]);
                own(&[], &[(North, West), (West, North)], &[]);
            }
            Model::GameCube => {
                own(&[Back, Start, Guide, LeftStick, RightStick, LeftShoulder, RightShoulder, Misc1], &[], &[&STICKS, &TRIGGERS]);
                own(&[], &[(East, South), (South, West), (West, North), (North, East)], &[]);
            }
        }
        pad
    }
}

/// Where one axis of a stick has been found to go. It grows if the stick goes further.
#[derive(Clone, Copy)]
struct Range {
    middle: i32,
    below: i32,
    above: i32,
}

impl Range {
    /// One for the reports with fewer numbers, which every controller fills the same.
    const PLAIN: Range = Range { middle: 0x8000, below: 0x4000, above: 0x3fff };

    /// From what its maker, or its owner, found. All ones is nothing.
    fn found([middle, below, above]: [u16; 3]) -> Range {
        let most = |found: u16, none: i32| if found == 0xfff { none } else { i32::from(found) };
        let part = |length: i32| (length as f32 * 0.7) as i32;
        let middle = most(middle, 2048);
        Range { middle, below: part(most(below, part(middle))), above: part(most(above, part(middle))) }
    }

    fn at(&mut self, place: u16) -> f32 {
        let from_middle = i32::from(place) - self.middle;
        let end = if from_middle < 0 { &mut self.below } else { &mut self.above };
        *end = (*end).max(from_middle.abs());
        if from_middle == 0 { 0.0 } else { from_middle as f32 / *end as f32 }
    }
}

/// The four lights for each player, as the console has them.
pub(super) const PLAYERS: [u8; 8] = [0x1, 0x3, 0x7, 0xf, 0x9, 0x5, 0xd, 0x6];

/// Which of them are on for one.
pub(super) fn lights(player: u8) -> u8 {
    PLAYERS[usize::from(player) % PLAYERS.len()]
}

/// The kinds of reports with what it holds.
const WHOLE: u8 = 0x30;
const WHOLE_AND_MORE: u8 = 0x31;
const SIMPLE: u8 = 0x3f;

// Commands:
const WHO: u8 = 0x02;
const REPORTS: u8 = 0x03;
const STORED: u8 = 0x10;
const LIGHTS: u8 = 0x30;

/// A command that USB has and Bluetooth hasn't, to send reports over it.
const USE_USB: [u8; 2] = [0x80, 4];

fn run(controller: &mut Controller) -> Result<(), Gone> {
    let id = controller.listed.id;
    let input_only = devices::kind(id) == devices::Kind::SwitchInputOnly;
    let (mut serial, mut simple, mut count) = (None, false, 0);
    let mut reports = Reports {
        model: if lists::GAMECUBE.contains(&id) { Model::GameCube } else { Model::Pro },
        input_only,
        ranges: [Range::PLAIN; 4],
        plain: [Range::PLAIN; 4],
        whole: false,
    };
    if !input_only {
        let Some(found) = set_up(controller) else { return Ok(()) };
        (serial, reports.ranges, simple, count) = (found.serial, found.ranges, found.simple, found.count);
        if reports.model != Model::GameCube {
            reports.model = found.model;
        }
    }
    let info = controller.info();
    controller.found_half(Info { serial: serial.or(info.serial.clone()), ..info }, if let Model::JoyCon(half) = reports.model { Some(half) } else { None });
    controller.holds(Pad::default());
    let _changed = simple.then(|| controller.changed());
    let gone = read(controller, &mut reports, &mut count);
    if simple && !controller.wanted() {
        // Others may only know the reports it started with.
        let _ = Talk::to(controller, &mut count).tell(REPORTS, &[SIMPLE]);
    }
    gone
}

fn read(controller: &mut Controller, reports: &mut Reports, count: &mut u8) -> Result<(), Gone> {
    let (id, bluetooth, input_only) = (controller.listed.id, controller.listed.bluetooth, reports.input_only);
    loop {
        // How long it may say nothing at all. (With simple reports it says only what changes.)
        let quiet = match (bluetooth, reports.whole) {
            _ if input_only => EVER,
            (true, true) => Duration::from_secs(3),
            (true, false) => EVER,
            (false, _) if id == (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_GRIP) => EVER,
            (false, _) => Duration::from_millis(100),
        };
        match controller.attend(quiet, |report, _| Some(reports.held(report)))? {
            Heard::Said(Some(pad)) => controller.holds(pad),
            Heard::Asked(_, Ask::Player(Some(player))) if !input_only => {
                Talk::to(controller, count).command(LIGHTS, &[lights(player)]);
            }
            Heard::Said(None) | Heard::Asked(..) | Heard::Time => {}
            Heard::Nothing if bluetooth => controller.away(),
            // (Steam may have stopped it.)
            Heard::Nothing => drop(send(controller, &USE_USB)),
        }
    }
}

/// What is found of a controller before it is read.
struct Found {
    model: Model,
    serial: Option<String>,
    ranges: [Range; 4],
    /// Whether it had simple reports, as far as is known.
    simple: bool,
    /// How many commands it has been sent.
    count: u8,
}

fn set_up(controller: &mut Controller) -> Option<Found> {
    let info = controller.listed.clone();
    let mut count = 0;
    let mut talk = Talk::to(controller, &mut count);
    let who = talk.who();
    let model = Model::of(&info, who.map(|(model, _)| model));
    if cfg!(target_os = "macos") {
        // (macOS has things to ask it too.)
        talk.hear(Duration::from_millis(250), |_| false);
    }
    if !info.bluetooth {
        talk.plug()?;
    }
    let ranges = talk.ranges()?;
    // Over Bluetooth it starts with the simple reports, where a Joy-Con's stick is a d-pad.
    let kind = if talk.sent == Some(WHOLE_AND_MORE) { WHOLE_AND_MORE } else { WHOLE };
    let simple = matches!(talk.sent, None | Some(SIMPLE));
    talk.command(REPORTS, &[kind]);
    if !info.bluetooth {
        send(talk.controller, &USE_USB).ok()?;
    }
    Some(Found { model, serial: who.map(|(_, serial)| address(serial)), ranges, simple, count })
}

/// What is asked of a controller, mostly before it is read.
struct Talk<'a, 'b> {
    controller: &'a mut Controller<'b>,
    /// How often to ask before it must have no answer.
    tries: usize,
    /// What its motors do, which goes with every command.
    still: [u8; 4],
    /// How many commands it has been sent, up to 16.
    count: &'a mut u8,
    /// The kind of reports it sent by itself, if it did.
    sent: Option<u8>,
}

impl<'a, 'b> Talk<'a, 'b> {
    fn to(controller: &'a mut Controller<'b>, count: &'a mut u8) -> Talk<'a, 'b> {
        let id = controller.listed.id;
        Talk {
            controller,
            tries: if id == (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_GRIP) { 20 } else { 5 },
            // (Each is stillness to all but a few, which take one for noise or don't start with the other.)
            still: if id == (VENDOR_NINTENDO, PRODUCT_NINTENDO_N64_CONTROLLER) { [0x00, 0x00, 0x01, 0x40] } else { [0x00, 0x01, 0x40, 0x40] },
            count,
            sent: None,
        }
    }

    /// Wait for a report that is wanted, for so long at most. (If the controller has gone, sending the next command
    /// fails.)
    fn hear(&mut self, wait: Duration, wanted: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
        let sent = &mut self.sent;
        let heard = |report: &[u8]| {
            if let Some(kind @ (WHOLE | WHOLE_AND_MORE | SIMPLE)) = report.first().copied() {
                sent.get_or_insert(kind);
            }
            wanted(report).then(|| report.to_vec())
        };
        self.controller.hear(wait, heard).ok().flatten()
    }

    /// Send a command till it is answered.
    fn ask(&mut self, send: impl Fn(&mut Self) -> std::io::Result<()>, answers: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
        for _ in 0..self.tries {
            send(self).ok()?;
            // (An answer takes about 30 ms.)
            if let Some(answer) = self.hear(Duration::from_millis(100), &answers) {
                return Some(answer);
            }
        }
        None
    }

    /// A command of USB's.
    fn ask_usb(&mut self, command: u8) -> Option<Vec<u8>> {
        self.ask(|talk| send(talk.controller, &[0x80, command]), |report| report.starts_with(&[0x81, command]))
    }

    /// Send a command, whatever the answer is.
    fn tell(&mut self, command: u8, with: &[u8]) -> std::io::Result<()> {
        let report = [&[0x01, *self.count], &self.still[..], &self.still, &[command], with].concat();
        *self.count = (*self.count + 1) % 16;
        send(self.controller, &report)
    }

    fn command(&mut self, command: u8, with: &[u8]) -> Option<Vec<u8>> {
        self.ask(
            |talk| talk.tell(command, with),
            |report| {
                // (Where it is asked for something stored, the answer says what again.)
                let stored = command != STORED || report.get(15..).is_some_and(|report| report.starts_with(with));
                matches!(report, [0x21, ..]) && report.get(13).is_some_and(|says| says & 0x80 != 0) && report.get(14) == Some(&command) && stored
            },
        )
    }

    /// The number of what it is, and its address.
    fn who(&mut self) -> Option<(u8, [u8; 6])> {
        if self.controller.listed.bluetooth {
            let answer = self.command(WHO, &[])?;
            Some((*answer.get(17)?, bytes(&answer, 19)?))
        } else {
            let answer = self.ask_usb(0x01)?;
            let mut address: [u8; 6] = bytes(&answer, 4)?;
            address.reverse();
            Some((answer[3], address))
        }
    }

    /// Have it listen to commands over USB.
    fn plug(&mut self) -> Option<()> {
        self.ask_usb(0x02)?;
        // (Some have no answer to these, and work.)
        self.ask_usb(0x03);
        self.ask_usb(0x02);
        send(self.controller, &USE_USB).ok()
    }

    fn stored<const N: usize>(&mut self, at: u16) -> Option<[u8; N]> {
        let [low, high] = at.to_le_bytes();
        bytes(&self.command(STORED, &[low, high, 0, 0, N as u8])?, 20)
    }

    /// Where its sticks go, by its owner if they have set that and by its maker if not.
    fn ranges(&mut self) -> Option<[Range; 4]> {
        // Two sticks, each after the two bytes that say it is set.
        let set: Option<[u8; 22]> = self.stored(0x8010);
        let owners = |at: usize| set.filter(|set| set[at..at + 2] == [0xb2, 0xa1]).and_then(|set| bytes(&set, at + 2));
        let (left, right): ([u8; 9], [u8; 9]) = match (owners(0), owners(11)) {
            (Some(left), Some(right)) => (left, right),
            (left, right) => {
                let made: [u8; 18] = self.stored(0x603d)?;
                (left.or(bytes(&made, 0))?, right.or(bytes(&made, 9))?)
            }
        };
        // (Each has them in an order of its own.)
        let [above_x, above_y, x, y, below_x, below_y] = twelves(&left);
        let left = [[x, below_x, above_x], [y, below_y, above_y]];
        let [x, y, below_x, below_y, above_x, above_y] = twelves(&right);
        let right = [[x, below_x, above_x], [y, below_y, above_y]];
        Some([left[0], left[1], right[0], right[1]].map(Range::found))
    }
}

/// Send a command, which is as long as every other.
fn send(controller: &mut Controller, command: &[u8]) -> std::io::Result<()> {
    let mut report = command.to_vec();
    report.resize(if controller.listed.bluetooth { 49 } else { 64 }, 0);
    controller.write(&report)
}

/// What a controller's reports are read by.
struct Reports {
    model: Model,
    /// Whether it says what it holds and no more, and listens to nothing.
    input_only: bool,
    ranges: [Range; 4],
    plain: [Range; 4],
    /// Whether the last was a whole one.
    whole: bool,
}

impl Reports {
    fn held(&mut self, report: &[u8]) -> Option<Pad> {
        let pad = match report {
            _ if self.input_only => {
                let [first, second, around, places @ ..] = bytes::<7>(report, 0)?;
                let mut pad = common(first, second, around, [0x02, 0x04, 0x01, 0x08]);
                sticks(&mut pad, places.map(stick));
                pad
            }
            [kind @ (WHOLE | WHOLE_AND_MORE | SIMPLE), state @ ..] => {
                self.whole = *kind != SIMPLE;
                if self.whole { self.whole(state)? } else { self.simple(state)? }
            }
            _ => return None,
        };
        Some(self.model.own(&pad))
    }

    fn whole(&mut self, state: &[u8]) -> Option<Pad> {
        use Button::*;
        let [right, middle, left]: [u8; 3] = bytes(state, 2)?;
        let places: [u16; 4] = twelves(&bytes::<6>(state, 5)?);
        let mut pad = Pad::default();
        press(&mut pad, right, &[(0x01, West), (0x02, North), (0x04, South), (0x08, East), (0x10, RightPaddle1), (0x20, RightPaddle2), (0x40, RightShoulder)]);
        press(&mut pad, middle, &[(0x01, Back), (0x02, Start), (0x04, RightStick), (0x08, LeftStick), (0x10, Guide), (0x20, Misc1)]);
        press(&mut pad, left, &[(0x01, DPadDown), (0x02, DPadUp), (0x04, DPadRight), (0x08, DPadLeft), (0x10, LeftPaddle2), (0x20, LeftPaddle1), (0x40, LeftShoulder)]);
        trigger_buttons(&mut pad, [left & 0x80 != 0, right & 0x80 != 0]);
        // (Here up is more.)
        for (((axis, way), range), place) in STICKS.into_iter().zip([1.0, -1.0, 1.0, -1.0]).zip(&mut self.ranges).zip(places) {
            pad.set_axis(axis, way * range.at(place));
        }
        Some(pad)
    }

    fn simple(&mut self, state: &[u8]) -> Option<Pad> {
        let [first, second, around, places @ ..] = bytes::<11>(state, 0)?;
        if let Model::JoyCon(half) = self.model {
            return Some(half.simple([first, second], around));
        }
        let mut pad = common(first, second, around, [0x01, 0x02, 0x04, 0x08]);
        if second & 0x80 != 0 {
            pad.set_axis(Axis::TriggerRight, 1.0);
        }
        for ((axis, range), place) in STICKS.into_iter().zip(&mut self.plain).zip(places.as_chunks().0) {
            pad.set_axis(axis, range.at(u16::from_le_bytes(*place)));
        }
        Some(pad)
    }
}

/// What the simple reports and the input-only controllers' share. `round` is the bits of the buttons from the south
/// one on, as [`Button`] has them.
fn common(first: u8, second: u8, around: u8, [south, east, west, north]: [u8; 4]) -> Pad {
    use Button::*;
    let mut pad = Pad::default();
    press(&mut pad, first, &[(south, South), (east, East), (west, West), (north, North), (0x10, LeftShoulder), (0x20, RightShoulder)]);
    trigger_buttons(&mut pad, [first & 0x40 != 0, first & 0x80 != 0]);
    press(&mut pad, second, &[(0x01, Back), (0x02, Start), (0x04, LeftStick), (0x08, RightStick), (0x10, Guide), (0x20, Misc1)]);
    dpad(&mut pad, around);
    pad
}

impl Half {
    /// A Joy-Con's simple report, which has it on its side, as it is upright.
    fn simple(self, [first, second]: [u8; 2], around: u8) -> Pad {
        use Button::*;
        let mut pad = Pad::default();
        match self {
            Half::Left => {
                press(&mut pad, first, &[(0x01, DPadLeft), (0x02, DPadDown), (0x04, DPadUp), (0x08, DPadRight), (0x10, LeftPaddle1), (0x20, LeftPaddle2)]);
                press(&mut pad, second, &[(0x01, Back), (0x04, LeftStick), (0x20, Misc1), (0x40, LeftShoulder)]);
            }
            Half::Right => {
                press(&mut pad, first, &[(0x01, East), (0x02, North), (0x04, South), (0x08, West), (0x10, RightPaddle2), (0x20, RightPaddle1)]);
                press(&mut pad, second, &[(0x02, Start), (0x08, RightStick), (0x10, Guide), (0x40, RightShoulder)]);
            }
        }
        let along = match around {
            7 | 0 | 1 => 1.0,
            3..=5 => -1.0,
            _ => 0.0,
        };
        let across = match around {
            1..=3 => 1.0,
            5..=7 => -1.0,
            _ => 0.0,
        };
        let (x, y, trigger, way) = match self {
            Half::Left => (Axis::LeftX, Axis::LeftY, Axis::TriggerLeft, 1.0),
            Half::Right => (Axis::RightX, Axis::RightY, Axis::TriggerRight, -1.0),
        };
        pad.set_axis(x, way * along);
        pad.set_axis(y, way * across);
        pad.set_axis(trigger, f32::from(second >> 7));
        pad
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::controller::bench::{Bench, Script};
    use super::super::tests::buttons;
    use super::*;

    fn pro() -> Listed {
        Listed { id: (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_PRO), bluetooth: true, ..Listed::default() }
    }

    /// The answers of a controller that says it is a `model`, whose sticks go 1000 each way from 2000.
    pub fn answers(model: u8) -> Vec<(String, Vec<u8>)> {
        let answer = |command: u8, with: &[u8]| [&[0x21][..], &[0; 12], &[0x80, command], with].concat();
        let any = "..".repeat(9);
        let sticks = [pack([1000, 1000, 2000, 2000, 1000, 1000]), pack([2000, 2000, 1000, 1000, 1000, 1000])].concat();
        vec![
            // Over USB:
            ("8001".into(), vec![0x81, 1, 0, model, 6, 5, 4, 3, 2, 1]),
            ("8002".into(), vec![0x81, 2]),
            ("8003".into(), vec![0x81, 3]),
            // Over either, the first of which is for Bluetooth alone:
            (format!("01{any}02"), answer(0x02, &[4, 0, model, 2, 1, 2, 3, 4, 5, 6])),
            (format!("01{any}103d600000"), answer(0x10, &[&[0x3d, 0x60, 0, 0, 18], &sticks[..]].concat())),
            (format!("01{any}03"), answer(0x03, &[])),
        ]
    }

    /// The answer of one whose owner has set how far its left stick goes, or both.
    pub fn owners(both: bool) -> (String, Vec<u8>) {
        let left = [vec![0xb2, 0xa1], pack([700, 800, 1900, 2100, 900, 600])].concat();
        let right = if both { [vec![0xb2, 0xa1], pack([1900, 2100, 900, 600, 700, 800])].concat() } else { vec![0xff; 11] };
        let answer = [&[0x21][..], &[0; 12], &[0x80, 0x10, 0x10, 0x80, 0, 0, 22], &left, &right].concat();
        (format!("01{}1010800000", "..".repeat(9)), answer)
    }

    /// A whole report with the sticks at these numbers.
    fn whole(buttons: [u8; 3], [left_x, left_y, right_x, right_y]: [u16; 4]) -> Vec<u8> {
        let stick = |x: u16, y: u16| [x as u8, (x >> 8 | (y & 15) << 4) as u8, (y >> 4) as u8];
        [&[WHOLE, 0, 0][..], &buttons, &stick(left_x, left_y), &stick(right_x, right_y), &[0; 37]].concat()
    }

    pub fn pack(numbers: [u16; 6]) -> Vec<u8> {
        numbers.chunks(2).flat_map(|two| [two[0] as u8, (two[0] >> 8 | (two[1] & 15) << 4) as u8, (two[1] >> 4) as u8]).collect()
    }

    #[test]
    fn a_pro_controller_is_set_up_and_read() {
        let mut script = Script { answers: answers(3), ..Script::default() };
        script.answers.retain(|(asked, _)| !asked.ends_with("03"));
        let mut bench = Bench::new(pro(), script, &[]);
        assert_eq!(bench.found, Some(("010203040506".into(), None)));
        assert!(bench.written.iter().any(|said| said[10..12] == [0x03, WHOLE]), "asked for whole reports");
        // A and ZR, Minus, up and ZL, the left stick half right and the right one all the way up.
        let pad = bench.says(&whole([0x88, 0x01, 0x82], [2350, 2000, 2000, 3000])).unwrap();
        assert_eq!(buttons(&pad), [Button::East, Button::Back, Button::DPadUp]);
        let axes = [Axis::LeftX, Axis::LeftY, Axis::RightY, Axis::TriggerLeft, Axis::TriggerRight].map(|axis| pad.axis(axis));
        assert_eq!(axes, [0.5, 0.0, -1.0, 1.0, 1.0]);
    }

    /// Where the owner has set one stick, it goes as they say and the other as its maker does. (SDL takes its maker's
    /// word for both then.)
    #[test]
    fn a_stick_set_by_its_owner_is_kept() {
        let mut script = Script { answers: answers(3), ..Script::default() };
        script.answers.push(owners(false));
        let pad = Bench::new(pro(), script, &[]).says(&whole([0; 3], [2145, 2100, 2350, 2000])).unwrap();
        assert_eq!(STICKS.map(|axis| pad.axis(axis)), [0.5, 0.0, 0.5, 0.0]);
    }

    /// It shows whose it is, and has its simple reports back when nobody wants it any more.
    #[test]
    fn it_is_lit_and_put_back() {
        let mut bench = Bench::new(pro(), Script { answers: answers(3), ..Script::default() }, &[]);
        bench.written.clear();
        bench.asks(Ask::Player(Some(2)));
        bench.says(&whole([0; 3], [2000; 4]));
        bench.wait(Duration::from_secs(1));
        let lights: Vec<_> = bench.written.drain(..).map(|said| [said[10], said[11]]).collect();
        assert_eq!(lights, [[LIGHTS, 0x7]; 5], "asked till it must have no answer");
        assert!(bench.says(&whole([0; 3], [2000; 4])).is_some() && bench.written.is_empty());
        bench.goes();
        assert!(bench.written.is_empty(), "it has gone");

        let mut script = Script { answers: answers(3), ..Script::default() };
        script.answers.retain(|(asked, _)| !asked.ends_with("03"));
        for (first, back) in [(SIMPLE, true), (WHOLE, false)] {
            let script = Script { answers: script.answers.clone(), ..Script::default() };
            let mut bench = Bench::new(pro(), script, &[[&[first][..], &[0; 48]].concat()]);
            bench.written.clear();
            bench.is_left();
            let said: Vec<_> = bench.written.iter().map(|said| [said[10], said[11]]).collect();
            assert_eq!(said, if back { vec![[REPORTS, SIMPLE]] } else { vec![] });
        }
    }

    #[test]
    fn one_that_never_answers_is_none() {
        let bench = Bench::new(pro(), Script::default(), &[]);
        assert!(bench.found.is_none() && !bench.runs());
    }

    /// The same buttons, by which way the Joy-Con is held.
    #[test]
    fn a_joy_con_turns() {
        let mut pad = Pad::default();
        [Button::DPadLeft, Button::LeftPaddle1, Button::LeftShoulder].into_iter().for_each(|button| pad.set(button, true));
        pad.set_axis(Axis::LeftX, 1.0);
        let turned = Half::Left.sideways(&pad);
        assert_eq!(buttons(&turned), [Button::South, Button::LeftShoulder, Button::LeftPaddle1]);
        assert_eq!((turned.axis(Axis::LeftX), turned.axis(Axis::LeftY)), (0.0, -1.0));
    }

    /// With whole reports it is gone after three seconds; with simple ones it may just have nothing new.
    #[test]
    fn a_silent_one_goes_after_a_while() {
        let mut bench = Bench::new(pro(), Script { answers: answers(3), ..Script::default() }, &[]);
        for (kind, stays) in [(WHOLE, false), (SIMPLE, true)] {
            assert!(bench.says(&[&[kind][..], &[0; 48]].concat()).is_some());
            bench.wait(Duration::from_millis(2900));
            assert!(bench.pad.is_some());
            bench.wait(Duration::from_millis(200));
            assert_eq!(bench.pad.is_some(), stays);
        }
    }
}
