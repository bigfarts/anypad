//! This against SDL's own reading of the same gamepads. Both are told what a page would be. (SDL's part for the browser,
//! JavaScript and all, runs on macOS for this: `tools/against-sdl/browser.m`.)

use super::reading::{About, Held, Os, Reading, Told};
use crate::gamepad::Ask;
use crate::mapping::own::Own;
use crate::oracle::{self, Dice, Differ, Oracle, in_words, players, state};
use std::time::Duration;

const AGENTS: [&str; 7] = [
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/139.0.0.0 Safari/537.36",
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:142.0) Gecko/20100101 Firefox/142.0",
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.0 Safari/605.1.15",
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/139.0.0.0 Safari/537.36",
    "Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/139.0.0.0 Mobile Safari/537.36",
    "Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.0 Mobile/15E148 Safari/604.1",
    "Something else",
];

const IDS: [&str; 24] = [
    "Wireless Controller (STANDARD GAMEPAD Vendor: 054c Product: 09cc)",
    "DualSense Wireless Controller (STANDARD GAMEPAD Vendor: 054c Product: 0ce6)",
    "Xbox 360 Controller (XInput STANDARD GAMEPAD)",
    "Xbox Wireless Controller (STANDARD GAMEPAD Vendor: 045e Product: 0b13)",
    "Pro Controller (STANDARD GAMEPAD Vendor: 057e Product: 2009)",
    "usb gamepad            (Vendor: 0810 Product: e501)",
    "8BitDo Tech Ltd  8BitDo  SN30 (Vendor: 2dc8 Product: 1234)",
    "Razer Razer Raiju Tournament Edition Wired (Vendor: 1532 Product: 9999)",
    "Unknown Gamepad (Vendor: 0000 Product: 0000)",
    "Half a Pad (Vendor: 1234 Product: 0000)",
    "Half a Pad (Vendor: 0000 Product: 1234)",
    "No Number (Vendor: wxyz Product: zzzz)",
    "xinput",
    "XInput Something",
    "046d-c216-Logitech Dual Action",
    "46d-c216-Logicool Dual Action",
    "54c-9cc-Wireless Controller - With a Dash ",
    "1234-5678-",
    "beef",
    "A Pad - 2",
    "a-pad",
    "Generic USB Joystick",
    "手柄 ゲームパッド ゲームパッド ゲームパッド ゲームパッド ゲームパッド ゲームパッド",
    "Mad Catz Inc. Controller (Vendor: 0738 Product: 4738)",
];

const FAR: [f64; 2] = [0.75, -0.5];

/// Somewhere a button or an axis may be, which is a round number more often than not.
fn somewhere(dice: &mut Dice, low: f64) -> f64 {
    let any = low + (1.0 - low) * dice.below(100_000) as f64 / 99_999.0;
    dice.one(&[low, 0.0, 1.0, 0.01, any, any, any])
}

