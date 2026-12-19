//! Valve's controllers: both Steam Controllers, and the Steam Deck's own. Till they are told otherwise they are a mouse
//! and a keyboard too.

use super::controller::{EVER, Heard, Said};
use super::plain::{Plain, run};
use super::{Controller, GRAVITY, Gone, Listed, Kind, TRIGGERS, bytes, number, place, press, sticks};
use crate::Button::*;
use crate::devices;
use crate::devices::ids::*;
use crate::gamepad::{Ask, Battery, Connection, Finger, Info, Power};
use crate::pads::Pad;
use std::io;
use std::time::{Duration, Instant};

pub(super) const FIRST: Kind = Kind {
    may_be: |info, _| {
        devices::kind(info.id) == devices::Kind::SteamController
            && match info.interface {
                _ if info.bluetooth => true,
                // (A dongle has one for each of four controllers. The others are the mouse's and the keyboard's.)
                Some(interface) if dongle(info) => (1..=4).contains(&interface),
                interface => interface == Some(2),
            }
    },
    run: first,
};

pub(super) const DECK: Kind = Kind { may_be: |info, _| devices::kind(info.id) == devices::Kind::SteamDeck, run: deck };

pub(super) const SECOND: Kind = Kind {
    may_be: |info, _| {
        devices::kind(info.id) == devices::Kind::SteamTriton
            && (!dongle(info) || info.interface.is_some_and(|interface| (2..=5).contains(&interface)))
    },
    run: second,
};

/// Whether it is what a controller is wireless through.
fn dongle(info: &Listed) -> bool {
    matches!(info.id.1, PRODUCT_VALVE_STEAM_CONTROLLER_DONGLE | PRODUCT_VALVE_STEAM_PROTEUS_DONGLE | PRODUCT_VALVE_STEAM_NEREID_DONGLE)
}

// Commands:
const CLEAR_MAPPINGS: u8 = 0x81;
const GET_ATTRIBUTES: u8 = 0x83;
const DEFAULT_MAPPINGS: u8 = 0x85;
const SET: u8 = 0x87;
const DEFAULT_SETTINGS: u8 = 0x8e;
const TAKE_IT: u8 = 0xb3;
const GET_WIRELESS_STATE: u8 = 0xb4;
const SHAKE: u8 = 0xeb;

// Settings:
const LEFT_TRACKPAD: u8 = 7;
const RIGHT_TRACKPAD: u8 = 8;
const LIZARD_MODE: u8 = 9;
const SMOOTH_MOUSE: u8 = 24;
const SENSORS: u8 = 48;
const WIRELESS_PACKETS: u8 = 49;
const LEFT_CLICK_PRESSURE: u8 = 52;
const RIGHT_CLICK_PRESSURE: u8 = 53;
/// What a trackpad does if it does nothing but say where it is touched.
const NOTHING: u16 = 7;
const MOUSE: u16 = 0;
/// What the sensors are to say: how they speed up and how they turn, or nothing.
const ACCELERATION: u16 = 0x08;
const TURNS: u16 = 0x10;

/// The setting for whether somebody wants to know what the sensors feel.
fn sensing(wanted: bool) -> (u8, u16) {
    (SENSORS, if wanted { ACCELERATION | TURNS } else { 0 })
}

/// The command for these settings.
fn set(settings: &[(u8, u16)]) -> Vec<u8> {
    let values = settings.iter().flat_map(|(setting, value)| [*setting, value.to_le_bytes()[0], value.to_le_bytes()[1]]);
    [SET, settings.len() as u8 * 3].into_iter().chain(values).collect()
}

/// A command as a feature report of `length` bytes.
fn report(number: u8, command: &[u8], length: usize) -> Vec<u8> {
    let mut report = [&[number], command].concat();
    report.resize(length, 0);
    report
}

/// A trigger's number, which goes up to 32767.
fn trigger(number: [u8; 2]) -> f32 {
    place(i32::from(u16::from_le_bytes(number)))
}

