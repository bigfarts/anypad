//! A controller that only has numbers for its buttons, axes and hats, as a gamepad. Its [`Mapping`] says which is which.

use super::{Input, Mapping, Output, Span};
use crate::Axis;
use crate::devices::{UsbId, lists};
use crate::pads::Pad;

/// An axis's lowest and highest number, which every system's are brought to.
pub const LOW: i32 = -32768;
pub const HIGH: i32 = 32767;

/// How far an axis may be off where it rested before it counts as moved.
const JITTER: i32 = HIGH / 80;

pub struct Numbered {
    binds: Vec<(Output, Input)>,
    axes: Vec<Place>,
    buttons: Vec<bool>,
    hats: Vec<u8>,
    pad: Pad,
    /// Whether its first four buttons are by label, as Steam has Nintendo's: the first is A, which is on the right.
    pub by_label: bool,
}

/// An axis. It gives nothing till it has moved, since such a one doesn't say where its axes rest.
#[derive(Clone, Copy, Default)]
struct Place {
    at: i32,
    /// Where it was when it was first heard of.
    rest: Option<i32>,
    /// Where it rests if it is a trigger, wherever it says it is at first.
    end: Option<i32>,
    heard_again: bool,
    moved: bool,
    /// What it gave last, by its place among the binds.
    gives: Option<usize>,
}

impl Numbered {
    /// One with so many axes, buttons and hats. `rests` are where its axes are known to rest; the others are asked.
    pub fn new(mapping: &Mapping, [axes, buttons, hats]: [usize; 3], rests: &[i32]) -> Numbered {
        let binds = mapping.binds.to_vec();
        let mut places: Vec<_> = (0..axes).map(|axis| Place { at: rests.get(axis).copied().unwrap_or_default(), rest: rests.get(axis).copied(), ..Place::default() }).collect();
        for (output, input) in &binds {
            if let (Output::Move(Axis::TriggerLeft | Axis::TriggerRight, _), Some((axis, (from, _)))) = (output, axis_range(*input))
                && let Some(place) = places.get_mut(axis)
            {
                (place.at, place.end) = (from, Some(from));
            }
        }
        Numbered { binds, axes: places, buttons: vec![false; buttons], hats: vec![0; hats], pad: Pad::default(), by_label: false }
    }

    /// The same, of one that says nothing of its axes till one is moved. What it says then of a trigger is taken for where
    /// that rests, as of any other.
    #[cfg_attr(not(any(android, test)), allow(dead_code))]
    pub fn unasked(mut self) -> Numbered {
        self.axes.iter_mut().for_each(|place| place.end = None);
        self
    }

    /// The same, of one whose axes are known to be where they say from the first.
    #[cfg_attr(not(desktop), allow(dead_code))]
    pub fn sure(mut self) -> Numbered {
        for place in &mut self.axes {
            (place.at, place.heard_again, place.moved) = (place.rest.unwrap_or_default(), true, true);
        }
        for number in 0..self.axes.len() {
            self.turn(number, self.axes[number].at);
        }
        self
    }

    /// Where its axes rest, if that is known by how many there are or by what it is.
    pub fn rests(id: UsbId, axes: usize) -> Vec<i32> {
        // (Two are a d-pad's or a stick's.)
        if axes == 2 || lists::ZERO_CENTERED.contains(&id) { vec![0; axes] } else { Vec::new() }
    }

    /// What it holds.
    pub fn pad(&self) -> Pad {
        self.pad
    }

    pub fn axis(&mut self, number: usize, at: i32) {
        let Some(axis) = self.axes.get_mut(number) else { return };
        // (Some say they are at an end till they are first moved.)
        let says_nothing = |rest: i32| !axis.heard_again && (rest <= -HIGH || rest == HIGH) && at.abs() < HIGH / 4;
        match axis.rest {
            None => (axis.rest, axis.at) = (Some(at), axis.end.unwrap_or(at)),
            Some(rest) if says_nothing(rest) => (axis.rest, axis.at) = (Some(at), at),
            Some(_) if at == axis.at => {}
            Some(rest) => {
                axis.heard_again = true;
                let had_moved = axis.moved;
                if had_moved || (at - axis.at).abs() > JITTER {
                    (axis.moved, axis.at) = (true, at);
                    // (It gave what it does where it rested, and lets go of that.)
                    if !had_moved {
                        self.turn(number, rest);
                    }
                    self.turn(number, at);
                }
            }
        }
    }

