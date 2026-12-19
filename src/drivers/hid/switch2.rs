//! The Switch 2's controllers over USB: its Joy-Cons, Pro Controller and GameCube controller. They have to be set up by
//! the commands they take beside their HID interface, and say nothing before. (There is no SDL driver for them over
//! Bluetooth, and none here.)

use super::controller::Said;
use super::plain::{Plain, run};
use super::switch::{lights, used};
use super::{Controller, GRAVITY, Gone, Half, Listed, Kind, STICKS, TRIGGERS, bytes, number, place, press, trigger_buttons, twelves};
use crate::devices::ids::*;
use crate::gamepad::{Ask, Info};
use crate::pads::Pad;
use crate::{Axis, Button::*};
use std::io;
use std::time::{Duration, Instant};

pub(super) const SWITCH_2: Kind = Kind { may_be: |info, _| !info.bluetooth && Model::of(info).is_some(), run: switch_2 };

#[derive(Clone, Copy, PartialEq, Eq)]
enum Model {
    JoyCon(Half),
    Pro,
    GameCube,
}

impl Model {
    fn of(info: &Listed) -> Option<Model> {
        Some(match info.id {
            (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_JOYCON_LEFT) => Model::JoyCon(Half::Left),
            (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_JOYCON_RIGHT) => Model::JoyCon(Half::Right),
            (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_PRO) => Model::Pro,
            (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH2_GAMECUBE_CONTROLLER) => Model::GameCube,
            _ => return None,
        })
    }
}