/// Both sticks' places, whose up is more.
fn both_sticks(pad: &mut Pad, places: [u8; 8]) {
    let at = |stick: usize| i32::from(i16::from_le_bytes([places[stick * 2], places[stick * 2 + 1]]));
    sticks(pad, [at(0), -at(1), at(2), -at(3)].map(place));
}

/// The buttons that the first controller and the Deck have the same.
fn shared_buttons(pad: &mut Pad, [first, second]: [u8; 2]) {
    press(pad, first, &[(0x04, RightShoulder), (0x08, LeftShoulder), (0x10, North), (0x20, East), (0x40, West), (0x80, South)]);
    press(pad, second, &[(0x01, DPadUp), (0x02, DPadRight), (0x04, DPadLeft), (0x08, DPadDown), (0x10, Back), (0x20, Guide), (0x40, Start)]);
}

/// How a controller turned and sped up, from its sensors' six numbers. Both go around the same way but for the first
/// controller's, whose third way to turn is the other way around.
fn feels(said: &mut Said, at: Duration, numbers: [f32; 6], third: f32) {
    let turns = 2000f32.to_radians() / 32768.0;
    let speeds_up = 2.0 * GRAVITY / 32768.0;
    let [x, y, z, turns_x, turns_y, turns_z] = numbers;
    said.feels(at, [turns_x, turns_z, third * turns_y].map(|number| number * turns), [x, z, -y].map(|number| number * speeds_up));
}

/// The fingers on the two trackpads, which have a place, up being more, and how hard it is pressed.
fn touch(pad: &mut Pad, report: &[u8], touched: [bool; 2], at: [usize; 2]) {
    for (trackpad, (touched, at)) in touched.into_iter().zip(at).enumerate() {
        let finger = touched.then(|| Finger {
            x: number(report, at) / 65536.0 + 0.5,
            y: -number(report, at + 2) / 65536.0 + 0.5,
            pressure: f32::from(u16::from_le_bytes([report[at + 4], report[at + 5]])) / 32768.0,
        });
        pad.touch(trackpad, 0, finger);
    }
}

/// How often the Deck is told not to be a mouse, which it is again after a while.
const REMINDED: Duration = Duration::from_secs(2);

fn deck(controller: &mut Controller) -> Result<(), Gone> {
    // (Its mouse and its keyboard look the same, and say nothing.)
    if controller.read(Duration::from_millis(16))?.is_none() {
        return Ok(());
    }
    let settings =
        [(SMOOTH_MOUSE, 0), (LEFT_TRACKPAD, NOTHING), (RIGHT_TRACKPAD, NOTHING), (LEFT_CLICK_PRESSURE, 0xffff), (RIGHT_CLICK_PRESSURE, 0xffff)];
    if tell_deck(controller, &settings).is_err() {
        return Ok(());
    }
    controller.wakes = Some(controller.now() + REMINDED);
    let more = [Misc1, Misc2, Misc3, Misc4, RightPaddle1, LeftPaddle1, RightPaddle2, LeftPaddle2, Touchpad];
    let info = controller.info().named("Steam Deck").with(&more).sensing(1_000_000.0 / EVERY.as_micros() as f32);
    run(controller, Info { rumble: true, touchpads: vec![1, 1], ..info }, None, Deck { at: Duration::ZERO })
}

fn tell_deck(controller: &mut Controller, settings: &[(u8, u16)]) -> io::Result<()> {
    controller.set_feature(&report(0, &[CLEAR_MAPPINGS], 65))?;
    controller.set_feature(&report(0, &set(settings), 65))?;
    // (It may have an answer waiting, which nobody needs.)
    let _ = controller.feature(0, 65);
    Ok(())
}

/// How long it is from one of the Deck's reports to the next.
const EVERY: Duration = Duration::from_millis(4);

struct Deck {
    /// When its last report was, by how many there were.
    at: Duration,
}

impl Plain for Deck {
    fn read(&mut self, report: &[u8], _: Duration, said: &mut Said) -> Option<()> {
        said.pad = deck_held(report)?;
        self.at += EVERY;
        feels(said, self.at, std::array::from_fn(|nth| number(report, 24 + nth * 2)), -1.0);
        Some(())
    }

