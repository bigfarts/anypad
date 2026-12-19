//! The Xbox 360's controllers, wired and through the wireless receiver, and the many made like them.

use super::controller::{EVER, Heard, Said};
use super::plain::{Plain, run, running_down};
use super::{Controller, Gone, Listed, Kind, coarse, place, press, sticks, triggers};
use crate::Button::*;
use crate::devices::PadType;
use crate::devices::ids::*;
use crate::gamepad::{Ask, Connection, Info};
use crate::pads::Pad;
use std::time::Duration;

pub(super) const WIRED: Kind = Kind { may_be: wired_may_be, run: wired };

pub(super) const WIRELESS: Kind = Kind { may_be: wireless_may_be, run: wireless };

/// The protocol of a receiver's interfaces.
const WIRELESS_PROTOCOL: u8 = 129;

/// Whether it is the gamepad Steam gives its games, which on macOS says it is a wired controller.
fn steams_own(info: &Listed) -> bool {
    cfg!(target_os = "macos") && info.id == (VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRED_CONTROLLER) && info.version == 0
}

fn wired_may_be(info: &Listed, pad_type: PadType) -> bool {
    match info.id {
        (VENDOR_ASTRO, PRODUCT_ASTRO_C40_XBOX360) => return true,
        // (A SHIELD's doesn't talk like one.)
        (VENDOR_NVIDIA, _) | (VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRELESS_RECEIVER | PRODUCT_XBOX360_WIRELESS_RECEIVER_THIRDPARTY2) => return false,
        _ => {}
    }
    // (The other interfaces are its headset's and its keyboard's.)
    if info.class.2 == WIRELESS_PROTOCOL || info.interface.is_some_and(|interface| interface > 0) {
        return false;
    }
    if cfg!(target_os = "macos") && info.class == (0, 0, 0) {
        // The other HID devices are the system's own driver's, and are read through its GameController. One it has no
        // driver for is read over raw USB, and has a class.
        return info.driver_360 || steams_own(info);
    }
    pad_type == PadType::Xbox360
}

fn wireless_may_be(info: &Listed, pad_type: PadType) -> bool {
    let receiver = matches!(
        info.id,
        (
            VENDOR_MICROSOFT,
            PRODUCT_XBOX360_WIRELESS_RECEIVER | PRODUCT_XBOX360_WIRELESS_RECEIVER_THIRDPARTY1 | PRODUCT_XBOX360_WIRELESS_RECEIVER_THIRDPARTY2
        )
    );
    (receiver && info.class.2 == 0) || (pad_type == PadType::Xbox360 && info.class.2 == WIRELESS_PROTOCOL)
}

fn wired(controller: &mut Controller) -> Result<(), Gone> {
    let driver_360 = controller.listed.driver_360;
    let up = if driver_360 || steams_own(&controller.listed) { -1 } else { 1 };
    run(controller, Info { rumble: true, player_light: true, ..controller.info() }, None, Wired { driver_360, up })
}

struct Wired {
    driver_360: bool,
    /// 1 where up is more.
    up: i32,
}

impl Plain for Wired {
    fn read(&mut self, report: &[u8], _: Duration, said: &mut Said) -> Option<()> {
        if report.first() == Some(&0) { held(&mut said.pad, report, self.up) } else { None }
    }

    fn does(&mut self, controller: &mut Controller, ask: Ask) {
        match ask {
            Ask::Rumble(motors, _) => {
                let [low, high] = coarse(motors);
                // (That driver wants its 0 sent too.)
                let (short, long) = ([0, 0x00, 0x04, low, high], [0, 0x08, 0, low, high, 0, 0, 0]);
                controller.send(if self.driver_360 { &short } else { &long });
            }
            Ask::Player(player) => controller.send(&[0x01, 0x03, light(player)]),
            _ => {}
        }
    }
}

/// What has one of the four lights around the guide button on, or none.
fn light(player: Option<u8>) -> u8 {
    player.map_or(0, |player| 6 + player % 4)
}

