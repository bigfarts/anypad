//! This against SDL's own reading of the same gamepads: one for every mapping there is, and more at random. Both are told
//! what Android would say. (SDL's part for Android, its Java and its C, runs on macOS for this, with
//! `tools/against-sdl/android` in Android's place.)

use super::mappings::{ANDROID, ANDROID_TO_28};
use super::reading::{Device, KEYS, Range, Reading, number, sensor};
use crate::devices::ids::*;
use crate::devices::lists;
use crate::mapping::Mapping;
use crate::mapping::own::Own;
use crate::gamepad::Sensed;
use crate::oracle::{Dice, Differ, Oracle, in_words, near, needs, players, state};
use std::collections::HashSet;
use std::time::Duration;

const JOYSTICK: i32 = 0x0100_0010;

/// The axes there are, the usual ones first.
const AXES: [i32; 20] = [0, 1, 11, 14, 22, 23, 17, 18, 12, 13, 19, 20, 21, 24, 25, 32, 33, 34, 35, 47];

fn range(axis: i32, dice: &mut Dice) -> Range {
    let (least, most) = match axis {
        17 | 18 | 22 | 23 => (0.0, 1.0),
        _ => dice.one(&[(-1.0, 1.0), (-1.0, 1.0), (-1.0, 1.0), (0.0, 1.0), (0.0, 255.0)]),
    };
    Range { axis, source: JOYSTICK, least, length: most - least }
}

fn hat() -> [Range; 2] {
    [15, 16].map(|axis| Range { axis, source: JOYSTICK, least: -1.0, length: 2.0 })
}

/// One that a mapping is for, with as much as that asks for.
fn of_mapping(mapping: &Mapping, dice: &mut Dice) -> Device {
    let info = mapping.id.info();
    let [buttons, axes, _] = needs(mapping);
    let has = KEYS.map(|(_, number)| info.version >> number.min(15) & 1 != 0 || usize::from(number) < buttons).to_vec();
    let mut ranges: Vec<Range> = AXES[..axes.max(2)].iter().map(|axis| range(*axis, dice)).collect();
    if dice.below(2) == 0 {
        ranges.extend(hat());
    }
    Device { name: "A Pad".into(), descriptor: "5d6ea1".into(), id: (info.vendor, info.product), sources: 0x0100_0511, has, ranges, ..Device::default() }
}

fn at_random(dice: &mut Dice) -> Device {
    let ids = [(0x1234, 0x5678), (0x1234, 0), (0, 0), (0x054c, 0x0ce6), (0x045e, 0x0b13), (VENDOR_NINTENDO, 0x2009), (VENDOR_NINTENDO, 0x2019),
        (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_LEFT), (VENDOR_NINTENDO, PRODUCT_NINTENDO_SWITCH_JOYCON_RIGHT),
        (VENDOR_VALVE, PRODUCT_STEAM_VIRTUAL_GAMEPAD), lists::NO_JOYSTICK[0], lists::ROG_MICE[0], lists::ZERO_CENTERED[0]];
    let names = ["A Pad", "Wireless Controller", "Nintendo Wireless Gamepad", "USB Keyboard", "Mouse thing", "DualSense Wireless Controller Touchpad", "Maker Maker Pad  Two", "ゲームパッド"];
    let some = dice.one(&[1, 2, 2, 8]);
    let mut ranges: Vec<Range> = Vec::new();
    for axis in AXES {
        if dice.below(if axis < 24 { 2 } else { 6 }) == 0 {
            ranges.push(range(axis, dice));
        }
    }
    ranges.extend(hat().into_iter().filter(|_| dice.below(8) > 0));
    for _ in 0..ranges.len() {
        let (one, other) = (dice.below(ranges.len()), dice.below(ranges.len()));
        ranges.swap(one, other);
    }
    // (Some devices have an axis twice, for another source.)
    for at in 0..ranges.len() {
        match dice.below(12) {
            0 => ranges[at].source = 0x1002,
            1 => ranges.push(Range { source: dice.one(&[0x1002, JOYSTICK]), ..ranges[at] }),
            _ => {}
        }
    }
    let last = dice.below(6) > 0;
    let has = KEYS.map(|(key, _)| dice.below(some) == 0 && !(last && key >= 200)).to_vec();
    Device {
        name: dice.one(&names).into(),
        descriptor: dice.one(&["5d6ea1", "0123456789abcdef0123456789abcdef01234567", ""]).into(),
        id: dice.one(&ids),
        sources: dice.one(&[0x0100_0511, 0x0100_0010, 0x0000_0401, 0x0000_0201, 0x0000_0101, 0x0000_1002]),
        has,
        ranges,
        ..Device::default()
    }
}

