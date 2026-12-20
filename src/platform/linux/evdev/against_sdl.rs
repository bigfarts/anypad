//! This against SDL's own reading of the same devices: one for every mapping there is, and more of no known kind. The
//! kernel makes them of what is written to `/dev/uinput`.
//!
//! `tools/against-sdl/build-systems.sh` makes the SDL this asks, and `tools/in-linux.sh` runs both.

use super::*;
use crate::platform::{Backend, open};
use crate::drivers::Gamepads;
use super::super::emulated::{Paired, reports, soon};
use super::super::ready;
use crate::oracle::{Dice, Oracle, State, in_words, named, near, needs, players, same, state, steams_file};
use crate::EventKind;
use rustix::event::{PollFd, PollFlags};
use rustix::ioctl::{Ioctl, IoctlOutput, Opcode, opcode};
use std::ffi::c_void;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;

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
    /// What its motors can do.
    motors: Vec<u16>,
}

/// One that is there till it is dropped.
struct Made {
    device: Arc<File>,
    /// What its motors are told: a `struct ff_effect`, and which the kernel calls it, once it is to start.
    shakes: Receiver<(Vec<u8>, u16)>,
    is_gone: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Pad {
    /// Its id for mappings.
    fn guid(&self) -> Guid {
        Guid::new(self.bus, self.ids.into(), None, Some(&self.name), 0, 0)
    }

    /// How many axes, buttons and hats it has at least.
    fn counts(&self) -> [usize; 3] {
        let axes = self.axes.iter().filter(|(axis, _)| !(HATS..HATS_END).contains(axis)).count();
        [axes, self.keys.len(), usize::from(self.axes.iter().any(|(axis, _)| *axis == HATS))]
    }

    fn make(&self) -> Made {
        let mut device = File::options().read(true).write(true).open("/dev/uinput").unwrap();
        let set = |number, value: u16| {
            // SAFETY: `UI_SET_...`, which take a number.
            unsafe { ioctl(&device, Tell(opcode::write::<i32>(b'U', number), value.into())) }.unwrap();
        };
        set(100, KEY);
        set(100, ABS);
        if !self.motors.is_empty() {
            set(100, FF);
        }
        self.motors.iter().for_each(|motor| set(107, *motor));
        self.keys.iter().for_each(|key| set(101, *key));
        let tell = |number, what: &mut [u8]| {
            // SAFETY: `UI_..._SETUP`, whose structures have these lengths.
            unsafe { ioctl(&device, Control { direction: Direction::Write, group: b'U', number, place: what }) }.unwrap();
        };
        for (axis, range) in &self.axes {
            set(103, *axis);
            let numbers = [i32::from(*axis), range.at, range.low, range.high, range.other[0], range.other[1], range.other[2]];
            tell(4, &mut numbers.map(i32::to_ne_bytes).concat());
        }
        let mut setup = [0; 92];
        for (place, id) in setup.as_chunks_mut::<2>().0.iter_mut().zip([self.bus, self.ids[0], self.ids[1], self.ids[2]]) {
            place.copy_from_slice(&id.to_ne_bytes());
        }
        setup[8..][..self.name.len()].copy_from_slice(self.name.as_bytes());
        // (It keeps as many effects as there are programs here, and more.)
        setup[88] = if self.motors.is_empty() { 0 } else { 16 };
        tell(3, &mut setup);
        // SAFETY: `UI_DEV_CREATE`, which takes nothing.
        unsafe { ioctl(&device, Tell(opcode::none(b'U', 1), 0)) }.unwrap();
        device.flush().unwrap();
        let (device, is_gone, (told, shakes)) = (Arc::new(device), Arc::<AtomicBool>::default(), channel());
        let (its, over) = (device.clone(), is_gone.clone());
        let thread = std::thread::spawn(move || {
            while !over.load(Ordering::Relaxed) {
                if ready([PollFd::new(&*its, PollFlags::IN)], Duration::from_millis(5)).is_ok_and(|[ready]| ready) {
                    answer(&its, &told);
                }
            }
        });
        Made { device, shakes, is_gone, thread: Some(thread) }
    }
}

/// Answer what the kernel asks a device with motors, and tell of what that is.
fn answer(mut device: &File, told: &Sender<(Vec<u8>, u16)>) {
    let mut event = [0; EVENT];
    if device.read(&mut event).is_err() {
        return;
    }
    let word = |at: usize| u16::from_ne_bytes([event[WHEN + at], event[WHEN + at + 1]]);
    let number: [u8; 4] = std::array::from_fn(|byte| event[WHEN + 4 + byte]);
    // SAFETY: `UI_BEGIN_FF_...` and `UI_END_FF_...`, whose structures have these lengths.
    let ask = |direction, number, place: &mut [u8]| unsafe { ioctl(device, Control { direction, group: b'U', number, place }) }.unwrap();
    match (word(0), word(2)) {
        // It has something to do with them, which it will say when to start.
        (0x101, 1) => {
            let mut upload = [&number[..], &[0; 4], &[0; EFFECT], &[0; EFFECT]].concat();
            ask(Direction::ReadWrite, 200, &mut upload);
            let effect = upload[8..][..EFFECT].to_vec();
            ask(Direction::Write, 201, &mut upload);
            let _ = told.send((effect, u16::MAX));
        }
        (0x101, 2) => {
            let mut erase = [&number[..], &[0; 8]].concat();
            ask(Direction::ReadWrite, 202, &mut erase);
            ask(Direction::Write, 203, &mut erase);
        }
        (FF, effect) if number != [0; 4] => drop(told.send((Vec::new(), effect))),
        _ => {}
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        self.is_gone.store(true, Ordering::Relaxed);
        self.thread.take().map(JoinHandle::join);
        // SAFETY: `UI_DEV_DESTROY`, which takes nothing.
        unsafe { ioctl(&*self.device, Tell(opcode::none(b'U', 2), 0)) }.unwrap();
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
        (&*self.device).write_all(&events.collect::<Vec<u8>>()).unwrap();
    }

    /// What its motors are told next: what to do, without what the kernel calls that, and whether it is that which is
    /// started.
    fn shaken(&self) -> (Vec<u8>, bool) {
        let next = || self.shakes.recv_timeout(Duration::from_secs(2)).unwrap();
        let ((mut effect, _), (_, started)) = (next(), next());
        let called = u16::from_ne_bytes([effect[2], effect[3]]);
        effect[2..4].fill(0);
        (effect, called == started)
    }
}

impl Dice {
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
    let [buttons, axes, hats] = needs(mapping);
    let name = if info.vendor == 0 {
        // (An id without a vendor has the name.)
        id[4..].iter().take_while(|byte| **byte != 0).map(|byte| char::from(*byte)).collect()
    } else if let Some(crc) = mapping.crc {
        named(crc)
    } else {
        "A Pad".into()
    };
    let hats = (0..hats as u16 * 2).map(|axis| (HATS + axis, HAT));
    Pad {
        bus: u16::from_le_bytes([id[0], id[1]]),
        ids: [info.vendor, info.product, info.version],
        name,
        keys: plain_keys().take(buttons.max(2)).collect(),
        axes: PLAIN_AXES.into_iter().take(axes.max(2)).map(|axis| (axis, dice.range())).chain(hats).collect(),
        motors: Vec::new(),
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
    Pad { bus: dice.one(&[3, 5]), ids: [vendor, 0x7000 + number, 0x0100], name: format!("Pad {number}"), keys, axes, motors: Vec::new() }
}

#[test]
#[ignore = "needs Linux as root, and SDL: tools/against-sdl/build-systems.sh"]
fn devices() {
    // (SDL watches a folder that is only there while there is something in it.)
    let _keyboard = Pad { keys: vec![30], name: "A Keyboard".into(), ..Pad::default() }.make();
    let mut dice = Dice::NEW;
    // (SDL's has no comma between these, so it reads them as one.)
    let joined = [0x03000000632500007805000011010000, 0x03000000790000001600000011010000, 0x03000000632500007505000011010000].map(Guid::hex);
    let known: Vec<Pad> = EVDEV.iter().filter(|mapping| !joined.contains(&mapping.id)).map(|mapping| of_mapping(mapping, &mut dice)).collect();
    let unknown: Vec<Pad> = (0..600).map(|number| unknown(number, &mut dice)).collect();
    // A third have a mapping of their player's own. SDL's are in a file.
    let has_own = known.iter().chain(&unknown).enumerate().filter(|(number, _)| number % 3 == 0);
    let own: Vec<String> = has_own.map(|(_, pad)| players(pad.guid(), pad.counts(), &mut dice) + if pad.name.len() % 2 == 0 { "platform:Linux,\n" } else { ",platform:linux,\n" }).collect();
    let (own, file) = (own.concat() + "03000000341200000070000000010000,Not,a:b0,platform:Windows,\n", std::env::temp_dir().join("anypad-mappings"));
    fs::write(&file, &own).unwrap();
    let mut oracle = Oracle::new(Command::new(std::env::var("ANYPAD_ORACLE").unwrap()).env("SDL_GAMECONTROLLERCONFIG_FILE", &file));
    let mut gamepads = open(&own).unwrap();
    // Both have it now, or this is what is different.
    let agree = |gamepads: &mut Gamepads, sdl: State| {
        let until = Instant::now() + Duration::from_millis(500);
        // (What there isn't can't be waited for. This is long enough to find what there is.)
        let least = Instant::now() + Duration::from_millis(if sdl.is_none() { 40 } else { 0 });
        loop {
            let ours = gamepads.held();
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
        let (mut compared, mut there, mut differ, mut unlike) = (0, 0, Vec::new(), Vec::new());
        for (number, pad) in pads.iter().enumerate() {
            let mut made = pad.make();
            let mut step = |gamepads: &mut Gamepads, what: String, sdl: State| {
                compared += 1;
                let same = agree(gamepads, sdl);
                same.map_err(|how| differ.push(format!("  {number}, {what}: {pad:x?}\n{how}"))).is_ok()
            };
            let mut first = oracle.ask("");
            let is_there = first.is_some();
            // (What moves before this one has seen it isn't a move.)
            let until = Instant::now() + Duration::from_millis(500);
            while is_there && gamepads.held().is_none() && Instant::now() < until {
                std::thread::sleep(Duration::from_micros(100));
            }
            // (Where only two axes are, they are known to rest in the middle. SDL doesn't say if they are elsewhere at
            // first.)
            if pad.axes.iter().filter(|(axis, _)| !(HATS..HATS_END).contains(axis)).count() <= 2 {
                pad.axes.iter().for_each(|(axis, range)| made.says(&[(ABS, *axis, range.low), (SYN, REPORT, 0), (ABS, *axis, range.high), (SYN, REPORT, 0)]));
                first = oracle.ask("");
            }
            there += usize::from(is_there);
            let mut goes_on = step(&mut gamepads, "at first".into(), first) && is_there;
            if goes_on {
                let (sdl, ours) = (oracle.say("i"), gamepads.gamepads().next().map(|pad| in_words(pad.info())).unwrap_or_default());
                if sdl != ours {
                    unlike.push(format!("  {number}: {pad:x?}\n    SDL  {sdl}\n    ours {ours}"));
                }
            }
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
                goes_on = step(&mut gamepads, format!("{round}, {event:x?}"), oracle.ask(""));
            }
            drop(made);
            if is_there && !step(&mut gamepads, "after it has gone".into(), oracle.ask("")) || differ.len() >= 8 {
                break;
            }
        }
        println!("{} {what}, {there} of them gamepads: {compared} states compared, {} differ, and {} gamepads are said to be something else", pads.len(), differ.len(), unlike.len());
        differ.iter().chain(unlike.iter().take(8)).for_each(|step| println!("{step}"));
        failed |= !differ.is_empty() || !unlike.is_empty();
    }
    assert!(!failed, "this differs from SDL");
}

/// Steam's own gamepads are said to be what is behind them, and have its buttons.
#[test]
#[ignore = "needs Linux as root, and SDL: tools/against-sdl/build-systems.sh"]
fn steams() {
    let _keyboard = Pad { keys: vec![30], name: "A Keyboard".into(), ..Pad::default() }.make();
    let file = steams_file();
    let environment = [("SteamVirtualGamepadInfo", file.to_str().unwrap()), ("SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD", "1")];
    // SAFETY: these tests run one after the other, and nothing else reads the environment now.
    environment.iter().for_each(|(name, value)| unsafe { std::env::set_var(name, value) });
    let keys = [SOUTH, EAST, NORTH, WEST, SHOULDERS[0], SHOULDERS[1], SELECT, START, MODE, STICKS[0], STICKS[1]];
    let axes = [X, Y, Z, RX, RY, RZ].map(|axis| (axis, Range { at: 0, low: if matches!(axis, Z | RZ) { 0 } else { -32768 }, high: 32767, other: [0; 3] }));
    for slot in 0..5 {
        let ids = [VENDOR_VALVE, PRODUCT_STEAM_VIRTUAL_GAMEPAD, 1];
        let pad = Pad { bus: 3, ids, name: format!("Microsoft X-Box 360 pad {slot}"), keys: keys.into(), axes: axes.iter().cloned().chain([(HATS, HAT), (HATS + 1, HAT)]).collect(), ..Pad::default() };
        let mut made = pad.make();
        let (mut oracle, mut gamepads) = (Oracle::given(), open("").unwrap());
        oracle.ask("");
        soon("the pad", || gamepads.held());
        let (sdl, ours) = (oracle.say("i"), in_words(gamepads.gamepads().next().unwrap().info()));
        println!("{ours}");
        assert_eq!(sdl, ours);
        assert_eq!(gamepads.gamepads().next().unwrap().player(), Some(slot));
        for key in keys {
            for down in [1, 0] {
                made.says(&[(KEY, key, down), (SYN, REPORT, 0)]);
                let sdl = oracle.ask("");
                assert_eq!(sdl.as_ref().map(|held| held.buttons.len()), Some(down as usize));
                soon("the same", || same(&sdl, &gamepads.held()).then_some(()));
            }
        }
    }
    // SAFETY: as above.
    environment.iter().for_each(|(name, _)| unsafe { std::env::remove_var(name) });
}

/// A joystick's motors are told the same, whatever kind they are.
#[test]
#[ignore = "needs Linux as root, and SDL: tools/against-sdl/build-systems.sh"]
fn motors() {
    let _keyboard = Pad { keys: vec![30], name: "A Keyboard".into(), ..Pad::default() }.make();
    let mut dice = Dice::NEW;
    let (mut compared, mut differ) = (0, Vec::new());
    for motors in [vec![RUMBLE], vec![RUMBLE, PERIODIC, SINE], vec![PERIODIC, SINE]] {
        let axes = [X, Y].map(|axis| (axis, Range { at: 0, low: -32768, high: 32767, other: [0; 3] }));
        let made = Pad { ids: [0x1234, 0x7777, 1], keys: vec![SOUTH, EAST], axes: axes.into(), name: "A Pad".into(), motors, ..Pad::default() }.make();
        let (mut oracle, mut gamepads) = (Oracle::given(), open("").unwrap());
        oracle.ask("");
        let pad = soon("the pad", || gamepads.held().and_then(|_| gamepads.gamepads().next().map(|pad| pad.id())));
        let (sdl, ours) = (oracle.say("i"), in_words(gamepads.gamepads().next().unwrap().info()));
        assert_eq!(sdl, ours);
        for _ in 0..100 {
            let [low, high] = std::array::from_fn(|_| dice.one(&[0, 0xffff, 0x1234, 0x8001]) ^ dice.below(0x1000) as u16);
            oracle.ask(&format!("m{low} {high} 60000"));
            let sdl = made.shaken();
            gamepads.ask(pad, Ask::Rumble([low, high], Duration::from_secs(60)));
            let ours = made.shaken();
            compared += 1;
            if sdl != ours || !sdl.1 {
                differ.push(format!("  {low}, {high}:\n    SDL  {sdl:x?}\n    ours {ours:x?}"));
            }
        }
    }
    println!("{compared} rumbles compared, {} differ", differ.len());
    differ.iter().take(8).for_each(|how| println!("{how}"));
    assert!(differ.is_empty(), "this differs from SDL");
}

/// A gamepad of two axes and 16 buttons, as a HID device says it.
const GAMEPAD: &[u8] = &[
    5, 1, 9, 5, 0xa1, 1, 0x85, 1, 0x16, 0, 0x80, 0x26, 0xff, 0x7f, 0x75, 16, 0x95, 2, 9, 0x30, 9, 0x31, 0x81, 2, // Its axes.
    5, 9, 0x19, 1, 0x29, 16, 0x15, 0, 0x25, 1, 0x75, 1, 0x95, 16, 0x81, 2, 0xc0, // Its buttons.
];

/// What feels how it is moved: three axes it speeds up along, in hundredths of a meter, and three it turns around, in
/// radians.
const SENSORS: &[u8] = &[
    5, 1, 9, 8, 0xa1, 1, 0x85, 1, 0x16, 1, 0x80, 0x26, 0xff, 0x7f, 0x75, 16, 0x95, 3, // Numbers of 16 bits, three each.
    0x35, 0, 0x45, 8, 0x55, 0, 0x65, 0x11, 9, 0x30, 9, 0x31, 9, 0x32, 0x81, 2, // Of 8 cm.
    0x35, 0, 0x46, 64, 0, 0x55, 0, 0x65, 0x12, 9, 0x33, 9, 0x34, 9, 0x35, 0x81, 2, // Of 64 radians.
    0xc0,
];

/// What a controller's sensors feel is the same, by the driver the kernel has for a DualSense, and by one that only does
/// as its descriptor says, with the vendor whose axes are others and without.
#[test]
#[ignore = "needs Linux as root, and SDL: tools/against-sdl/build-systems.sh"]
fn sensors() {
    let _keyboard = Pad { keys: vec![30], name: "A Keyboard".into(), ..Pad::default() }.make();
    let nodes = |folder: &str, start: &str| -> Vec<PathBuf> {
        let nodes = fs::read_dir(folder).into_iter().flatten().flatten().map(|node| node.path());
        nodes.filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(start))).collect()
    };
    let mut dice = Dice::NEW;
    let (mut compared, mut differ) = (0, Vec::new());
    for (what, vendor) in [("DualSense", VENDOR_SONY), ("Nintendo's", VENDOR_NINTENDO), ("another", 0x1234)] {
        let before = nodes("/dev/input", "event").len();
        let has_sensors = |node: &PathBuf| File::open(node).is_ok_and(|device| Kind::of(&device).is_ok_and(|kind| kind == Kind::Sensors));
        let features = [(5, 41), (9, 20), (0x20, 64)].map(|(number, length)| (number, [&[number][..], &vec![7; length - 1]].concat()));
        // The last of its devices is the one with sensors.
        let made = if what == "DualSense" {
            vec![Paired::on(3, (VENDOR_SONY, PRODUCT_SONY_DS5), "A DualSense", &reports(1, 63), features.into())]
        } else {
            let of = |name: &str, descriptor: &[u8]| Paired::on(3, (vendor, 0x7777), name, descriptor, Vec::new());
            vec![of("A Pad", GAMEPAD), of("A Pad's Sensors", SENSORS)]
        };
        soon("its sensors", || nodes("/dev/input", "event").iter().any(has_sensors).then_some(()));
        // (It isn't to be read over HID.)
        nodes("/dev", "hidraw").into_iter().for_each(|node| fs::remove_file(node).unwrap());
        let (mut oracle, mut gamepads, mut count) = (Oracle::given(), open("").unwrap(), 0_u32);
        oracle.ask("");
        let pad = soon("the pad", || gamepads.held().and_then(|_| gamepads.gamepads().next().map(|pad| pad.id())));
        let (sdl, ours) = (oracle.say("i"), in_words(gamepads.gamepads().next().unwrap().info()));
        if sdl != ours {
            differ.push(format!("  {what}:\n    SDL  {sdl}\n    ours {ours}"));
        }
        // (The kernel doesn't tell of an axis that is where it was.)
        let mut moves = |dice: &mut Dice| {
            count += 1;
            let feels = [0; 6].map(|_| (dice.roll() as i16 & !1 | count as i16 & 1).to_le_bytes()).concat();
            let report = if what == "DualSense" {
                [&[1, 0x80, 0x80, 0x80, 0x80, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0][..], &feels, &(count * 12_345).to_le_bytes(), &[0x80; 32]].concat()
            } else {
                [&[1][..], &feels].concat()
            };
            made.last().unwrap().says(&report);
        };
        oracle.ask("s1");
        gamepads.ask(pad, Ask::Sensors(true));
        soon("what it feels", || {
            moves(&mut dice);
            (!gamepads.felt().is_empty()).then_some(())
        });
        moves(&mut dice);
        // (What is on its way is told by then.)
        std::thread::sleep(Duration::from_millis(50));
        oracle.ask("");
        gamepads.felt();
        for round in 0..301 {
            if round == 300 {
                oracle.ask("s0");
                gamepads.ask(pad, Ask::Sensors(false));
                std::thread::sleep(Duration::from_millis(50));
            }
            moves(&mut dice);
            let (sdl, until) = (oracle.ask("").map(|held| held.felt).unwrap_or_default(), Instant::now() + Duration::from_millis(500));
            let mut ours = Vec::new();
            while ours.len() < sdl.len() && Instant::now() < until {
                ours.extend(gamepads.felt());
            }
            compared += sdl.len();
            let same = sdl.iter().zip(&ours).all(|(sdl, ours)| (sdl.sensor, sdl.at) == (ours.sensor, ours.at) && near(sdl.felt, ours.felt));
            if sdl.len() != (if round == 300 { 0 } else { 2 }) || sdl.len() != ours.len() || !same {
                differ.push(format!("  {what}, {round}:\n    SDL  {sdl:?}\n    ours {ours:?}"));
            }
        }
        drop((oracle, gamepads, made));
        soon("its end", || (nodes("/dev/input", "event").len() == before).then_some(()));
    }
    println!("{compared} feelings compared, {} differ", differ.len());
    differ.iter().take(8).for_each(|how| println!("{how}"));
    assert!(differ.is_empty(), "this differs from SDL");
}

