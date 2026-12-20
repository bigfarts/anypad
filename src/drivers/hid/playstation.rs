//! The PlayStation 4's and 5's controllers, and the many made like them: pads, arcade sticks and guitars.

use super::controller::{EVER, Said};
use super::plain::{Plain, run};
use super::{Controller, GRAVITY, Gone, Kind, QUIET, address, bytes, coarse, crc32, dpad, in_pairs, number, press, stick, sticks};
use crate::devices::{PadType, UsbId};
use crate::devices::ids::*;
use crate::gamepad::{Ask, Battery, Connection, Finger, Info, Light, Power, Sensor, SensorInfo};
use crate::pads::Pad;
use crate::{Axis, Button::*};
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
    rumble: bool,
    touchpad: bool,
    sensors: bool,
    /// A light of any color.
    light: bool,
    /// The five lights of a DualSense, that show whose it is.
    player_lights: bool,
    guitar: Guitar,
}

/// Those of one that says nothing of them.
const NONE: Parts = Parts { rumble: false, touchpad: false, sensors: false, light: false, player_lights: false, guitar: Guitar { pickups: false, tilt: false, whammy: false } };

/// Sony's own.
const SONYS: Parts = Parts { rumble: true, touchpad: true, sensors: true, light: true, player_lights: true, guitar: NONE.guitar };

impl Parts {
    /// What another maker's answered that it has.
    fn of(answer: &[u8]) -> Parts {
        let has = |at: usize, bit: u8| answer[at] & bit != 0;
        let guitar = |bit: u8| answer[5] == 1 && has(24, bit);
        Parts {
            rumble: has(4, 0x08),
            touchpad: has(4, 0x40),
            sensors: has(4, 0x02),
            light: has(4, 0x04),
            player_lights: has(20, 0x80),
            guitar: Guitar { pickups: guitar(1), tilt: guitar(2), whammy: guitar(4) },
        }
    }

    /// Whether there is anything to send it.
    fn listens(self) -> bool {
        self.rumble || self.light || self.player_lights
    }

    /// What one is that has these. Its sensors say something at that rate.
    fn info(self, info: Info, rate: f32) -> Info {
        let info = if self.sensors { info.sensing(rate) } else { info };
        let tilts = (self.guitar.tilt && !self.sensors).then_some(SensorInfo { sensor: Sensor::Accelerometer, rate: 250.0 });
        Info {
            rumble: self.rumble,
            light: if self.light { Light::Color } else { Light::None },
            player_light: self.player_lights,
            touchpads: if self.touchpad { vec![2] } else { vec![] },
            sensors: info.sensors.iter().copied().chain(tilts).collect(),
            ..if self.touchpad { info.with(&[Touchpad]) } else { info }
        }
    }
}

