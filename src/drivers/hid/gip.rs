//! The Xbox One's and Series X's controllers over USB, where they speak the Gaming Input Protocol
//! (<https://aka.ms/gipdocs>). It is read only on macOS, for the ones that has no driver of its own for: the other
//! systems' own drivers have them all. Over Bluetooth they speak HID ([`super::xbox_one`]).
//!
//! One says hello, is asked what it is, is told to start, and then says what it holds. What is attached to it, a
//! headset or a keyboard, isn't read.

use super::controller::{EVER, Heard};
use super::plain::wide_triggers;
use super::xbox_one::Motors;
use super::{Controller, Gone, Listed, Kind, bytes, place, press, stick, sticks, trigger_buttons};
use crate::Axis::{LeftTrigger, RightTrigger, RightX, RightY};
use crate::Button::{self, *};
use crate::devices::{PadType, UsbId, lists};
use crate::devices::ids::*;
use crate::gamepad::{Ask, Battery, Info, Light, Power};
use crate::pads::Pad;
use std::time::{Duration, Instant};

pub(super) const GIP: Kind = Kind { may_be, run };

fn may_be(info: &Listed, pad_type: PadType) -> bool {
    // (The other interfaces are for its sound.)
    info.class == (0xff, 71, 208) && info.interface == Some(0) && pad_type == PadType::XboxOne
}

const ELITE: UsbId = (VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_ELITE_SERIES_1);
const ELITE_2: UsbId = (VENDOR_MICROSOFT, PRODUCT_XBOX_ONE_ELITE_SERIES_2);

/// How long one just attached may take to say hello.
const HELLO_WITHIN: Duration = Duration::from_secs(2);

/// How long it may take to say what it is, and how often it is asked again.
const ANSWERS: Duration = Duration::from_millis(500);
const ASKED_AGAIN: u8 = 3;

/// How long the next part of a message may take.
const NEXT_PART: Duration = Duration::from_secs(1);

/// The most a message in parts may have.
const LONGEST: usize = 0x4000;

// A message's flags. The last is for what it is from: the controller, or something attached to it.
const PART: u8 = 0x80;
const FIRST_PART: u8 = 0x40;
const PROTOCOLS_OWN: u8 = 0x20;
const ANSWER_WANTED: u8 = 0x10;
const ATTACHED: u8 = 0x07;

/// What a message is: one of the protocol's own, or one for the kind of controller it is.
#[derive(Clone, Copy, PartialEq)]
enum Message {
    Own(u8),
    Kinds(u8),
}

const RECEIVED: Message = Message::Own(0x01);
const HELLO: Message = Message::Own(0x02);
const STATUS: Message = Message::Own(0x03);
const WHAT_IT_IS: Message = Message::Own(0x04);
const STATE: Message = Message::Own(0x05);
const SECURITY: Message = Message::Own(0x06);
const GUIDE: Message = Message::Own(0x07);
const LIGHT: Message = Message::Own(0x0a);
const FIRMWARE: Message = Message::Own(0x0c);
const CAPABILITIES: Message = Message::Kinds(0x00);
const MOTORS: Message = Message::Kinds(0x09);
const FIRST_REPORTS: Message = Message::Kinds(0x0a);
const ELITES_REPORT: Message = Message::Kinds(0x0c);
const COLOR: Message = Message::Kinds(0x0e);
const REPORT: Message = Message::Kinds(0x20);
const ELITES_SETTING: Message = Message::Kinds(0x4d);

impl Message {
    fn of(kind: u8, flags: u8) -> Message {
        if flags & PROTOCOLS_OWN != 0 { Message::Own(kind) } else { Message::Kinds(kind) }
    }

    fn kind_and_flags(self) -> [u8; 2] {
        match self {
            Message::Own(kind) => [kind, PROTOCOLS_OWN],
            Message::Kinds(kind) => [kind, 0],
        }
    }
}

/// A message that comes in parts, as far as it has.
struct Parts {
    message: Message,
    said: Vec<u8>,
    /// How long it is to be.
    whole: usize,
    /// When the next part has to be there.
    by: Instant,
}

/// How much is known of what it is.
enum Known {
    /// Nothing, and it has till then to say hello.
    Nothing { by: Instant },
    /// It has been asked, and is asked again then, so many times more.
    Asked { again: Instant, left: u8 },
    /// It didn't say, so it is taken for a usual one, till it does.
    Guessed,
    Told,
}

