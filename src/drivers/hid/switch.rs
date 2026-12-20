//! The Switch's controllers, the old consoles' controllers made for it, and the many made like them.

use super::controller::{EVER, Said};
use super::plain::{Plain, run};
use super::{Controller, GRAVITY, Gone, Listed, Kind, STICKS, TRIGGERS, address, bytes, dpad, number, press, stick, sticks, trigger_buttons, twelves};
use crate::devices::{self, PadType, UsbId, lists};
use crate::devices::ids::*;
use crate::gamepad::{Ask, Battery, Connection, Info, Labels, Light, Power, Sensed, Sensor, SensorInfo};
use crate::pads::{AXES, BUTTONS, Pad};
use crate::{Axis, Button};
use std::io;
use std::time::{Duration, Instant};

pub(super) const SWITCH: Kind = Kind { may_be, run: switch };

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
        turned.set_battery(pad.battery());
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
        let mut all = Pad::default();
        info.buttons.iter().for_each(|button| all.set(*button, true));
        info.axes.iter().for_each(|axis| all.set_axis(*axis, 1.0));
        let (buttons, axes) = used(&self.sideways(&all));
        Info { buttons, axes, ..info.clone() }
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

/// The buttons and axes that are at work.
pub(super) fn used(pad: &Pad) -> (Vec<Button>, Vec<Axis>) {
    let buttons = BUTTONS.into_iter().filter(|button| pad.held(*button)).collect();
    (buttons, AXES.into_iter().filter(|axis| pad.axis(*axis) != 0.0).collect())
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
    /// The number of what it is, by the one it says, if it says one. 0 is for one that doesn't say.
    fn number(info: &Listed, said: Option<u8>) -> u8 {
        match (said, info.id) {
            // (The grip says so for a side with none in it.)
            (Some(0), (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_GRIP)) => if info.interface == Some(1) { 1 } else { 2 },
            // (Over USB it says it is a Pro Controller.)
            (Some(3), (_, PRODUCT_NINTENDO_N64_CONTROLLER)) => 12,
            _ => said.unwrap_or(0),
        }
    }

    fn of(number: u8, id: UsbId) -> Model {
        match (number, id) {
            (0, (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_LEFT)) | (1, _) => Model::JoyCon(Half::Left),
            (0, (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_RIGHT)) | (2, _) => Model::JoyCon(Half::Right),
            (7, _) => Model::Famicom(Half::Left),
            (8, _) => Model::Famicom(Half::Right),
            (9 | 10, _) => Model::Nes,
            (11, _) => Model::Snes,
            (12, _) => Model::N64,
            (13, _) => Model::Genesis,
            _ => Model::Pro,
        }
    }

    /// Whether it is an old console's controller, which feels nothing.
    fn is_old(self) -> bool {
        !matches!(self, Model::Pro | Model::JoyCon(_) | Model::GameCube)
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
const HOME: u8 = 0x38;
const SENSORS: u8 = 0x40;
const MOTORS: u8 = 0x48;

/// The kind of report that only tells it what its motors do.
const RUMBLE: u8 = 0x10;

/// A command that USB has and Bluetooth hasn't, to send reports over it.
const USE_USB: [u8; 2] = [0x80, 4];

fn switch(controller: &mut Controller) -> Result<(), Gone> {
    let id = controller.listed.id;
    let input_only = devices::kind(id) == devices::Kind::SwitchInputOnly;
    let mut talk = Talk::to(id);
    let (mut ranges, mut feeling, mut number) = ([Range::PLAIN; 4], None, 0);
    let mut info = controller.info();
    let mut model = if lists::GAMECUBE.contains(&id) { Model::GameCube } else { Model::Pro };
    if !input_only {
        let Some((model_number, address)) = talk.set_up(controller, &mut ranges, &mut feeling) else { return Ok(()) };
        (number, model) = (model_number, Model::of(model_number, id));
        info = about(controller, number, model);
        info.serial = address.or(info.serial);
    }
    // Nintendo's own have a ring around the home button that can be lit, of any brightness. (Others' may not, and turn
    // themselves off if it is asked for.)
    let own = matches!((number, id), (1..=3, _) | (0, (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_PRO))) || (number == 0 && matches!(model, Model::JoyCon(_)));
    let mut all = Pad::default();
    BUTTONS.into_iter().for_each(|button| all.set(button, true));
    AXES.into_iter().for_each(|axis| all.set_axis(axis, 1.0));
    let (buttons, axes) = used(&model.own(&all));
    let info = Info {
        buttons,
        axes,
        rumble: own && !input_only,
        light: if own && !input_only && model != Model::JoyCon(Half::Left) { Light::White } else { Light::None },
        player_light: !input_only,
        ..if feeling.is_some() { info.sensing(200.0) } else { info }
    };
    let simple = matches!(talk.first, None | Some(SIMPLE)) && !input_only;
    let _changed = simple.then(|| controller.changed());
    let switch = Switch {
        model,
        input_only,
        bluetooth: controller.listed.bluetooth,
        grip: id == (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_GRIP),
        ring: own,
        ranges,
        plain: [Range::PLAIN; 4],
        talk,
        feeling,
        start: controller.now(),
        waits: [0; 2],
        stops: false,
        turns: false,
        told: None,
    };
    run(controller, info, None, switch)
}

/// What one is by its number. Most are known by the id that Nintendo's have then.
fn about(controller: &Controller, number: u8, model: Model) -> Info {
    let (name, product) = match (number, model) {
        (_, Model::JoyCon(Half::Left)) => ("Nintendo Switch Joy-Con (L)", Some(PRODUCT_NINTENDO_SWITCH_JOYCON_LEFT)),
        (_, Model::JoyCon(Half::Right)) => ("Nintendo Switch Joy-Con (R)", Some(PRODUCT_NINTENDO_SWITCH_JOYCON_RIGHT)),
        (3 | 6, _) => ("Nintendo Switch Pro Controller", Some(PRODUCT_NINTENDO_SWITCH_PRO)),
        (0, _) if controller.listed.id == (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_PRO) => ("Nintendo Switch Pro Controller", None),
        (7, _) => ("Nintendo Family Computer Controller (1)", None),
        (8, _) => ("Nintendo Family Computer Controller (2)", None),
        (9, _) => ("Nintendo NES Controller (L)", None),
        (10, _) => ("Nintendo NES Controller (R)", None),
        (11, _) => ("Nintendo SNES Controller", Some(PRODUCT_NINTENDO_SNES_CONTROLLER)),
        (12, _) => ("Nintendo N64 Controller", Some(PRODUCT_NINTENDO_N64_CONTROLLER)),
        (13, _) => ("Nintendo SEGA Genesis Controller", Some(PRODUCT_NINTENDO_SEGA_GENESIS_CONTROLLER)),
        _ => ("", None),
    };
    let mut info = match product.filter(|_| number != 0) {
        Some(product) => Info { name: name.into(), ..Listed { id: (VENDOR_NINTENDO, product), ..controller.listed.clone() }.info(controller.pad_type) },
        None if name.is_empty() => controller.info(),
        None => controller.info().named(name),
    };
    if number == 11 {
        // (It is no Switch Pro Controller, but its buttons are where that has them.)
        info.labels = Some(Labels::Nintendo);
    }
    info.guid.0[15] = number;
    info
}

/// How a controller is told and asked things.
struct Talk {
    /// How often to ask before it must have no answer.
    tries: usize,
    /// What its motors do when they are still.
    still: [u8; 4],
    /// What its left and its right motor do, which goes with every command.
    motors: [[u8; 4]; 2],
    /// How many commands it has been sent, up to 16.
    count: u8,
    /// The kind of reports it sent by itself, if it did, and the kind it sends now.
    first: Option<u8>,
    kind: Option<u8>,
}

impl Talk {
    fn to(id: UsbId) -> Talk {
        // (Each is stillness to all but a few, which take one for noise or don't start with the other.)
        let still = if id == (VENDOR_NINTENDO, PRODUCT_NINTENDO_N64_CONTROLLER) { [0x00, 0x00, 0x01, 0x40] } else { [0x00, 0x01, 0x40, 0x40] };
        let tries = if id == (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_GRIP) { 20 } else { 5 };
        Talk { tries, still, motors: [still; 2], count: 0, first: None, kind: None }
    }

    /// Ask what it is and where its sticks go, and have it send whole reports. Its number and its address are returned.
    fn set_up(&mut self, controller: &mut Controller, ranges: &mut [Range; 4], feeling: &mut Option<Feeling>) -> Option<(u8, Option<String>)> {
        let info = controller.listed.clone();
        let who = self.who(controller);
        let number = Model::number(&info, who.map(|(number, _)| number));
        if cfg!(target_os = "macos") {
            // (macOS has things to ask it too.)
            self.hear(controller, Duration::from_millis(250), |_| false);
        }
        if !info.bluetooth {
            self.plug(controller)?;
        }
        *ranges = self.ranges(controller)?;
        let realmz = info.id == (VENDOR_PDP, PRODUCT_PDP_REALMZ_WIRELESS);
        if !Model::of(number, info.id).is_old() && !realmz {
            *feeling = Some(Feeling::new(self.scales(controller)));
        }
        self.command(controller, MOTORS, &[1]);
        // Over Bluetooth it starts with the simple reports, where a Joy-Con's stick is a d-pad.
        self.have_whole(controller);
        if !info.bluetooth {
            send(controller, &USE_USB).ok()?;
        }
        Some((number, who.map(|(_, address)| address).filter(|address| *address != [0; 6]).map(address)))
    }

    /// Have it send whole reports, of the kind it started with if it did.
    fn have_whole(&mut self, controller: &mut Controller) {
        let kind = if self.first == Some(WHOLE_AND_MORE) { WHOLE_AND_MORE } else { WHOLE };
        if self.kind.replace(kind) != Some(kind) {
            self.command(controller, REPORTS, &[kind]);
        }
    }

    /// Wait for a report that is wanted, for so long at most. (If the controller has gone, sending the next command
    /// fails.)
    fn hear(&mut self, controller: &mut Controller, wait: Duration, wanted: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
        let heard = |report: &[u8]| {
            if let Some(kind @ (WHOLE | WHOLE_AND_MORE | SIMPLE)) = report.first().copied() && self.first.is_none() {
                (self.first, self.kind) = (Some(kind), Some(kind));
            }
            wanted(report).then(|| report.to_vec())
        };
        controller.hear(wait, heard).ok().flatten()
    }

    /// Send a command till it is answered.
    fn ask(&mut self, controller: &mut Controller, send: impl Fn(&mut Self, &mut Controller) -> io::Result<()>, answers: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
        for _ in 0..self.tries {
            send(self, controller).ok()?;
            // (An answer takes about 30 ms.)
            if let Some(answer) = self.hear(controller, Duration::from_millis(100), &answers) {
                return Some(answer);
            }
        }
        None
    }

    /// A command of USB's.
    fn ask_usb(&mut self, controller: &mut Controller, command: u8) -> Option<Vec<u8>> {
        self.ask(controller, |_, controller| send(controller, &[0x80, command]), |report| report.starts_with(&[0x81, command]))
    }

    /// Send a report that says what its motors do, and maybe has a command, whatever the answer is.
    fn tell(&mut self, controller: &mut Controller, kind: u8, command: &[u8]) -> io::Result<()> {
        let report = [&[kind, self.count], self.motors.as_flattened(), command].concat();
        self.count = (self.count + 1) % 16;
        send(controller, &report)
    }

    fn command(&mut self, controller: &mut Controller, command: u8, with: &[u8]) -> Option<Vec<u8>> {
        self.ask(
            controller,
            |talk, controller| talk.tell(controller, 0x01, &[&[command], with].concat()),
            |report| {
                // (Where it is asked for something stored, the answer says what again.)
                let stored = command != STORED || report.get(15..).is_some_and(|report| report.starts_with(with));
                matches!(report, [0x21, ..]) && report.get(13).is_some_and(|says| says & 0x80 != 0) && report.get(14) == Some(&command) && stored
            },
        )
    }

    /// The number of what it is, and its address.
    fn who(&mut self, controller: &mut Controller) -> Option<(u8, [u8; 6])> {
        if controller.listed.bluetooth {
            let answer = self.command(controller, WHO, &[])?;
            Some((*answer.get(17)?, bytes(&answer, 19)?))
        } else {
            let answer = self.ask_usb(controller, 0x01)?;
            let mut address: [u8; 6] = bytes(&answer, 4)?;
            address.reverse();
            Some((answer[3], address))
        }
    }

    /// Have it listen to commands over USB.
    fn plug(&mut self, controller: &mut Controller) -> Option<()> {
        self.ask_usb(controller, 0x02)?;
        // (Some have no answer to these, and work.)
        self.ask_usb(controller, 0x03);
        self.ask_usb(controller, 0x02);
        send(controller, &USE_USB).ok()
    }

    fn stored<const N: usize>(&mut self, controller: &mut Controller, at: u16) -> Option<[u8; N]> {
        let [low, high] = at.to_le_bytes();
        bytes(&self.command(controller, STORED, &[low, high, 0, 0, N as u8])?, 20)
    }

    /// Where its sticks go, by its owner if they have set that and by its maker if not.
    fn ranges(&mut self, controller: &mut Controller) -> Option<[Range; 4]> {
        // Two sticks, each after the two bytes that say it is set.
        let set: Option<[u8; 22]> = self.stored(controller, 0x8010);
        let owners = |at: usize| set.filter(|set| set[at..at + 2] == IS_SET).and_then(|set| bytes(&set, at + 2));
        let (left, right): ([u8; 9], [u8; 9]) = match (owners(0), owners(11)) {
            (Some(left), Some(right)) => (left, right),
            (left, right) => {
                let made: [u8; 18] = self.stored(controller, 0x603d)?;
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

    /// How much one more is of each number its sensors say: three for how it speeds up, and three for how it turns.
    fn scales(&mut self, controller: &mut Controller) -> [f32; 6] {
        const USUAL: [f32; 2] = [1.0 / 4096.0, 1.0 / 14.2842];
        // Each has three for when it lay still, and three for a known strength.
        let made: Option<[u8; 24]> = self.stored(controller, 0x6020);
        let set: Option<[u8; 20]> = if made.is_some() { self.stored(controller, 0x8026) } else { None };
        let set = set.filter(|set| set[..2] == IS_SET);
        std::array::from_fn(|at| {
            let (kind, axis) = (at / 3, at % 3);
            let one = made.and_then(|made| {
                let still = set.map_or(number(&made, kind * 12 + axis * 2), |set| number(&set, 2 + kind * 12 + axis * 2));
                let strong = number(&made, kind * 12 + 6 + axis * 2);
                (strong != still).then(|| [4.0, 936.0][kind] / (strong - still))
            });
            one.unwrap_or(USUAL[kind]) * [GRAVITY, std::f32::consts::PI / 180.0][kind]
        })
    }
}

/// What comes before something its owner has set.
const IS_SET: [u8; 2] = [0xb2, 0xa1];

/// Send a command, which is as long as every other.
fn send(controller: &mut Controller, command: &[u8]) -> std::io::Result<()> {
    let mut report = command.to_vec();
    report.resize(if controller.listed.bluetooth { 49 } else { 64 }, 0);
    controller.write(&report)
}

/// How strong a motor is asked to be, up to [`u16::MAX`], for each of the strengths it has.
const STRENGTHS: [u16; 101] = [
    0, 514, 775, 921, 1096, 1303, 1550, 1843, 2192, 2606, 3100, 3686, 4383, 5213, 6199, 7372, 7698, 8039, 8395, 8767, 9155, 9560, 9984, 10426, 10887,
    11369, 11873, 12398, 12947, 13520, 14119, 14744, 15067, 15397, 15734, 16079, 16431, 16790, 17158, 17534, 17918, 18310, 18711, 19121, 19540, 19967,
    20405, 20851, 21308, 21775, 22251, 22739, 23236, 23745, 24265, 24797, 25340, 25894, 26462, 27041, 27633, 28238, 28856, 29488, 30134, 30794, 31468,
    32157, 32861, 33581, 34316, 35068, 35836, 36620, 37422, 38242, 39079, 39935, 40809, 41703, 42616, 43549, 44503, 45477, 46473, 47491, 48531, 49593,
    50679, 51789, 52923, 54082, 55266, 56476, 57713, 58977, 60268, 61588, 62936, 64315, 65535,
];

/// What a motor is told, to make a low sound and a high one as loud as that.
fn sounds(motors: [u16; 2]) -> [u8; 4] {
    let [low, high] = motors.map(|strength| STRENGTHS.partition_point(|most| *most < strength) as u8);
    // (The other bits are how low and how high.)
    [0x74, high * 2, 0x3d | (low % 2) << 7, 0x40 + low / 2]
}

/// How bright the home button's ring is, up to 15, for a light's red, green and blue.
fn brightness(color: [u8; 3]) -> u8 {
    let percent = (f32::from(color.into_iter().max().unwrap_or(0)) / 255.0 * 100.0) as u8;
    if percent < 65 { (percent + 5 * u8::from(percent > 0)) / 10 } else { (15.0 * (f32::from(percent) / 100.0).powf(2.13)).ceil() as u8 }
}

/// What a controller's sensors feel.
struct Feeling {
    scales: [f32; 6],
    /// Whether somebody wants to know.
    is_wanted: bool,
    /// How long it is from one to the next, which is what it has been so far, and when the last was.
    apart: Duration,
    at: Duration,
    /// How many there were since then, to find that out.
    count: u32,
    since: Duration,
    /// Whether they ever said anything, and when they were last turned on as they had stopped.
    works: bool,
    has_stopped: bool,
    started: Duration,
}

impl Feeling {
    fn new(scales: [f32; 6]) -> Feeling {
        let zero = Duration::ZERO;
        Feeling { scales, is_wanted: false, apart: Duration::from_millis(5), at: zero, count: 0, since: zero, works: false, has_stopped: false, started: zero }
    }

    /// Take the three that a report has, the last of which comes first. `right` is for a right Joy-Con, whose sensors are
    /// the other way around.
    fn take(&mut self, report: &[u8], now: Duration, right: bool, said: &mut Said) {
        let Some(three) = bytes::<36>(report, 0).filter(|_| self.is_wanted) else { return };
        if three[..6] == [0; 6] {
            // (Something has turned them off.)
            self.has_stopped = self.works;
            return;
        }
        self.works = true;
        self.count += 3;
        if self.count >= 1000 {
            self.apart = (now - self.since) / self.count;
            (self.count, self.since) = (0, now);
        }
        let way = if right { 1.0 } else { -1.0 };
        for one in three.as_chunks::<12>().0.iter().rev() {
            self.at += self.apart;
            let felt = |kind: usize| {
                let [x, y, z] = std::array::from_fn(|axis| number(one, (kind * 3 + axis) * 2) * self.scales[kind * 3 + axis]);
                [way * y, -way * z, -x]
            };
            said.feels(self.at, felt(1), felt(0));
        }
    }
}

struct Switch {
    model: Model,
    /// Whether it says what it holds and no more, and listens to nothing.
    input_only: bool,
    bluetooth: bool,
    /// Whether it is the Joy-Cons' grip, which says nothing for a side with none in it.
    grip: bool,
    /// Whether the home button has a light.
    ring: bool,
    ranges: [Range; 4],
    plain: [Range; 4],
    talk: Talk,
    feeling: Option<Feeling>,
    start: Instant,
    /// What the motors are to do next, and whether they are to stop after that. They were told something too shortly ago.
    waits: [u16; 2],
    stops: bool,
    turns: bool,
    told: Option<Instant>,
}

/// How far apart the motors can be told something. (More often, some miss it or turn themselves off.)
const APART: Duration = Duration::from_millis(30);

/// How often they are told to go on.
const AGAIN: Duration = Duration::from_millis(50);

impl Plain for Switch {
    fn read(&mut self, report: &[u8], now: Duration, said: &mut Said) -> Option<()> {
        // (Not an answer, which comes between the others.)
        if !self.input_only && report.first() != Some(&0x21) {
            self.talk.kind = report.first().copied();
        }
        let pad = match report {
            _ if self.input_only => {
                let [first, second, around, places @ ..] = bytes::<7>(report, 0)?;
                let mut pad = common(first, second, around, [0x02, 0x04, 0x01, 0x08]);
                sticks(&mut pad, places.map(stick));
                pad
            }
            [WHOLE | WHOLE_AND_MORE, state @ ..] => {
                let mut pad = self.whole(state)?;
                if let (Some(feeling), Some(state)) = (&mut self.feeling, state.get(12..)) {
                    feeling.take(state, now, self.model == Model::JoyCon(Half::Right), said);
                }
                // (Eight is full.)
                let left = (state[1] >> 5) * 2;
                let power = match state[1] & 0x10 != 0 {
                    true if left == 8 => Power::Charged,
                    true => Power::Charging,
                    false => Power::Battery,
                };
                pad.set_battery(Battery { power, percent: Some((f32::from(left.min(8)) / 8.0 * 100.0).round() as u8) });
                pad
            }
            [SIMPLE, state @ ..] => self.simple(state)?,
            _ => return None,
        };
        let battery = if pad.battery() == Battery::default() { said.pad.battery() } else { pad.battery() };
        said.pad = self.model.own(&pad);
        said.pad.set_battery(battery);
        Some(())
    }

    fn heard(&mut self, controller: &mut Controller) {
        let now = controller.now() - self.start;
        if let Some(feeling) = &mut self.feeling
            && std::mem::take(&mut feeling.has_stopped)
            && now >= feeling.started + Duration::from_secs(3)
        {
            feeling.started = now;
            self.talk.command(controller, SENSORS, &[1]);
        }
    }

    fn does(&mut self, controller: &mut Controller, ask: Ask) {
        match ask {
            _ if self.input_only => {}
            Ask::Player(player) => drop(self.talk.command(controller, LIGHTS, &[player.map_or(0, lights)])),
            Ask::Rumble(motors, _) => self.rumble(controller, motors),
            Ask::Light(color) if self.ring && self.model != Model::JoyCon(Half::Left) => {
                let light = brightness(color) << 4;
                // (Once, for good.)
                self.talk.command(controller, HOME, &[0x01, light, light, 0]);
            }
            Ask::Sensors(wanted) => {
                let now = controller.now() - self.start;
                if let Some(feeling) = &mut self.feeling {
                    (feeling.is_wanted, feeling.count, feeling.since) = (wanted, 0, now);
                    self.talk.have_whole(controller);
                    self.talk.command(controller, SENSORS, &[wanted.into()]);
                }
            }
            Ask::Send(report) => self.send(controller, &report),
            Ask::Light(_) | Ask::RumbleTriggers(..) => {}
        }
    }

    fn wakes(&mut self, controller: &mut Controller) {
        if self.waits != [0; 2] {
            let motors = std::mem::take(&mut self.waits);
            self.turn(controller, motors);
        } else if std::mem::take(&mut self.stops) {
            self.turn(controller, [0; 2]);
        } else if self.turns {
            self.tell_motors(controller);
        }
    }

    /// How long it may say nothing at all. (With simple reports it says only what changes.)
    fn patience(&self) -> Duration {
        match (self.bluetooth, self.talk.kind) {
            _ if self.input_only => EVER,
            (true, Some(SIMPLE)) => EVER,
            (true, _) => Duration::from_secs(3),
            (false, _) if self.grip => EVER,
            (false, _) => Duration::from_millis(100),
        }
    }

    fn silent(&mut self, controller: &mut Controller) {
        if !self.bluetooth {
            // (Steam may have stopped it.)
            let _ = send(controller, &USE_USB);
            return;
        }
        if let Some(feeling) = &mut self.feeling {
            feeling.is_wanted = false;
        }
        (self.waits, self.stops, self.turns, controller.wakes) = ([0; 2], false, false, None);
        self.talk.motors = [self.talk.still; 2];
        controller.away();
    }

    fn half(&self) -> Option<Half> {
        if let Model::JoyCon(half) = self.model { Some(half) } else { None }
    }

    fn is_left(&mut self, controller: &mut Controller) {
        if !self.input_only && matches!(self.talk.first, None | Some(SIMPLE)) {
            // Others may only know the reports it started with.
            let _ = self.talk.tell(controller, 0x01, &[REPORTS, SIMPLE]);
        }
    }
}

impl Switch {
    fn rumble(&mut self, controller: &mut Controller, motors: [u16; 2]) {
        if self.told.is_none_or(|told| controller.now() >= told + APART) {
            return self.turn(controller, motors);
        }
        if motors == [0; 2] {
            // (What waits is done first, so that the shortest is felt.)
            self.stops = true;
        } else {
            (self.waits, self.stops) = (self.waits.max(motors), false);
        }
        self.plan(controller);
    }

    fn turn(&mut self, controller: &mut Controller, motors: [u16; 2]) {
        self.turns = motors != [0; 2];
        self.talk.motors = [if self.turns { sounds(motors) } else { self.talk.still }; 2];
        self.tell_motors(controller);
    }

    fn tell_motors(&mut self, controller: &mut Controller) {
        let _ = self.talk.tell(controller, RUMBLE, &[]);
        self.told = Some(controller.now());
        self.plan(controller);
    }

    /// When the motors are to be told something next.
    fn plan(&self, controller: &mut Controller) {
        let wait = if self.waits != [0; 2] || self.stops { Some(APART) } else { self.turns.then_some(AGAIN) };
        controller.wakes = self.told.zip(wait).map(|(told, wait)| told + wait);
    }

    /// Send a game's own report: what the motors do, or a command and what goes with it.
    fn send(&mut self, controller: &mut Controller, report: &[u8]) {
        match report {
            [RUMBLE, _, motors @ ..] if motors.len() == 8 => {
                self.talk.motors.as_flattened_mut().copy_from_slice(motors);
                (self.waits, self.stops) = ([0; 2], false);
                self.tell_motors(controller);
            }
            // (One that isn't for the motors, and is as long as those that are.)
            _ if report.len() == 10 => {}
            // (It would stop sending reports over USB.)
            [REPORTS, ..] if !self.bluetooth => {}
            [HOME, ..] if !self.ring => {}
            [command, with @ ..] if (1..=38).contains(&with.len()) => drop(self.talk.command(controller, *command, with)),
            _ => {}
        }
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
            (format!("01{any}48"), answer(0x48, &[])),
            (format!("01{any}1020600000"), answer(0x10, &[&[0x20, 0x60, 0, 0, 24], &numbers(&[10, -20, 30, 16400, 16300, 16200, 5, -6, 7, 13300, 13400, 13500])[..]].concat())),
        ]
    }

    fn numbers(numbers: &[i16]) -> Vec<u8> {
        numbers.iter().flat_map(|number| number.to_le_bytes()).collect()
    }

    /// The answer of one whose owner has set how its sensors lie still.
    pub fn owners_sensors() -> (String, Vec<u8>) {
        let set = [vec![0xb2, 0xa1], numbers(&[100, 200, -300, 0, 0, 0, 40, -50, 60])].concat();
        (format!("01{}1026800000", "..".repeat(9)), [&[0x21][..], &[0; 12], &[0x80, 0x10, 0x26, 0x80, 0, 0, 20], &set].concat())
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

    /// Its motors are told something new at most every 30 ms, the strongest of what was asked since, and again every 50 ms
    /// while they turn.
    #[test]
    fn its_motors_are_told_now_and_then() {
        let mut bench = Bench::new(pro(), Script { answers: answers(3), ..Script::default() }, &[]);
        let told = |bench: &mut Bench| -> Vec<[u8; 4]> {
            let reports = bench.written.drain(..).filter(|report| report[0] == RUMBLE);
            reports.map(|report| [report[2], report[3], report[4], report[5]]).collect()
        };
        let shake = |bench: &mut Bench, low: u16| bench.asks(Ask::Rumble([low, 0], Duration::from_secs(1)));
        told(&mut bench);
        for low in [0x4000, 0xffff, 0x8000] {
            shake(&mut bench, low);
        }
        assert_eq!(told(&mut bench), [sounds([0x4000, 0])]);
        bench.wait(Duration::from_millis(30));
        assert_eq!(told(&mut bench), [sounds([0xffff, 0])]);
        bench.wait(Duration::from_millis(100));
        assert_eq!(told(&mut bench), [sounds([0xffff, 0]); 2]);
        shake(&mut bench, 0);
        bench.wait(Duration::from_secs(1));
        assert_eq!(told(&mut bench), [[0x00, 0x01, 0x40, 0x40]]);

        // A game's own.
        let report = [RUMBLE, 0, 1, 2, 3, 4, 5, 6, 7, 8];
        bench.asks(Ask::Send(report.into()));
        assert_eq!(told(&mut bench), [[1, 2, 3, 4]]);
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
