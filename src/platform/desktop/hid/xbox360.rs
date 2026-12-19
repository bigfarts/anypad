//! The Xbox 360's controllers, wired and through the wireless receiver, and the many made like them.

use super::controller::LOOKS;
use super::plain::run_lit;
use super::{Controller, Gone, Info, Kind, place, press, sticks, triggers};
use crate::Button::*;
use crate::platform::desktop::devices::PadType;
use crate::platform::desktop::ids::*;
use crate::platform::pads::Pad;

pub(super) const WIRED: Kind = Kind { may_be: wired_may_be, run: wired };

pub(super) const WIRELESS: Kind = Kind { may_be: wireless_may_be, run: wireless };

/// The protocol of a receiver's interfaces.
const WIRELESS_PROTOCOL: u8 = 129;

/// Whether it is the gamepad Steam gives its games, which on macOS says it is a wired controller.
fn steams_own(info: &Info) -> bool {
    cfg!(target_os = "macos") && info.id == (VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRED_CONTROLLER) && info.version == 0
}

fn wired_may_be(info: &Info, pad_type: PadType) -> bool {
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

fn wireless_may_be(info: &Info, pad_type: PadType) -> bool {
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
    let up = if controller.info.driver_360 || steams_own(&controller.info) { -1 } else { 1 };
    run_lit(controller, None, None, |player| Some(vec![0x01, 0x03, light(player)]), |pad, report| {
        *pad = held(report, up).filter(|_| report[0] == 0)?;
        Some(())
    })
}

/// What has one of the four lights around the guide button on.
fn light(player: u8) -> u8 {
    6 + player % 4
}

/// A receiver, which has an interface for each of four controllers.
fn wireless(controller: &mut Controller) -> Result<(), Gone> {
    // Have it say if there is one now.
    if controller.write(&[0x08, 0x00, 0x0f, 0xc0, 0, 0, 0, 0, 0, 0, 0, 0]).is_err() {
        return Ok(());
    }
    controller.found(None);
    let mut here = false;
    loop {
        if let Some(player) = controller.new_player() {
            let _ = controller.write(&[0x00, 0x00, 0x08, 0x40 + light(player), 0, 0, 0, 0, 0, 0, 0, 0]);
        }
        enum Said {
            Here(bool),
            Holds(Pad),
        }
        let said = |report: &[u8]| match report {
            [0x08, state] => Some(Said::Here(state & 0x80 != 0)),
            // (Its number and its battery's charge come in reports as long.)
            [0x00, 0x0f, 0x00, 0xf0, ..] | [0x00, 0x00, 0x00, 0x13, ..] => None,
            [0x00, kind, _, _, state @ ..] if state.len() == 25 && kind & 1 != 0 => held(state, 1).map(Said::Holds),
            _ => None,
        };
        match controller.hear(LOOKS, said)? {
            Some(Said::Here(now)) if now != here => {
                here = now;
                if here { controller.holds(Pad::default()) } else { controller.away() }
            }
            Some(Said::Holds(pad)) if here => controller.holds(pad),
            _ => {}
        }
    }
}

/// What a report says. `up` is 1 where up is more.
fn held(report: &[u8], up: i32) -> Option<Pad> {
    let [first, second, left, right, places @ ..] = super::bytes::<12>(report, 2)?;
    let mut pad = Pad::default();
    press(&mut pad, first, &[(0x01, DPadUp), (0x02, DPadDown), (0x04, DPadLeft), (0x08, DPadRight)]);
    press(&mut pad, first, &[(0x10, Start), (0x20, Back), (0x40, LeftStick), (0x80, RightStick)]);
    press(&mut pad, second, &[(0x01, LeftShoulder), (0x02, RightShoulder), (0x04, Guide)]);
    press(&mut pad, second, &[(0x10, South), (0x20, East), (0x40, West), (0x80, North)]);
    triggers(&mut pad, [left, right]);
    let at = |stick: usize| i32::from(i16::from_le_bytes([places[stick * 2], places[stick * 2 + 1]]));
    sticks(&mut pad, [at(0), -up * at(1), at(2), -up * at(3)].map(place));
    Some(pad)
}

#[cfg(test)]
mod tests {
    use super::super::controller::bench::{Bench, Script};
    use super::super::tests::buttons;
    use super::*;

    /// A receiver's controller is there while it says so, whatever else it says.
    #[test]
    fn a_receivers_controller_comes_and_goes() {
        let info = Info { id: (VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRELESS_RECEIVER), ..Info::default() };
        let mut bench = Bench::new(info, Script::default(), &[]);
        assert!(bench.found.is_some() && bench.pad.is_none());
        let mut said = [0; 29];
        (said[1], said[7]) = (1, 0x10);
        assert_eq!(bench.says(&said), None);
        assert!(bench.says(&[0x08, 0x80]).is_some());
        assert_eq!(buttons(&bench.says(&said).unwrap()), [South]);
        assert_eq!(bench.says(&[0x08, 0x00]), None);
    }

    /// It shows whose it is once it is there, and again if it has been away.
    #[test]
    fn a_light_shows_whose_it_is() {
        let info = Info { id: (VENDOR_MICROSOFT, PRODUCT_XBOX360_WIRELESS_RECEIVER), ..Info::default() };
        let mut bench = Bench::new(info, Script::default(), &[]);
        bench.written.clear();
        let mut lights = |player: Option<u8>, says: &[u8]| {
            player.into_iter().for_each(|player| bench.is_players(player));
            bench.says(says);
            bench.wait(LOOKS);
            std::mem::take(&mut bench.written).into_iter().map(|report| report[3]).collect::<Vec<_>>()
        };
        assert_eq!(lights(Some(1), &[0x08, 0x00]), []);
        assert_eq!(lights(None, &[0x08, 0x80]), [0x47]);
        assert_eq!(lights(None, &[0x08, 0x80]), []);
        assert_eq!(lights(Some(6), &[0x08, 0x80]), [0x48]);
        assert_eq!(lights(None, &[0x08, 0x00]), []);
        assert_eq!(lights(None, &[0x08, 0x80]), [0x48]);
    }
}
