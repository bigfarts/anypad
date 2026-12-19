//! The PlayStation 4's and 5's controllers, and the many made like them: pads, arcade sticks and guitars.

use super::{Change, Device, Driver, Info, Kind, Opened, bytes, crc32, stick};
use crate::platform::desktop::devices::{PadType, UsbId};
use crate::platform::desktop::ids::*;
use crate::platform::pads::Pad;
use crate::{Axis, Button};
use std::time::Duration;

pub(super) const DUALSHOCK_4: Kind = Kind { may_be: |info, pad_type| pad_type == PadType::Ps4 || may_say_so(info.id, pad_type), open: DualShock4::open };

pub(super) const DUALSENSE: Kind = Kind {
    may_be: |info, pad_type| {
        // (It is listed as one, and doesn't talk like one.)
        info.id != (VENDOR_BACKBONE, PRODUCT_BACKBONE_ONE_PS5_V2) && (pad_type == PadType::Ps5 || may_say_so(info.id, pad_type))
    },
    open: DualSense::open,
};

/// Whether a device nothing is known of may be asked if it is a PlayStation's. Not just any: some lock up.
fn may_say_so(id: UsbId, pad_type: PadType) -> bool {
    let asked = match id.0 {
        VENDOR_CRKD | VENDOR_DRAGONRISE | VENDOR_CORSAIR | VENDOR_HORI | VENDOR_MADCATZ | VENDOR_MAYFLASH | VENDOR_NACON
        | VENDOR_NACON_ALT | VENDOR_PDP | VENDOR_POWERA | VENDOR_POWERA_ALT | VENDOR_QANBA | VENDOR_RED_OCTANE_GAMES
        | VENDOR_SHANWAN | VENDOR_SHANWAN_ALT | VENDOR_ZEROPLUS => true,
        // (SZ-MYPOWER.)
        0x7545 => true,
        _ => false,
    };
    asked && pad_type == PadType::Standard && id != (VENDOR_MADCATZ, PRODUCT_MADCATZ_SAITEK_SIDE_PANEL_CONTROL_DECK)
}

/// What a controller of another maker's has besides a pad's buttons, by what it says when asked.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Guitar {
    pickups: bool,
    tilt: bool,
    whammy: bool,
}

impl Guitar {
    /// Ask a controller if it is one of a console's, which answers with the console's own `mark`.
    fn ask(device: &mut dyn Device, mark: u8) -> Option<Guitar> {
        let answer = device.feature(3, 64).ok().filter(|answer| answer.len() == 48 && answer[2] == mark)?;
        let has = |bit: u8| answer[5] == 1 && answer[24] & bit != 0;
        Some(Guitar { pickups: has(1), tilt: has(2), whammy: has(4) })
    }

    /// Put a guitar's own parts where a PlayStation 3's guitar has them.
    fn add(self, pad: &mut Pad, [pickup, whammy, tilt]: [u8; 3]) {
        const PICKUPS: [f32; 5] = [24576.0, 11008.0, -1792.0, -13568.0, -26880.0];
        if self.whammy {
            pad.set_axis(Axis::RightX, stick(whammy));
        }
        if let Some(pickup) = PICKUPS.get(usize::from(pickup)).filter(|_| self.pickups) {
            pad.set_axis(Axis::RightY, pickup / 32767.0);
        }
        if self.tilt {
            pad.set(Button::RightShoulder, tilt > 0xf0);
        }
    }
}

/// What is in every report of either controller, wherever it has it.
fn held(sticks: [u8; 4], buttons: [u8; 3], triggers: [u8; 2]) -> Pad {
    let mut pad = Pad::default();
    let axes = [Axis::LeftX, Axis::LeftY, Axis::RightX, Axis::RightY];
    axes.into_iter().zip(sticks).for_each(|(axis, at)| pad.set_axis(axis, stick(at)));
    // (An arcade stick's triggers are buttons only.)
    for (axis, at, button) in [(Axis::TriggerLeft, triggers[0], 0x04), (Axis::TriggerRight, triggers[1], 0x08)] {
        let pressed = at == 0 && buttons[1] & button != 0;
        pad.set_axis(axis, if pressed { 1.0 } else { f32::from(at) / 255.0 });
    }
    // The d-pad's directions go around from up, and 8 is none.
    let dpad = buttons[0] & 0x0f;
    pad.set(Button::DPadUp, matches!(dpad, 7 | 0 | 1));
    pad.set(Button::DPadRight, matches!(dpad, 1..=3));
    pad.set(Button::DPadDown, matches!(dpad, 3..=5));
    pad.set(Button::DPadLeft, matches!(dpad, 5..=7));
    for (byte, bit, button) in [
        (0, 0x10, Button::West),
        (0, 0x20, Button::South),
        (0, 0x40, Button::East),
        (0, 0x80, Button::North),
        (1, 0x01, Button::LeftShoulder),
        (1, 0x02, Button::RightShoulder),
        (1, 0x10, Button::Back),
        (1, 0x20, Button::Start),
        (1, 0x40, Button::LeftStick),
        (1, 0x80, Button::RightStick),
        (2, 0x01, Button::Guide),
        (2, 0x02, Button::Touchpad),
    ] {
        pad.set(button, buttons[byte] & bit != 0);
    }
    pad
}