    fn does(&mut self, controller: &mut Controller, ask: Ask) {
        if let Ask::Rumble([low, high], _) = ask {
            let ([low, low_high], [high, high_high]) = (low.to_le_bytes(), high.to_le_bytes());
            // (Of no kind and no strength of its own, with the left motor a little louder.)
            let _ = controller.set_feature(&report(0, &[SHAKE, 0, 0, 0, 0, low, low_high, high, high_high, 2, 0], 65));
        }
    }

    fn wakes(&mut self, controller: &mut Controller) {
        let _ = tell_deck(controller, &[(RIGHT_TRACKPAD, NOTHING)]);
        controller.wakes = Some(controller.now() + REMINDED);
    }
}

fn deck_held(report: &[u8]) -> Option<Pad> {
    if report.len() != 64 || !report.starts_with(&[0x01, 0x00, 0x09, 64]) {
        return None;
    }
    let mut pad = Pad::default();
    let [first, second, third, fourth, _, sixth, seventh] = bytes(report, 8)?;
    shared_buttons(&mut pad, [first, second]);
    press(&mut pad, second, &[(0x80, LeftPaddle2)]);
    press(&mut pad, third, &[(0x01, RightPaddle2), (0x02, Touchpad), (0x04, Misc2), (0x40, LeftStick)]);
    press(&mut pad, fourth, &[(0x04, RightStick)]);
    press(&mut pad, sixth, &[(0x02, LeftPaddle1), (0x04, RightPaddle1), (0x40, Misc3), (0x80, Misc4)]);
    press(&mut pad, seventh, &[(0x04, Misc1)]);
    TRIGGERS.into_iter().zip([bytes(report, 44)?, bytes(report, 46)?]).for_each(|(axis, at)| pad.set_axis(axis, trigger(at)));
    both_sticks(&mut pad, bytes(report, 48)?);
    // (Their places are beside each other, and what they are pressed with is at the end.)
    let trackpad = |at: usize, pressed: usize| -> Option<[u8; 6]> { [bytes::<4>(report, at)?.as_slice(), &bytes::<2>(report, pressed)?].concat().try_into().ok() };
    touch(&mut pad, &[trackpad(16, 56)?, trackpad(20, 58)?].concat(), [0x08, 0x10].map(|finger| third & finger != 0), [0, 6]);
    Some(pad)
}

/// How often the second controller is told not to be a mouse, and to go on shaking. (It stops by itself after 50 ms.)
const SECOND_REMINDED: Duration = Duration::from_secs(3);
const SHAKEN: Duration = Duration::from_millis(40);

/// How long it is from one thing its sensors feel to the next, in microseconds.
const SECONDS_EVERY: f32 = 4032.0;

#[derive(Default)]
struct Second {
    here: bool,
    said: Said,
    /// By its sensors' clock, and what that said last, which goes around.
    at: Duration,
    tick: u32,
    motors: [u16; 2],
    /// When it was last told each.
    reminded: Option<Instant>,
    shaken: Option<Instant>,
}

fn second(controller: &mut Controller) -> Result<(), Gone> {
    let more = [Misc1, Misc2, Misc3, Misc4, Misc5, Misc6, RightPaddle1, LeftPaddle1, RightPaddle2, LeftPaddle2, Touchpad];
    let info = controller.info().named("Steam Controller").with(&more).sensing(1_000_000.0 / SECONDS_EVERY);
    controller.found(Info { rumble: true, touchpads: vec![1, 1], ..info });
    let mut second = Second::default();
    second.is_here(controller, !dongle(&controller.listed));
    loop {
        controller.wakes = second.keeps(controller);
        match controller.attend(EVER, |report, _| Some(report.to_vec()))? {
            Heard::Said(report) => second.says(controller, &report),
            Heard::Asked(_, Ask::Rumble(motors, _)) => {
                second.motors = motors;
                second.shake(controller);
            }
            Heard::Asked(_, Ask::Sensors(wanted)) => {
                let _ = controller.set_feature(&report(1, &set(&[sensing(wanted)]), 64));
            }
            Heard::Asked(_, Ask::Send(report)) if report.len() == 64 => {
                let _ = controller.set_feature(&report);
            }
            Heard::Asked(..) | Heard::Time | Heard::Nothing => {}
        }
    }
}

