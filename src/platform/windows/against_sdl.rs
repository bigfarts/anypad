//! This against SDL's own reading of the same joysticks, one for every mapping there is and more at random, and of the
//! same controllers of XInput's. They are made up by a dinput8.dll and an XInput1_4.dll that both find beside them.
//!
//! `tools/against-sdl/build-systems.sh` makes those and the SDL this asks, and `tools/in-wine.sh` runs this.

use super::mappings::DIRECT_INPUT;
use super::{direct_input, xinput};
use crate::devices::{self, System};
use crate::drivers::hid::Listed;
use crate::devices::ids::*;
use crate::mapping::Mapping;
use crate::gamepad::Info;
use crate::mapping::own::Own;
use crate::oracle::{Dice, Differ, Oracle, in_words, named, needs, players, state, steams_file};
use crate::drivers::reader::{News, Reader, Told};
use crate::drivers::steam::Steam;
use crate::pads::Pad;
use crate::{Axis, Button, EventKind};
use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{HSTRING, s};

/// What tells one of the libraries what it has, a line at a time.
fn made_up(library: &str) -> impl Fn(&str) {
    // SAFETY: names that end in a zero, and what the function is.
    let tell = unsafe {
        let tell = GetProcAddress(LoadLibraryW(&HSTRING::from(library)).unwrap(), s!("made_up"));
        std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "C" fn(*const c_char)>(tell.expect("the library is the made-up one"))
    };
    move |line| {
        let line = CString::new(line).unwrap();
        // SAFETY: a line that ends in a zero, which is only read.
        unsafe { tell(line.as_ptr()) }
    }
}

/// What one of them says has been done.
fn did(library: &str) -> String {
    // SAFETY: names that end in a zero, and what the function is. What it says is there till it is asked again.
    unsafe {
        let did = GetProcAddress(LoadLibraryW(&HSTRING::from(library)).unwrap(), s!("made_up_did"));
        let did = std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "C" fn() -> *const c_char>(did.expect("the library is the made-up one"));
        CStr::from_ptr(did()).to_str().unwrap().into()
    }
}

const PATH: &str = r"\\?\hid#vid_1234&pid_5678#6&1&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";

/// A joystick, and each thing it has: what it is, and where.
struct Made {
    info: Listed,
    motors: bool,
    has: Vec<(&'static str, i64)>,
}

/// The axes DirectInput has numbers for, in their order.
const AXES: [&str; 8] = ["x", "y", "z", "X", "Y", "Z", "s", "s"];

fn axis(dice: &mut Dice) -> i64 {
    let somewhere = dice.below(65536) as i64 - 32768;
    dice.one(&[-32768, 32767, 0, 0, 300, -500, 8000, -8300, somewhere, somewhere])
}

impl Made {
    /// The one a mapping is for, with no more than it says.
    fn of(mapping: &Mapping, dice: &mut Dice) -> Made {
        let (id, [buttons, axes, hats]) = (mapping.id.info(), needs(mapping));
        let product = mapping.crc.map_or("A Pad".into(), named);
        let info = Listed { id: (id.vendor, id.product), product, ..Listed::default() };
        let has = (0..axes).map(|at| *AXES.get(at).unwrap_or(&"s")).chain(std::iter::repeat_n("b", buttons)).chain(std::iter::repeat_n("p", hats));
        let has: Vec<_> = has.collect();
        Made { info, motors: dice.below(2) == 0, has: has.into_iter().map(|what| (what, somewhere(what, dice))).collect() }
    }

    /// The same with more, in any order.
    fn jumbled(mut self, dice: &mut Dice) -> Made {
        for _ in 0..dice.below(6) {
            let more = dice.one(&["b", "b", "p", "?", "x", "y", "Z", "z!", "X!", "s!"]);
            self.has.push((more, somewhere(more, dice)));
        }
        // (A third slider has no place of its own, and SDL takes a hat for it.)
        let mut sliders = 0;
        self.has.retain(|(what, _)| {
            sliders += usize::from(what.starts_with('s'));
            sliders <= 2 || !what.starts_with('s')
        });
        (1..self.has.len()).rev().for_each(|at| self.has.swap(at, dice.below(at + 1)));
        self
    }

    fn line(&self) -> String {
        let start = format!("joystick\t{PATH}\t{:x}\t{:x}\t{}", self.info.id.0, self.info.id.1, self.info.product);
        let start = if self.motors { start + "\tf" } else { start };
        self.has.iter().fold(start, |line, (what, at)| format!("{line}\t{what}={at}"))
    }

