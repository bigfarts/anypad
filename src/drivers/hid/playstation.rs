//! The PlayStation 4's and 5's controllers, and the many made like them: pads, arcade sticks and guitars.

use super::controller::Heard;
use super::{Controller, Gone, Kind, QUIET, address, bytes, crc32, dpad, press, stick, sticks};
use crate::devices::{PadType, UsbId};
use crate::devices::ids::*;
use crate::gamepad::{Ask, Info};
use crate::pads::Pad;
use crate::{Axis, Button};
use std::time::Duration;

pub(super) const DUALSHOCK_4: Kind = Kind {
    may_be: |info, pad_type| pad_type == PadType::Ps4 || may_say_so(info.id, pad_type),
    run: dualshock_4,
};

pub(super) const DUALSENSE: Kind = Kind {
    may_be: |info, pad_type| {
        // (It is listed as one, and doesn't talk like one.)
        info.id != (VENDOR_BACKBONE, PRODUCT_BACKBONE_ONE_PS5_V2) && (pad_type == PadType::Ps5 || may_say_so(info.id, pad_type))
    },
    run: dualsense,
};

/// Whether a device nothing is known of may be asked if it is a PlayStation's. Not just any: some lock up.
pub(super) fn may_say_so(id: UsbId, pad_type: PadType) -> bool {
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

/// What a controller has besides a pad's buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Parts {
    guitar: Guitar,
    /// A light of any color.
    light: bool,
    /// The five lights of a DualSense, that show whose it is.
    player_lights: bool,
}

/// Sony's own.
const SONYS: Parts = Parts { guitar: Guitar { pickups: false, tilt: false, whammy: false }, light: true, player_lights: true };