/// Whether a Bluetooth report is whole: it ends in a CRC of itself and the byte the radio had before it.
fn whole(report: &[u8]) -> bool {
    report.split_last_chunk().is_some_and(|(said, crc)| crc32([0xa1].into_iter().chain(said.iter().copied())) == u32::from_le_bytes(*crc))
}

/// A Bluetooth address, which these say backwards after the report's number.
fn address(report: &[u8]) -> Option<String> {
    let said: [u8; 6] = bytes(report, 1)?;
    (said != [0; 6]).then(|| said.iter().rev().map(|byte| format!("{byte:02x}")).collect())
}

/// The clock in a dongle's reports. They go on with no controller on, and it stands still.
#[derive(Default)]
struct Clock(Option<Vec<u8>>);

impl Clock {
    fn runs(&mut self, now: &[u8]) -> bool {
        let before = self.0.replace(now.into());
        before.is_some_and(|before| before != now)
    }
}

struct DualShock4 {
    bluetooth: bool,
    /// Whether it has been switched to its whole reports, which it starts without on Bluetooth.
    whole_reports: bool,
    /// Whether a controller can go from the device.
    dongle: bool,
    clock: Option<Clock>,
    guitar: Guitar,
    /// How many more of its reports were whole than not. (Some copies never learned the CRC.)
    trust: u16,
}

impl DualShock4 {
    fn open(info: &Info, pad_type: PadType, device: &mut dyn Device) -> Option<Opened> {
        let sony = info.id.0 == VENDOR_SONY;
        let says = if sony { None } else { Guitar::ask(device, 0x27) };
        if pad_type != PadType::Ps4 && says.is_none() {
            return None;
        }
        let nacons_dongle = info.id == (VENDOR_NACON_ALT, PRODUCT_NACON_REVOLUTION_5_PRO_PS4_WIRELESS);
        let dongle = nacons_dongle || info.id == (VENDOR_SONY, PRODUCT_SONY_DS4_DONGLE);
        let strikepad = info.id == (VENDOR_SONY, PRODUCT_SONY_DS4_STRIKEPAD);
        let asked = if sony && !strikepad && !info.bluetooth { device.feature(0x12, 64).ok().as_deref().and_then(address) } else { None };
        let whole_reports = !info.bluetooth || !sony || {
            let first = device.read(Duration::from_millis(16)).ok().flatten();
            first.is_some_and(|report| matches!(report[..], [0x11..=0x19, ..]))
        };
        let driver = DualShock4 {
            bluetooth: info.bluetooth,
            whole_reports,
            dongle,
            clock: nacons_dongle.then(Clock::default),
            guitar: says.unwrap_or_default(),
            trust: 0,
        };
        let here = !dongle || asked.is_some();
        Some(Opened { driver: Box::new(driver), serial: asked.unwrap_or_else(|| info.serial.clone()), here })
    }

    /// Whether to take a Bluetooth report: not a broken one from a controller whose reports are whole.
    fn trusts(&mut self, report: &[u8]) -> bool {
        if whole(report) {
            self.trust = self.trust.saturating_add(1);
            return true;
        }
        self.trust = self.trust.saturating_sub(1);
        self.trust < 3
    }
}

impl Driver for DualShock4 {
    fn report(&mut self, report: &[u8]) -> Option<Change> {
        let state = match report {
            [0x01, state @ ..] if state.len() == 9 => state,
            [0x01, state @ ..] if state.len() >= 63 => {
                let stopped = self.clock.as_mut().is_some_and(|clock| !clock.runs(&state[9..11]));
                // (A bit is set while Sony's dongle has no controller on.)
                if stopped || state[30] & 0x04 != 0 {
                    return None;
                }
                state
            }
            [0x11..=0x19, flags, _, state @ ..] if report.len() >= 78 && flags & 0x80 != 0 => {
                if !self.trusts(&report[..78]) {
                    return None;
                }
                self.whole_reports = true;
                state
            }
            _ => return None,
        };
        let mut pad = held(bytes(state, 0)?, bytes(state, 4)?, bytes(state, 7)?);
        if let Some(parts) = bytes(state, 42) {
            self.guitar.add(&mut pad, parts);
        }
        Some(Change::Holds(pad))
    }