impl Second {
    fn is_here(&mut self, controller: &mut Controller, here: bool) {
        if here != std::mem::replace(&mut self.here, here) {
            *self = Second { here, ..Second::default() };
            if here { controller.says(&mut self.said) } else { controller.away() }
        }
    }

    fn says(&mut self, controller: &mut Controller, report: &[u8]) {
        match *report {
            // (What says it has come may have been missed.)
            [0x42 | 0x45 | 0x47, ..] => self.is_here(controller, true),
            [0x43, power, percent, ..] if self.here && report.len() >= 15 => {
                let percent = Some(percent);
                self.said.pad.set_battery(match power {
                    1 => Battery { power: Power::Battery, percent },
                    2 => Battery { power: Power::Charging, percent },
                    4 => Battery { power: Power::Charged, percent },
                    _ => Battery::default(),
                });
            }
            [0x46 | 0x79, now @ (1 | 2), ..] => return self.is_here(controller, now == 2),
            _ => return,
        }
        if report[0] != 0x43 && self.holds(report).is_none() {
            return;
        }
        if self.here {
            controller.says(&mut self.said);
        }
    }

    fn holds(&mut self, report: &[u8]) -> Option<()> {
        let battery = self.said.pad.battery();
        self.said.pad = second_held(report)?;
        self.said.pad.set_battery(battery);
        // (Newer ones count every 32 µs, in two bytes.)
        let (tick, passed) = if report[0] == 0x47 {
            let tick = u16::from_le_bytes(bytes(report, 32)?);
            (tick.into(), u64::from(tick.wrapping_sub(self.tick as u16)) * 32)
        } else {
            let tick = u32::from_le_bytes(bytes(report, 30)?);
            (tick, tick.wrapping_sub(self.tick).into())
        };
        if passed != 0 {
            (self.tick, self.at) = (tick, self.at + Duration::from_micros(passed));
            feels(&mut self.said, self.at, std::array::from_fn(|nth| number(report, 34 + nth * 2)), -1.0);
        }
        Some(())
    }

    fn shake(&mut self, controller: &mut Controller) {
        let [[low, low_high], [high, high_high]] = self.motors.map(u16::to_le_bytes);
        controller.send(&[0x80, 0, 0, 0, low, low_high, 0, high, high_high, 0]);
        self.shaken = Some(controller.now());
    }

    /// Tell it again what it forgets after a while, and say when to do so next.
    fn keeps(&mut self, controller: &mut Controller) -> Option<Instant> {
        if !self.here {
            return None;
        }
        let now = controller.now();
        if self.reminded.is_none_or(|at| now >= at + SECOND_REMINDED) {
            let _ = controller.set_feature(&report(1, &set(&[(LIZARD_MODE, 0)]), 64));
            self.reminded = Some(now);
        }
        let shakes = self.motors != [0; 2];
        if shakes && self.shaken.is_some_and(|at| now >= at + SHAKEN) {
            self.shake(controller);
        }
        [self.reminded.map(|at| at + SECOND_REMINDED), self.shaken.filter(|_| shakes).map(|at| at + SHAKEN)].into_iter().flatten().min()
    }
}

