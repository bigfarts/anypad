//! This against SDL's own reading of the same gamepads: one for every mapping there is, and more at random. Both are told
//! what Android would say. (SDL's part for Android, its Java and its C, runs on macOS for this, with
//! `tools/against-sdl/android` in Android's place.)

use super::mappings::{ANDROID, ANDROID_TO_28};
use super::reading::{About, Device, KEYS, Range, Reading, number};
use crate::devices::ids::*;
use crate::devices::{self, lists};
use crate::mapping::Mapping;
use crate::oracle::{self, Dice, Differ, Oracle, needs, state, type_name};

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

fn line(device: &Device, version: i32) -> String {
    let Device { name, descriptor, id, sources, has, ranges, .. } = device;
    let join = |all: Vec<String>| all.join(" ");
    let keys = join(KEYS.iter().zip(has).filter(|(_, has)| **has).map(|((key, _), _)| key.to_string()).collect());
    let ranges = join(ranges.iter().map(|range| format!("{}:{}:{}:{}", range.axis, range.source, range.least, range.least + range.length)).collect());
    format!("pad\t{version}\t{name}\t{descriptor}\t{}\t{}\t{sources}\t{keys}\t{ranges}\t0\t-", id.0, id.1)
}

#[test]
#[ignore = "it needs SDL built to be asked: tools/against-sdl"]
fn gamepads() {
    let (mut oracle, mut dice) = (Oracle::given(), Dice::NEW);
    let known: Vec<_> = ANDROID.iter().chain(ANDROID_TO_28).map(|mapping| of_mapping(mapping, &mut dice)).collect();
    let others: Vec<_> = (0..3000).map(|_| at_random(&mut dice)).collect();
    for (what, devices) in [("of a mapping", known), ("at random", others)] {
        let mut differ = Differ::new(what);
        for device in &devices {
            differ.devices += 1;
            let version = dice.one(&[28, 30, 35]);
            assert!(oracle.ask("gone").is_none());
            let there = oracle.ask(&line(device, version));
            let reading = Reading::of(device, version, &[]);
            let ours = reading.as_ref().map(|(reading, _)| state(&reading.pad()));
            if !differ.same(|| format!("{device:?} on {version}"), there, ours) {
                continue;
            }
            let Some((mut reading, About { id, name, guid })) = reading else { continue };
            differ.there += 1;
            // (SDL has nothing to say of one without a product by its id.)
            let id = if id.0 == 0 || id.1 == 0 { (guid.info().vendor, guid.info().product) } else { id };
            let pad_type = type_name(devices::pad_type(id, Some(&name), true));
            assert_eq!(oracle.about(), oracle::About { guid, id, pad_type, name }, "{device:?}");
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
    }
}