/// Its sensors are found when they come after it.
#[test]
#[ignore = "needs Linux as root: tools/in-linux.sh"]
fn sensors_come_later() {
    let id = (0x1234, 0x7777);
    let mut gamepads = open("").unwrap();
    let _pad = Paired::new(id, "A Pad", GAMEPAD, Vec::new());
    let there = soon("the pad", || gamepads.held().and_then(|_| gamepads.gamepads().next().map(|pad| (pad.id(), pad.info().sensors.len()))));
    assert_eq!(there.1, 0);
    gamepads.ask(there.0, Ask::Sensors(true));
    let sensors = Paired::new(id, "A Pad's Sensors", SENSORS, Vec::new());
    soon("its sensors", || gamepads.held().and_then(|_| (gamepads.gamepads().next()?.info().sensors.len() == 2).then_some(())));
    let mut count = 0;
    soon("what they feel", || {
        count += 1;
        sensors.says(&[1, count, 0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0]);
        (!gamepads.felt().is_empty()).then_some(())
    });
}

/// The kernel keeps 64 events, and what it holds after more is right all the same. (SDL's may not be.)
#[test]
#[ignore = "needs Linux as root: tools/in-linux.sh"]
fn what_is_lost_is_asked_for() {
    let faces = [(SOUTH, Button::South), (EAST, Button::East), (NORTH, Button::West), (WEST, Button::North), (SELECT, Button::Back), (START, Button::Start)];
    let axes = [X, Y].map(|axis| (axis, Range { at: 0, low: -32768, high: 32767, other: [0; 3] }));
    let pad = Pad { ids: [0x1234, 0x7777, 1], keys: faces.map(|(key, _)| key).into(), axes: axes.into(), name: "A Pad".into(), ..Pad::default() };
    let (mut made, mut gamepads, mut dice) = (pad.make(), open("").unwrap(), Dice::NEW);
    for round in 0..200 {
        let mut held = [false; 6];
        let events: Vec<_> = (0..2000).map(|_| (dice.below(6), dice.below(2))).collect();
        events.iter().for_each(|(key, value)| held[*key] = *value == 1);
        made.says(&events.iter().flat_map(|(key, value)| [(KEY, faces[*key].0, *value as i32), (SYN, REPORT, 0)]).collect::<Vec<_>>());
        let wanted: Vec<Button> = faces.iter().zip(held).filter(|(_, held)| *held).map(|((_, button), _)| *button).collect();
        let until = Instant::now() + Duration::from_secs(1);
        while gamepads.held().is_none_or(|held| held.buttons != wanted) {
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

    /// What its sensors have felt since the last.
    fn felt(&mut self) -> Vec<Sensed> {
        let sensed = |event: crate::Event| if let EventKind::Sensed(sensed) = event.kind { Some(sensed) } else { None };
        self.poll().into_iter().filter_map(sensed).collect()
    }
}
