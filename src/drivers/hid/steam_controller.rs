//! Valve's controllers: both Steam Controllers, and the Steam Deck's own. Till they are told otherwise they are a mouse
//! and a keyboard too.

use super::controller::{EVER, Heard};
use super::{Controller, Gone, Listed, Kind, TRIGGERS, bytes, place, press, sticks};
use crate::Button::*;
use crate::devices;
use crate::devices::ids::*;
use crate::pads::Pad;
use std::io;
use std::time::Duration;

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
const GET_WIRELESS_STATE: u8 = 0xb4;

// Settings:
const LEFT_TRACKPAD: u8 = 7;
const RIGHT_TRACKPAD: u8 = 8;
const LIZARD_MODE: u8 = 9;
const SMOOTH_MOUSE: u8 = 24;
const WIRELESS_PACKETS: u8 = 49;
const LEFT_CLICK_PRESSURE: u8 = 52;
const RIGHT_CLICK_PRESSURE: u8 = 53;
/// What a trackpad does if it does nothing but say where it is touched.
const NOTHING: u16 = 7;
const MOUSE: u16 = 0;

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

/// How often the Deck's and the second controller are told not to be a mouse, which they are again after a while.
const REMINDED: Duration = Duration::from_secs(2);

fn deck(controller: &mut Controller) -> Result<(), Gone> {
    // (Its mouse and its keyboard look the same, and say nothing.)
    if controller.read(Duration::from_millis(16))?.is_none() {
        return Ok(());
    }
    let tell = |controller: &mut Controller, settings: &[(u8, u16)]| -> io::Result<()> {
        controller.set_feature(&report(0, &[CLEAR_MAPPINGS], 65))?;
        controller.set_feature(&report(0, &set(settings), 65))?;
        // (It may have an answer waiting, which nobody needs.)
        let _ = controller.feature(0, 65);
        Ok(())
    };
    let settings =
        [(SMOOTH_MOUSE, 0), (LEFT_TRACKPAD, NOTHING), (RIGHT_TRACKPAD, NOTHING), (LEFT_CLICK_PRESSURE, 0xffff), (RIGHT_CLICK_PRESSURE, 0xffff)];
    if tell(controller, &settings).is_err() {
        return Ok(());
    }
    controller.found(controller.info());
    controller.holds(Pad::default());
    let mut due = controller.now() + REMINDED;
    loop {
        if let Heard::Said(pad) = controller.attend(due.saturating_duration_since(controller.now()), |report, _| deck_held(report))? {
            controller.holds(pad);
        }
        if controller.now() >= due {
            let _ = tell(controller, &[(RIGHT_TRACKPAD, NOTHING)]);
            due = controller.now() + REMINDED;
        }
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
    Some(pad)
}

fn second(controller: &mut Controller) -> Result<(), Gone> {
    enum Said {
        Here(bool),
        Holds(Pad),
    }
    controller.found(controller.info());
    let mut here = !dongle(&controller.listed);
    if here {
        controller.holds(Pad::default());
    }
    let mut due = controller.now();
    loop {
        if here && controller.now() >= due {
            let _ = controller.set_feature(&report(1, &set(&[(LIZARD_MODE, 0)]), 64));
            due = controller.now() + REMINDED;
        }
        let wait = if here { due.saturating_duration_since(controller.now()) } else { EVER };
        let said = controller.attend(wait, |report, _| match *report {
            [0x42 | 0x45 | 0x47, ..] => second_held(report).map(Said::Holds),
            [0x46 | 0x79, 1, ..] => Some(Said::Here(false)),
            [0x46 | 0x79, 2, ..] => Some(Said::Here(true)),
            _ => None,
        })?;
        match said {
            Heard::Said(Said::Holds(pad)) => {
                // (What says it has come may have been missed.)
                if !here {
                    (here, due) = (true, controller.now());
                }
                controller.holds(pad);
            }
            Heard::Said(Said::Here(now)) if now != here => {
                (here, due) = (now, controller.now());
                if here { controller.holds(Pad::default()) } else { controller.away() }
            }
            _ => {}
        }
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

/// Have the first controller be nothing but a gamepad.
fn set_up(controller: &mut Controller) -> Result<bool, Gone> {
    if !tell(controller, &[GET_ATTRIBUTES])? {
        return Ok(false);
    }
    let mut answers = false;
    for _ in 0..10 {
        answers |= answer(controller)?.is_some_and(|answer| answer.first() == Some(&GET_ATTRIBUTES));
        if answers {
            break;
        }
    }
    let settings = set(&[(WIRELESS_PACKETS, 2), (LEFT_TRACKPAD, NOTHING), (RIGHT_TRACKPAD, NOTHING), (SMOOTH_MOUSE, 0)]);
    Ok(answers && tell(controller, &[CLEAR_MAPPINGS])? && tell(controller, &[DEFAULT_SETTINGS, 0])? && tell(controller, &settings)?)
}

fn first(controller: &mut Controller) -> Result<(), Gone> {
    let dongle = dongle(&controller.listed);
    if !if dongle { tell(controller, &[GET_WIRELESS_STATE])? } else { set_up(controller)? } {
        return Ok(());
    }
    controller.found(controller.info());
    let _changed = controller.changed();
    let gone = read_first(controller, !dongle);
    // It is a mouse again for the system. (If it has gone, this does nothing.)
    for command in [vec![DEFAULT_MAPPINGS], vec![DEFAULT_SETTINGS, 0], set(&[(RIGHT_TRACKPAD, MOUSE)])] {
        let _ = tell(controller, &command);
    }
    gone
}

fn read_first(controller: &mut Controller, mut here: bool) -> Result<(), Gone> {
    if here {
        controller.holds(Pad::default());
    }
    let (mut pieces, mut state) = (Pieces::default(), State::default());
    loop {
        let bluetooth = controller.listed.bluetooth;
        let said = controller.attend(EVER, |report, _| if bluetooth { pieces.add(report) } else { Some(report.to_vec()) })?;
        let Heard::Said(packet) = said else { continue };
        let now = match &packet[..] {
            [0x01, 0x00, 0x03, length, event, ..] if *length > 0 => *event != 1,
            // (What says it has come may have been missed.)
            packet if state.take(packet).is_some() => true,
            _ => continue,
        };
        if now && !here {
            state = State::default();
            here = set_up(controller)?;
        } else if !now && here {
            here = false;
            controller.away();
        }
        if here {
            controller.holds(state.pad());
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
        if let [0x01, 0x00, kind, ..] = packet {
            if !matches!(kind, 1 | 7) {
                return None;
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
}
