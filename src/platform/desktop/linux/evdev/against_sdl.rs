//! This against SDL's own reading of the same devices: one for every mapping there is, and more of no known kind. The
//! kernel makes them of what is written to `/dev/uinput`.
//!
//! `tools/against-sdl/build-evdev.sh` makes the SDL this asks, and `tools/in-linux.sh` runs both.

use super::*;
use crate::platform::Backend;
use crate::platform::desktop::Gamepads;
use crate::platform::desktop::guid::crc16;
use crate::platform::desktop::oracle::{Dice, Oracle, State, state};
use rustix::ioctl::{Ioctl, IoctlOutput, Opcode, opcode};
use std::ffi::c_void;
use std::io::Write;
use std::process::Command;

/// Tell `/dev/uinput` a number, or nothing.
struct Tell(Opcode, usize);

// SAFETY: these take their number in the pointer's place, and look at nothing.
unsafe impl Ioctl for Tell {
    type Output = ();

    const IS_MUTATING: bool = false;

    fn opcode(&self) -> Opcode {
        self.0
    }

    fn as_ptr(&mut self) -> *mut c_void {
        std::ptr::without_provenance_mut(self.1)
    }

    unsafe fn output_from_ptr(_: IoctlOutput, _: *mut c_void) -> rustix::io::Result<()> {
        Ok(())
    }
}

/// A device to make.
#[derive(Debug, Default)]
struct Pad {
    bus: u16,
    ids: [u16; 3],
    name: String,
    keys: Vec<u16>,
    axes: Vec<(u16, Range)>,
}

/// One that is there till it is dropped.
struct Made(File);

impl Pad {
    fn make(&self) -> Made {
        let mut device = File::options().write(true).open("/dev/uinput").unwrap();
        let set = |number, value: u16| {
            // SAFETY: `UI_SET_...`, which take a number.
            unsafe { ioctl(&device, Tell(opcode::write::<i32>(b'U', number), value.into())) }.unwrap();
        };
        set(100, KEY);
        set(100, ABS);
        self.keys.iter().for_each(|key| set(101, *key));
        let tell = |number, what: &mut [u8]| {
            // SAFETY: `UI_..._SETUP`, whose structures have these lengths.
            unsafe { ioctl(&device, Ask { direction: Direction::Write, group: b'U', number, place: what }) }.unwrap();
        };
        for (axis, range) in &self.axes {
            set(103, *axis);
            let numbers = [i32::from(*axis), range.at, range.low, range.high, range.other[0], range.other[1], range.other[2]];
            tell(4, &mut numbers.map(i32::to_ne_bytes).concat());
        }
        let mut setup = [0; 92];
        for (place, id) in setup.chunks_exact_mut(2).zip([self.bus, self.ids[0], self.ids[1], self.ids[2]]) {
            place.copy_from_slice(&id.to_ne_bytes());
        }
        setup[8..][..self.name.len()].copy_from_slice(self.name.as_bytes());
        tell(3, &mut setup);
        // SAFETY: `UI_DEV_CREATE`, which takes nothing.
        unsafe { ioctl(&device, Tell(opcode::none(b'U', 1), 0)) }.unwrap();
        device.flush().unwrap();
        Made(device)
    }
}

impl Made {
    fn says(&mut self, events: &[(u16, u16, i32)]) {
        let events = events.iter().flat_map(|(kind, code, value)| {
            let mut event = [0; EVENT];
            event[WHEN..][..2].copy_from_slice(&kind.to_ne_bytes());
            event[WHEN + 2..][..2].copy_from_slice(&code.to_ne_bytes());
            event[WHEN + 4..].copy_from_slice(&value.to_ne_bytes());
            event
        });
        self.0.write_all(&events.collect::<Vec<u8>>()).unwrap();
    }
}

impl Dice {
    fn below(&mut self, end: usize) -> usize {
        (self.roll() % end as u64) as usize
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }

    /// How far an axis goes, and where it is.
    fn range(&mut self) -> Range {
        let (low, high) = self.one(&[(0, 255), (-32768, 32767), (0, 1023), (-127, 127), (0, 65535), (0, 4095), (-2048, 2047), (0, 1), (-1, 1), (3, 3)]);
        let other = if self.below(2) == 0 { [0; 3] } else { [0, 0, 1 + self.below(40) as i32] };
        Range { at: self.place(low, high), low, high, other }
    }

    /// Somewhere on an axis. The ends and the middle are where most are, most of the time.
    fn place(&mut self, low: i32, high: i32) -> i32 {
        let middle = low + (high - low) / 2;
        let near = (high - low) / 100;
        let any = low + self.below((high - low) as usize + 1) as i32;
        self.one(&[low, high, middle, middle + near, any, any]).clamp(low, high)
    }

    fn some(&mut self, codes: &[u16], of: usize) -> Vec<u16> {
        codes.iter().copied().filter(|_| self.below(of) == 0).collect()
    }
}

const HAT: Range = Range { at: 0, low: -1, high: 1, other: [0; 3] };