/// Ask another maker's if it is one of a console's, which answers with the console's own `mark`.
fn ask(controller: &mut Controller, mark: u8) -> Option<Vec<u8>> {
    controller.feature(3, 64).ok().filter(|answer| answer.len() == 48 && answer[2] == mark)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Guitar {
    pickups: bool,
    tilt: bool,
    whammy: bool,
}

impl Guitar {
    /// Put a guitar's own parts where a PlayStation 3's guitar has them.
    fn add(self, said: &mut Said, now: Duration, [pickup, whammy, tilt]: [u8; 3]) {
        const PICKUPS: [f32; 5] = [24576.0, 11008.0, -1792.0, -13568.0, -26880.0];
        if self.whammy {
            said.pad.set_axis(Axis::RightX, stick(whammy));
        }
        if let Some(pickup) = PICKUPS.get(usize::from(pickup)).filter(|_| self.pickups) {
            said.pad.set_axis(Axis::RightY, pickup / 32767.0);
        }
        if self.tilt {
            said.pad.set(RightShoulder, tilt > 0xf0);
            said.speeds_up(now, [f32::from(tilt) / 255.0 * GRAVITY, 0.0, 0.0]);
        }
    }
}

/// What is in every report of either controller, wherever it has it.
fn held(pad: &mut Pad, places: [u8; 4], [first, second, third]: [u8; 3], triggers: [u8; 2], touchpad: bool) {
    sticks(pad, places.map(stick));
    // (An arcade stick's triggers are buttons only.)
    let pressed = |at: u8, bit: u8| if at == 0 && second & bit != 0 { 255 } else { at };
    super::triggers(pad, [pressed(triggers[0], 0x04), pressed(triggers[1], 0x08)]);
    dpad(pad, first & 0x0f);
    press(pad, first, &[(0x10, West), (0x20, South), (0x40, East), (0x80, North)]);
    press(pad, second, &[(0x01, LeftShoulder), (0x02, RightShoulder), (0x10, Back), (0x20, Start), (0x40, LeftStick), (0x80, RightStick)]);
    press(pad, third, &[(0x01, Guide)]);
    pad.set(Touchpad, touchpad && third & 0x02 != 0);
}

/// The fingers on a touchpad so many numbers high.
fn touch(pad: &mut Pad, state: &[u8], height: f32) {
    for (finger, touch) in state.as_chunks::<4>().0.iter().take(2).enumerate() {
        let [x, y] = [u16::from_le_bytes([touch[1], touch[2] & 0x0f]), u16::from_le_bytes([touch[2], touch[3]]) >> 4];
        let at = Finger { x: f32::from(x) / 1920.0, y: f32::from(y) / height, pressure: 1.0 };
        pad.touch(0, finger, (touch[0] & 0x80 == 0).then_some(at));
    }
}

/// A battery so many tenths full, or a little more.
fn tenths(power: Power, left: u8) -> Battery {
    Battery { power, percent: Some((left * 10 + 5).min(100)) }
}

/// What each number of its sensors is at rest, and how much one more is: three of its gyroscope and three of its
/// accelerometer.
#[derive(Clone, Copy)]
struct Scales([(f32, f32); 6]);

impl Scales {
    /// `turns` is how many degrees a second one is, `gravity` how many g, and `own` is what this very controller's are,
    /// compared to all others'.
    fn new(turns: f32, gravity: f32, own: Option<[(f32, f32); 6]>) -> Scales {
        let own = own.unwrap_or([(0.0, 1.0); 6]);
        let scale = |at| if at < 3 { turns * std::f32::consts::PI / 180.0 } else { gravity * GRAVITY };
        Scales(std::array::from_fn(|at| (own[at].0, own[at].1 * scale(at))))
    }

    /// How it turned and how it sped up, as it says there.
    fn felt(&self, state: &[u8]) -> ([f32; 3], [f32; 3]) {
        let felt = |at: usize| (number(state, at * 2) - self.0[at].0) * self.0[at].1;
        ([felt(0), felt(1), felt(2)], [felt(3), felt(4), felt(5)])
    }
}

/// How Sony's own controllers' sensors are, which each says of itself: a 16th of a degree a second, and an 8192th of a g.
const TURNS: f32 = 1.0 / 16.0;
const SPEEDS_UP: f32 = 1.0 / 8192.0;

/// How one's own differ from that. It says what they said at the factory at rest, turned either way, and with either end
/// up. `by_way` is whether all that it said turned one way come first.
fn calibration(report: &[u8], by_way: bool) -> Option<[(f32, f32); 6]> {
    let said = |at: usize| number(report, 1 + at * 2);
    let speeds = said(9) + said(10);
    let own = std::array::from_fn(|axis| {
        if axis < 3 {
            let rest = said(axis);
            let [one, other] = if by_way { [3 + axis, 6 + axis] } else { [3 + axis * 2, 4 + axis * 2] }.map(|at| (said(at) - rest).abs());
            (rest, speeds / TURNS / (one + other))
        } else {
            let [up, down] = [5 + axis * 2, 6 + axis * 2].map(said);
            ((up + down) / 2.0, 2.0 / SPEEDS_UP / (up - down))
        }
    });
    // (Some have made this up.)
    let is_sane = |(rest, scale): &(f32, f32)| rest.abs() <= 1024.0 && (1.0 - scale).abs() <= 0.5;
    (report.len() >= 35 && own.iter().all(is_sane)).then_some(own)
}

/// What a controller was told.
#[derive(Default)]
struct Told {
    /// For low and for high sounds.
    motors: [u8; 2],
    color: Option<[u8; 3]>,
    player: Option<u8>,
}

impl Told {
    /// Its light's red, green and blue: the game's, or its player's. The first four are as a PlayStation 4 has them.
    fn color(&self, [orange, teal, white]: [[u8; 3]; 3]) -> [u8; 3] {
        let colors = [[0x00, 0x00, 0x40], [0x40, 0x00, 0x00], [0x00, 0x40, 0x00], [0x20, 0x00, 0x20], orange, teal, white];
        self.color.unwrap_or(colors[usize::from(self.player.unwrap_or(0)) % colors.len()])
    }
}

/// A report to send: what it starts with, and what it changes after that. Over Bluetooth it has to end in its CRC.
fn report(start: &[u8], state: &[u8], length: usize, bluetooth: bool) -> Vec<u8> {
    let mut report = [start, state].concat();
    report.resize(length, 0);
    if bluetooth {
        let end = length - 4;
        let crc = crc32([0xa2].into_iter().chain(report[..end].iter().copied()));
        report[end..].copy_from_slice(&crc.to_le_bytes());
    }
    report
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
    let says = if sony { None } else { ask(controller, 0x27) };
    if !sony && controller.pad_type != PadType::Ps4 && says.is_none() {
        return Ok(());
    }
    let parts = match &says {
        _ if sony => Parts { player_lights: false, ..SONYS },
        // (These say they have a light, and hang if they are sent one.)
        Some(says) if matches!(id, (VENDOR_PDP, PRODUCT_VICTRIX_FS_PRO | PRODUCT_VICTRIX_FS_PRO_V2)) => {
            Parts { rumble: false, light: false, player_lights: false, ..Parts::of(says) }
        }
        Some(says) => Parts { player_lights: false, ..Parts::of(says) },
        None if id.0 == VENDOR_RAZER => Parts { rumble: true, touchpad: true, ..NONE },
        None => NONE,
    };
    // Others say how much one is: so many of so many.
    let part = |at: usize, usual: f32| {
        let says = says.as_deref()?;
        let [many, of] = [number(says, at), number(says, at + 2)];
        Some(if many != 0.0 && of != 0.0 { many / of } else { usual })
    };
    let strike_pad = id == (VENDOR_SONY, PRODUCT_SONY_DS4_STRIKEPAD);
    let units = match (part(10, TURNS), part(14, SPEEDS_UP)) {
        // (It says only half of it, and some of it the wrong way around.)
        _ if strike_pad => (TURNS * 2.0, SPEEDS_UP * -2.0),
        (Some(turns), Some(speeds_up)) => (turns, speeds_up),
        _ => (TURNS, SPEEDS_UP),
    };

    let nacons_dongle = id == (VENDOR_NACON_ALT, PRODUCT_NACON_REVOLUTION_5_PRO_PS4_WIRELESS);
    let sonys_dongle = id == (VENDOR_SONY, PRODUCT_SONY_DS4_DONGLE);
    let dongle = nacons_dongle || sonys_dongle;
    let asked = if sony && !strike_pad && !bluetooth { controller.feature(0x12, 64).ok().as_deref().and_then(serial) } else { None };
    let whole_reports = !bluetooth || !sony || matches!(controller.read(FIRST)?.as_deref(), Some([0x11..=0x19, ..]));

    let info = controller.info().typed(PadType::Ps4);
    let info = Info { serial: asked.or(info.serial.as_deref().map(in_pairs)), ..if sony { info.named("PS4 Controller") } else { info } };
    let info = if dongle { Info { connection: Connection::Wireless, ..info } } else { info };
    let dualshock = DualShock4 {
        parts,
        sony,
        bluetooth,
        dongle,
        by_way: bluetooth || sonys_dongle,
        units,
        scales: Scales::new(units.0, units.1, None),
        is_calibrated: !sony,
        whole_reports,
        clock: nacons_dongle.then(Clock::default),
        trust: 0,
        told: Told::default(),
        stamp: 0,
        ticks: 0,
    };
    run(controller, parts.info(info, 250.0), None, dualshock)
}

/// How long to wait for a controller's first report, by which to tell if they are whole.
const FIRST: Duration = Duration::from_millis(16);

/// Send a Bluetooth controller an empty report, which does nothing but show if it is still there.
fn nudge(controller: &mut Controller, start: [u8; 2]) {
    let mut report = [0; 78];
    report[..2].copy_from_slice(&start);
    controller.send(&report);
}

struct DualShock4 {
    parts: Parts,
    sony: bool,
    bluetooth: bool,
    /// Whether it is a dongle, which a controller can go from.
    dongle: bool,
    /// What its sensors' numbers are, and what they are of this very one, once it was asked. See [`calibration`].
    by_way: bool,
    units: (f32, f32),
    scales: Scales,
    is_calibrated: bool,
    /// Whether it has been switched to its whole reports, which it starts without on Bluetooth.
    whole_reports: bool,
    clock: Option<Clock>,
    /// How many more of its reports were whole than not. (Some copies never learned the CRC.)
    trust: u16,
    told: Told,
    /// Its sensors' clock, as it was last and altogether.
    stamp: u16,
    ticks: u64,
}

impl Plain for DualShock4 {
    fn read(&mut self, report: &[u8], now: Duration, said: &mut Said) -> Option<()> {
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
        held(&mut said.pad, bytes(state, 0)?, bytes(state, 4)?, bytes(state, 7)?, self.parts.touchpad);
        if state.len() <= 9 {
            return Some(());
        }
        if self.parts.touchpad && self.whole_reports {
            touch(&mut said.pad, &state[34..], 920.0);
        }
        if self.sony && self.whole_reports {
            said.pad.set_battery(match (state[29] & 0x10 != 0, state[29] & 0x0f) {
                (false, left) => tenths(Power::Battery, left),
                (true, left @ ..=10) => tenths(Power::Charging, left),
                (true, 11) => Battery { power: Power::Charged, percent: Some(100) },
                _ => Battery::default(),
            });
        }
        if self.parts.sensors {
            let stamp = u16::from_le_bytes(bytes(state, 9)?);
            self.ticks += u64::from(stamp.wrapping_sub(std::mem::replace(&mut self.stamp, stamp)));
            // (Each is 16 thirds of a microsecond.)
            let (turned, sped_up) = self.scales.felt(&state[12..]);
            said.feels(Duration::from_nanos(self.ticks * 16_000 / 3), turned, sped_up);
        }
        self.parts.guitar.add(said, now, bytes(state, 42)?);
        Some(())
    }

    fn does(&mut self, controller: &mut Controller, ask: Ask) {
        // What a report is to change. (Other makers' take the light and the rumble together or not at all.)
        const RUMBLE: u8 = 0x01;
        const LIGHT: u8 = 0x02;
        match ask {
            Ask::Rumble(motors, _) if self.parts.rumble => {
                self.told.motors = coarse(motors);
                self.tell(controller, RUMBLE);
            }
            Ask::Light(color) if self.parts.light => {
                self.told.color = Some(color);
                self.tell(controller, LIGHT);
            }
            Ask::Player(player) => {
                self.told.player = player;
                self.tell(controller, LIGHT);
            }
            Ask::Send(state) => self.send(controller, RUMBLE | LIGHT, &state),
            Ask::Sensors(true) => self.calibrate(controller),
            _ => {}
        }
    }

    fn patience(&self) -> Duration {
        QUIET
    }

    fn silent(&mut self, controller: &mut Controller) {
        if self.dongle {
            self.told = Told::default();
            controller.away();
        } else if self.bluetooth && self.whole_reports {
            // (One without whole reports may just have nothing new: the 8BitDo Zero 2 says only what changes.)
            nudge(controller, [0x11, 0xc0]);
        }
    }

    fn is_there(&self) -> bool {
        !self.dongle
    }
}

impl DualShock4 {
    /// Whether to take a Bluetooth report: not a broken one from a controller whose reports are whole.
    fn trusts(&mut self, report: &[u8]) -> bool {
        if whole(report) {
            self.trust = self.trust.saturating_add(1);
            return true;
        }
        self.trust = self.trust.saturating_sub(1);
        self.trust < 3
    }

    /// Send it all that it was told, of which it is to change some. Over Bluetooth this switches it to whole reports.
    fn tell(&self, controller: &mut Controller, changes: u8) {
        let [low, high] = if self.parts.rumble { self.told.motors } else { [0; 2] };
        let color = self.told.color([[0x02, 0x01, 0x00], [0x00, 0x01, 0x01], [0x01, 0x01, 0x01]]);
        let [red, green, blue] = if self.parts.light { color } else { [0; 3] };
        self.send(controller, changes, &[high, low, red, green, blue]);
    }

    fn send(&self, controller: &mut Controller, changes: u8, state: &[u8]) {
        if !self.parts.listens() {
            return;
        }
        controller.send(&if self.bluetooth && self.sony {
            // (The second byte is how often it reports too: every 4 ms.)
            report(&[0x11, 0xc4, 0, changes, 0, 0], state, 78, true)
        } else {
            // (With how its light blinks, where that isn't told apart.)
            let changes = if self.sony && changes != 0x03 { changes } else { 0x07 };
            report(&[0x05, changes, 0, 0], state, 32, self.bluetooth)
        });
    }

    /// Ask it how its sensors are.
    fn calibrate(&mut self, controller: &mut Controller) {
        // (A dongle may not know at once.)
        for _ in 0..if self.is_calibrated { 0 } else { 5 } {
            let mut said = controller.feature(0x02, 64);
            if self.bluetooth && said.is_ok() {
                said = controller.feature(0x05, 64);
            }
            let Ok(said) = said else { break };
            if said.iter().skip(1).any(|byte| *byte != 0) {
                self.scales = Scales::new(self.units.0, self.units.1, calibration(&said, self.by_way));
                break;
            }
            if controller.sleep(Duration::from_millis(2)).is_err() {
                break;
            }
        }
        self.is_calibrated = true;
    }
}

fn dualsense(controller: &mut Controller) -> Result<(), Gone> {
    let (id, bluetooth) = (controller.listed.id, controller.listed.bluetooth);
    let sony = id.0 == VENDOR_SONY;
    let says = if sony { None } else { ask(controller, 0x28) };
    if !sony && controller.pad_type != PadType::Ps5 && says.is_none() {
        return Ok(());
    }
    let parts = match (&says, id) {
        _ if sony => SONYS,
        // (It rumbles, and doesn't say so.)
        (Some(says), (VENDOR_NACON_ALT, PRODUCT_NACON_REVOLUTION_5_PRO_PS5_WIRED | PRODUCT_NACON_REVOLUTION_5_PRO_PS5_WIRELESS)) => {
            Parts { rumble: true, ..Parts::of(says) }
        }
        (Some(says), _) => Parts::of(says),
        // (These don't say anything.)
        (None, (VENDOR_RAZER, PRODUCT_RAZER_WOLVERINE_V2_PRO_PS5_WIRED | PRODUCT_RAZER_WOLVERINE_V2_PRO_PS5_WIRELESS)) => {
            Parts { touchpad: true, sensors: true, ..NONE }
        }
        (None, (VENDOR_RAZER, PRODUCT_RAZER_KITSUNE | PRODUCT_RAZER_RAIJU_V3_PRO_PS5_WIRED | PRODUCT_RAZER_RAIJU_V3_PRO_PS5_WIRELESS)) => {
            Parts { touchpad: true, ..NONE }
        }
        (None, _) => NONE,
    };
    let whole_reports = controller.read(FIRST)?.is_some_and(|report| report.len() == 64 || report.first() == Some(&0x31));
    // (Asking one for this switches it to whole reports, which it is only once the program reads it.)
    let mut ask = |number| if sony && whole_reports { controller.feature(number, 64).ok() } else { None };
    let (asked, firmware) = (ask(9).as_deref().and_then(serial), ask(0x20).and_then(|says| bytes(&says, 44)).map_or(0, u16::from_le_bytes));
    let dongle = matches!(
        id,
        (VENDOR_NACON_ALT, PRODUCT_NACON_REVOLUTION_5_PRO_PS5_WIRELESS)
            | (VENDOR_RAZER, PRODUCT_RAZER_WOLVERINE_V2_PRO_PS5_WIRELESS | PRODUCT_RAZER_RAIJU_V3_PRO_PS5_WIRELESS)
    );
    let edge = id == (VENDOR_SONY, PRODUCT_SONY_DS5_EDGE);

    let info = controller.info().typed(PadType::Ps5);
    let info = Info { serial: asked.or(info.serial.as_deref().map(in_pairs)), firmware, ..info };
    let info = if dongle { Info { connection: Connection::Wireless, ..info } } else { info };
    let info = match sony {
        true if edge => info.named("DualSense Edge Wireless Controller"),
        true => info.named("DualSense Wireless Controller"),
        false => info,
    };
    let info = if parts.touchpad { info.with(&[Misc1]) } else { info };
    let info = if edge { info.with(&[RightPaddle1, LeftPaddle1, RightPaddle2, LeftPaddle2]) } else { info };
    let dualsense = DualSense {
        parts,
        bluetooth,
        edge,
        others: parts.touchpad && !sony || says.is_some(),
        whole_reports,
        is_switched: false,
        clock: dongle.then(Clock::default),
        // (One that wasn't asked is taken for a new one.)
        strong: sony && (edge || firmware == 0 || firmware >= 0x0224),
        scales: None,
        told: Told::default(),
        listens: !bluetooth,
        is_due: false,
        stamp: 0,
        ticks: 0,
    };
    run(controller, parts.info(info, if bluetooth || edge { 1000.0 } else { 250.0 }), None, dualsense)
}

struct DualSense {
    parts: Parts,
    bluetooth: bool,
    /// Whether it has the buttons on the back and under the sticks.
    edge: bool,
    /// Whether its reports are as other makers' are.
    others: bool,
    /// Whether it has been switched to its whole reports, which it starts without on Bluetooth.
    whole_reports: bool,
    /// Whether it was sent what does that.
    is_switched: bool,
    /// For a dongle, which a controller can go from.
    clock: Option<Clock>,
    /// Whether its motors are as strong as they seem, which they are since some firmware.
    strong: bool,
    /// What its sensors' numbers are, once it was asked.
    scales: Option<Scales>,
    told: Told,
    /// Whether its lights can be changed. Over Bluetooth they show for ten seconds that it is connected, and have to be
    /// told after that that it is over.
    listens: bool,
    /// Whether they are to be changed as soon as they can.
    is_due: bool,
    /// Its sensors' clock, as it was last and altogether.
    stamp: u32,
    ticks: u64,
}

/// How far a DualSense's clock is when it has shown that it is connected.
const SHOWN: u32 = 10_200_000;

/// What a report changes of a DualSense's lights: that of any color, whatever it shows by itself, and the five.
const COLOR: u8 = 0x04;
const RESET: u8 = 0x08;
const FIVE: u8 = 0x10;

impl Plain for DualSense {
    fn read(&mut self, report: &[u8], now: Duration, said: &mut Said) -> Option<()> {
        match report {
            // (Without whole reports, it is laid out as the DualShock 4 is.)
            [0x01, state @ ..] if matches!(state.len(), 9 | 77) => {
                held(&mut said.pad, bytes(state, 0)?, bytes(state, 4)?, bytes(state, 7)?, self.parts.touchpad);
                Some(())
            }
            [0x01, state @ ..] => {
                if let (Some(clock), Some(now)) = (&mut self.clock, state.get(11..15).filter(|_| state.len() >= 47))
                    && !clock.runs(now)
                {
                    return None;
                }
                self.state(state, now, said)
            }
            [0x31, _, state @ ..] if whole(report) => {
                self.whole_reports = true;
                self.state(state, now, said)
            }
            _ => None,
        }
    }

    fn does(&mut self, controller: &mut Controller, ask: Ask) {
        match ask {
            Ask::Rumble(motors, _) if self.parts.rumble => {
                if self.told.motors == [0; 2] {
                    // (They are for sounds too. This ends that.)
                    self.tell(controller, 0, true);
                }
                self.told.motors = coarse(motors);
                self.tell(controller, 0, false);
            }
            Ask::Light(color) if self.parts.light => {
                self.told.color = Some(color);
                self.light(controller, COLOR);
            }
            Ask::Player(player) => {
                self.told.player = player;
                if self.bluetooth && !self.whole_reports && !std::mem::replace(&mut self.is_switched, true) {
                    // One that changes nothing switches it to whole reports.
                    self.tell(controller, 0, false);
                }
                self.light(controller, COLOR | FIVE);
            }
            Ask::Send(state) => self.send(controller, &state),
            Ask::Sensors(true) if self.scales.is_none() => {
                let own = controller.feature(0x05, 64).ok().and_then(|says| calibration(&says, false));
                self.scales = Some(Scales::new(TURNS, SPEEDS_UP, own));
            }
            _ => {}
        }
    }

    fn heard(&mut self, controller: &mut Controller) {
        let is_over = self.stamp >= SHOWN || self.others || !self.parts.sensors;
        if self.is_due && self.whole_reports && is_over {
            (self.is_due, self.listens) = (false, true);
            self.tell(controller, RESET, false);
            self.tell(controller, COLOR | FIVE, false);
        }
    }

    fn patience(&self) -> Duration {
        if self.clock.is_some() || self.bluetooth { QUIET } else { EVER }
    }

    fn silent(&mut self, controller: &mut Controller) {
        if self.is_there() {
            nudge(controller, [0x31, 0x02]);
        } else {
            (self.told, self.is_switched) = (Told::default(), false);
            controller.away();
        }
    }

    fn is_there(&self) -> bool {
        // (Without whole reports, it can't be asked over Bluetooth if it is there: that would switch it to them.)
        self.clock.is_none() && (!self.bluetooth || self.whole_reports)
    }
}

impl DualSense {
    /// What a whole report says.
    fn state(&mut self, state: &[u8], now: Duration, said: &mut Said) -> Option<()> {
        let buttons: [u8; 3] = bytes(state, 7)?;
        held(&mut said.pad, bytes(state, 0)?, buttons, bytes(state, 4)?, self.parts.touchpad);
        said.pad.set(Misc1, self.parts.touchpad && buttons[2] & 0x04 != 0);
        if self.edge {
            press(&mut said.pad, buttons[2], &[(0x10, LeftPaddle2), (0x20, RightPaddle2), (0x40, LeftPaddle1), (0x80, RightPaddle1)]);
        }
        let (touchpad, battery) = if self.others { (31, 29) } else { (32, 52) };
        if let Some(fingers) = state.get(touchpad..touchpad + 8).filter(|_| self.parts.touchpad) {
            touch(&mut said.pad, fingers, 1070.0);
        }
        match state.get(battery).map(|battery| (battery >> 4, battery & 0x0f)) {
            // (It has none.)
            None => {}
            Some((_, 0x0c)) if self.others => {}
            Some((0, left)) => said.pad.set_battery(tenths(Power::Battery, left)),
            Some((1, left)) => said.pad.set_battery(tenths(Power::Charging, left)),
            Some((2, _)) => said.pad.set_battery(Battery { power: Power::Charged, percent: Some(100) }),
            Some(_) => said.pad.set_battery(Battery::default()),
        }
        if let Some(stamp) = bytes(state, 27).map(u32::from_le_bytes).filter(|_| self.parts.sensors) {
            // (Others' is in microseconds and half as long, and Sony's in thirds of them.)
            let stamp = if self.others { stamp & 0xffff } else { stamp };
            let passed = stamp.wrapping_sub(std::mem::replace(&mut self.stamp, stamp));
            self.ticks += u64::from(if self.others { passed & 0xffff } else { passed });
            let at = if self.others { Duration::from_micros(self.ticks) } else { Duration::from_nanos(self.ticks * 1000 / 3) };
            if let Some(scales) = &self.scales {
                let (turned, sped_up) = scales.felt(&state[15..]);
                said.feels(at, turned, sped_up);
            }
        }
        if let Some(parts) = bytes(state, 39).filter(|_| self.others) {
            self.parts.guitar.add(said, now, parts);
        }
        Some(())
    }

    /// Change some of its lights to what it was told, as soon as that can be.
    fn light(&mut self, controller: &mut Controller, changes: u8) {
        // (Without whole reports there is no telling if it listens. One that has been on for a while does, and others may
        // never have them.)
        if self.listens || !self.whole_reports {
            self.tell(controller, changes, false);
        }
        self.is_due |= !self.listens;
    }

    /// Send it what it was told of its motors, and change some of its lights. `starts` is whether the motors are about to
    /// start.
    fn tell(&self, controller: &mut Controller, changes: u8, starts: bool) {
        const PLAYERS: [u8; 7] = [0x04, 0x0a, 0x15, 0x1b, 0x1f, 0x11, 0x0e];
        let [low, high] = self.told.motors;
        let mut state = [0; 47];
        if self.parts.rumble && [low, high] != [0; 2] {
            if self.strong {
                (state[0], state[2], state[3], state[38]) = (0x02, high, low, 0x04);
            } else {
                (state[0], state[2], state[3]) = (0x03, high >> 1, low >> 1);
            }
        }
        if self.parts.rumble && starts {
            state[0] |= 0x02;
        }
        if self.parts.light {
            state[1] = changes & (RESET | COLOR);
        }
        if state[1] & COLOR != 0 {
            state[44..].copy_from_slice(&self.told.color([[0x20, 0x10, 0x00], [0x00, 0x10, 0x10], [0x10, 0x10, 0x10]]));
        }
        if self.parts.player_lights && changes & FIVE != 0 {
            state[1] |= FIVE;
            // (The sixth bit has them change at once.)
            state[43] = self.told.player.map_or(0, |player| PLAYERS[usize::from(player) % PLAYERS.len()] | 0x20);
        }
        self.send(controller, &state);
    }

    fn send(&self, controller: &mut Controller, state: &[u8]) {
        if self.parts.listens() {
            controller.send(&if self.bluetooth { report(&[0x31, 0x00, 0x10], state, 78, true) } else { report(&[0x02], state, 48, false) });
        }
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
        assert_eq!(buttons(&pad), [South, Guide, LeftShoulder, DPadUp, DPadRight, Touchpad]);
        let axes = [Axis::LeftX, Axis::LeftY, Axis::LeftTrigger, Axis::RightTrigger].map(|a| pad.axis(a));
        assert_eq!(axes, [-1.0, 1.0, 0.2, 1.0]);
    }

    #[test]
    fn a_dualsense_is_read_wired_and_not() {
        let set = [(7, 0x28), (8, 0x10), (9, 0x04), (5, 255)];
        for (bluetooth, said) in [(false, report(1, 64, 1, 7, &set)), (true, sent(report(0x31, 78, 2, 7, &set)))] {
            let pad = bench(DS5, bluetooth, &[], std::slice::from_ref(&said)).says(&said).unwrap();
            assert_eq!(buttons(&pad), [South, Back, Misc1]);
            assert_eq!(pad.axis(Axis::RightTrigger), 1.0);
        }
    }

    #[test]
    fn only_an_edge_has_paddles() {
        let held = |id| buttons(&bench(id, false, &[], &[]).says(&report(1, 64, 1, 7, &[(9, 0xf0)])).unwrap());
        assert_eq!(held(DS5), []);
        let paddles = [RightPaddle1, LeftPaddle1, RightPaddle2, LeftPaddle2];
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
        assert_eq!(says(&south), [South]);
        for _ in 0..4 {
            assert_eq!(says(&sent(east.clone())), [East]);
        }
        assert_eq!([says(&south), says(&south)], [[East], [South]]);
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
        assert_eq!(buttons(&pad), [RightShoulder]);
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
