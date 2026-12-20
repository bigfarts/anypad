//! The GameCube's controllers, by their adapters: Nintendo's for the Wii U, the ones made like it, and EVORETRO's, which
//! are HID devices of their own kind with their switch on PC. Each has four controllers.

use super::controller::{EVER, Heard};
use super::{Controller, FIRST, Gone, Kind, STICKS, TRIGGERS, bytes, press};
use crate::Button::{self, *};
use crate::devices::ids::*;
use crate::gamepad::{Ask, Connection, Info};
use crate::pads::Pad;
use std::time::Duration;

pub(super) const ADAPTER: Kind = Kind { may_be: |info, _| info.id == (VENDOR_NINTENDO, PRODUCT_NINTENDO_GAMECUBE_ADAPTER), run: nintendos };

pub(super) const EVORETRO: Kind = Kind {
    may_be: |info, _| {
        matches!(
            info.id,
            (VENDOR_DRAGONRISE, PRODUCT_EVORETRO_GAMECUBE_ADAPTER1 | PRODUCT_EVORETRO_GAMECUBE_ADAPTER2 | PRODUCT_EVORETRO_GAMECUBE_ADAPTER3)
        )
    },
    run: evoretros,
};

const CONTROLLERS: usize = 4;

/// How far the sticks and triggers of one have been found to go, from the least to the most. No controller says how far
/// its own do.
#[derive(Clone, Copy)]
struct Ranges([(u8, u8); 6]);

impl Ranges {
    /// How far they go at least. (A trigger may rest further up than it does here.)
    const LEAST: Ranges = Ranges([(40, 216); 6]);

    /// Where the sticks and the triggers are, with the sticks' up more.
    fn axes(&mut self, pad: &mut Pad, places: [u8; 6]) {
        for (at, (axis, place)) in STICKS.into_iter().chain(TRIGGERS).zip(places).enumerate() {
            let (least, most) = &mut self.0[at];
            (*least, *most) = ((*least).min(place), (*most).max(place));
            let part = f32::from(place - *least) / f32::from(*most - *least);
            let along = part * 2.0 - 1.0;
            pad.set_axis(axis, if at >= 4 { part } else if at % 2 == 1 { -along } else { along });
        }
    }
}

/// What the one in a place is, which says whose it is. `rumble` is whether the adapter has the power for its motor.
fn info(controller: &Controller, which: u8, connection: Connection, rumble: bool) -> Info {
    let buttons = vec![South, East, West, North, Start, RightShoulder, DPadUp, DPadDown, DPadLeft, DPadRight, Misc3, Misc4];
    Info { buttons, connection, rumble, player: Some(which), ..controller.info().named("Nintendo GameCube Controller") }
}

/// One of Nintendo's.
struct One {
    ranges: Ranges,
    connection: Connection,
    rumbles: bool,
}

/// Nintendo's, whose every report has all four.
fn nintendos(controller: &mut Controller) -> Result<(), Gone> {
    if controller.write(&[0x13]).is_err() {
        return Ok(());
    }
    controller.sleep(Duration::from_millis(10))?;
    (0..CONTROLLERS as u8).for_each(|which| controller.found_in(which, info(controller, which, Connection::Wired, false), None));
    let mut here = [const { None::<One> }; CONTROLLERS];
    // What every motor does, with the report's number.
    let mut motors = [0x11, 0, 0, 0, 0];
    loop {
        let heard = controller.attend(EVER, |report, _| (report.first() == Some(&0x21)).then(|| bytes::<36>(report, 1)).flatten())?;
        let before = motors;
        match heard {
            Heard::Said(places) => {
                for ((which, one), place) in (0..).zip(&mut here).zip(places.as_chunks::<9>().0) {
                    // (It is there on a wire or without one.)
                    if place[0] & 0x30 == 0 {
                        if one.take().is_some() {
                            motors[1 + usize::from(which)] = 0;
                            controller.away_in(which);
                        }
                        continue;
                    }
                    // (The motors' power comes over the adapter's second plug. A WaveBird has none.)
                    let connection = if place[0] & 0x20 != 0 { Connection::Wireless } else { Connection::Wired };
                    let rumbles = place[0] & 0x04 != 0 && connection == Connection::Wired;
                    if !one.as_ref().is_some_and(|one| (one.connection, one.rumbles) == (connection, rumbles)) {
                        controller.is_in(which, info(controller, which, connection, rumbles));
                    }
                    let one = one.get_or_insert(One { ranges: Ranges::LEAST, connection, rumbles });
                    (one.connection, one.rumbles) = (connection, rumbles);
                    controller.holds_in(which, held(&mut one.ranges, place));
                }
            }
            Heard::Asked(which, Ask::Rumble(sounds, _)) if here[usize::from(which)].as_ref().is_some_and(|one| one.rumbles) => {
                motors[1 + usize::from(which)] = (sounds != [0; 2]).into();
            }
            Heard::Asked(..) | Heard::Time | Heard::Nothing => {}
        }
        if motors != before {
            controller.send(&motors);
        }
    }
}

fn held(ranges: &mut Ranges, place: &[u8; 9]) -> Pad {
    const ROUND: [(u8, Button); 8] =
        [(0x01, South), (0x02, West), (0x04, East), (0x08, North), (0x10, DPadLeft), (0x20, DPadRight), (0x40, DPadDown), (0x80, DPadUp)];
    let mut pad = Pad::default();
    press(&mut pad, place[1], &ROUND);
    // (The last are the triggers' clicks, at their ends.)
    press(&mut pad, place[2], &[(0x01, Start), (0x02, RightShoulder), (0x04, Misc4), (0x08, Misc3)]);
    ranges.axes(&mut pad, std::array::from_fn(|at| place[3 + at]));
    pad
}