/// The keys a joystick without names for them has, from the first, and the axes.
fn plain_keys() -> impl Iterator<Item = u16> {
    (TRIGGER..0x140).chain(HAPPY..KEYS_END)
}
const PLAIN_AXES: [u16; 14] = [X, Y, Z, RX, RY, RZ, THROTTLE, RUDDER, WHEEL, GAS, BRAKE, 0x18, 0x19, 0x1a];

/// A device a mapping is for, with as much as that asks for.
fn of_mapping(mapping: &Mapping, dice: &mut Dice) -> Pad {
    let (info, id) = (mapping.id.info(), mapping.id.0);
    let (mut buttons, mut axes, mut hats) = (2, 2, 0);
    for (_, input) in mapping.binds.iter() {
        match input {
            Input::Button(button) => buttons = buttons.max(usize::from(*button) + 1),
            Input::Axis(axis, _) | Input::Flipped(axis, _) => axes = axes.max(usize::from(*axis) + 1),
            Input::Hat(hat, _) => hats = hats.max(u16::from(*hat) + 1),
        }
    }
    let name = if info.vendor == 0 {
        // (An id without a vendor has the name.)
        id[4..].iter().take_while(|byte| **byte != 0).map(|byte| char::from(*byte)).collect()
    } else if let Some(crc) = mapping.crc {
        // (Some name that has it.)
        let names = (0..u32::MAX).map(|number| format!("A Pad {number:x}"));
        names.into_iter().find(|name| crc16(0, name.as_bytes()) == crc).unwrap()
    } else {
        "A Pad".into()
    };
    let hats = (0..hats * 2).map(|axis| (HATS + axis, HAT));
    Pad {
        bus: u16::from_le_bytes([id[0], id[1]]),
        ids: [info.vendor, info.product, info.version],
        name,
        keys: plain_keys().take(buttons).collect(),
        axes: PLAIN_AXES.into_iter().take(axes).map(|axis| (axis, dice.range())).chain(hats).collect(),
    }
}

/// A device of no known kind, which may say what each of its keys and axes is.
fn unknown(number: u16, dice: &mut Dice) -> Pad {
    let vendor = dice.one(&[VENDOR_SONY, VENDOR_MICROSOFT, 0x1234, 0x1234, 0]);
    let whole = [SOUTH, EAST, NORTH, WEST, SELECT, START, MODE, STICKS[0], STICKS[1]];
    let rest = [RECORD, SHOULDERS[0], SHOULDERS[1], TRIGGERS[0], TRIGGERS[1], NUMBER_1, TRIGGER, 0x132, 0x135, 30];
    let often = dice.one(&[1, 2]);
    let mut keys = dice.some(&whole, often);
    keys.extend(dice.some(&rest, 2));
    for group in [&DPAD, &GRIPS, &[HAPPY, HAPPY + 1, HAPPY + 2, HAPPY + 3], &[HAPPY + 4, HAPPY + 5, HAPPY + 6, HAPPY + 7]] {
        let often = dice.one(&[1, 3, 100, 100]);
        keys.extend(dice.some(group, often));
    }
    let often = dice.one(&[1, 1, 1, 1, 1, 1, 1, 2]);
    let mut axes = dice.some(&[X, Y], often);
    let often = dice.one(&[1, 2, 3]);
    axes.extend(dice.some(&[Z, RX, RY, RZ], often));
    axes.extend(dice.some(&[GAS, BRAKE, WHEEL, HATS + 2, HATS + 3, HATS + 4, HATS + 5], 4));
    let mut axes: Vec<_> = axes.into_iter().map(|axis| (axis, dice.range())).collect();
    // (SDL doesn't say if a hat is held at first.)
    axes.iter_mut().filter(|(axis, _)| *axis >= HATS).for_each(|(_, range)| range.at = 0);
    // (A d-pad of axes that go all the way isn't compared: SDL has it the wrong way.)
    if dice.below(3) != 0 {
        axes.extend([(HATS, HAT), (HATS + 1, HAT)]);
    }
    Pad { bus: dice.one(&[3, 5]), ids: [vendor, 0x7000 + number, 0x0100], name: format!("Pad {number}"), keys, axes }
}

/// Whether two are the same, but for what SDL cuts off and this rounds.
fn same(sdl: &State, ours: &State) -> bool {
    match (sdl, ours) {
        (Some((held, axes)), Some((our_held, our_axes))) => held == our_held && axes.iter().zip(our_axes).all(|(sdl, ours)| sdl.abs_diff(*ours) <= 1),
        (None, None) => true,
        _ => false,
    }
}

