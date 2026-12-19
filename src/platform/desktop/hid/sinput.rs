//! Controllers that speak SInput, an open protocol that has them say what parts they have
//! (<https://docs.handheldlegend.com/s/sinput>).

use super::plain::run_lit;
use super::{Controller, Gone, Kind, TRIGGERS, address, bytes, place, trigger_buttons};
use crate::platform::desktop::ids::*;
use crate::platform::pads::Pad;
use crate::{Axis, Button, Button::*};
use std::time::Duration;

pub(super) const SINPUT: Kind = Kind {
    may_be: |info, _| {
        matches!(
            info.id,
            (
                VENDOR_RASPBERRYPI,
                PRODUCT_HANDHELDLEGEND_SINPUT_GENERIC
                    | PRODUCT_HANDHELDLEGEND_PROGCC
                    | PRODUCT_HANDHELDLEGEND_GCULTIMATE
                    | PRODUCT_BONZIRICHANNEL_FIREBIRD
                    | PRODUCT_VOIDGAMING_PS4FIREBIRD
            ) | (VENDOR_ANDGAMER, PRODUCT_VOIDGAMING_GENESIS_SINPUT)
        )
    },
    run: sinput,
};

fn sinput(controller: &mut Controller) -> Result<(), Gone> {
    let mut ask = [0; 48];
    ask[..2].copy_from_slice(&[0x03, 0x02]);
    // (It may not listen at once.)
    if !(0..8).any(|_| controller.write(&ask).is_ok()) {
        return Ok(());
    }
    let answer = controller.hear(Duration::from_millis(100), |report| {
        if report.len() == 64 && report.starts_with(&[0x02, 0x02]) { bytes::<24>(report, 2) } else { None }
    })?;
    let Some(answer) = answer else { return Ok(()) };
    let parts = Parts::new(answer[2], [answer[13], answer[14], answer[15]]);
    let is_lit = answer[2] & 0x02 != 0;
    let lights = |player: u8| {
        let mut lights = vec![0; 48];
        lights[..3].copy_from_slice(&[0x03, 0x03, player.saturating_add(1)]);
        is_lit.then_some(lights)
    };
    run_lit(controller, Some(address(answer[18..].iter().copied())), None, lights, |pad, report| parts.held(pad, report))
}

/// What a controller has.
#[derive(Debug, PartialEq)]
struct Parts {
    left_stick: bool,
    right_stick: bool,
    /// Which triggers say how far they are pressed.
    triggers: [bool; 2],
    /// Whether they are buttons only.
    trigger_buttons: bool,
    /// Its buttons, by their byte and bit.
    buttons: Vec<(usize, u8, Button)>,
}