/// What sets one up once its memory is read. (What some of these do is only known as "it has to be sent".)
const SET_UP: [&[u8]; 10] = [
    &[0x07, 0x91, 0, 0x01, 0, 0, 0, 0],
    // What its reports are to have, beside what it holds: where it is moved, for one.
    &[0x0c, 0x91, 0, 0x02, 0, 4, 0, 0, 0x27, 0, 0, 0],
    &[0x11, 0x91, 0, 0x01, 0, 0, 0, 0],
    &[0x0a, 0x91, 0, 0x08, 0, 20, 0, 0, 1, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x35, 0, 0x46, 0, 0, 0, 0, 0, 0, 0, 0],
    &[0x0c, 0x91, 0, 0x04, 0, 4, 0, 0, 0x27, 0, 0, 0],
    &[0x01, 0x91, 0, 0x0c, 0, 0, 0, 0],
    // Its rumble.
    &[0x01, 0x91, 0, 0x01, 0, 0, 0, 0],
    // The buttons on the Joy-Cons' charging grip.
    &[0x08, 0x91, 0, 0x02, 0, 4, 0, 0, 1, 0, 0, 0],
    // The kind of its reports, which is the one every model has alike,
    &[0x03, 0x91, 0, 0x0a, 0, 4, 0, 0, 5, 0, 0, 0],
    // and to send them.
    &[0x03, 0x91, 0, 0x0d, 0, 8, 0, 0, 1, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
];

/// Where one axis of a stick rests, and how far it goes each way from there.
#[derive(Clone, Copy, Default)]
struct Range {
    middle: u16,
    above: u16,
    below: u16,
}

impl Range {
    fn at(self, at: u16) -> f32 {
        if self.middle == 0 || self.above == 0 || self.below == 0 {
            // (It isn't known, so it goes over all the numbers there are.)
            return place((f32::from(at) / 4096.0 * 65535.0) as i32 - 0x8000);
        }
        let from_middle = f32::from(at) - f32::from(self.middle);
        from_middle / f32::from(if from_middle < 0.0 { self.below } else { self.above })
    }
}

/// What its memory says of how it was made, and of how its owner has set it since.
#[derive(Default)]
struct Made {
    /// A stick's across and along.
    left: [Range; 2],
    right: [Range; 2],
    /// Where a GameCube controller's triggers rest.
    triggers: [u8; 2],
    /// How it turns by its gyroscope when it lies still.
    turns: [f32; 3],
    serial: Option<String>,
}

/// Read one of its memory's blocks, if it answers.
fn block(controller: &mut Controller, at: u32) -> io::Result<Option<[u8; 0x40]>> {
    let mut command = [0x02, 0x91, 0, 0x01, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    command[12..].copy_from_slice(&at.to_le_bytes());
    Ok(bytes(&controller.command(&command)?, 0x10))
}

fn made(controller: &mut Controller, model: Model) -> io::Result<Made> {
    let stick = |packed: &[u8]| {
        let [x, y, above_x, above_y, below_x, below_y] = twelves(packed);
        [Range { middle: x, above: above_x, below: below_x }, Range { middle: y, above: above_y, below: below_y }]
    };
    let mut made = Made::default();
    // (A Joy-Con's only stick is in the first place, whichever it is.)
    let sticks = if matches!(model, Model::JoyCon(_)) { 1 } else { 2 };
    for (stick_at, makers, owners) in [(&mut made.left, 0x13080, 0x1f_c040), (&mut made.right, 0x130c0, 0x1f_c080)].into_iter().take(sticks) {
        if let Some(block) = block(controller, makers)? {
            *stick_at = stick(&block[0x28..]);
        }
        if let Some([0xb2, 0xa1, owners @ ..]) = block(controller, owners)? {
            *stick_at = stick(&owners);
        }
    }
    if model == Model::GameCube
        && let Some([left, right, ..]) = block(controller, 0x13140)?
    {
        made.triggers = [left, right];
    }
    if let Some(block) = block(controller, 0x13040)? {
        made.turns = std::array::from_fn(|axis| f32::from_le_bytes(bytes(&block, 4 + axis * 4).unwrap_or_default()));
    }
    if let Some(block) = block(controller, 0x13000)? {
        let serial = block[2..18].iter().take_while(|letter| **letter != 0).copied().collect();
        made.serial = String::from_utf8(serial).ok().filter(|serial| !serial.is_empty());
    }
    Ok(made)
}

fn switch_2(controller: &mut Controller) -> Result<(), Gone> {
    let Some(model) = Model::of(&controller.listed) else { return Ok(()) };
    let set_up = made(controller, model).and_then(|made| SET_UP.into_iter().try_for_each(|command| controller.command(command).map(drop)).map(|()| made));
    let made = match set_up {
        Ok(made) => made,
        Err(why) => {
            log::warn!("gamepad: setting up {}: {why}", controller.listed.name());
            return Ok(());
        }
    };
    let mut info = match model {
        Model::JoyCon(_) => controller.info(),
        Model::Pro => controller.info().named("Nintendo Switch Pro Controller"),
        Model::GameCube => controller.info().named("Nintendo GameCube Controller"),
    };
    let (buttons, axes) = held(&[0xff; 64], model, &Made::default()).as_ref().map(used).unwrap_or_default();
    info.serial = made.serial.clone().or(info.serial);
    let info = Info { buttons, axes, rumble: true, player_light: true, ..info.sensing(250.0) };
    run(controller, info, None, Switch2 { model, made, feeling: Feeling::default(), motors: Motors::default() })
}

struct Switch2 {
    model: Model,
    made: Made,
    feeling: Feeling,
    motors: Motors,
}

impl Plain for Switch2 {
    fn read(&mut self, report: &[u8], _: Duration, said: &mut Said) -> Option<()> {
        said.pad = held(report, self.model, &self.made)?;
        self.feeling.take(report, &self.made, said);
        Some(())
    }

    fn heard(&mut self, controller: &mut Controller) {
        if std::mem::take(&mut self.feeling.is_new) && !self.feeling.is_wanted {
            senses(controller, false);
        }
        // (They are told something new once it has said something, which it does every 4 ms.)
        if let Some(report) = self.motors.report(controller.now(), self.model) {
            controller.send(&report);
        }
    }

    fn does(&mut self, controller: &mut Controller, ask: Ask) {
        match ask {
            Ask::Player(player) => {
                let _ = controller.command(&[0x09, 0x91, 0, 0x07, 0, 8, 0, 0, player.map_or(0, lights), 0, 0, 0, 0, 0, 0, 0]);
            }
            Ask::Rumble(strengths, _) => {
                self.motors.is_new |= strengths != self.motors.strengths;
                self.motors.strengths = strengths;
            }
            Ask::Sensors(wanted) => {
                self.feeling.is_wanted = wanted;
                // (Till it is known how its clock goes, they stay on.)
                if self.feeling.clock.is_some() {
                    senses(controller, wanted);
                }
            }
            Ask::RumbleTriggers(..) | Ask::Light(_) | Ask::Send(_) => {}
        }
    }

    fn half(&self) -> Option<Half> {
        if let Model::JoyCon(half) = self.model { Some(half) } else { None }
    }
}

/// Have its reports say what its sensors feel, or not.
fn senses(controller: &mut Controller, wanted: bool) {
    let _ = controller.command(&[0x0c, 0x91, 0, 0x04, 0, 4, 0, 0, if wanted { 0x27 } else { 0x23 }, 0, 0, 0]);
}

#[derive(Default)]
struct Feeling {
    is_wanted: bool,
    /// How many reports there were to find out how its clock goes, and what that said in the first of them.
    count: u32,
    first: Option<u32>,
    clock: Option<Clock>,
    is_new: bool,
}

struct Clock {
    /// How many tenths of a nanosecond one is, and how many radians a second the most its gyroscope says.
    one: u64,
    turns: f32,
    /// What it said last, and how many there were in all.
    tick: u32,
    ticks: u64,
}

impl Feeling {
    fn take(&mut self, report: &[u8], made: &Made, said: &mut Said) {
        let Some(tick) = bytes(report, 0x2b).map(u32::from_le_bytes).filter(|tick| *tick != 0) else { return };
        if self.clock.is_none() {
            self.find_out(tick);
        }
        let Some(clock) = &mut self.clock else { return };
        clock.ticks += u64::from(tick.wrapping_sub(std::mem::replace(&mut clock.tick, tick)));
        let at = Duration::from_nanos((u128::from(clock.ticks) * u128::from(clock.one) / 10) as u64);
        let [x, y, z, turns_x, turns_y, turns_z] = std::array::from_fn(|nth| number(report, 0x31 + nth * 2) / 32767.0);
        let [still_x, still_y, still_z] = made.turns;
        let turned = [turns_x * clock.turns - still_x, turns_z * clock.turns - still_z, -turns_y * clock.turns + still_y];
        said.feels(at, turned, [x, z, -y].map(|number| number * 8.0 * GRAVITY));
    }

    /// Its clock is mostly in microseconds, and in some it isn't, whose gyroscope goes further too. That shows after a
    /// hundred reports, of which there is one every 4 ms.
    fn find_out(&mut self, tick: u32) {
        const REPORTS: u32 = 100;
        self.count += 1;
        let Some(first) = self.first else {
            // (The first few may be older.)
            if self.count >= 5 {
                (self.first, self.count) = (Some(tick), 0);
            }
            return;
        };
        if self.count < REPORTS {
            return;
        }
        // (In thousandths of microseconds.)
        let one = 1000 * u64::from(tick.wrapping_sub(first)) / u64::from(REPORTS * 4);
        (self.first, self.count) = (None, 0);
        if one == 0 {
            return;
        }
        let is_usual = (900_000..1_100_000).contains(&one);
        let (one, turns) = if is_usual { (10_000, 34.8) } else { (10_000_000_000 / one, 40.0) };
        (self.clock, self.is_new) = (Some(Clock { one, turns, tick, ticks: 0 }), true);
    }
}

#[derive(Default)]
struct Motors {
    /// The one for low sounds, and the one for high ones.
    strengths: [u16; 2],
    is_new: bool,
    /// When they are to be told again.
    due: Option<Instant>,
    /// How many reports there were.
    count: u8,
    /// How much longer the GameCube controller's only motor was on than it was to be.
    over: u32,
}

impl Motors {
    /// What to tell them, if it is time for that.
    fn report(&mut self, now: Instant, model: Model) -> Option<[u8; 64]> {
        let turns = self.strengths != [0; 2];
        if !turns && !self.is_new || self.due.is_some_and(|due| now < due) {
            return None;
        }
        let mut report = [0; 64];
        report[1] = 0x50 | self.count & 0x0f;
        match model {
            Model::GameCube => {
                report[0] = 3;
                report[2] = self.only();
            }
            Model::JoyCon(_) => {
                report[0] = 1;
                report[2..7].copy_from_slice(&sounds(self.strengths));
            }
            Model::Pro => {
                report[0] = 2;
                report[2..7].copy_from_slice(&sounds(self.strengths));
                report.copy_within(1..7, 0x11);
            }
        }
        self.count = self.count.wrapping_add(1);
        self.is_new = false;
        self.due = turns.then(|| self.due.unwrap_or(now) + Duration::from_millis(12));
        Some(report)
    }

    /// The GameCube controller's only motor is either on or off, and is weaker for being off at times.
    fn only(&mut self) -> u8 {
        let strength = u32::from(self.strengths[0].max(self.strengths[1]));
        if strength == 0 {
            self.over = 0;
            2
        } else if self.over < strength {
            self.over += 0xffff - strength;
            1
        } else {
            self.over -= strength;
            0
        }
    }
}

/// Two sounds so strong, in the way the controllers take them. (At most less than half as strong as they could be, which
/// may be more than is good for them.)
fn sounds(strengths: [u16; 2]) -> [u8; 5] {
    const HIGH: u16 = 0x187;
    const LOW: u16 = 0x112;
    const MOST: u32 = 29000;
    let [low, high] = strengths.map(|strength| (u32::from(strength) * MOST / 0xffff) as u16);
    [
        HIGH as u8,
        (high >> 4) as u8 & 0xfc | (HIGH >> 8) as u8,
        (high >> 12) as u8 | (LOW << 4) as u8,
        low as u8 & 0xc0 | (LOW >> 4) as u8 & 0x3f,
        (low >> 8) as u8,
    ]
}

fn held(report: &[u8], model: Model, made: &Made) -> Option<Pad> {
    let report: &[u8; 64] = report.first_chunk()?;
    let [first, second, third, fourth]: [u8; 4] = bytes(report, 5)?;
    let [left_x, left_y, right_x, right_y] = twelves(&bytes::<6>(report, 11)?);
    let triggers: [u8; 2] = bytes(report, 61)?;
    let mut pad = Pad::default();
    if model != Model::JoyCon(Half::Right) {
        press(&mut pad, third, &[(0x01, DPadDown), (0x02, DPadUp), (0x04, DPadRight), (0x08, DPadLeft)]);
    }
    let mut stick = |[x, y]: [Axis; 2], at: [u16; 2], ranges: &[Range; 2]| {
        pad.set_axis(x, ranges[0].at(at[0]));
        pad.set_axis(y, -ranges[1].at(at[1]));
    };
    let [left, right] = [[STICKS[0], STICKS[1]], [STICKS[2], STICKS[3]]];
    match model {
        Model::JoyCon(Half::Left) => {
            stick(left, [left_x, left_y], &made.left);
            press(&mut pad, second, &[(0x01, Back), (0x08, LeftStick), (0x20, Misc1)]);
            // (Its rail's buttons can't be reached with it on the grip, whose button is the first of them then.)
            press(&mut pad, third, &[(0x10, LeftPaddle2), (0x40, LeftShoulder)]);
            pad.set(LeftPaddle1, third & 0x20 != 0 || fourth & 0x02 != 0);
            pad.set_axis(Axis::TriggerLeft, f32::from(third >> 7));
        }
        Model::JoyCon(Half::Right) => {
            stick(right, [right_x, right_y], &made.left);
            press(&mut pad, first, &[(0x01, West), (0x02, North), (0x04, South), (0x08, East), (0x20, RightPaddle2), (0x40, RightShoulder)]);
            press(&mut pad, second, &[(0x02, Start), (0x04, RightStick), (0x10, Guide), (0x40, Misc2)]);
            pad.set(RightPaddle1, first & 0x10 != 0 || fourth & 0x01 != 0);
            pad.set_axis(Axis::TriggerRight, f32::from(first >> 7));
        }
        Model::Pro => {
            stick(left, [left_x, left_y], &made.left);
            stick(right, [right_x, right_y], &made.right);
            press(&mut pad, first, &[(0x01, West), (0x02, North), (0x04, South), (0x08, East), (0x40, RightShoulder)]);
            press(&mut pad, second, &[(0x01, Back), (0x02, Start), (0x04, RightStick), (0x08, LeftStick), (0x10, Guide), (0x20, Misc1), (0x40, Misc2)]);
            press(&mut pad, third, &[(0x40, LeftShoulder)]);
            press(&mut pad, fourth, &[(0x01, RightPaddle1), (0x02, LeftPaddle1)]);
            trigger_buttons(&mut pad, [third, first].map(|byte| byte & 0x80 != 0));
        }
        Model::GameCube => {
            stick(left, [left_x, left_y], &made.left);
            stick(right, [right_x, right_y], &made.right);
            // (Its buttons are where a GameCube's are: A in the middle, with B to the west and X to the east.)
            press(&mut pad, first, &[(0x01, North), (0x02, East), (0x04, West), (0x08, South), (0x40, Misc4), (0x80, RightShoulder)]);
            press(&mut pad, second, &[(0x02, Start), (0x10, Guide), (0x20, Misc1), (0x40, Misc2)]);
            press(&mut pad, third, &[(0x40, Misc3), (0x80, LeftShoulder)]);
            for ((axis, at), rest) in TRIGGERS.into_iter().zip(triggers).zip(made.triggers) {
                pad.set_axis(axis, ((f32::from(at) - f32::from(rest)) / (232.0 - f32::from(rest))).clamp(0.0, 1.0));
            }
        }
    }
    Some(pad)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The GameCube controller's motor is on for as much of the time as it is to be strong, and is stopped once.
    #[test]
    fn a_motor_is_weaker_for_being_off_at_times() {
        let start = Instant::now();
        let mut motors = Motors { strengths: [0x4000, 0], is_new: true, ..Motors::default() };
        let told = |motors: &mut Motors, from: u32, to: u32| -> Vec<u8> {
            (from..to).filter_map(|nth| motors.report(start + nth * Duration::from_millis(4), Model::GameCube)).map(|report| report[2]).collect()
        };
        let on = told(&mut motors, 0, 300);
        assert_eq!((on.len(), on.iter().filter(|now| **now == 1).count()), (100, 26));
        (motors.strengths, motors.is_new) = ([0; 2], true);
        assert_eq!(told(&mut motors, 300, 600), [2]);
    }
}