/// The kinds of controllers, by what their reports say. Any other is read as a gamepad.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Model {
    Gamepad,
    ArcadeStick,
    FlightStick,
    Guitar,
    Drums,
}

/// How an Elite's paddles are read, which depends on its firmware.
#[derive(Clone, Copy, PartialEq)]
enum Paddles {
    First,
    /// The second Elite's are in its reports, with the profile in use at this place.
    Second {
        profile: usize,
    },
    /// They are in a report of their own.
    Apart,
}

/// What it is, as it says itself.
struct About {
    model: Model,
    /// How long a report is at least that has a share button, and how far that is from its end.
    share: Option<(usize, usize)>,
    /// The messages it takes, of those that only some do.
    takes: Vec<Message>,
    /// Whether it has motors, and its triggers have.
    rumble: [bool; 2],
}

struct Gip<'a, 'b> {
    controller: &'a mut Controller<'b>,
    id: UsbId,
    known: Known,
    about: About,
    firmware: (u16, u16),
    paddles: Option<Paddles>,
    parts: Option<Parts>,
    /// The numbers of the last messages sent to it: the protocol's own, the ones about security, and the rest.
    numbers: [u8; 3],
    /// What it holds, once it is known what it is.
    pad: Option<Pad>,
    motors: Motors,
}

fn run(controller: &mut Controller) -> Result<(), Gone> {
    controller.found(controller.info());
    let (id, known) = (controller.listed.id, Known::Nothing { by: controller.now() + HELLO_WITHIN });
    let mut gip = Gip { controller, id, known, about: About::usual(id), firmware: (0, 0), paddles: None, parts: None, numbers: [0; 3], pad: None, motors: Motors::new(Duration::from_millis(10)) };
    if id == (VENDOR_PDP, PRODUCT_PDP_ROCK_CANDY) {
        // (It doesn't say hello.)
        gip.ask(ASKED_AGAIN);
    }
    loop {
        let wait = gip.next().map_or(EVER, |next| next.saturating_duration_since(gip.controller.now()));
        match gip.controller.attend(wait, |packet, _| Some(packet.to_vec()))? {
            Heard::Said(packet) => drop(gip.hear(&packet)),
            Heard::Asked(_, ask) => gip.does(&ask),
            Heard::Time => gip.shake(),
            Heard::Nothing => {}
        }
        gip.look_after();
    }
}

impl Gip<'_, '_> {
    fn does(&mut self, ask: &Ask) {
        let [main, triggers] = self.about.rumble;
        match ask {
            Ask::Rumble(..) if main => self.motors.take(ask),
            Ask::RumbleTriggers(..) if triggers => self.motors.take(ask),
            // (The first is for white.)
            Ask::Light([red, green, blue]) if self.id == ELITE_2 => return self.send(COLOR, &[0, 0, *red, *green, *blue]),
            _ => return,
        }
        self.shake();
    }

    /// Tell its motors what they haven't been told yet, if it is time for it.
    fn shake(&mut self) {
        if let Some([left, right, low, high]) = self.motors.next(self.controller) {
            // (All four, for a little longer than till they are told again, in hundredths of a second.)
            self.send_numbered(MOTORS, 0, &[0, 0x0f, left, right, low, high, 205, 0, 0]);
        }
    }

    /// Say what it is, as far as that is known.
    fn is(&mut self) {
        let mut more: Vec<Button> = Vec::new();
        if self.paddles.is_some() || self.id == ELITE_2 {
            more.extend([RightPaddle1, LeftPaddle1, RightPaddle2, LeftPaddle2]);
        }
        if self.about.share.is_some() || self.id == HOTAS_ONE {
            more.push(Misc1);
        }
        let [rumble, trigger_rumble] = self.about.rumble;
        let light = if self.id == ELITE_2 { Light::Color } else { Light::None };
        self.controller.is(Info { rumble, trigger_rumble, light, ..self.controller.info().with(&more) });
    }

    /// When there is something to do if it says nothing.
    fn next(&self) -> Option<Instant> {
        match (&self.parts, &self.known) {
            (Some(parts), _) => Some(parts.by),
            (None, Known::Nothing { by: next } | Known::Asked { again: next, .. }) => Some(*next),
            (None, Known::Guessed | Known::Told) => None,
        }
    }

    /// Do what is due.
    fn look_after(&mut self) {
        let now = self.controller.now();
        if self.next().is_none_or(|next| now < next) {
            return;
        }
        if self.parts.take().is_some() {
            return;
        }
        match self.known {
            Known::Asked { left: again @ 1.., .. } => self.ask(again - 1),
            _ => {
                self.guess();
                self.start();
            }
        }
    }