    /// Have an axis give what it does there.
    fn turn(&mut self, number: usize, at: i32) {
        let gives = |(_, input): &(Output, Input)| {
            axis_range(*input).is_some_and(|(axis, (from, to))| axis == number && (from.min(to)..=from.max(to)).contains(&at))
        };
        let now = self.binds.iter().position(gives);
        if let Some(before) = std::mem::replace(&mut self.axes[number].gives, now) {
            let before = self.binds[before].0;
            if now.is_none_or(|now| !self.binds[now].0.is_same(before)) {
                self.let_go(before);
            }
        }
        let Some((output, Some((_, (from, to))))) = now.map(|now| (self.binds[now].0, axis_range(self.binds[now].1))) else { return };
        match output {
            Output::Move(axis, span) => {
                let (low, high) = range(axis, span);
                let there = if (from, to) == (low, high) {
                    at
                } else {
                    let part = (at - from) as f32 / (to - from) as f32;
                    low + (part * (high - low) as f32) as i32
                };
                self.put(axis, there);
            }
            Output::Press(button) => {
                let half = from + (to - from) / 2;
                self.pad.set(button, if to < from { at <= half } else { at >= half });
            }
        }
    }

    pub fn button(&mut self, number: usize, held: bool) {
        let number = if self.by_label && number < 4 { number ^ 1 } else { number };
        if self.buttons.get(number).is_none_or(|was| *was == held) {
            return;
        }
        self.buttons[number] = held;
        match self.binds.iter().find(|(_, input)| matches!(input, Input::Button(button) if usize::from(*button) == number)) {
            Some((Output::Press(button), _)) => self.pad.set(*button, held),
            Some((Output::Move(axis, span), _)) => {
                let (low, high) = range(*axis, *span);
                self.put(*axis, if held { high } else { low });
            }
            None => {}
        }
    }

    /// A hat's directions, added up.
    pub fn hat(&mut self, number: usize, held: u8) {
        let Some(was) = self.hats.get_mut(number) else { return };
        let changed = std::mem::replace(was, held) ^ held;
        for at in 0..self.binds.len() {
            let (output, Input::Hat(hat, direction)) = self.binds[at] else { continue };
            if usize::from(hat) != number || changed & direction == 0 {
                continue;
            }
            match output {
                _ if held & direction == 0 => self.let_go(output),
                Output::Press(button) => self.pad.set(button, true),
                Output::Move(axis, span) => self.put(axis, range(axis, span).1),
            }
        }
    }

    fn let_go(&mut self, output: Output) {
        match output {
            Output::Press(button) => self.pad.set(button, false),
            Output::Move(axis, _) => self.put(axis, 0),
        }
    }

    fn put(&mut self, axis: Axis, at: i32) {
        self.pad.set_axis(axis, at as f32 / HIGH as f32);
    }
}

impl Output {
    /// Whether another is the same button, or any part of the same axis.
    fn is_same(self, other: Output) -> bool {
        match (self, other) {
            (Output::Press(one), Output::Press(other)) => one == other,
            (Output::Move(one, _), Output::Move(other, _)) => one == other,
            _ => false,
        }
    }
}

/// From where to where a part of an axis goes.
fn span(span: Span) -> (i32, i32) {
    match span {
        Span::Whole => (LOW, HIGH),
        Span::Upper => (0, HIGH),
        Span::Lower => (0, LOW),
    }
}

/// The same of a gamepad's axis.
fn range(axis: Axis, part: Span) -> (i32, i32) {
    match axis {
        Axis::TriggerLeft | Axis::TriggerRight => span(Span::Upper),
        _ => span(part),
    }
}