fn second_held(report: &[u8]) -> Option<Pad> {
    if report.len() < 46 {
        return None;
    }
    let mut pad = Pad::default();
    let [first, second, third, fourth] = bytes(report, 2)?;
    press(&mut pad, first, &[(0x01, South), (0x02, East), (0x04, West), (0x08, North)]);
    press(&mut pad, first, &[(0x10, Misc1), (0x20, RightStick), (0x40, Start), (0x80, RightPaddle1)]);
    press(&mut pad, second, &[(0x01, RightPaddle2), (0x02, RightShoulder), (0x40, Back), (0x80, LeftStick)]);
    press(&mut pad, second, &[(0x04, DPadDown), (0x08, DPadRight), (0x10, DPadLeft), (0x20, DPadUp)]);
    press(&mut pad, third, &[(0x01, Guide), (0x02, LeftPaddle1), (0x04, LeftPaddle2), (0x08, LeftShoulder), (0x10, Misc4), (0x40, Misc2)]);
    press(&mut pad, fourth, &[(0x01, Misc3), (0x04, Touchpad), (0x10, Misc6), (0x20, Misc5)]);
    TRIGGERS.into_iter().zip([bytes(report, 6)?, bytes(report, 8)?]).for_each(|(axis, at)| pad.set_axis(axis, trigger(at)));
    both_sticks(&mut pad, bytes(report, 10)?);
    // (Newer ones say first when they were touched.)
    let at = if report[0] == 0x47 { [20, 26] } else { [18, 24] };
    touch(&mut pad, report, [fourth & 0x02 != 0, third & 0x20 != 0], at);
    Some(pad)
}

/// Bluetooth's reports hold this much of a packet, after their number and which piece it is.
const PIECE: usize = 18;

/// Send the first controller a command.
fn tell(controller: &mut Controller, command: &[u8]) -> Result<bool, Gone> {
    if controller.listed.bluetooth {
        let pieces = command.chunks(PIECE).count();
        return Ok(command.chunks(PIECE).zip(0..).all(|(piece, at)| {
            let last = if usize::from(at) + 1 == pieces { 0x40 } else { 0 };
            controller.set_feature(&report(3, &[&[0x80 | last | at], piece].concat(), PIECE + 2)).is_ok()
        }));
    }
    let command = report(0, command, 65);
    insist(controller, |controller| controller.set_feature(&command).ok()).map(|sent| sent.is_some())
}

/// Try something till it works. (A controller that is wireless fails till its radio has been there and back.)
fn insist<T>(controller: &mut Controller, mut what: impl FnMut(&mut Controller) -> Option<T>) -> Result<Option<T>, Gone> {
    for _ in 0..50 {
        if let Some(done) = what(controller) {
            return Ok(Some(done));
        }
        controller.sleep(Duration::from_micros(500))?;
    }
    Ok(None)
}

/// The first controller's answer to a command.
fn answer(controller: &mut Controller) -> Result<Option<Vec<u8>>, Gone> {
    if !controller.listed.bluetooth {
        return insist(controller, |controller| controller.feature(0, 65).ok().map(|answer| answer[1..].to_vec()));
    }
    let mut pieces = Pieces::default();
    for _ in 0..16 {
        // (Windows and macOS have the number twice.)
        let twice = usize::from(cfg!(any(windows, target_os = "macos")));
        let piece = controller.feature(3, PIECE + 2 + twice).ok();
        if let Some(packet) = piece.as_deref().and_then(|piece| pieces.add(piece.get(twice..)?)) {
            return Ok(Some(packet));
        }
    }
    Ok(None)
}

/// Have the first controller be nothing but a gamepad. This says how long it is from one of its reports to the next.
fn set_up(controller: &mut Controller) -> Result<Option<Duration>, Gone> {
    if !tell(controller, &[GET_ATTRIBUTES])? {
        return Ok(None);
    }
    let mut attributes = None;
    for _ in 0..10 {
        attributes = answer(controller)?.filter(|answer| answer.first() == Some(&GET_ATTRIBUTES));
        if attributes.is_some() {
            break;
        }
    }
    let Some([_, length, attributes @ ..]) = attributes.as_deref() else { return Ok(None) };
    let length = usize::from(*length);
    if length > attributes.len() + 2 {
        return Ok(None);
    }
    // (The last counts if it is there twice.)
    let every = attributes[..length.min(attributes.len())].as_chunks::<5>().0.iter().rev().find(|said| said[0] == EVERY_MICROSECONDS);
    let every = every.map_or(9000, |[_, every @ ..]| u32::from_le_bytes(*every));
    let settings = set(&[(WIRELESS_PACKETS, 2), (LEFT_TRACKPAD, NOTHING), (RIGHT_TRACKPAD, NOTHING), (SMOOTH_MOUSE, 0)]);
    let is_set = tell(controller, &[CLEAR_MAPPINGS])? && tell(controller, &[DEFAULT_SETTINGS, 0])? && tell(controller, &settings)?;
    Ok(is_set.then(|| Duration::from_micros(every.into())))
}