    /// Ask it what it is, and so many times more if it doesn't say.
    fn ask(&mut self, left: u8) {
        self.known = Known::Asked { again: self.controller.now() + ANSWERS, left };
        self.send(WHAT_IT_IS, &[]);
    }

    /// Take it for a usual one.
    fn guess(&mut self) {
        (self.known, self.about) = (Known::Guessed, About::usual(self.id));
        if self.id == ELITE_2 {
            // What its firmware is, which it says when it says hello.
            self.send(FIRMWARE, &[1, 2, 0, 0, 0]);
        }
        self.find_paddles();
        self.is();
        self.holds(self.pad.unwrap_or_default());
    }

    /// Have it say what it holds.
    fn start(&mut self) {
        if self.id == ELITE_2 {
            // (Nobody says what this is, and some firmware doesn't start without.)
            self.send(STATE, &[6, 0, 0, 0, 0, 0, 0, 0x55, 0x53, 0, 0, 0, 0, 0, 0]);
        }
        self.find_paddles();
        self.send(STATE, &[0]);
        // (Some don't start without these either.)
        for (message, said) in [(LIGHT, &[0, 1, 20][..]), (SECURITY, &[1, 0]), (FIRST_REPORTS, &[0, 0, 0]), (CAPABILITIES, &[])] {
            if self.about.takes.contains(&message) {
                self.send(message, said);
            }
        }
        self.is();
        self.holds(self.pad.unwrap_or_default());
    }

    fn find_paddles(&mut self) {
        self.paddles = match (self.id, self.firmware) {
            (ELITE, _) => Some(Paddles::First),
            (ELITE_2, (4, _)) => Some(Paddles::Second { profile: 15 }),
            (ELITE_2, (5, 11..17)) => Some(Paddles::Apart),
            (ELITE_2, (5, _)) => Some(Paddles::Second { profile: 20 }),
            _ => None,
        };
        if self.paddles == Some(Paddles::Apart) {
            self.send(ELITES_SETTING, &[7, 0]);
        }
    }

    fn holds(&mut self, pad: Pad) {
        self.pad = Some(pad);
        self.controller.holds(pad);
    }

    fn send(&mut self, message: Message, said: &[u8]) {
        let number = &mut self.numbers[match message {
            SECURITY => 1,
            Message::Own(_) => 0,
            Message::Kinds(_) => 2,
        }];
        // (There is no 0.)
        *number = *number % 255 + 1;
        let number = *number;
        self.send_numbered(message, number, said);
    }

    fn send_numbered(&mut self, message: Message, number: u8, said: &[u8]) {
        let [kind, flags] = message.kind_and_flags();
        // (None of these is so long that its length takes a second byte. One that isn't sent has the controller gone,
        // which its next report tells.)
        let _ = self.controller.write(&[&[kind, flags, number, said.len() as u8], said].concat());
    }

    /// Take a packet, which has a message or a part of one.
    fn hear(&mut self, packet: &[u8]) -> Option<()> {
        let [kind, flags, sent, rest @ ..] = packet else { return None };
        if flags & ATTACHED != 0 {
            return None;
        }
        let message = Message::of(*kind, *flags);
        let (length, rest) = number(rest)?;
        // How much of the message has come, and how much hasn't.
        let (come, left) = if flags & PART == 0 {
            self.take(message, rest.get(..length)?)?;
            (length, 0)
        } else if flags & FIRST_PART != 0 {
            let (whole, rest) = number(rest)?;
            let said = rest.get(..length).filter(|_| length <= whole && whole <= LONGEST)?.to_vec();
            self.parts = Some(Parts { message, said, whole, by: self.controller.now() + NEXT_PART });
            (length, whole - length)
        } else {
            let (at, rest) = number(rest)?;
            let parts = self.parts.as_mut().filter(|parts| parts.message == message)?;
            let in_turn = at == parts.said.len();
            if in_turn {
                let said = rest.get(..length).filter(|_| at + length <= parts.whole)?;
                parts.said.extend_from_slice(said);
                parts.by = self.controller.now() + NEXT_PART;
            }
            let (come, left) = (parts.said.len(), parts.whole - parts.said.len());
            if in_turn && length == 0 {
                // (The last has nothing.)
                let parts = self.parts.take().filter(|_| left == 0)?;
                self.take(message, &parts.said)?;
            } else if !in_turn {
                // It goes on from here, whether or not it wants to know.
                self.received(message, *sent, come, left);
                return None;
            }
            (come, left)
        };
        if flags & ANSWER_WANTED != 0 {
            self.received(message, *sent, come, left);
        }
        Some(())
    }