/// What a device has of motors, a light and sensors, which the version may be too old for. (SDL takes one with an
/// accelerometer for one with a gyroscope too, and one without for one without, so these have both or neither.)
fn with_more(device: &Device, dice: &mut Dice) -> Device {
    let sensors = if dice.below(2) == 0 { vec![] } else { [1, 4].into_iter().filter_map(sensor).collect() };
    Device { motors: dice.below(4), light: dice.below(2) == 0, sensors, ..device.clone() }
}

/// How many axes a joystick of it has.
fn axes(device: &Device) -> usize {
    let is_axis = |range: &&Range| range.source & 0x10 != 0 && !matches!(range.axis, 15 | 16);
    device.ranges.iter().filter(is_axis).map(|range| range.axis).collect::<HashSet<_>>().len()
}

fn line(device: &Device, version: i32) -> String {
    let Device { name, descriptor, id, sources, has, ranges, .. } = device;
    let join = |all: Vec<String>| all.join(" ");
    let keys = join(KEYS.iter().zip(has).filter(|(_, has)| **has).map(|((key, _), _)| key.to_string()).collect());
    let ranges = join(ranges.iter().map(|range| format!("{}:{}:{}:{}", range.axis, range.source, range.least, range.least + range.length)).collect());
    let more = [if device.light { "l" } else { "-" }, if device.sensors.is_empty() { "" } else { "ag" }].concat();
    format!("pad\t{version}\t{name}\t{descriptor}\t{}\t{}\t{sources}\t{keys}\t{ranges}\t{}\t{more}", id.0, id.1, device.motors)
}

#[test]
#[ignore = "it needs SDL built to be asked: tools/against-sdl"]
fn gamepads() {
    let (mut main, mut dice) = (Oracle::given(), Dice::NEW);
    let known: Vec<_> = ANDROID.iter().chain(ANDROID_TO_28).map(|mapping| of_mapping(mapping, &mut dice)).collect();
    let others: Vec<_> = (0..3000).map(|_| at_random(&mut dice)).collect();
    for (what, devices) in [("of a mapping", known), ("at random", others)] {
        let mut differ = Differ::new(what);
        let mut asks = 0;
        for device in &devices {
            differ.devices += 1;
            let version = dice.one(&[28, 30, 31, 35]);
            let mut device = with_more(device, &mut dice);
            // Some have a mapping of their player's own.
            let is_own = differ.devices % 100 == 50;
            let guid = Reading::of(&device, version, &Own::default()).filter(|_| is_own).map(|(_, info)| info.guid);
            let own = guid.map(|guid| players(guid, [axes(&device), 15, 0], &mut dice)).unwrap_or_default();
            let mut its = guid.map(|_| Oracle::with(&own));
            let oracle = its.as_mut().unwrap_or(&mut main);
            assert!(oracle.ask("gone").is_none());
            let there = oracle.ask(&line(&device, version));
            // (What it has besides is what the app's part says, as it is on a phone.)
            let has = numbers(&oracle.say("ours\thas"));
            (device.motors, device.light) = (has[0] as usize, has[1] != 0);
            device.sensors = [1, 4].into_iter().zip(&has[2..]).filter(|(_, has)| **has != 0).filter_map(|(kind, _)| sensor(kind)).collect();
            let device = &device;
            let reading = Reading::of(device, version, &Own::here(&own, Some(version)));
            let ours = reading.as_ref().map(|(reading, _)| state(&reading.pad()));
            if !differ.same(|| format!("{device:?} on {version}"), there, ours) {
                continue;
            }
            let Some((mut reading, info)) = reading else { continue };
            differ.there += 1;
            // (SDL takes the buttons in its id for its version.)
            let says = oracle.say("i");
            let mut says: Vec<&str> = says.split('\t').collect();
            says[4] = "0";
            assert_eq!(says.join("\t"), in_words(&info), "{device:?}");
            asks += same_asks(oracle, &reading, device, &mut dice);
            for step in 0..30 {
                let (what, sdl) = if dice.below(2) == 0 {
                    // (One of its keys, one of the left Joy-Con's d-pad, or one that is no gamepad's.)
                    let (code, scan) = match dice.below(12) {
                        0..=1 => (0, 0x220 + dice.below(4) as i32),
                        2 => (dice.one(&[130, 66, 24, 0]), 0),
                        _ => (KEYS[dice.below(KEYS.len())].0, 0),
                    };
                    let down = dice.below(3) > 0;
                    if let Some(number) = number(code, scan) {
                        reading.key(number, down);
                    }
                    let line = format!("key\t{code}\t{scan}\t{}", u8::from(down));
                    (line.clone(), oracle.ask(&line))
                } else {
                    let mut at = [0f32; 48];
                    for range in &device.ranges {
                        let anywhere = dice.below(1000) as f32 / 999.0;
                        let part = dice.one(&[0.0, 0.5, 1.0, 0.505, anywhere, anywhere]);
                        at[range.axis as usize] = range.least + range.length * part;
                    }
                    reading.motion(|axis| at[axis as usize]);
                    let line = (0..48).fold("set".to_string(), |line, axis| format!("{line}\t{axis}:{}", at[axis]));
                    (line.clone(), oracle.ask(&line))
                };
                if !differ.same(|| format!("step {step}, {what}: {device:?}"), sdl, Some(state(&reading.pad()))) {
                    break;
                }
            }
        }
        differ.done();
        println!("  and {asks} things asked of them");
    }
}