/// Which axis an input is, and from where to where it goes.
fn axis_range(input: Input) -> Option<(usize, (i32, i32))> {
    match input {
        Input::Axis(axis, part) => Some((axis.into(), span(part))),
        Input::Flipped(axis, part) => {
            let (from, to) = span(part);
            Some((axis.into(), (to, from)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Button;
    use crate::mapping::{DOWN, LEFT, UP};

    fn numbered(binds: &str, rests: &[i32]) -> Numbered {
        Numbered::new(&Mapping::parse(&format!("{:032x},A Pad,{binds},", 3)).unwrap(), [6, 12, 1], rests)
    }

    /// Nothing is known of where an axis rests till it has moved from there.
    #[test]
    fn an_axis_gives_nothing_till_it_moves() {
        let mut pad = numbered("leftx:a0,lefttrigger:a2,righttrigger:a3", &[]);
        pad.axis(0, 900);
        pad.axis(0, 1200);
        // (A trigger may say it is half pressed till it is first touched.)
        pad.axis(3, 0);
        pad.axis(3, LOW);
        pad.axis(3, LOW + 300);
        assert_eq!(pad.pad(), Pad::default());
        pad.axis(0, -HIGH);
        assert_eq!(pad.pad().axis(Axis::LeftX), -1.0);
        pad.axis(3, 20000);
        assert!((pad.pad().axis(Axis::TriggerRight) - 0.805).abs() < 0.001);
        // (It says it is at an end at first.)
        pad.axis(1, LOW);
        pad.axis(1, 100);
        pad.axis(2, LOW);
        pad.axis(2, HIGH);
        assert_eq!(pad.pad().axis(Axis::TriggerLeft), 1.0);
    }

    #[test]
    fn an_axis_may_be_two_things() {
        let mut pad = numbered("dpleft:-a0,dpright:+a0,righttrigger:a1~", &[0, 0]);
        pad.axis(0, -30000);
        assert!(pad.pad().held(Button::DPadLeft));
        pad.axis(0, 30000);
        assert!(!pad.pad().held(Button::DPadLeft) && pad.pad().held(Button::DPadRight));
        pad.axis(0, 5000);
        assert!(!pad.pad().held(Button::DPadRight), "less than half the way");
        pad.axis(1, LOW);
        assert_eq!(pad.pad().axis(Axis::TriggerRight), 1.0);
    }

    /// A stick's two halves may be two axes. One that leaves where it rested lets go of the stick, whatever the other does.
    #[test]
    fn an_axis_was_where_it_rested() {
        let mut pad = numbered("-lefty:-a0,+lefty:+a1", &[]);
        pad.axis(0, -9000);
        pad.axis(1, 0);
        pad.axis(1, HIGH);
        assert_eq!(pad.pad().axis(Axis::LeftY), 1.0);
        pad.axis(0, 300);
        assert_eq!(pad.pad().axis(Axis::LeftY), 0.0);
        // (A trigger that is known to rest at its low end hasn't moved there.)
        let mut pad = numbered("a:a0~", &[LOW]);
        pad.axis(0, LOW);
        assert!(!pad.pad().held(Button::South));
    }

    #[test]
    fn hats_and_buttons_may_be_axes() {
        let mut pad = numbered("-lefty:h0.1,+lefty:h0.4,dpleft:h0.8,lefttrigger:b3,a:b1", &[]);
        pad.hat(0, UP | LEFT);
        assert!(pad.pad().held(Button::DPadLeft) && pad.pad().axis(Axis::LeftY) == -1.0);
        pad.hat(0, DOWN);
        assert!(!pad.pad().held(Button::DPadLeft) && pad.pad().axis(Axis::LeftY) == 1.0);
        pad.hat(0, 0);
        pad.button(3, true);
        pad.button(1, true);
        pad.button(40, true);
        assert!(pad.pad().held(Button::South) && pad.pad().axis(Axis::TriggerLeft) == 1.0 && pad.pad().axis(Axis::LeftY) == 0.0);
    }
}