    /// Tell it how much of its message has come.
    fn received(&mut self, message: Message, number: u8, come: usize, left: usize) {
        let [kind, flags] = message.kind_and_flags();
        let ([a, b, c, d], [e, f]) = ((come as u32).to_le_bytes(), (left as u16).to_le_bytes());
        self.send_numbered(RECEIVED, number, &[0, kind, flags, a, b, c, d, e, f]);
    }

    /// Take a whole message. One that isn't known isn't answered.
    fn take(&mut self, message: Message, said: &[u8]) -> Option<()> {
        match message {
            HELLO => {
                let hello: &[u8; 28] = said.try_into().ok()?;
                self.firmware = (word(hello, 12)?, word(hello, 14)?);
                if matches!(self.known, Known::Nothing { .. } | Known::Guessed) {
                    self.ask(ASKED_AGAIN);
                }
            }
            WHAT_IT_IS => {
                self.about = About::told(self.id, said)?;
                self.known = Known::Told;
                self.start();
            }
            // One that says this without a hello said that before, to another program, and has started.
            STATUS | REPORT if matches!(self.known, Known::Nothing { .. }) => {
                self.guess();
                return self.take(message, said);
            }
            STATUS => {
                if let (Some(mut pad), [said, ..]) = (self.pad, said) {
                    pad.set_battery(battery(*said));
                    self.holds(pad);
                }
            }
            FIRMWARE => {
                let [1, ..] = said else { return None };
                self.firmware = (word(said, 6)?, word(said, 8).filter(|_| said.len() >= 14)?);
                self.find_paddles();
            }
            GUIDE => {
                let [pressed, which, ..] = said else { return None };
                if let Some(mut pad) = self.pad.filter(|_| *which == 0x5b) {
                    pad.set(Guide, pressed & 3 != 0);
                    self.holds(pad);
                }
            }
            REPORT | ELITES_REPORT => {
                // (Till it is known what it is, it isn't known what this says.)
                let Some(mut pad) = self.pad else { return Some(()) };
                if message == REPORT { self.held(&mut pad, said)? } else { self.paddles_apart(&mut pad, said)? }
                self.holds(pad);
            }
            _ => return None,
        }
        Some(())
    }

