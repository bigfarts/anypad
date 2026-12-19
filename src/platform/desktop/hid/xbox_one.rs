//! The Xbox One's and Series X's controllers over Bluetooth. Over USB they don't speak HID, and the systems read them.

use super::plain::{run, wide, wide_triggers};
use super::{Info, Kind, bytes, dpad, press, sticks};
use crate::Button::*;
use crate::platform::desktop::devices::{PadType, UsbId, lists};
use crate::platform::desktop::ids::*;
use crate::platform::pads::Pad;

pub(super) const BLUETOOTH: Kind = Kind {
    may_be,
    run: |controller| {
        let id = controller.info.id;
        let mut reports = Reports { elite: ELITE.contains(&id), share: !lists::OLD_XBOX_ONE.contains(&id), guide_apart: false };
        run(controller, None, None, |pad, report| reports.held(pad, report))
    },
};

const ELITE: [UsbId; 2] =
    [(VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_ELITE_SERIES_2_BLUETOOTH), (VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_ELITE_SERIES_2_BLE)];

fn may_be(info: &Info, pad_type: PadType) -> bool {
    // macOS's GameController has the others.
    let microsofts = matches!(
        info.id,
        (
            VENDOR_MICROSOFT,
            PRODUCT_XBOX_ONE_ADAPTIVE_BLUETOOTH
                | PRODUCT_XBOX_ONE_ADAPTIVE_BLE
                | PRODUCT_XBOX_ONE_S_REV1_BLUETOOTH
                | PRODUCT_XBOX_ONE_S_REV2_BLUETOOTH
                | PRODUCT_XBOX_ONE_S_REV2_BLE
                | PRODUCT_XBOX_ONE_ELITE_SERIES_2_BLUETOOTH
                | PRODUCT_XBOX_ONE_ELITE_SERIES_2_BLE
                | PRODUCT_XBOX_SERIES_X_BLE
        )
    );
    // (Windows has an interface of its own for them, however they are attached.)
    !cfg!(windows) && info.bluetooth && pad_type == PadType::XboxOne && (microsofts || !cfg!(target_os = "macos"))
}

struct Reports {
    /// Whether it has paddles.
    elite: bool,
    /// Whether it has a share button.
    share: bool,
    /// Whether it has said its guide button is in a report of its own.
    guide_apart: bool,
}

impl Reports {
    fn held(&mut self, pad: &mut Pad, report: &[u8]) -> Option<()> {
        if let [2, guide, ..] = report {
            self.guide_apart = true;
            press(pad, *guide, &[(0x01, Guide)]);
            return Some(());
        }
        let [1, places @ .., around, first, second] = bytes::<16>(report, 0)? else { return None };
        sticks(pad, [0, 2, 4, 6].map(|at| wide([places[at], places[at + 1]])));
        wide_triggers(pad, [[places[8], places[9]], [places[10], places[11]]], 1023);
        // (It goes around from 1, and 0 is none.)
        dpad(pad, around.wrapping_sub(1));
        // The first Xbox One S's, whose guide button is always apart:
        let Some(&third) = report.get(16) else {
            press(pad, first, &[(0x01, South), (0x02, East), (0x04, West), (0x08, North)]);
            press(pad, first, &[(0x10, LeftShoulder), (0x20, RightShoulder), (0x40, Back), (0x80, Start)]);
            press(pad, second, &[(0x01, LeftStick), (0x02, RightStick)]);
            return Some(());
        };
        press(pad, first, &[(0x01, South), (0x02, East), (0x08, West), (0x10, North), (0x40, LeftShoulder), (0x80, RightShoulder)]);
        press(pad, second, &[(0x08, Start), (0x20, LeftStick), (0x40, RightStick)]);
        if !self.guide_apart {
            press(pad, second, &[(0x10, Guide)]);
        }
        // (Where one with a share button has that, one without may have its back button.)
        pad.set(Back, second & 0x04 != 0 || (!self.share && third & 0x01 != 0));
        pad.set(Misc1, self.share && third & 0x01 != 0);
        if self.elite {
            // Where the paddles are, and the profile in use, whose own buttons they are in any but the first.
            let (paddles, profile) = match report.len() {
                55 => (report[33], report[35]),
                39 => (report[17], report[19]),
                20 => (report[19], report[17]),
                _ => return Some(()),
            };
            let paddles = if profile == 0 { paddles } else { 0 };
            press(pad, paddles, &[(0x01, RightPaddle1), (0x02, RightPaddle2), (0x04, LeftPaddle1), (0x08, LeftPaddle2)]);
        }
        Some(())
    }
}