    fn quiet(&mut self, device: &mut dyn Device) -> Option<Change> {
        if self.dongle {
            return Some(Change::Away);
        }
        if self.bluetooth && self.whole_reports {
            nudge(device, [0x11, 0xc0]);
        }
        // (One without whole reports may just have nothing new: the 8BitDo Zero 2 says only what changes.)
        None
    }
}

/// Send a Bluetooth controller an empty report, which does nothing but show if it is still there.
fn nudge(device: &mut dyn Device, start: [u8; 2]) {
    let mut report = [0; 78];
    report[..2].copy_from_slice(&start);
    // (If it has gone, the next read says so.)
    let _ = device.write(&report);
}

struct DualSense {
    bluetooth: bool,
    /// Whether it has been switched to its whole reports, which it starts without on Bluetooth.
    whole_reports: bool,
    /// Whether it has the buttons on the back and under the sticks.
    edge: bool,
    /// For a dongle, which a controller can go from.
    clock: Option<Clock>,
    guitar: Guitar,
}

impl DualSense {
    fn open(info: &Info, pad_type: PadType, device: &mut dyn Device) -> Option<Opened> {
        let sony = info.id.0 == VENDOR_SONY;
        let says = if sony { None } else { Guitar::ask(device, 0x28) };
        if pad_type != PadType::Ps5 && says.is_none() {
            return None;
        }
        let first = device.read(Duration::from_millis(16)).ok().flatten();
        let whole_reports = first.is_some_and(|report| report.len() == 64 || report.first() == Some(&0x31));
        // (Asking one for this switches it to whole reports, so one that isn't is left as it is.)
        let asked = if sony && whole_reports { device.feature(9, 64).ok().as_deref().and_then(address) } else { None };
        let dongle = matches!(
            info.id,
            (VENDOR_NACON_ALT, PRODUCT_NACON_REVOLUTION_5_PRO_PS5_WIRELESS)
                | (VENDOR_RAZER, PRODUCT_RAZER_WOLVERINE_V2_PRO_PS5_WIRELESS | PRODUCT_RAZER_RAIJU_V3_PRO_PS5_WIRELESS)
        );
        let driver = DualSense {
            bluetooth: info.bluetooth,
            whole_reports,
            edge: info.id == (VENDOR_SONY, PRODUCT_SONY_DS5_EDGE),
            clock: dongle.then(Clock::default),
            guitar: says.unwrap_or_default(),
        };
        Some(Opened { driver: Box::new(driver), serial: asked.unwrap_or_else(|| info.serial.clone()), here: !dongle })
    }

    /// What a whole report says.
    fn state(&self, state: &[u8]) -> Option<Pad> {
        let [first, second, third]: [u8; 3] = bytes(state, 7)?;
        let mut pad = held(bytes(state, 0)?, [first, second, third], bytes(state, 4)?);
        pad.set(Button::Misc1, third & 0x04 != 0);
        if self.edge {
            pad.set(Button::LeftPaddle2, third & 0x10 != 0);
            pad.set(Button::RightPaddle2, third & 0x20 != 0);
            pad.set(Button::LeftPaddle1, third & 0x40 != 0);
            pad.set(Button::RightPaddle1, third & 0x80 != 0);
        }
        if let Some(parts) = bytes(state, 39) {
            self.guitar.add(&mut pad, parts);
        }
        Some(pad)
    }
}

impl Driver for DualSense {
    fn report(&mut self, report: &[u8]) -> Option<Change> {
        let pad = match report {
            // (Without whole reports, it is laid out as the DualShock 4 is.)
            [0x01, state @ ..] if matches!(state.len(), 9 | 77) => held(bytes(state, 0)?, bytes(state, 4)?, bytes(state, 7)?),
            [0x01, state @ ..] => {
                if let (Some(clock), Some(now)) = (&mut self.clock, state.get(11..15).filter(|_| state.len() >= 48))
                    && !clock.runs(now)
                {
                    return None;
                }
                self.state(state)?
            }
            [0x31, _, state @ ..] if whole(report) => {
                self.whole_reports = true;
                self.state(state)?
            }
            _ => return None,
        };
        Some(Change::Holds(pad))
    }