    fn held(&self, pad: &mut Pad, report: &[u8]) -> Option<()> {
        let [first, second, ..] = bytes::<6>(report, 0)?;
        press(pad, first, &[(0x04, Start), (0x08, Back), (0x10, South), (0x20, East), (0x40, West), (0x80, North)]);
        press(pad, second, &[(0x01, DPadUp), (0x02, DPadDown), (0x04, DPadLeft), (0x08, DPadRight)]);
        press(pad, second, &[(0x10, LeftShoulder), (0x20, RightShoulder)]);
        match self.about.model {
            Model::Gamepad => {
                let [a, b, c, d, places @ ..] = bytes::<12>(report, 2)?;
                press(pad, second, &[(0x40, LeftStick), (0x80, RightStick)]);
                wide_triggers(pad, [[a, b], [c, d]], 1023);
                let at = |stick: usize| i32::from(i16::from_le_bytes([places[stick * 2], places[stick * 2 + 1]]));
                sticks(pad, [at(0), !at(1), at(2), !at(3)].map(place));
            }
            Model::ArcadeStick => {
                press(pad, second, &[(0x10, RightShoulder), (0x20, LeftShoulder)]);
                let [a, b, c, d] = bytes(report, 2)?;
                match report.get(18) {
                    Some(more) => trigger_buttons(pad, [0x80, 0x40].map(|bit| more & bit != 0)),
                    None => wide_triggers(pad, [[a, b], [c, d]], 1023),
                }
            }
            Model::FlightStick => {
                let [fire, more, _, _, _, _, _, _, _, a, b, c, d, e, f, throttle @ ..] = bytes::<17>(report, 2)?;
                press(pad, fire, &[(0x01, LeftStick), (0x02, RightStick)]);
                let [roll, pitch, yaw] = [[a, b], [c, d], [e, f]].map(|at| place(i16::from_le_bytes(at).into()));
                sticks(pad, [roll, pitch, yaw, 0.0]);
                let far = |at| f32::from(u16::from_le_bytes(at)) / 65535.0;
                pad.set_axis(LeftTrigger, far(throttle));
                if self.id == HOTAS_ONE {
                    pad.set(Misc1, more & 1 != 0);
                    pad.set_axis(RightTrigger, bytes(report, 19).map_or(0.0, far));
                }
            }
            Model::Guitar => {
                let [tilt, whammy, pickup, _, solo, ..] = bytes::<8>(report, 2)?;
                press(pad, second, &[(0x40, RightStick)]);
                pad.set(RightShoulder, tilt >= 0xd0);
                pad.set_axis(RightX, stick(whammy));
                trigger_buttons(pad, [solo != 0, false]);
                // (Its five pickups, where the PlayStation 3's guitars have them.)
                if let Some(at) = [-26880, -13568, -1792, 11008, 24576].get(usize::from(pickup >> 4)) {
                    pad.set_axis(RightY, place(*at));
                }
            }
            Model::Drums => {
                // Each half of a byte is how hard one was hit: four drums, and three cymbals, which press the d-pad or
                // a stick too, as the PlayStation 3's do.
                let [red_yellow, blue_green, yellow_blue_cymbals, green_cymbal] = bytes(report, 2)?;
                let (high, low) = (|hits: u8| hits & 0xf0 != 0, |hits: u8| hits & 0x0f != 0);
                let hit = [
                    (DPadUp, high(yellow_blue_cymbals)),
                    (DPadDown, low(yellow_blue_cymbals)),
                    (South, low(blue_green) || high(green_cymbal)),
                    (East, high(red_yellow)),
                    (West, high(blue_green) || low(yellow_blue_cymbals)),
                    (North, low(red_yellow) || high(yellow_blue_cymbals)),
                ];
                hit.into_iter().filter(|(_, hit)| *hit).for_each(|(button, _)| pad.set(button, true));
                pad.set(LeftStick, red_yellow | blue_green != 0);
                pad.set(RightStick, yellow_blue_cymbals | green_cymbal != 0);
            }
        }
        if let Some((least, from_end)) = self.about.share {
            pad.set(Misc1, report.len() >= least && report[report.len() - from_end] & 1 != 0);
        }
        match self.paddles {
            Some(Paddles::First) => {
                let paddles = report.get(28).filter(|paddles| **paddles & 0x10 != 0).unwrap_or(&0);
                press(pad, *paddles, &[(0x02, RightPaddle1), (0x08, RightPaddle2), (0x01, LeftPaddle1), (0x04, LeftPaddle2)]);
            }
            Some(Paddles::Second { profile }) => second_paddles(pad, report, profile),
            Some(Paddles::Apart) | None => {}
        }
        Some(())
    }

    /// The second Elite's report of what its paddles are, whatever its profile has them do.
    fn paddles_apart(&self, pad: &mut Pad, report: &[u8]) -> Option<()> {
        match self.paddles? {
            Paddles::Apart => second_paddles(pad, report.get(..17)?, 15),
            Paddles::First | Paddles::Second { .. } => {}
        }
        Some(())
    }
}

/// The second Elite's paddles, which are another button's in any profile but the first.
fn second_paddles(pad: &mut Pad, report: &[u8], profile: usize) {
    let own = report.get(profile).is_none_or(|profile| profile & 3 == 0);
    let paddles = report.get(14).filter(|_| own).unwrap_or(&0);
    press(pad, *paddles, &[(0x01, RightPaddle1), (0x02, RightPaddle2), (0x04, LeftPaddle1), (0x08, LeftPaddle2)]);
}

/// What its battery says of itself.
fn battery(said: u8) -> Battery {
    let full = said & 3;
    let power = match (said >> 2 & 3, said >> 4 & 3) {
        (0, _) => return Battery { power: Power::Wired, percent: None },
        (1 | 2, 0) => Power::Battery,
        (1 | 2, 1) if full == 3 => Power::Charged,
        (1 | 2, 1) => Power::Charging,
        _ => return Battery::default(),
    };
    Battery { power, percent: Some([1, 25, 50, 100][usize::from(full)]) }
}

const HOTAS_ONE: UsbId = (VENDOR_THRUSTMASTER, PRODUCT_THRUSTMASTER_T_FLIGHT_HOTAS_ONE);