/// A receiver, which has an interface for each of four controllers.
fn wireless(controller: &mut Controller) -> Result<(), Gone> {
    // Have it say if there is one now.
    if controller.write(&[0x08, 0x00, 0x0f, 0xc0, 0, 0, 0, 0, 0, 0, 0, 0]).is_err() {
        return Ok(());
    }
    let info = controller.info().named("Xbox 360 Wireless Controller");
    controller.found(Info { rumble: true, player_light: true, connection: Connection::Wireless, ..info });
    let mut pad: Option<Pad> = None;
    loop {
        match controller.attend(EVER, |report, _| Some(report.to_vec()))? {
            Heard::Said(report) => match (&report[..], &mut pad) {
                ([0x08, state], there) => {
                    let is_there = state & 0x80 != 0;
                    if is_there != there.is_some() {
                        *there = is_there.then(Pad::default);
                        if let Some(pad) = there { controller.holds(*pad) } else { controller.away() }
                    }
                }
                (report, Some(pad)) if report.len() == 29 => {
                    match report {
                        // What it is, and how full its battery is:
                        [0x00, 0x0f, 0x00, 0xf0, ..] => pad.set_battery(running_down(report[17])),
                        [0x00, 0x00, 0x00, 0x13, left, ..] => pad.set_battery(running_down(*left)),
                        [0x00, kind, _, _, state @ ..] if kind & 1 != 0 => drop(held(pad, state, 1)),
                        _ => continue,
                    }
                    controller.holds(*pad);
                }
                _ => {}
            },
            Heard::Asked(_, Ask::Rumble(motors, _)) => {
                let [low, high] = coarse(motors);
                controller.send(&[0x00, 0x01, 0x0f, 0xc0, 0, low, high, 0, 0, 0, 0, 0]);
            }
            Heard::Asked(_, Ask::Player(player)) => controller.send(&[0x00, 0x00, 0x08, 0x40 + light(player), 0, 0, 0, 0, 0, 0, 0, 0]),
            _ => {}
        }
    }
}

/// What a report says. `up` is 1 where up is more.
fn held(pad: &mut Pad, report: &[u8], up: i32) -> Option<()> {
    let [first, second, left, right, places @ ..] = super::bytes::<12>(report, 2)?;
    press(pad, first, &[(0x01, DPadUp), (0x02, DPadDown), (0x04, DPadLeft), (0x08, DPadRight)]);
    press(pad, first, &[(0x10, Start), (0x20, Back), (0x40, LeftStick), (0x80, RightStick)]);
    press(pad, second, &[(0x01, LeftShoulder), (0x02, RightShoulder), (0x04, Guide)]);
    press(pad, second, &[(0x10, South), (0x20, East), (0x40, West), (0x80, North)]);
    triggers(pad, [left, right]);
    let at = |stick: usize| i32::from(i16::from_le_bytes([places[stick * 2], places[stick * 2 + 1]]));
    sticks(pad, [at(0), -up * at(1), at(2), -up * at(3)].map(place));
    Some(())
}

#[cfg(test)]
mod tests {
    use super::super::controller::bench::{Bench, Script};
    use super::super::tests::buttons;
    use super::*;

    /// A receiver's controller is there while it says so, whatever else it says.
    #[test]
    fn a_receivers_controller_comes_and_goes() {
        let info = Listed { id: (VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRELESS_RECEIVER), ..Listed::default() };
        let mut bench = Bench::new(info, Script::default(), &[]);
        assert!(bench.found.is_some() && bench.pad.is_none());
        let mut said = [0; 29];
        (said[1], said[7]) = (1, 0x10);
        assert_eq!(bench.says(&said), None);
        assert!(bench.says(&[0x08, 0x80]).is_some());
        assert_eq!(buttons(&bench.says(&said).unwrap()), [South]);
        assert_eq!(bench.says(&[0x08, 0x00]), None);
    }

    /// It shows whose it is each time that is asked, in four lights.
    #[test]
    fn a_light_shows_whose_it_is() {
        let info = Listed { id: (VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRELESS_RECEIVER), ..Listed::default() };
        let mut bench = Bench::new(info, Script::default(), &[]);
        bench.written.clear();
        let mut lights = |player: Option<u8>, says: &[u8]| {
            player.into_iter().for_each(|player| bench.asks(Ask::Player(Some(player))));
            bench.says(says);
            std::mem::take(&mut bench.written).into_iter().map(|report| report[3]).collect::<Vec<_>>()
        };
        assert_eq!(lights(None, &[0x08, 0x80]), []);
        assert_eq!(lights(Some(1), &[0x08, 0x80]), [0x47]);
        assert_eq!(lights(None, &[0x08, 0x80]), []);
        assert_eq!(lights(Some(6), &[0x08, 0x80]), [0x48]);
    }
}