#[test]
#[ignore = "needs Linux as root, and SDL: tools/against-sdl/build-evdev.sh"]
fn devices() {
    // (SDL watches a folder that is only there while there is something in it.)
    let _keyboard = Pad { keys: vec![30], name: "A Keyboard".into(), ..Pad::default() }.make();
    let mut oracle = Oracle::new(&mut Command::new(std::env::var("ANYPAD_ORACLE").expect("ANYPAD_ORACLE is the program with SDL")));
    let mut gamepads = Gamepads::open().unwrap();
    let mut dice = Dice::NEW;
    // (SDL's has no comma between these, so it reads them as one.)
    let joined = [0x03000000632500007805000011010000, 0x03000000790000001600000011010000, 0x03000000632500007505000011010000].map(Guid::hex);
    let known: Vec<Pad> = EVDEV.iter().filter(|mapping| !joined.contains(&mapping.id)).map(|mapping| of_mapping(mapping, &mut dice)).collect();
    let unknown: Vec<Pad> = (0..600).map(|number| unknown(number, &mut dice)).collect();
    let mut ours = None;
    // Both have it now, or this is what is different.
    let mut agree = |sdl: State| {
        let until = Instant::now() + Duration::from_millis(500);
        // (What there isn't can't be waited for. This is long enough to find what there is.)
        let least = Instant::now() + Duration::from_millis(if sdl.is_none() { 40 } else { 0 });
        loop {
            ours = gamepads.held();
            if Instant::now() >= least && same(&sdl, &ours) {
                return Ok(());
            }
            if Instant::now() >= until {
                return Err(format!("    SDL  {sdl:?}\n    ours {ours:?}"));
            }
            std::thread::sleep(Duration::from_micros(100));
        }
    };
    let mut failed = false;
    for (what, pads) in [("of a mapping", known), ("of no known kind", unknown)] {
        let (mut compared, mut there, mut differ) = (0, 0, Vec::new());
        for (number, pad) in pads.iter().enumerate() {
            let mut made = pad.make();
            let mut step = |what: String, sdl: State| {
                compared += 1;
                let same = agree(sdl);
                same.map_err(|how| differ.push(format!("  {number}, {what}: {pad:x?}\n{how}"))).is_ok()
            };
            let mut first = oracle.ask("");
            let is_there = first.is_some();
            // (Where only two axes are, they are known to rest in the middle. SDL doesn't say if they are elsewhere at
            // first.)
            if pad.axes.iter().filter(|(axis, _)| !(HATS..HATS_END).contains(axis)).count() <= 2 {
                pad.axes.iter().for_each(|(axis, range)| made.says(&[(ABS, *axis, range.low), (SYN, REPORT, 0), (ABS, *axis, range.high), (SYN, REPORT, 0)]));
                first = oracle.ask("");
            }
            there += usize::from(is_there);
            let mut goes_on = step("at first".into(), first) && is_there;
            for round in 0..60 {
                if !goes_on {
                    break;
                }
                let event = match dice.below(pad.keys.len() + pad.axes.len()) {
                    key if key < pad.keys.len() => (KEY, pad.keys[key], dice.below(2) as i32),
                    axis => {
                        let (axis, range) = &pad.axes[axis - pad.keys.len()];
                        (ABS, *axis, dice.place(range.low, range.high))
                    }
                };
                made.says(&[event, (SYN, REPORT, 0)]);
                goes_on = step(format!("{round}, {event:x?}"), oracle.ask(""));
            }
            drop(made);
            if is_there && !step("after it has gone".into(), oracle.ask("")) || differ.len() >= 8 {
                break;
            }
        }
        println!("{} {what}, {there} of them gamepads: {compared} states compared, {} differ", pads.len(), differ.len());
        differ.iter().for_each(|step| println!("{step}"));
        failed |= !differ.is_empty();
    }
    assert!(!failed, "this differs from SDL");
}

/// The kernel keeps 64 events, and what it holds after more is right all the same. (SDL's may not be.)
#[test]
#[ignore = "needs Linux as root: tools/in-linux.sh"]
fn what_is_lost_is_asked_for() {
    let faces = [(SOUTH, Button::South), (EAST, Button::East), (NORTH, Button::West), (WEST, Button::North), (SELECT, Button::Back), (START, Button::Start)];
    let axes = [X, Y].map(|axis| (axis, Range { at: 0, low: -32768, high: 32767, other: [0; 3] }));
    let pad = Pad { ids: [0x1234, 0x7777, 1], keys: faces.map(|(key, _)| key).into(), axes: axes.into(), name: "A Pad".into(), ..Pad::default() };
    let (mut made, mut gamepads, mut dice) = (pad.make(), Gamepads::open().unwrap(), Dice::NEW);
    for round in 0..200 {
        let mut held = [false; 6];
        let events: Vec<_> = (0..2000).map(|_| (dice.below(6), dice.below(2))).collect();
        events.iter().for_each(|(key, value)| held[*key] = *value == 1);
        made.says(&events.iter().flat_map(|(key, value)| [(KEY, faces[*key].0, *value as i32), (SYN, REPORT, 0)]).collect::<Vec<_>>());
        let wanted: Vec<Button> = faces.iter().zip(held).filter(|(_, held)| *held).map(|((_, button), _)| *button).collect();
        let until = Instant::now() + Duration::from_secs(1);
        while gamepads.held().is_none_or(|(held, _)| held != wanted) {
            assert!(Instant::now() < until, "{round}: {wanted:?} are held, and not {:?}", gamepads.held());
            std::thread::sleep(Duration::from_micros(100));
        }
    }
}

impl Gamepads {
    /// What the one gamepad there is holds.
    fn held(&mut self) -> State {
        self.poll();
        self.roster.only().as_ref().map(state)
    }
}