/// What each kind of controller says it is.
const MODELS: [(&[u8], Model); 14] = [
    (b"Windows.Xbox.Input.Gamepad", Model::Gamepad),
    (b"Microsoft.Xbox.Input.ArcadeStick", Model::ArcadeStick),
    (b"Windows.Xbox.Input.ArcadeStick", Model::ArcadeStick),
    (b"Microsoft.Xbox.Input.FlightStick", Model::FlightStick),
    (b"Windows.Xbox.Input.FlightStick", Model::FlightStick),
    (b"Microsoft.Xbox.Input.Wheel", Model::Gamepad),
    (b"Windows.Xbox.Input.Wheel", Model::Gamepad),
    (b"Windows.Xbox.Input.NavigationController", Model::Gamepad),
    (b"Activision.Xbox.Input.GH7", Model::Gamepad),
    (b"MadCatz.Xbox.Guitar.Stratocaster", Model::Guitar),
    (b"PDP.Xbox.Guitar.Jaguar", Model::Guitar),
    (b"MadCatz.Xbox.Drums.Glam", Model::Drums),
    (b"PDP.Xbox.Drums.Tablah", Model::Drums),
    (b"Windows.Xbox.Input.Headset", Model::Gamepad),
];

// The things it may say it can do that matter here.
const NEEDS_NO_SECURITY: u128 = 0x7a34ce77_7de2_45c6_8ca4_0042c08bd94a;
const HAS_SHARE: u128 = 0xecddd2fe_d387_4294_bd96_1a712e3dc77d;
/// Its reports end in 8 bytes more.
const SAYS_WHEN: u128 = 0x87f2e56b_c3bb_49b1_8265_fffff37799ee;

impl About {
    /// What one is that doesn't say.
    fn usual(id: UsbId) -> About {
        About::new(id, Model::Gamepad, true, false, vec![LIGHT, SECURITY, MOTORS])
    }

    fn new(id: UsbId, model: Model, has_share: bool, says_when: bool, takes: Vec<Message>) -> About {
        const NO_MOTORS: [UsbId; 3] = [(VENDOR_POWERA, PRODUCT_BDA_XB1_FIGHTPAD), (VENDOR_RAZER, PRODUCT_RAZER_ATROX), HOTAS_ONE];
        const NONE_IN_TRIGGERS: [UsbId; 2] = [(VENDOR_POWERA, PRODUCT_BDA_XB1_CLASSIC), (VENDOR_POWERA, PRODUCT_BDA_XB1_SPECTRA_PRO)];
        let rumble = takes.contains(&MOTORS) && !NO_MOTORS.contains(&id);
        let rumble = [rumble, rumble && !NONE_IN_TRIGGERS.contains(&id)];
        let model = match id {
            (VENDOR_RAZER, PRODUCT_RAZER_ATROX) => Model::ArcadeStick,
            HOTAS_ONE => Model::FlightStick,
            _ => model,
        };
        // (The Elites' is the button that changes the profile.)
        let has_share = has_share && !matches!(id, ELITE | ELITE_2) && !lists::OLD_XBOX_ONE.contains(&id);
        let says_when = says_when || id == (VENDOR_MICROSOFT, PRODUCT_XBOX_SERIES_X);
        About { model, share: has_share.then_some(if says_when { (40, 26) } else { (23, 18) }), takes, rumble }
    }

    /// What it says it is. This has a header, then what the controller is, and then each message for its kind.
    fn told(id: UsbId, said: &[u8]) -> Option<About> {
        let header = usize::from(word(said, 0)?);
        let is = said.get(header.max(16)..)?;
        let (is, messages) = is.split_at_checked(word(is, 0)?.into())?;
        // Each list in it starts with how many it has. Where it starts is at a place of its own, and 0 if there is none.
        let list = |place| match usize::from(word(is, place)?) {
            0 => Some((0, &[][..])),
            at => is.get(at..)?.split_first().map(|(many, list)| (usize::from(*many), list)),
        };
        let (many, own) = list(8)?;
        let mut takes: Vec<_> = own.get(..many)?.iter().map(|kind| Message::Own(*kind)).collect();

        let (many, mut names) = list(10)?;
        let mut model = None;
        for _ in 0..many {
            let (name, rest) = names.get(2..)?.split_at_checked(word(names, 0)?.into())?;
            model = model.or_else(|| MODELS.iter().find(|(known, _)| *known == name).map(|(_, model)| *model));
            names = rest;
        }

        let (many, can) = list(12)?;
        let can: Vec<_> = can.get(..many * 16)?.as_chunks().0.iter().map(uuid).collect();
        if can.contains(&NEEDS_NO_SECURITY) {
            takes.retain(|message| *message != SECURITY);
        }

        let (many, mut messages) = messages.split_first()?;
        for _ in 0..*many {
            let (message, rest) = messages.split_at_checked(word(messages, 0)?.into())?;
            // Whether it is for the controller, or asks it for something.
            let (kind, way) = (Message::Kinds(message[2]), bytes::<4>(message, 7)?[0]);
            let takes_it = if kind == MOTORS { way & 0x08 != 0 && word(message, 3)? >= 9 } else { way & 0x28 != 0 };
            if takes_it {
                takes.push(kind);
            }
            messages = rest;
        }
        Some(About::new(id, model.unwrap_or(Model::Gamepad), can.contains(&HAS_SHARE), can.contains(&SAYS_WHEN), takes))
    }
}