    fn quiet(&mut self, device: &mut dyn Device) -> Option<Change> {
        if self.clock.is_some() || (self.bluetooth && !self.whole_reports) {
            // (A nudge would switch it to whole reports.)
            return Some(Change::Away);
        }
        if self.bluetooth {
            nudge(device, [0x31, 0x02]);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::Scripted;
    use super::*;

    fn open(kind: &Kind, id: UsbId, pad_type: PadType, bluetooth: bool, device: &mut Scripted) -> Option<Opened> {
        (kind.open)(&Info { id, bluetooth, ..Info::default() }, pad_type, device)
    }

    fn pad(change: Option<Change>) -> Pad {
        match change {
            Some(Change::Holds(pad)) => pad,
            other => panic!("{other:?}"),
        }
    }

    fn buttons(pad: &Pad) -> Vec<Button> {
        crate::platform::pads::BUTTONS.into_iter().filter(|b| pad.held(*b)).collect()
    }

    /// A report of `length` bytes that are 0 but for those given, with the sticks and the d-pad at rest.
    fn report(length: usize, start: usize, buttons: usize, set: &[(usize, u8)]) -> Vec<u8> {
        let mut report = vec![0; length];
        report[start..start + 4].fill(0x80);
        report[start + buttons] = 8;
        set.iter().for_each(|(at, byte)| report[start + at] = *byte);
        report
    }

    fn signed(mut report: Vec<u8>) -> Vec<u8> {
        let end = report.len() - 4;
        let crc = crc32([0xa1].into_iter().chain(report[..end].iter().copied()));
        report[end..].copy_from_slice(&crc.to_le_bytes());
        report
    }

    const DS4: UsbId = (VENDOR_SONY, 0x09cc);
    const DS5: UsbId = (VENDOR_SONY, 0x0ce6);

    #[test]
    fn a_dualshock_4_is_read() {
        let mut device = Scripted { features: [(0x12, vec![0x12, 6, 5, 4, 3, 2, 1])].into(), ..Scripted::default() };
        let mut opened = open(&DUALSHOCK_4, DS4, PadType::Ps4, false, &mut device).unwrap();
        assert_eq!((opened.serial.as_str(), opened.here), ("010203040506", true));
        // Up and right with the cross, L1, the PS button and the touchpad, half of L2, R2 as a button only.
        let mut said = report(64, 1, 4, &[(0, 0), (1, 255), (4, 0x21), (5, 0x09), (6, 0x03), (7, 51)]);
        said[0] = 1;
        let pad = pad(opened.driver.report(&said));
        assert_eq!(buttons(&pad), [Button::South, Button::Guide, Button::LeftShoulder, Button::DPadUp, Button::DPadRight, Button::Touchpad]);
        let axes = [Axis::LeftX, Axis::LeftY, Axis::TriggerLeft, Axis::TriggerRight].map(|a| pad.axis(a));
        assert_eq!(axes, [-1.0, 1.0, 0.2, 1.0]);
    }

    #[test]
    fn the_dpad_goes_around() {
        use Button::{DPadDown as Down, DPadLeft as Left, DPadRight as Right, DPadUp as Up};
        let around: [&[Button]; 9] = [&[Up], &[Up, Right], &[Right], &[Down, Right], &[Down], &[Down, Left], &[Left], &[Up, Left], &[]];
        for (at, directions) in around.into_iter().enumerate() {
            assert_eq!(buttons(&held([0x80; 4], [at as u8, 0, 0], [0; 2])), directions);
        }
    }

    #[test]
    fn a_dualsense_is_read_wired_and_not() {
        let set = [(7, 0x28), (8, 0x10), (9, 0x04), (5, 255)];
        let mut wired = report(64, 1, 7, &set);
        wired[0] = 1;
        let mut radio = report(78, 2, 7, &set);
        radio[..2].copy_from_slice(&[0x31, 0x10]);
        for (bluetooth, said) in [(false, wired), (true, signed(radio))] {
            let mut device = Scripted { reports: [said.clone()].into(), ..Scripted::default() };
            let mut opened = open(&DUALSENSE, DS5, PadType::Ps5, bluetooth, &mut device).unwrap();
            let pad = pad(opened.driver.report(&said));
            assert_eq!(buttons(&pad), [Button::South, Button::Back, Button::Misc1]);
            assert_eq!(pad.axis(Axis::TriggerRight), 1.0);
        }
    }

    #[test]
    fn only_an_edge_has_paddles() {
        let mut said = report(64, 1, 7, &[(9, 0xf0)]);
        said[0] = 1;
        let held = |id| buttons(&pad(open(&DUALSENSE, id, PadType::Ps5, false, &mut Scripted::default()).unwrap().driver.report(&said)));
        assert_eq!(held(DS5), []);
        let paddles = [Button::RightPaddle1, Button::LeftPaddle1, Button::RightPaddle2, Button::LeftPaddle2];
        assert_eq!(held((VENDOR_SONY, PRODUCT_SONY_DS5_EDGE)), paddles);
    }

    /// A DualSense's broken report is never taken; a DualShock 4's is till it has shown it can do better.
    #[test]
    fn a_broken_report_is_left() {
        let mut said = report(78, 2, 7, &[]);
        said[0] = 0x31;
        let mut dualsense = open(&DUALSENSE, DS5, PadType::Ps5, true, &mut Scripted::default()).unwrap().driver;
        assert_eq!(dualsense.report(&said), None);

        let mut said = report(78, 3, 4, &[]);
        said[..2].copy_from_slice(&[0x11, 0xc0]);
        let mut dualshock = open(&DUALSHOCK_4, DS4, PadType::Ps4, true, &mut Scripted::default()).unwrap().driver;
        assert!(dualshock.report(&said).is_some());
        for _ in 0..4 {
            assert!(dualshock.report(&signed(said.clone())).is_some());
        }
        assert!(dualshock.report(&said).is_none() && dualshock.report(&said).is_some());
    }

    /// A dongle is there before its controller, which is there while the clock runs.
    #[test]
    fn a_dongles_controller_comes_and_goes() {
        let id = (VENDOR_RAZER, PRODUCT_RAZER_WOLVERINE_V2_PRO_PS5_WIRELESS);
        let mut device = Scripted::default();
        let mut opened = open(&DUALSENSE, id, PadType::Ps5, false, &mut device).unwrap();
        assert!(!opened.here);
        let mut at = |clock| {
            let mut said = report(64, 1, 7, &[(11, clock)]);
            said[0] = 1;
            opened.driver.report(&said).is_some()
        };
        assert_eq!([at(1), at(1), at(2), at(3), at(3)], [false, false, true, true, false]);
        assert_eq!(opened.driver.quiet(&mut device), Some(Change::Away));
    }

    /// A controller nobody knows is one if it says so, and a guitar's parts are where a PlayStation 3's are.
    #[test]
    fn another_makers_says_what_it_is() {
        let id = (VENDOR_HORI, 0xffff);
        assert!((DUALSENSE.may_be)(&Info { id, ..Info::default() }, PadType::Standard));
        assert!(!(DUALSENSE.may_be)(&Info { id, ..Info::default() }, PadType::SwitchPro));
        assert!(open(&DUALSENSE, id, PadType::Standard, false, &mut Scripted::default()).is_none());

        let mut answer = vec![0; 48];
        (answer[0], answer[2], answer[5], answer[24]) = (3, 0x28, 1, 7);
        let mut device = Scripted { features: [(3, answer)].into(), ..Scripted::default() };
        assert!(open(&DUALSHOCK_4, id, PadType::Standard, false, &mut device).is_none());
        let mut opened = open(&DUALSENSE, id, PadType::Standard, false, &mut device).unwrap();
        let mut said = report(64, 1, 7, &[(39, 1), (40, 255), (41, 0xff)]);
        said[0] = 1;
        let pad = pad(opened.driver.report(&said));
        assert_eq!(buttons(&pad), [Button::RightShoulder]);
        assert_eq!((pad.axis(Axis::RightX), pad.axis(Axis::RightY)), (1.0, 11008.0 / 32767.0));
    }

    /// Only a Bluetooth controller with whole reports is nudged: it would switch another to them.
    #[test]
    fn a_quiet_controller_is_nudged() {
        let mut device = Scripted::default();
        let mut quiet = |kind, id, pad_type, bluetooth, whole: Option<u8>| {
            device.reports = whole.map(|number| vec![number; 78]).into_iter().collect();
            let change = open(kind, id, pad_type, bluetooth, &mut device).unwrap().driver.quiet(&mut device);
            (change, device.written.pop().map(|report| (report[0], report.len())))
        };
        assert_eq!(quiet(&DUALSENSE, DS5, PadType::Ps5, true, Some(0x31)), (None, Some((0x31, 78))));
        assert_eq!(quiet(&DUALSENSE, DS5, PadType::Ps5, true, None), (Some(Change::Away), None));
        assert_eq!(quiet(&DUALSHOCK_4, DS4, PadType::Ps4, true, Some(0x11)), (None, Some((0x11, 78))));
        assert_eq!(quiet(&DUALSHOCK_4, DS4, PadType::Ps4, true, None), (None, None));
        assert_eq!(quiet(&DUALSHOCK_4, DS4, PadType::Ps4, false, None), (None, None));
    }
}