impl Parts {
    /// By what a controller says it has, and which buttons, whose first byte every one has all of.
    fn new(has: u8, [second, third, fourth]: [u8; 3]) -> Parts {
        let (left_stick, right_stick) = (has & 0x10 != 0, has & 0x20 != 0);
        let triggers = [has & 0x40 != 0, has & 0x80 != 0];
        let (analog, pressed) = (triggers != [false; 2], second & 0x30 != 0);

        let mut buttons = vec![(0, 0x01, South), (0, 0x02, East), (0, 0x04, West), (0, 0x08, North)];
        buttons.extend([(0, 0x10, DPadUp), (0, 0x20, DPadDown), (0, 0x40, DPadLeft), (0, 0x80, DPadRight), (2, 0x01, Start)]);
        let mut add = |there: bool, more: &[(usize, u8, Button)]| if there { buttons.extend(more) };
        add(left_stick, &[(1, 0x01, LeftStick)]);
        add(right_stick, &[(1, 0x02, RightStick)]);
        match second & 0x0c {
            0x0c => add(true, &[(1, 0x04, LeftShoulder), (1, 0x08, RightShoulder)]),
            // (An only one is the left, wherever it is.)
            only => add(only != 0, &[(1, only, LeftShoulder)]),
        }
        let paddles = second & 0xc0 != 0;
        add(paddles, &[(1, 0x40, LeftPaddle1), (1, 0x80, RightPaddle1)]);
        add(paddles && third & 0x30 != 0, &[(2, 0x10, LeftPaddle2), (2, 0x20, RightPaddle2)]);
        // (One that has any of these has those before it too.)
        add(third & 0x0e != 0, &[(2, 0x02, Back)]);
        add(third & 0x0c != 0, &[(2, 0x04, Guide)]);
        add(third & 0x08 != 0, &[(2, 0x08, Misc1)]);
        add(third & 0x40 != 0, &[(2, 0x40, Touchpad)]);

        // Those without a name come first, then the clicks at the triggers' ends, and the second touchpad.
        const MORE: [Button; 5] = [Misc2, Misc3, Misc4, Misc5, Misc6];
        let unnamed = match fourth & 0x0f {
            0x01 => 1,
            0x03 => 2,
            0x07 => 3,
            0x0f => 4,
            _ => 0,
        };
        add(true, &std::array::from_fn::<_, 4, _>(|at| (3, 1 << at, MORE[at]))[..unnamed]);
        let clicks = analog && pressed;
        // (The clicks are the third and the fourth if they can be, as on a GameCube's.)
        let mut left = MORE.into_iter().skip(if clicks { unnamed.max(1) } else { unnamed });
        let rest = [(1, 0x10, clicks), (1, 0x20, clicks), (2, 0x80, third & 0xc0 == 0xc0)];
        for ((byte, bit, _), button) in rest.into_iter().filter(|(.., there)| *there).zip(&mut left) {
            add(true, &[(byte, bit, button)]);
        }
        Parts { left_stick, right_stick, triggers, trigger_buttons: pressed && !analog, buttons }
    }

    fn held(&self, pad: &mut Pad, report: &[u8]) -> Option<()> {
        let [0x01, _, _, held @ ..] = bytes::<7>(report, 0)? else { return None };
        let at = |place: usize| Some(i32::from(i16::from_le_bytes(bytes(report, place)?)));
        self.buttons.iter().for_each(|(byte, bit, button)| pad.set(*button, held[*byte] & bit != 0));
        for (there, axes, from) in [(self.left_stick, [Axis::LeftX, Axis::LeftY], 7), (self.right_stick, [Axis::RightX, Axis::RightY], 11)] {
            if there {
                pad.set_axis(axes[0], place(at(from)?));
                pad.set_axis(axes[1], place(at(from + 2)?));
            }
        }
        if self.trigger_buttons {
            trigger_buttons(pad, [held[1] & 0x10 != 0, held[1] & 0x20 != 0]);
        }
        for ((axis, there), from) in TRIGGERS.into_iter().zip(self.triggers).zip([15, 17]) {
            if there {
                pad.set_axis(axis, (at(from)? + 0x8000) as f32 / 65535.0);
            }
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_controller_has_what_it_says() {
        let button = |parts: &Parts, byte, bit| parts.buttons.iter().find(|part| (part.0, part.1) == (byte, bit)).map(|part| part.2);
        // A GameCube's: the triggers' clicks leave the second place free.
        let gamecube = Parts::new(0xf0, [0x38, 0x01, 0]);
        assert_eq!([button(&gamecube, 1, 0x10), button(&gamecube, 1, 0x20)], [Some(Misc3), Some(Misc4)]);
        assert_eq!((button(&gamecube, 1, 0x08), button(&gamecube, 2, 0x02)), (Some(LeftShoulder), None));
        // A small one, whose triggers are buttons.
        let small = Parts::new(0, [0x3c, 0x03, 0]);
        assert!(small.trigger_buttons && !small.left_stick && button(&small, 1, 0x10).is_none());
        // One with more than there are places for.
        let full = Parts::new(0xf0, [0xff, 0xff, 0x0f]);
        assert_eq!([button(&full, 3, 0x08), button(&full, 1, 0x10), button(&full, 1, 0x20)], [Some(Misc5), Some(Misc6), None]);
    }
}