/// The attribute that says how long it is from one report to the next.
const EVERY_MICROSECONDS: u8 = 11;

/// What the first controller is, which says something so often.
fn about(controller: &Controller, every: Duration) -> Info {
    let rate = if every.is_zero() { 0.0 } else { 1_000_000.0 / every.as_micros() as f32 };
    let info = controller.info().named("Steam Controller").with(&[LeftPaddle1, RightPaddle1]).sensing(rate);
    Info {
        connection: if dongle(&controller.listed) { Connection::Wireless } else { info.connection },
        // (Windows has none of its own.)
        serial: info.serial.filter(|_| !cfg!(windows)),
        ..info
    }
}

fn first(controller: &mut Controller) -> Result<(), Gone> {
    let every = if !dongle(&controller.listed) {
        let Some(every) = set_up(controller)? else { return Ok(()) };
        Some(every)
    } else if tell(controller, &[GET_WIRELESS_STATE])? {
        None
    } else {
        return Ok(());
    };
    controller.found(about(controller, every.unwrap_or(Duration::from_millis(9))));
    let _changed = controller.changed();
    let gone = read_first(controller, every);
    // It is a mouse again for the system. (If it has gone, this does nothing.)
    for command in [vec![DEFAULT_MAPPINGS], vec![DEFAULT_SETTINGS, 0], set(&[(RIGHT_TRACKPAD, MOUSE)])] {
        let _ = tell(controller, &command);
    }
    gone
}

/// Read one that says something so often, if it is there now.
fn read_first(controller: &mut Controller, mut every: Option<Duration>) -> Result<(), Gone> {
    if every.is_some() {
        controller.holds(Pad::default());
    }
    let (mut pieces, mut state, mut at) = (Pieces::default(), State::default(), Duration::ZERO);
    loop {
        let bluetooth = controller.listed.bluetooth;
        let packet = match controller.attend(EVER, |report, _| if bluetooth { pieces.add(report) } else { Some(report.to_vec()) })? {
            Heard::Said(packet) => packet,
            Heard::Asked(_, Ask::Sensors(wanted)) => {
                tell(controller, &set(&[sensing(wanted)]))?;
                continue;
            }
            Heard::Asked(_, Ask::Send(report)) if report.len() == 65 => {
                if bluetooth {
                    tell(controller, &report[1..])?;
                } else {
                    insist(controller, |controller| controller.set_feature(&report).ok())?;
                }
                continue;
            }
            _ => continue,
        };
        let (now, holds) = match &packet[..] {
            [0x01, 0x00, 0x03, length, event, ..] if *length > 0 => (*event != 1, false),
            // (What says it has come may have been missed.)
            packet if state.take(packet).is_some() => (true, true),
            _ => continue,
        };
        if now && every.is_none() {
            (state, at) = (State::default(), Duration::ZERO);
            // (If it is a new one that wants to be the dongle's, it is.)
            tell(controller, &[TAKE_IT])?;
            every = set_up(controller)?;
            if let Some(every) = every {
                controller.is(about(controller, every));
                controller.holds(Pad::default());
            }
        } else if !now && every.take().is_some() {
            controller.away();
        }
        if let Some(every) = every.filter(|_| holds) {
            at += every;
            let mut said = Said { pad: state.pad(), ..Said::default() };
            feels(&mut said, at, state.felt, 1.0);
            controller.says(&mut said);
        }
    }
}

/// A packet whose pieces come one by one.
#[derive(Default)]
struct Pieces(Vec<u8>);