fn numbers(list: &str) -> Vec<i32> {
    list.trim_matches(['[', ']']).split(", ").map(|number| number.parse().unwrap()).collect()
}

/// Ask the same of SDL's and of this, and of the part that is in the app, which does to the device what it is to.
fn same_asks(oracle: &mut Oracle, reading: &Reading, device: &Device, dice: &mut Dice) -> u32 {
    let (mut asks, mut shakes, mut feels) = (0, [0; 2], false);
    oracle.say("did");
    for _ in 0..6 {
        match dice.below(4) {
            0 | 1 => {
                let strengths = [0; 2].map(|_: u16| dice.one(&[0, 1, 100, 200, 0x3fff, 0x8000, 0xffff]));
                oracle.ask(&format!("ask\tm {} {} 60000", strengths[0], strengths[1]));
                // (It says nothing of one that shakes like that already.)
                if std::mem::replace(&mut shakes, strengths) == strengths || device.motors == 0 {
                    assert_eq!(oracle.say("did"), "");
                    continue;
                }
                let each = reading.strengths(strengths).iter().fold(String::new(), |each, strength| format!("{each}\t{strength}"));
                assert_eq!(oracle.say("did"), oracle.say(&format!("ours\tshake{each}")), "{strengths:?}");
            }
            2 if device.light => {
                let [red, green, blue] = [0; 3].map(|_: u8| dice.roll() as u8);
                oracle.ask(&format!("ask\tc {red} {green} {blue}"));
                let color = i32::from_be_bytes([0xff, red, green, blue]);
                assert_eq!(oracle.say("did"), oracle.say(&format!("ours\tlight\t{color}")));
            }
            3 if !device.sensors.is_empty() => {
                feels = !feels;
                let on = u8::from(feels);
                oracle.ask(&format!("ask\ts {on}"));
                let sdl = oracle.say("did");
                // (SDL turns both on for either. What listens last is this one's, so what is felt is asked of SDL's first.)
                let felt = [1, 4].map(|kind| (kind, dice.below(1 << 40), [0; 3].map(|_: i32| dice.below(4000) as i32 - 2000)));
                let line = |(kind, at, [x, y, z]): (i32, usize, [i32; 3])| format!("feel\t{kind}\t{at}\t{x}\t{y}\t{z}");
                let said = if feels { felt.map(|felt| oracle.ask(&line(felt)).unwrap().felt) } else { Default::default() };
                let ours = oracle.say(&format!("ours\tfeel\t{on}"));
                assert!(ours.split(", ").all(|did| sdl.contains(did)) && !ours.is_empty(), "{sdl} is not {ours}");
                for (said, (kind, at, felt)) in said.iter().zip(felt).filter(|_| feels) {
                    oracle.ask(&line((kind, at, felt)));
                    let [x, y, z] = felt;
                    assert_eq!(oracle.say("did"), format!("felt 7 {kind} {at} {x} {y} {z}"));
                    let ours = Sensed { sensor: sensor(kind).unwrap(), felt: felt.map(|felt| felt as f32), at: Duration::from_nanos(at as u64) };
                    let [sdl] = said[..] else { panic!("{said:?}") };
                    assert!(sdl.sensor == ours.sensor && sdl.at == ours.at && near(sdl.felt, ours.felt), "{sdl:?} is not {ours:?}");
                }
            }
            _ => continue,
        }
        asks += 1;
    }
    let left = oracle.say("ours\tclose");
    assert!(!feels || left.contains("sensor 1 off, sensor 4 off"), "{left}");
    asks
}