/// How often EVORETRO's are told to keep their motors on. They stop soon after the last.
const AGAIN: Duration = Duration::from_millis(16);

/// EVORETRO's, whose every report has one. It doesn't say which are there.
fn evoretros(controller: &mut Controller) -> Result<(), Gone> {
    let first = controller.read(FIRST)?;
    // (Those before their firmware's version 7 don't rumble.)
    let rumbles = first.as_ref().is_some_and(|report| report.len() == NEW);
    // (Windows has a device for each.)
    let controllers = if cfg!(windows) { 1 } else { CONTROLLERS };
    for which in 0..controllers as u8 {
        controller.found_in(which, info(controller, which, Connection::Wired, rumbles), None);
        controller.holds_in(which, Pad::default());
    }
    let mut ranges = [Ranges::LEAST; CONTROLLERS];
    let mut held = |report: &[u8]| {
        let (which, place, turned) = match report.len() {
            NEW => (0, report, false),
            // The ones before say which, and have its yellow stick the other way around.
            10 => (usize::from(report[0]).checked_sub(1)?, &report[1..], true),
            _ => return None,
        };
        let which = if cfg!(windows) { 0 } else { which };
        Some((which as u8, held_on_pc(ranges.get_mut(which)?, place, turned)))
    };
    if let Some((which, pad)) = first.as_deref().and_then(&mut held) {
        controller.holds_in(which, pad);
    }
    // (All have the same motor.)
    let mut turns = false;
    loop {
        match controller.attend(EVER, |report, _| held(report))? {
            Heard::Said((which, pad)) => {
                controller.holds_in(which, pad);
                continue;
            }
            Heard::Asked(_, Ask::Rumble(sounds, _)) if rumbles && turns != (sounds != [0; 2]) => turns = !turns,
            Heard::Time if turns => {}
            Heard::Asked(..) | Heard::Time | Heard::Nothing => continue,
        }
        let strength = if turns { 0xff } else { 0 };
        controller.send(&[0, strength, strength]);
        controller.wakes = turns.then(|| controller.now() + AGAIN);
    }
}

/// How long the reports of their newer firmware are.
const NEW: usize = 9;

fn held_on_pc(ranges: &mut Ranges, place: &[u8], turned: bool) -> Pad {
    let mut pad = Pad::default();
    press(&mut pad, place[0], &[(0x01, East), (0x02, South), (0x04, West), (0x08, North), (0x10, Misc3), (0x20, Misc4), (0x80, RightShoulder)]);
    press(&mut pad, place[1], &[(0x02, Start), (0x10, DPadUp), (0x20, DPadRight), (0x40, DPadDown), (0x80, DPadLeft)]);
    let yellow = |at: usize, turned: bool| if turned { 0xff - place[at] } else { place[at] };
    ranges.axes(&mut pad, [place[2], 0xff - place[3], yellow(5, turned), yellow(4, !turned), place[6], place[7]]);
    pad
}

#[cfg(test)]
mod tests {
    use super::super::Listed;
    use super::super::controller::bench::{Bench, Script};
    use super::super::tests::buttons;
    use super::*;
    use crate::Axis;

    fn adapter() -> Bench {
        let info = Listed { id: (VENDOR_NINTENDO, PRODUCT_NINTENDO_GAMECUBE_ADAPTER), ..Listed::default() };
        Bench::new(info, Script::default(), &[])
    }

    /// A report with these four, the sticks at rest.
    fn report(slots: [[u8; 3]; 4]) -> Vec<u8> {
        [0x21].into_iter().chain(slots.into_iter().flat_map(|slot| slot.into_iter().chain([128, 128, 128, 128, 40, 40]))).collect()
    }

    #[test]
    fn four_controllers_come_and_go() {
        let mut bench = adapter();
        assert_eq!(bench.written, [[0x13]]);
        bench.says(&report([[0x10, 0x01, 0], [0; 3], [0x24, 0, 0x01], [0; 3]]));
        assert_eq!(bench.pads.map(|pad| pad.map(|pad| buttons(&pad))), [Some(vec![South]), None, Some(vec![Start]), None]);
        bench.says(&report([[0; 3], [0; 3], [0x24, 0x80, 0x02], [0x10, 0x02, 0]]));
        assert_eq!(bench.pads.map(|pad| pad.map(|pad| buttons(&pad))), [None, None, Some(vec![RightShoulder, DPadUp]), Some(vec![West])]);
        bench.goes();
        assert_eq!(bench.pads, [None; 4]);
    }

    /// A stick goes to its end at least where every one does, and further if this one is seen to.
    #[test]
    fn a_stick_that_goes_further_is_followed() {
        let mut bench = adapter();
        let mut at = |x: u8, y: u8| {
            let mut report = report([[0x10, 0, 0], [0; 3], [0; 3], [0; 3]]);
            (report[4], report[5]) = (x, y);
            bench.says(&report).map(|pad| (pad.axis(Axis::LeftX), pad.axis(Axis::LeftY))).unwrap()
        };
        assert_eq!(at(128, 128), (0.0, 0.0));
        assert_eq!(at(216, 216), (1.0, -1.0));
        assert_eq!(at(255, 40), (1.0, 1.0));
        assert!(at(216, 40).0 < 0.7);
    }
}