impl Pieces {
    /// Add a report's, and have the whole packet if that was its last.
    fn add(&mut self, report: &[u8]) -> Option<Vec<u8>> {
        // (It may still send its mouse's, and empty ones.)
        let [3, which, piece @ ..] = report else { return None };
        if piece.len() != PIECE {
            self.0.clear();
            return None;
        }
        if which & 0x80 == 0 {
            return None;
        }
        let at = usize::from(which & 0x07);
        if at * PIECE != self.0.len() {
            self.0.clear();
            if at != 0 {
                return None;
            }
        }
        self.0.extend(piece);
        (which & 0x40 != 0).then(|| std::mem::take(&mut self.0))
    }
}

/// What the first controller holds, which a Bluetooth packet has only what is new of.
#[derive(Default)]
struct State {
    buttons: [u8; 3],
    triggers: [u8; 2],
    stick: [f32; 2],
    right_stick: [f32; 2],
    /// How it sped up and how it turned.
    felt: [f32; 6],
}

/// In the third byte of the buttons: whether there is a finger on each trackpad, the stick's button, and whether the stick
/// and the left trackpad are both in use.
const LEFT_FINGER: u8 = 0x08;
const RIGHT_FINGER: u8 = 0x10;
const STICK: u8 = 0x40;
const BOTH: u8 = 0x80;

impl State {
    /// Take what a packet says, if it is one that says this.
    fn take(&mut self, packet: &[u8]) -> Option<()> {
        let pair = |at: usize| Some([bytes(packet, at)?, bytes(packet, at + 2)?].map(|place| f32::from(i16::from_le_bytes(place))));
        let mut feels = |from: usize, at: usize| {
            let felt = packet.get(at..at + 6)?;
            self.felt[from..from + 3].copy_from_slice(&[0, 2, 4].map(|at| number(felt, at)));
            Some(())
        };
        if let [0x01, 0x00, kind, ..] = packet {
            // (The second kind has at most one of the two.)
            match kind {
                1 => drop((feels(0, 28)?, feels(3, 34)?)),
                7 => match packet.get(24)? {
                    2 => feels(0, 25)?,
                    3 => feels(3, 25)?,
                    _ => {}
                },
                _ => return None,
            }
            let (left, right) = (pair(16)?, pair(20)?);
            self.buttons = bytes(packet, 8)?;
            self.triggers = bytes(packet, 11)?;
            self.touched(right);
            let third = &mut self.buttons[2];
            // It has the stick and the left trackpad in one place, and says which by the finger. With both in use it
            // has them in turn.
            if *third & LEFT_FINGER == 0 {
                self.stick = left;
                // (Old ones have the trackpad's click for the stick's.)
                if *third & (BOTH | 0x02) == 0x02 {
                    *third |= STICK;
                }
            } else if *third & BOTH == 0 {
                self.stick = [0.0; 2];
            }
            return Some(());
        }
        let [has, more, ..] = *packet else { return None };
        if has & 0x0f != 4 {
            return None;
        }
        let mut at = 2;
        let mut part = |there: bool, length: usize| {
            let from = at;
            at += if there { length } else { 0 };
            there.then_some(from)
        };
        let (buttons, triggers, _) = (part(has & 0x10 != 0, 3), part(has & 0x20 != 0, 2), part(has & 0x40 != 0, 3));
        let (stick, _, right) = (part(has & 0x80 != 0, 4), part(more & 0x01 != 0, 4), part(more & 0x02 != 0, 4));
        let (sped_up, turned) = (part(more & 0x04 != 0, 6), part(more & 0x08 != 0, 6));
        if let Some(at) = sped_up {
            feels(0, at)?;
        }
        if let Some(at) = turned {
            feels(3, at)?;
        }
        if let Some(at) = buttons {
            self.buttons = bytes(packet, at)?;
        }
        if let Some(at) = triggers {
            self.triggers = bytes(packet, at)?;
        }
        if let Some(at) = stick {
            self.stick = pair(at)?;
        }
        if let Some(at) = right {
            self.touched(pair(at)?);
        }
        Some(())
    }