impl Parts {
    /// Ask another maker's if it is one of a console's, which answers with the console's own `mark`.
    fn ask(controller: &mut Controller, mark: u8) -> Option<Parts> {
        let answer = controller.feature(3, 64).ok().filter(|answer| answer.len() == 48 && answer[2] == mark)?;
        let has = |bit: u8| answer[5] == 1 && answer[24] & bit != 0;
        let guitar = Guitar { pickups: has(1), tilt: has(2), whammy: has(4) };
        Some(Parts { guitar, light: answer[4] & 0x04 != 0, player_lights: answer[20] & 0x80 != 0 })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Guitar {
    pickups: bool,
    tilt: bool,
    whammy: bool,
}

impl Guitar {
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
fn held(places: [u8; 4], [first, second, third]: [u8; 3], triggers: [u8; 2]) -> Pad {
    use Button::*;
    let mut pad = Pad::default();
    sticks(&mut pad, places.map(stick));
    // (An arcade stick's triggers are buttons only.)
    let pressed = |at: u8, bit: u8| if at == 0 && second & bit != 0 { 255 } else { at };
    super::triggers(&mut pad, [pressed(triggers[0], 0x04), pressed(triggers[1], 0x08)]);
    dpad(&mut pad, first & 0x0f);
    press(&mut pad, first, &[(0x10, West), (0x20, South), (0x40, East), (0x80, North)]);
    press(&mut pad, second, &[(0x01, LeftShoulder), (0x02, RightShoulder), (0x10, Back), (0x20, Start), (0x40, LeftStick), (0x80, RightStick)]);
    press(&mut pad, third, &[(0x01, Guide), (0x02, Touchpad)]);
    pad
}

/// The light's red, green and blue for each player: the first four as a PlayStation 4 has them.
fn color(player: u8, [orange, teal, white]: [[u8; 3]; 3]) -> [u8; 3] {
    let colors = [[0x00, 0x00, 0x40], [0x40, 0x00, 0x00], [0x00, 0x40, 0x00], [0x20, 0x00, 0x20], orange, teal, white];
    colors[usize::from(player) % colors.len()]
}

/// A Bluetooth report to send, with what it has to end in.
fn signed(mut report: Vec<u8>) -> Vec<u8> {
    let end = report.len() - 4;
    let crc = crc32([0xa2].into_iter().chain(report[..end].iter().copied()));
    report[end..].copy_from_slice(&crc.to_le_bytes());
    report
}

/// The report that gives a DualShock 4's light the color of its player. Over Bluetooth it switches it to whole reports.
fn dualshock_4s_light(player: u8, sony: bool, bluetooth: bool) -> Vec<u8> {
    // What the rest is to change. (Other makers' take the light and the rumble together or not at all.)
    const LIGHT: u8 = 0x02;
    const ALL: u8 = 0x07;
    let color = color(player, [[0x02, 0x01, 0x00], [0x00, 0x01, 0x01], [0x01, 0x01, 0x01]]);
    let mut report = if bluetooth && sony {
        // (The second byte is how often it reports too: every 4 ms.)
        [&[0x11, 0xc4, 0, LIGHT, 0, 0, 0, 0][..], &color, &[0; 67]].concat()
    } else {
        [&[0x05, if sony { LIGHT } else { ALL }, 0, 0, 0, 0][..], &color, &[0; 23]].concat()
    };
    if bluetooth {
        report = signed(report);
    }
    report
}

/// What a report changes of a DualSense's lights: that of any color, whatever it shows by itself, and the five.
const COLOR: u8 = 0x04;
const RESET: u8 = 0x08;
const FIVE: u8 = 0x10;

/// The report that changes some of a DualSense's lights to its player's. Over Bluetooth, one that changes nothing
/// switches it to whole reports.
fn dualsenses_lights(changes: u8, player: u8, bluetooth: bool) -> Vec<u8> {
    // (The sixth bit has them change at once.)
    const PLAYERS: [u8; 7] = [0x04, 0x0a, 0x15, 0x1b, 0x1f, 0x11, 0x0e];
    let mut state = [0; 47];
    state[1] = changes;
    if changes & FIVE != 0 {
        state[43] = PLAYERS[usize::from(player) % PLAYERS.len()] | 0x20;
    }
    if changes & COLOR != 0 {
        state[44..].copy_from_slice(&color(player, [[0x20, 0x10, 0x00], [0x00, 0x10, 0x10], [0x10, 0x10, 0x10]]));
    }
    if bluetooth { signed([&[0x31, 0x00, 0x10][..], &state, &[0; 28]].concat()) } else { [&[0x02][..], &state].concat() }
}

/// Whether a Bluetooth report is whole: it ends in a CRC of itself and the byte the radio had before it.
fn whole(report: &[u8]) -> bool {
    report.split_last_chunk().is_some_and(|(said, crc)| crc32([0xa1].into_iter().chain(said.iter().copied())) == u32::from_le_bytes(*crc))
}

/// A Bluetooth address, which these say backwards after the report's number.
fn serial(report: &[u8]) -> Option<String> {
    let said: [u8; 6] = bytes(report, 1)?;
    (said != [0; 6]).then(|| address(said.into_iter().rev()))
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

fn dualshock_4(controller: &mut Controller) -> Result<(), Gone> {
    let (id, bluetooth) = (controller.listed.id, controller.listed.bluetooth);
    let sony = id.0 == VENDOR_SONY;
    let says = if sony { Some(SONYS) } else { Parts::ask(controller, 0x27) };
    if controller.pad_type != PadType::Ps4 && says.is_none() {
        return Ok(());
    }
    let parts = says.unwrap_or_default();
    // (These say they have a light, and hang if they are sent one.)
    let is_lit = parts.light && !matches!(id, (VENDOR_PDP, PRODUCT_VICTRIX_FS_PRO | PRODUCT_VICTRIX_FS_PRO_V2));
    let nacons_dongle = id == (VENDOR_NACON_ALT, PRODUCT_NACON_REVOLUTION_5_PRO_PS4_WIRELESS);
    let dongle = nacons_dongle || id == (VENDOR_SONY, PRODUCT_SONY_DS4_DONGLE);
    let asked = if sony && id.1 != PRODUCT_SONY_DS4_STRIKEPAD && !bluetooth {
        controller.feature(0x12, 64).ok().as_deref().and_then(serial)
    } else {
        None
    };
    let whole_reports = !bluetooth || !sony || matches!(controller.read(FIRST)?.as_deref(), Some([0x11..=0x19, ..]));
    let mut reports = DualShock4 { whole_reports, clock: nacons_dongle.then(Clock::default), guitar: parts.guitar, trust: 0 };
    let info = controller.info();
    controller.found(Info { serial: asked.or(info.serial.clone()), ..info });
    if !dongle {
        controller.holds(Pad::default());
    }
    loop {
        match controller.attend(QUIET, |report| reports.held(report))? {
            Heard::Said(pad) => controller.holds(pad),
            Heard::Asked(_, Ask::Player(Some(player))) if is_lit => {
                // (If it has gone, the next read says so.)
                let _ = controller.write(&dualshock_4s_light(player, sony, bluetooth));
            }
            Heard::Asked(..) | Heard::Time => {}
            Heard::Nothing if dongle => controller.away(),
            Heard::Nothing if bluetooth && reports.whole_reports => nudge(controller, [0x11, 0xc0]),
            // (One without whole reports may just have nothing new: the 8BitDo Zero 2 says only what changes.)
            Heard::Nothing => {}
        }
    }
}

/// How long to wait for a controller's first report, by which to tell if they are whole.
const FIRST: Duration = Duration::from_millis(16);

/// Send a Bluetooth controller an empty report, which does nothing but show if it is still there.
fn nudge(controller: &mut Controller, start: [u8; 2]) {
    let mut report = [0; 78];
    report[..2].copy_from_slice(&start);
    // (If it has gone, the next read says so.)
    let _ = controller.write(&report);
}

struct DualShock4 {
    /// Whether it has been switched to its whole reports, which it starts without on Bluetooth.
    whole_reports: bool,
    clock: Option<Clock>,
    guitar: Guitar,
    /// How many more of its reports were whole than not. (Some copies never learned the CRC.)
    trust: u16,
}

impl DualShock4 {
    fn held(&mut self, report: &[u8]) -> Option<Pad> {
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
        Some(pad)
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

fn dualsense(controller: &mut Controller) -> Result<(), Gone> {
    let (id, bluetooth) = (controller.listed.id, controller.listed.bluetooth);
    let sony = id.0 == VENDOR_SONY;
    let says = if sony { Some(SONYS) } else { Parts::ask(controller, 0x28) };
    if controller.pad_type != PadType::Ps5 && says.is_none() {
        return Ok(());
    }
    let parts = says.unwrap_or_default();
    let lights = if parts.light { COLOR } else { 0 } | if parts.player_lights { FIVE } else { 0 };
    let whole_reports = controller.read(FIRST)?.is_some_and(|report| report.len() == 64 || report.first() == Some(&0x31));
    // (Asking one for this switches it to whole reports, which it is only once the program reads it.)
    let asked = if sony && whole_reports { controller.feature(9, 64).ok().as_deref().and_then(serial) } else { None };
    let dongle = matches!(
        id,
        (VENDOR_NACON_ALT, PRODUCT_NACON_REVOLUTION_5_PRO_PS5_WIRELESS)
            | (VENDOR_RAZER, PRODUCT_RAZER_WOLVERINE_V2_PRO_PS5_WIRELESS | PRODUCT_RAZER_RAIJU_V3_PRO_PS5_WIRELESS)
    );
    let mut reports = DualSense {
        whole_reports,
        edge: id == (VENDOR_SONY, PRODUCT_SONY_DS5_EDGE),
        clock: dongle.then(Clock::default),
        guitar: parts.guitar,
        shown: !bluetooth || !sony,
    };
    let info = controller.info();
    controller.found(Info { serial: asked.or(info.serial.clone()), ..info });
    // Without whole reports, it can't be asked over Bluetooth if it is there: that would switch it to them.
    let shows = |whole_reports: bool| !dongle && (!bluetooth || whole_reports);
    if shows(whole_reports) {
        controller.holds(Pad::default());
    }
    // Whose it is, if its lights are still to be told, and whether they listen.
    let (mut player, mut is_reset) = (None, !bluetooth);
    loop {
        if reports.shown && (!bluetooth || reports.whole_reports) && let Some(player) = player.take() {
            if !std::mem::replace(&mut is_reset, true) {
                let _ = controller.write(&dualsenses_lights(RESET & lights << 1, player, bluetooth));
            }
            let _ = controller.write(&dualsenses_lights(lights, player, bluetooth));
        }
        match controller.attend(QUIET, |report| reports.held(report))? {
            Heard::Said(pad) => controller.holds(pad),
            Heard::Asked(_, Ask::Player(Some(new))) if lights != 0 => {
                player = Some(new);
                if bluetooth && !reports.whole_reports {
                    // (One that has been on for a while listens already, and another maker's may never have whole
                    // reports.)
                    let _ = controller.write(&dualsenses_lights(0, new, bluetooth));
                    let _ = controller.write(&dualsenses_lights(lights, new, bluetooth));
                }
            }
            Heard::Asked(..) | Heard::Time => {}
            Heard::Nothing if !shows(reports.whole_reports) => controller.away(),
            Heard::Nothing if bluetooth => nudge(controller, [0x31, 0x02]),
            Heard::Nothing => {}
        }
    }
}

struct DualSense {
    /// Whether it has been switched to its whole reports, which it starts without on Bluetooth.
    whole_reports: bool,
    /// Whether it has the buttons on the back and under the sticks.
    edge: bool,
    /// For a dongle, which a controller can go from.
    clock: Option<Clock>,
    guitar: Guitar,
    /// Whether it has shown that it is connected, which its light does for ten seconds over Bluetooth. It doesn't listen
    /// till then.
    shown: bool,
}

/// How far a DualSense's clock is when that is over.
const SHOWN: u32 = 10_200_000;

impl DualSense {
    fn held(&mut self, report: &[u8]) -> Option<Pad> {
        match report {
            // (Without whole reports, it is laid out as the DualShock 4 is.)
            [0x01, state @ ..] if matches!(state.len(), 9 | 77) => Some(held(bytes(state, 0)?, bytes(state, 4)?, bytes(state, 7)?)),
            [0x01, state @ ..] => {
                if let (Some(clock), Some(now)) = (&mut self.clock, state.get(11..15).filter(|_| state.len() >= 48))
                    && !clock.runs(now)
                {
                    return None;
                }
                self.state(state)
            }
            [0x31, _, state @ ..] if whole(report) => {
                self.whole_reports = true;
                self.shown |= bytes(state, 27).is_some_and(|clock| u32::from_le_bytes(clock) >= SHOWN);
                self.state(state)
            }
            _ => None,
        }
    }

    /// What a whole report says.
    fn state(&self, state: &[u8]) -> Option<Pad> {
        use Button::*;
        let buttons: [u8; 3] = bytes(state, 7)?;
        let mut pad = held(bytes(state, 0)?, buttons, bytes(state, 4)?);
        press(&mut pad, buttons[2], &[(0x04, Misc1)]);
        if self.edge {
            press(&mut pad, buttons[2], &[(0x10, LeftPaddle2), (0x20, RightPaddle2), (0x40, LeftPaddle1), (0x80, RightPaddle1)]);
        }
        if let Some(parts) = bytes(state, 39) {
            self.guitar.add(&mut pad, parts);
        }
        Some(pad)
    }
}

#[cfg(test)]
mod tests {
    use super::super::controller::bench::{Bench, Script};
    use super::super::tests::buttons;
    use super::super::Listed;
    use super::*;

    fn bench(id: UsbId, bluetooth: bool, features: &[Vec<u8>], first: &[Vec<u8>]) -> Bench {
        let features = features.iter().map(|report| (report[0], report.clone())).collect();
        Bench::new(Listed { id, bluetooth, ..Listed::default() }, Script { features, ..Script::default() }, first)
    }

    /// A report of `length` bytes that are 0 but for those given, with the sticks and the d-pad at rest.
    fn report(number: u8, length: usize, start: usize, buttons: usize, set: &[(usize, u8)]) -> Vec<u8> {
        let mut report = vec![0; length];
        report[0] = number;
        report[start..start + 4].fill(0x80);
        report[start + buttons] = 8;
        set.iter().for_each(|(at, byte)| report[start + at] = *byte);
        report
    }

    /// With the CRC of a report it sends.
    fn sent(mut report: Vec<u8>) -> Vec<u8> {
        let end = report.len() - 4;
        let crc = crc32([0xa1].into_iter().chain(report[..end].iter().copied()));
        report[end..].copy_from_slice(&crc.to_le_bytes());
        report
    }

    const DS4: UsbId = (VENDOR_SONY, 0x09cc);
    const DS5: UsbId = (VENDOR_SONY, 0x0ce6);

    #[test]
    fn a_dualshock_4_is_read() {
        let mut bench = bench(DS4, false, &[vec![0x12, 6, 5, 4, 3, 2, 1]], &[]);
        assert_eq!((bench.found.take(), bench.pad), (Some(("010203040506".into(), None)), Some(Pad::default())));
        // Up and right with the cross, L1, the PS button and the touchpad, half of L2, R2 as a button only.
        let pad = bench.says(&report(1, 64, 1, 4, &[(0, 0), (1, 255), (4, 0x21), (5, 0x09), (6, 0x03), (7, 51)])).unwrap();
        assert_eq!(buttons(&pad), [Button::South, Button::Guide, Button::LeftShoulder, Button::DPadUp, Button::DPadRight, Button::Touchpad]);
        let axes = [Axis::LeftX, Axis::LeftY, Axis::TriggerLeft, Axis::TriggerRight].map(|a| pad.axis(a));
        assert_eq!(axes, [-1.0, 1.0, 0.2, 1.0]);
    }

    #[test]
    fn a_dualsense_is_read_wired_and_not() {
        let set = [(7, 0x28), (8, 0x10), (9, 0x04), (5, 255)];
        for (bluetooth, said) in [(false, report(1, 64, 1, 7, &set)), (true, sent(report(0x31, 78, 2, 7, &set)))] {
            let pad = bench(DS5, bluetooth, &[], std::slice::from_ref(&said)).says(&said).unwrap();
            assert_eq!(buttons(&pad), [Button::South, Button::Back, Button::Misc1]);
            assert_eq!(pad.axis(Axis::TriggerRight), 1.0);
        }
    }

    #[test]
    fn only_an_edge_has_paddles() {
        let held = |id| buttons(&bench(id, false, &[], &[]).says(&report(1, 64, 1, 7, &[(9, 0xf0)])).unwrap());
        assert_eq!(held(DS5), []);
        let paddles = [Button::RightPaddle1, Button::LeftPaddle1, Button::RightPaddle2, Button::LeftPaddle2];
        assert_eq!(held((VENDOR_SONY, PRODUCT_SONY_DS5_EDGE)), paddles);
    }

    /// A DualSense's broken report is never taken; a DualShock 4's is till it has shown it can do better.
    #[test]
    fn a_broken_report_is_left() {
        assert_eq!(bench(DS5, true, &[], &[]).says(&report(0x31, 78, 2, 7, &[])), None);

        let mut dualshock = bench(DS4, true, &[], &[]);
        let said = |button: u8| {
            let mut said = report(0x11, 78, 3, 4, &[(4, 8 | button)]);
            said[1] = 0xc0;
            said
        };
        let (south, east) = (said(0x20), said(0x40));
        let mut says = |report: &[u8]| buttons(&dualshock.says(report).unwrap());
        assert_eq!(says(&south), [Button::South]);
        for _ in 0..4 {
            assert_eq!(says(&sent(east.clone())), [Button::East]);
        }
        assert_eq!([says(&south), says(&south)], [[Button::East], [Button::South]]);
    }

    /// Over Bluetooth a DualSense is switched to its whole reports, and its lights are left till it has shown that it is
    /// connected. What has been sent to it, by the first byte that says what it changes:
    #[test]
    fn a_dualsense_is_lit() {
        let changes = |bench: &mut Bench, at: usize| std::mem::take(&mut bench.written).iter().map(|report| report[at]).collect::<Vec<_>>();
        let mut wired = bench(DS5, false, &[], &[]);
        wired.asks(Ask::Player(Some(1)));
        wired.says(&report(1, 64, 1, 7, &[]));
        assert_eq!(changes(&mut wired, 2), [COLOR | FIVE]);

        let mut wireless = bench(DS5, true, &[], &[]);
        wireless.asks(Ask::Player(Some(1)));
        wireless.says(&report(1, 10, 1, 4, &[]));
        assert_eq!(changes(&mut wireless, 4), [0, COLOR | FIVE]);
        let [low, middle, high, highest] = SHOWN.to_le_bytes();
        wireless.says(&sent(report(0x31, 78, 2, 7, &[(27, low), (28, middle), (29, high - 1), (30, highest)])));
        assert_eq!(changes(&mut wireless, 4), []);
        let whole = sent(report(0x31, 78, 2, 7, &[(27, low), (28, middle), (29, high), (30, highest)]));
        wireless.says(&whole);
        assert_eq!(changes(&mut wireless, 4), [RESET, COLOR | FIVE]);
        wireless.asks(Ask::Player(Some(0)));
        wireless.says(&whole);
        assert_eq!(changes(&mut wireless, 4), [COLOR | FIVE]);
    }

    /// A dongle is there before its controller, which is there while the clock runs.
    #[test]
    fn a_dongles_controller_comes_and_goes() {
        let mut bench = bench((VENDOR_RAZER, PRODUCT_RAZER_WOLVERINE_V2_PRO_PS5_WIRELESS), false, &[], &[]);
        assert!(bench.found.is_some());
        let mut at = |clock| bench.says(&report(1, 64, 1, 7, &[(11, clock)])).is_some();
        assert_eq!([at(1), at(1), at(2), at(3)], [false, false, true, true]);
        // (It goes on, and the clock doesn't.)
        bench.wait(QUIET / 2);
        assert!(bench.says(&report(1, 64, 1, 7, &[(11, 3)])).is_some());
        bench.wait(QUIET / 2);
        assert!(bench.pad.is_none());
    }

    /// A controller nobody knows is one if it says so, and a guitar's parts are where a PlayStation 3's are.
    #[test]
    fn another_makers_says_what_it_is() {
        let id = (VENDOR_HORI, 0xffff);
        assert!((DUALSENSE.may_be)(&Listed { id, ..Listed::default() }, PadType::Standard));
        assert!(!(DUALSENSE.may_be)(&Listed { id, ..Listed::default() }, PadType::SwitchPro));
        assert!(bench(id, false, &[], &[]).found.is_none());

        let mut answer = vec![0; 48];
        (answer[0], answer[2], answer[5], answer[24]) = (3, 0x28, 1, 7);
        let pad = bench(id, false, &[answer], &[]).says(&report(1, 64, 1, 7, &[(39, 1), (40, 255), (41, 0xff)])).unwrap();
        assert_eq!(buttons(&pad), [Button::RightShoulder]);
        assert_eq!((pad.axis(Axis::RightX), pad.axis(Axis::RightY)), (1.0, 11008.0 / 32767.0));
    }

    /// Only a Bluetooth controller with whole reports is nudged: it would switch another to them.
    #[test]
    fn a_quiet_controller_is_nudged() {
        let quiet = |id, bluetooth, whole: Option<u8>| {
            let mut bench = bench(id, bluetooth, &[], &whole.map(|number| vec![number; 78]).into_iter().collect::<Vec<_>>());
            bench.wait(QUIET);
            (bench.pad.is_some(), bench.written.pop().map(|report| (report[0], report.len())))
        };
        assert_eq!(quiet(DS5, true, Some(0x31)), (true, Some((0x31, 78))));
        assert_eq!(quiet(DS5, true, None), (false, None));
        assert_eq!(quiet(DS4, true, Some(0x11)), (true, Some((0x11, 78))));
        assert_eq!(quiet(DS4, true, None), (true, None));
        assert_eq!(quiet(DS4, false, None), (true, None));
    }
}