fn word(said: &[u8], at: usize) -> Option<u16> {
    bytes(said, at).map(u16::from_le_bytes)
}

/// A number of seven bits a byte, the least first, all but the last of which have the eighth. And what is after it.
fn number(said: &[u8]) -> Option<(usize, &[u8])> {
    let last = said.iter().take(4).position(|byte| byte & 0x80 == 0)?;
    let (number, rest) = said.split_at(last + 1);
    Some((number.iter().rev().fold(0, |number, byte| number << 7 | usize::from(byte & 0x7f)), rest))
}

/// A UUID, whose first three parts come with the least byte first.
fn uuid(said: &[u8; 16]) -> u128 {
    let mut uuid = *said;
    uuid[..4].reverse();
    uuid[4..6].reverse();
    uuid[6..8].reverse();
    u128::from_be_bytes(uuid)
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::controller::bench::{Bench, Script, hex};
    use super::super::tests::buttons;
    use super::*;

    pub const CLASS: (u8, u8, u8) = (0xff, 71, 208);
    pub const CAN_SHARE: u128 = HAS_SHARE;
    pub const CAN_SAY_WHEN: u128 = SAYS_WHEN;

    fn digits(mut number: usize) -> Vec<u8> {
        let mut digits = vec![number as u8 & 0x7f];
        while number > 0x7f {
            number >>= 7;
            *digits.last_mut().unwrap() |= 0x80;
            digits.push(number as u8 & 0x7f);
        }
        digits
    }

    pub fn packet(kind: u8, flags: u8, number: u8, said: &[u8]) -> Vec<u8> {
        [&[kind, flags, number], &digits(said.len())[..], said].concat()
    }

    /// What one says first, with the firmware it has.
    pub fn hello(firmware: [u8; 2]) -> Vec<u8> {
        let mut hello = [0; 28];
        (hello[12], hello[14], hello[22], hello[24], hello[26]) = (firmware[0], firmware[1], 1, 1, 1);
        packet(2, 0x20, 1, &hello)
    }

    /// What one says it is, in parts, each as the answer to what the last is answered with.
    pub fn says_it_is(name: &str, can: &[u128]) -> Vec<(String, Vec<u8>)> {
        let names = [&[2][..], &[4, 0], b"Some", &[name.len() as u8, 0], name.as_bytes()].concat();
        let can: Vec<u8> = can.iter().flat_map(|can| uuid(&can.to_be_bytes()).to_be_bytes()).collect();
        let lists = [vec![1, 1], vec![8, 1, 2, 3, 4, 6, 7, 0x0c, 0x1e], vec![6, 1, 4, 5, 6, 0x0a, 0x0c], names, [vec![can.len() as u8 / 16], can].concat()];
        let mut starts = vec![0, 0, 0, 0];
        let mut length = 16;
        for list in &lists {
            starts.extend([length as u8, (length >> 8) as u8]);
            length += list.len();
        }
        starts.extend([0, 0]);
        starts[0..2].copy_from_slice(&[length as u8, (length >> 8) as u8]);
        // It takes both messages only some take, and sends its reports.
        let messages = [(0x0a, 0x08), (0x00, 0x20), (0x20, 0x10)].map(|(kind, way)| [15, 0, kind, 14, 0, 1, 0, way, 0, 0, 0, 0, 0, 0, 0]);
        let said = [starts, lists.concat(), vec![3], messages.concat()].concat();
        let whole = said.len() + 16;
        let header = [16, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, whole as u8, (whole >> 8) as u8];
        let said = [&header[..], &said].concat();

        let mut answers = Vec::new();
        let mut asked = "0420..00".to_string();
        for (part, what) in said.chunks(50).chain([&[][..]]).enumerate() {
            // (The last isn't to be answered.)
            let flags = if part == 0 { 0xf0 } else if what.is_empty() { 0xa0 } else { 0xb0 };
            let at = part * 50;
            let place = if part == 0 { whole } else { at.min(whole) };
            answers.push((asked, [&[4, flags, 9], &digits(what.len())[..], &digits(place), what].concat()));
            asked = format!("01200909000420{}", hex(&((at + what.len()) as u32).to_le_bytes()));
        }
        answers
    }

    fn info(id: UsbId) -> Listed {
        Listed { id, class: CLASS, interface: Some(0), ..Listed::default() }
    }

    fn held(buttons: [u8; 2], length: usize) -> Vec<u8> {
        let mut report = vec![0; length];
        report[..2].copy_from_slice(&buttons);
        packet(0x20, 0, 1, &report)
    }

    #[test]
    fn it_is_asked_what_it_is_and_started() {
        let script = Script { answers: says_it_is("PDP.Xbox.Guitar.Jaguar", &[]), ..Script::default() };
        let mut bench = Bench::new(info((VENDOR_PDP, 0x0170)), script, &[hello([1, 2])]);
        assert!(bench.pad.is_some());
        let written: Vec<_> = bench.written.iter().map(|sent| hex(sent)).collect();
        assert_eq!(written, ["0520020100", "0a200303000114", "062001020100", "0a000103000000", "00000200"]);
        // (Its tilt is the other shoulder.)
        assert_eq!(buttons(&bench.says(&held([0x10, 0x30], 14)).unwrap()), [South, LeftShoulder]);
        // One that wants to know whether it was heard is told.
        bench.written.clear();
        bench.says(&packet(7, 0x30, 5, &[1, 0x5b]));
        assert!(bench.pad.unwrap().held(Guide));
        assert_eq!(bench.written.iter().map(|sent| hex(sent)).collect::<Vec<_>>(), ["01200509000720020000000000"]);
    }

    #[test]
    fn one_that_never_says_what_it_is_is_taken_for_a_usual_one() {
        let mut bench = Bench::new(info((VENDOR_MICROSOFT, 0x02dd)), Script::default(), &[hello([1, 2])]);
        for _ in 0..3 {
            assert_eq!(bench.says(&held([0x10, 0], 14)), None);
            bench.wait(Duration::from_millis(500));
        }
        bench.wait(Duration::from_millis(499));
        assert!(bench.pad.is_none() && bench.written.iter().filter(|sent| sent[0] == 4).count() == 4);
        bench.wait(Duration::from_millis(1));
        assert_eq!(buttons(&bench.says(&held([0x10, 0], 14)).unwrap()), [South]);
    }

    #[test]
    fn one_without_a_hello_is_started_after_a_while() {
        let mut bench = Bench::new(info((VENDOR_MICROSOFT, 0x02dd)), Script::default(), &[]);
        bench.wait(Duration::from_millis(1900));
        assert!(bench.pad.is_none() && bench.written.is_empty());
        bench.wait(Duration::from_millis(100));
        assert!(bench.pad.is_some());
        assert_eq!(hex(&bench.written[0]), "0520010100");
    }

    /// A part that doesn't follow the last is asked for again, and a message whose parts stop coming is forgotten.
    #[test]
    fn parts_that_go_missing_are_asked_for() {
        let mut bench = Bench::new(info((VENDOR_MICROSOFT, 0x02dd)), Script::default(), &[]);
        bench.says(&held([0, 0], 14));
        let told = |bench: &mut Bench| bench.written.drain(..).map(|sent| hex(&sent[4..])).collect::<Vec<_>>();
        bench.written.clear();
        // A report in parts: 4 bytes of 14, then what is too far on, and then the rest.
        bench.says(&[0x20, 0xc0, 1, 4, 14, 0x10, 0, 0, 0]);
        bench.says(&[0x20, 0x80, 1, 2, 8, 0, 0]);
        assert_eq!(told(&mut bench), ["002000040000000a00"]);
        let rest = [&[0x20, 0x90, 1, 10, 4][..], &[0; 10]].concat();
        bench.says(&rest);
        assert_eq!(told(&mut bench), ["0020000e0000000000"]);
        assert_eq!(buttons(&bench.says(&[0x20, 0x80, 1, 0, 14]).unwrap()), [South]);

        bench.says(&[0x20, 0xc0, 1, 4, 14, 0x20, 0, 0, 0]);
        bench.wait(Duration::from_secs(1));
        bench.says(&rest);
        assert!(told(&mut bench).is_empty());
        assert_eq!(buttons(&bench.says(&[0x20, 0x80, 1, 0, 14]).unwrap()), [South]);
    }
}