    /// The right trackpad is the right stick. It is turned on the controller, and where it is touched is a little off.
    fn touched(&mut self, [x, y]: [f32; 2]) {
        let (sin, cos) = 15f32.to_radians().sin_cos();
        let off = if self.buttons[2] & RIGHT_FINGER != 0 { 1000.0 } else { 0.0 };
        self.right_stick = [cos * x - sin * y + off, sin * x + cos * y + off];
    }

    fn pad(&self) -> Pad {
        let mut pad = Pad::default();
        let [first, second, third] = self.buttons;
        shared_buttons(&mut pad, [first, second]);
        press(&mut pad, second, &[(0x80, LeftPaddle1)]);
        press(&mut pad, third, &[(0x01, RightPaddle1), (0x04, RightStick), (STICK, LeftStick)]);
        // (They are pressed all the way well before their most.)
        let all_the_way = |at: u8| f32::from(u16::from(at) << 7 | u16::from(at)) / 26000.0;
        TRIGGERS.into_iter().zip(self.triggers).for_each(|(axis, at)| pad.set_axis(axis, all_the_way(at)));
        let ([x, y], [right_x, right_y]) = (self.stick, self.right_stick);
        sticks(&mut pad, [x, -y, right_x, -right_y].map(|place| place / 32767.0));
        pad
    }
}

#[cfg(test)]
mod tests {
    use super::super::controller::bench::{Bench, Script};
    use super::super::tests::buttons;
    use super::*;

    /// A packet in pieces is taken when its last comes, and not if one is missing.
    #[test]
    fn a_packet_comes_in_pieces() {
        let piece = |which: u8, byte: u8| [&[3, which][..], &[byte; PIECE]].concat();
        let mut pieces = Pieces::default();
        assert_eq!(pieces.add(&piece(0xc0, 1)), Some(vec![1; PIECE]));
        assert_eq!(pieces.add(&piece(0x80, 1)), None);
        assert_eq!(pieces.add(&piece(0xc1, 1)).map(|packet| packet.len()), Some(2 * PIECE));
        assert_eq!([pieces.add(&piece(0x80, 1)), pieces.add(&piece(0xc2, 1)), pieces.add(&piece(0xc1, 1))], [None, None, None]);
        assert_eq!(pieces.add(&piece(0xc0, 2)), Some(vec![2; PIECE]));
    }

    /// A dongle's controller is there once the dongle says so, and while it does.
    #[test]
    fn a_dongles_controller_comes_and_goes() {
        let id = (VENDOR_VALVE, PRODUCT_VALVE_STEAM_CONTROLLER_DONGLE);
        let script = Script { features: [(0, report(0, &[GET_ATTRIBUTES], 65))].into(), ..Script::default() };
        let mut bench = Bench::new(Listed { id, interface: Some(1), ..Listed::default() }, script, &[]);
        assert!(bench.found.is_some() && bench.pad.is_none());
        assert!(bench.says(&[1, 0, 3, 1, 2]).is_some());
        let mut state = [0; 64];
        (state[0], state[2], state[8]) = (1, 1, 0x80);
        assert_eq!(buttons(&bench.says(&state).unwrap()), [South]);
        assert!(bench.says(&[1, 0, 3, 1, 1]).is_none());
    }

    /// The second one forgets what it is told after a while.
    #[test]
    fn the_second_is_told_again() {
        let id = (VENDOR_VALVE, 0x1302);
        let mut bench = Bench::new(Listed { id, ..Listed::default() }, Script::default(), &[]);
        bench.wait(Duration::from_millis(5900));
        assert_eq!(bench.set.drain(..).map(|set| [set[1], set[3]]).collect::<Vec<_>>(), [[SET, LIZARD_MODE]; 2]);
        bench.asks(Ask::Rumble([0x1234, 0], Duration::from_millis(100)));
        bench.wait(Duration::from_secs(1));
        let shakes: Vec<_> = bench.written.drain(..).map(|said| [said[4], said[5]]).collect();
        assert_eq!(shakes, [[0x34, 0x12], [0x34, 0x12], [0x34, 0x12], [0, 0]]);
    }
}