#[test]
#[ignore = "it needs SDL built to be asked: tools/against-sdl"]
fn gamepads() {
    let (mut main, mut dice, mut differ) = (Oracle::given(), Dice::NEW, Differ::new("of a page's"));
    let mut all_played = 0;
    for number in 0..3000 {
        let agent = dice.one(&AGENTS);
        let effects = dice.one(&["-", "dual-rumble", "dual-rumble trigger-rumble"]);
        let told = Told { id: dice.one(&IDS).into(), standard: dice.below(3) > 0, rumble: effects != "-", trigger_rumble: effects.contains("trigger") };
        let mapping = if told.standard { "standard" } else { dice.one(&["", "xr-standard"]) };
        let any = [dice.below(13), dice.below(21)];
        let axes = dice.one(&[4, 4, 4, 6, 2, 10, any[0]]);
        let buttons = dice.one(&[17, 17, 16, 18, 15, 11, any[1]]);
        let os = Os::of(agent);
        let is_hat = |axis: usize| axis == 9 && axes >= 10 && !told.standard && os == Some(Os::Windows);
        let mut held = Held { buttons: vec![(false, 0.0); buttons], axes: vec![0.0; axes] };

        // Some have a mapping of their player's own. (What its joystick's name is doesn't change by that.)
        let mut own = String::new();
        if number % 100 == 99 {
            own = players(About::of(&told, os).guid, [axes, buttons.saturating_sub(6), 0], &mut dice).replacen(",Mine,", ",*,", 1).replacen(",My Pad,", ",*,", 1);
        }
        let mut its = (!own.is_empty()).then(|| Oracle::with(&own));
        let oracle = its.as_mut().unwrap_or(&mut main);
        // (Each program counts its own.)
        let effects_played = if own.is_empty() { &mut all_played } else { &mut 0 };
        let there = oracle.ask(&format!("pad\t{agent}\t{}\t{mapping}\t{effects}\t{axes}\t{buttons}", told.id));
        assert!(there.is_some(), "every one is a gamepad");
        (differ.devices, differ.there) = (differ.devices + 1, differ.there + 1);
        let (mut reading, info) = Reading::new(&told, os, &About::of(&told, os), &Own::here(&own, None), &held);
        // (SDL says every gamepad it has no mapping for is a "Standard Gamepad", but for what its joystick's name is.)
        assert_eq!(oracle.about(), oracle::About::of(&info), "{told:?} in {agent}");
        let but_for_the_name = |says: &str| says.split_once('\t').unwrap().1.to_string();
        assert_eq!(but_for_the_name(&oracle.say("i")), but_for_the_name(&in_words(&info)), "{told:?} in {agent}");
        // (It says nothing of what shakes like that already.)
        let mut shakes = [[0; 2]; 2];
        for _ in 0..6 {
            let strengths = [0; 2].map(|_: u16| dice.one(&[0, 1, 0x3fff, 0x8000, 0xffff]));
            let triggers = dice.below(2);
            oracle.ask(&format!("{} {} {} 60000", ["m", "t"][triggers], strengths[0], strengths[1]));
            let ask = [Ask::Rumble, Ask::RumbleTriggers][triggers](strengths, Duration::from_mins(1));
            let can = [told.rumble, told.trigger_rumble][triggers];
            if can && std::mem::replace(&mut shakes[triggers], strengths) != strengths {
                *effects_played += 1;
                let how = reading.shake(&ask).unwrap();
                let (weak, strong, left, right) = (how.weak, how.strong, how.left, how.right);
                let played = oracle.say("did");
                let (count, played) = played.split_once(' ').unwrap();
                assert_eq!(count, effects_played.to_string());
                let numbers: Vec<f64> = played.split([':', ',', '}']).filter_map(|number| number.parse().ok()).collect();
                assert!(played.starts_with("dual-rumble {\"startDelay\":0,\"duration\":3000,\"weakMagnitude\":"), "{played}");
                assert_eq!(numbers, [0.0, 3000.0, weak, strong, left, right], "{played}");
            }
        }

        reading.read(&held);
        #[allow(clippy::needless_range_loop)]
        for step in 0..22 {
            for axis in 0..axes {
                held.axes[axis] = match step {
                    // (SDL has the first it hears of an axis be where it rests.)
                    0 | 1 => if is_hat(axis) { 9.0 / 7.0 } else { FAR[step] },
                    _ if is_hat(axis) => (dice.below(9) as f64 * 2.0 - 7.0) / 7.0,
                    _ => somewhere(&mut dice, -1.0),
                };
            }
            for button in &mut held.buttons {
                let value = if step < 2 { (FAR[step] + 1.0) / 2.0 } else { somewhere(&mut dice, 0.0) };
                *button = (step > 1 && value > 0.1, value);
            }
            let line = held.axes.iter().map(f64::to_string).chain(held.buttons.iter().map(|(pressed, value)| format!("{} {value}", u8::from(*pressed)))).fold("set".to_string(), |line, field| line + "\t" + &field);
            let (sdl, ours) = (oracle.ask(&line), Some(state(&reading.read(&held))));
            if step >= 2 && !differ.same(|| format!("{number}, step {step}: {told:?} in {os:?}, {held:?}"), sdl, ours) {
                break;
            }
        }
        assert!(oracle.ask("gone").is_none());
    }
    differ.done();
    println!("  and {all_played} effects played");
}