    fn set(&self) -> String {
        self.has.iter().fold("set".into(), |line, (_, at)| format!("{line}\t{at}"))
    }
}

fn somewhere(what: &str, dice: &mut Dice) -> i64 {
    match what {
        "b" => dice.below(2) as i64,
        "p" => {
            let way = dice.below(36000) as i64;
            dice.one(&[-1, 0xffff, 0, 4500, 9000, 13500, 18000, 22500, 27000, 31500, way])
        }
        _ => axis(dice),
    }
}

fn compare(what: &'static str, devices: impl Iterator<Item = Made>, dice: &mut Dice) {
    let (mut oracle, made_up) = (Oracle::given(), made_up("dinput8.dll"));
    let (mut differ, steam) = (Differ::new(what), Steam::default());
    for mut made in devices {
        differ.devices += 1;
        // (Nothing is pressed at first: SDL says nothing of what already is.)
        for (what, at) in &mut made.has {
            match *what {
                "b" => *at = 0,
                "p" => *at = -1,
                _ => {}
            }
        }
        let is_left = devices::ignored(System::Windows, made.info.id, &made.info.product) || steam.keeps(System::Windows, made.info.id, 0);
        let own = RefCell::new(String::new());
        let ours = |made: &Made| {
            made_up(&made.line());
            (!is_left).then(|| direct_input::Asked::of(&made.info, &HSTRING::from(PATH.to_ascii_uppercase()), Own::here(&own.borrow(), None))).flatten()
        };
        let mut reads = ours(&made);
        // Some have a mapping of their player's own, and some of those are for any device.
        let mut its = None;
        if differ.devices % 16 == 0
            && let Some(read) = &reads
        {
            let line = players(read.info().guid, read.counts(), dice);
            if differ.devices % 48 == 0 {
                made.info.id = (0x1234, 0x4321);
                own.replace(format!("default{}", &line[32..]));
            } else {
                own.replace(line);
            }
            its = Some(Oracle::with(&own.borrow()));
            reads = ours(&made);
        }
        let oracle = its.as_mut().unwrap_or(&mut oracle);
        // (Sticks known to rest in the middle do. SDL doesn't say if they are elsewhere at first.)
        if reads.as_ref().is_some_and(|reads| reads.rests_in_the_middle(made.info.id)) {
            made.has.iter_mut().filter(|(what, _)| !matches!(*what, "b" | "p")).for_each(|(_, at)| *at = 0);
            reads = ours(&made);
        }
        let (mut ours, sdl) = (reads, oracle.ask(&made.line()));
        differ.there += usize::from(ours.is_some());
        let when = |made: &Made| format!("{:04x?}, {:?}, {:?} {}", made.info.id, made.info.product, made.has, own.borrow());
        let mut is_same = differ.same(|| when(&made), sdl, ours.as_mut().map(|ours| state(&ours.pad())));
        if let Some(ours) = &ours {
            is_same &= differ.also(|| when(&made), oracle.say("i"), in_words(&Info { rumble: ours.has_motors(), ..ours.info().clone() }));
        }
        let mut shakes = [0; 2];
        for _ in 0..if ours.is_some() && is_same { 60 } else { 0 } {
            if dice.below(8) == 0 {
                let strengths = [0; 2].map(|_: u16| dice.one(&[0, 1, 2, 3, 0x3fff, 0x8000, 0xffff, 777]));
                oracle.ask(&format!("m {} {} 60000", strengths[0], strengths[1]));
                // (SDL asks it nothing if it shakes like that already.)
                if std::mem::replace(&mut shakes, strengths) != strengths {
                    ours.as_mut().unwrap().shake(strengths);
                }
                let says = oracle.say("did");
                if !differ.also(|| format!("{}, {strengths:?}", when(&made)), says.split("; ").next().unwrap(), &did("dinput8.dll")) {
                    break;
                }
            }
            for _ in 0..1 + dice.below(3) {
                let one = dice.below(made.has.len());
                made.has[one].1 = somewhere(made.has[one].0, dice);
            }
            made_up(&made.set());
            is_same = differ.same(|| when(&made), oracle.ask(&made.set()), ours.as_mut().map(|ours| state(&ours.pad())));
            if !is_same {
                break;
            }
        }
        drop(ours);
        assert_eq!(did("dinput8.dll"), "nothing");
        made_up("gone");
        oracle.ask("gone");
    }
    differ.done();
}

#[test]
#[ignore = "needs SDL and made-up libraries: tools/in-wine.sh"]
fn joysticks() {
    let (mut dice, mut others) = (Dice::NEW, Dice::NEW);
    compare("joysticks of a mapping", DIRECT_INPUT.iter().map(|mapping| Made::of(mapping, &mut dice)), &mut others);
    compare("that have more, in any order", DIRECT_INPUT.iter().map(|mapping| Made::of(mapping, &mut dice).jumbled(&mut dice)), &mut others);
}

#[test]
#[ignore = "needs SDL and made-up libraries: tools/in-wine.sh"]
fn xinputs_controllers() {
    compare_xinputs("of XInput's", None);
    // Steam's own are theirs too, and half of these are.
    compare_xinputs("of XInput's or Steam's", Some(steams_file()));
}

fn compare_xinputs(what: &'static str, steams: Option<PathBuf>) {
    let oracle = |own: &str| {
        let mut program = Command::new(std::env::var("ANYPAD_ORACLE").unwrap());
        if let Some(file) = &steams {
            program.env("SteamVirtualGamepadInfo", file).env("SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD", "1");
        }
        Oracle::new(program.env("SDL_GAMECONTROLLERCONFIG", own))
    };
    let (mut main, made_up, mut dice) = (oracle(""), made_up("XInput1_4.dll"), Dice::NEW);
    let mut differ = Differ::new(what);
    for _ in 0..400 {
        differ.devices += 1;
        let slot = dice.below(4) as u32;
        let kind = dice.one(&[1, 1, 1, 0, 2, 3, 4, 5, 6, 7, 8, 11, 19, 21]);
        let unknown = (0x1000 + dice.below(0x1000) as u16, dice.below(0x1_0000) as u16);
        let ids = [(0x045e, 0x028e), (0x045e, 0x02ea), (0, 0), (0xffff, 0), (VENDOR_VALVE, PRODUCT_STEAM_VIRTUAL_GAMEPAD), devices::lists::NO_JOYSTICK[0], unknown];
        let id = if steams.is_some() && dice.below(2) == 0 { ids[4] } else { dice.one(&ids) };
        let controller = format!("controller {slot} {kind} {:x} {:x} {:x} {:x} {}", dice.one(&[0, 2]), id.0, id.1, dice.below(3), dice.below(5));
        made_up(&controller);
        let read = |own: &str| xinput::Asked::of(slot, Steam { gives_its_own: steams.is_some(), behind: steams.clone(), ..Steam::default() }, Own::here(own, None));
        let mut ours = read("");
        // Some have a mapping of their player's own, and some of those are for all of XInput's.
        let mut its = None;
        if differ.devices % 16 == 0
            && let Some(read_so) = &ours
        {
            let line = players(read_so.info().guid, [6, 11, 1], &mut dice);
            let line = if differ.devices % 32 == 0 { format!("xinput{}", &line[32..]) } else { line };
            (its, ours) = (Some(oracle(&line)), read(&line));
        }
        let oracle = its.as_mut().unwrap_or(&mut main);
        let sdl = oracle.ask(&controller);
        differ.there += usize::from(ours.is_some());
        let mut is_same = differ.same(|| controller.clone(), sdl, ours.as_mut().map(|ours| state(&ours.pad())));
        if let Some(ours) = &ours {
            is_same &= differ.also(|| controller.clone(), oracle.say("i"), in_words(&ours.info()));
        }
        let mut packet = 0;
        for _ in 0..if ours.is_some() && is_same { 60 } else { 0 } {
            if dice.below(4) == 0 {
                let battery = format!("battery {slot} {} {}", dice.one(&[0, 1, 2, 3, 255]), dice.below(5));
                made_up(&battery);
                oracle.ask(&battery);
                let strengths = [0; 2].map(|_: u16| dice.one(&[0, 1, 0x3fff, 0x8000, 0xffff]));
                oracle.ask(&format!("m {} {} 60000", strengths[0], strengths[1]));
                ours.as_ref().unwrap().shake(strengths);
                let says = oracle.say("did");
                differ.also(|| format!("{controller}, {strengths:?}"), says.split("; ").nth(1).unwrap(), &did("XInput1_4.dll"));
            }
            // (What has the same number isn't news, and what has none.)
            packet += dice.below(4);
            let sticks = [(); 4].map(|()| axis(&mut dice));
            let held = dice.below(0x1_0000) & dice.below(0x1_0000);
            let triggers = [(); 2].map(|()| { let at = dice.below(256); dice.one(&[0, 255, at]) });
            let holds = format!("holds {slot} {packet} {held:x} {} {} {} {} {} {}", triggers[0], triggers[1], sticks[0], sticks[1], sticks[2], sticks[3]);
            made_up(&holds);
            is_same = differ.same(|| format!("{controller}, {holds}"), oracle.ask(&holds), ours.as_mut().map(|ours| state(&ours.pad())));
            if !is_same {
                break;
            }
        }
        made_up(&format!("away {slot}"));
        oracle.ask(&format!("away {slot}"));
    }
    differ.done();
}

/// Wait till a thread tells this.
fn hear(told: &Told, wanted: News) {
    let until = Instant::now() + Duration::from_secs(5);
    while !told.take().iter().any(|sent| sent.news == wanted) {
        assert!(Instant::now() < until, "nothing tells {wanted:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Its thread tells what a joystick of DirectInput's does, from when it comes till it goes.
#[test]
#[ignore = "needs made-up libraries: tools/in-wine.sh"]
fn a_joystick_comes_and_goes() {
    let (made_up, (reader, told, _wanting)) = (made_up("dinput8.dll"), Reader::new(Steam::default(), Arc::default()));
    let mapping = Mapping::parse("03000000341200007856000000000000,A Pad,a:b0,leftx:a0,").unwrap();
    let about = Info::mapped("A Pad", mapping.id, &mapping);
    reader.line().thread(move |line| drop(direct_input::read(&HSTRING::from(PATH), about, &mapping, &line)));
    // (DirectInput has it a little later than Windows does.)
    std::thread::sleep(Duration::from_millis(30));
    made_up(&format!("joystick\t{PATH}\t1234\t5678\tA Pad\tb=0\tx=0"));
    let mut pad = Pad::default();
    hear(&told, News::Holds(pad));
    // (It is pressed and let go of in no time, and that is told too.)
    made_up("set\t1\t0");
    made_up("set\t0\t0");
    pad.set(Button::South, true);
    hear(&told, News::Holds(pad));
    made_up("set\t0\t32767");
    pad.set(Button::South, false);
    pad.set_axis(Axis::LeftX, 1.0);
    hear(&told, News::Holds(pad));
    made_up("gone");
    hear(&told, News::Gone);
}

/// A program is told of a controller, from when it comes till it goes.
#[test]
#[ignore = "needs made-up libraries: tools/in-wine.sh"]
fn a_controller_is_a_gamepad() {
    let made_up = made_up("XInput1_4.dll");
    made_up("controller 1 1 0 45e 28e 0 0");
    let mut gamepads = crate::Gamepads::new().unwrap();
    let mut hear = |wanted: &dyn Fn(&EventKind) -> bool| {
        let until = Instant::now() + Duration::from_secs(5);
        while !gamepads.poll().iter().any(|event| wanted(&event.kind)) {
            assert!(Instant::now() < until, "nothing tells of it");
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    hear(&|kind| matches!(kind, EventKind::Connected));
    made_up("holds 1 1 1000 0 0 0 0 0 0");
    hear(&|kind| matches!(kind, EventKind::Pressed(Button::South)));
    made_up("away 1");
    hear(&|kind| matches!(kind, EventKind::Disconnected));
}

/// The same of a controller of XInput's, whose slot is free again after it.
#[test]
#[ignore = "needs made-up libraries: tools/in-wine.sh"]
fn a_controller_comes_and_goes() {
    let (made_up, (reader, told, _wanting)) = (made_up("XInput1_4.dll"), Reader::new(Steam::default(), Arc::default()));
    let mut slots = xinput::Slots::new();
    slots.look(&reader);
    assert!(told.take().is_empty());
    for _ in 0..2 {
        made_up("controller 2 1 0 45e 28e 0 0");
        slots.look(&reader);
        slots.look(&reader);
        let mut pad = Pad::default();
        hear(&told, News::Holds(pad));
        made_up("holds 2 1 400 0 255 0 0 0 0");
        pad.set(Button::Guide, true);
        pad.set_axis(Axis::TriggerRight, 1.0);
        hear(&told, News::Holds(pad));
        made_up("away 2");
        hear(&told, News::Gone);
        assert!(told.take().is_empty(), "it is there once");
        std::thread::sleep(Duration::from_millis(20));
    }
}
