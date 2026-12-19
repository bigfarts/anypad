//! A controller's driver is one function that does all there is to do with it, from first to last: ask it what it is,
//! set it up, and read its reports till it is gone. Every controller has a thread for that ([`Reader`]), so a driver
//! waits for its controller, and neither the game nor another controller does.

use super::{DRIVERS, Half, Info, SETTLES};
use crate::platform::desktop::devices::{self, PadType, System};
use crate::platform::desktop::reader::{Changed, Line, News, Reader};
use crate::platform::pads::Pad;
use std::io;
use std::time::{Duration, Instant};

/// A HID device opened, on the thread that reads it.
pub(in crate::platform::desktop) trait Device {
    /// Wait for an input report, for so long at most. It starts with its number only if the device numbers them. An
    /// error is for good: the device is gone.
    fn read(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>>;

    /// Send an output report, whose first byte is its number, or 0 if the device doesn't number them.
    fn write(&mut self, report: &[u8]) -> io::Result<()>;

    /// Ask for a feature report, of `length` bytes at most with its number.
    fn feature(&mut self, number: u8, length: usize) -> io::Result<Vec<u8>>;

    /// Send a feature report, whose first byte is its number.
    fn set_feature(&mut self, report: &[u8]) -> io::Result<()>;

    /// Send a command to the USB interface some have for that beside their HID one, and wait for the answer. There may
    /// be none, which is empty.
    fn command(&mut self, command: &[u8]) -> io::Result<Vec<u8>>;

    /// The time, which the tests' device has its own.
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// The device has gone, or nobody wants to hear of it any more: the driver is through.
#[derive(Debug)]
pub(super) struct Gone;

/// A controller, as its driver has it.
pub(super) struct Controller<'a> {
    pub info: Info,
    pub pad_type: PadType,
    device: &'a mut dyn Device,
    line: &'a Line,
    found: bool,
    /// Whether it is there, and the player it was last said to be, of the first if it has several.
    here: bool,
    player: Option<u8>,
}

/// The system's own way to read a device that is none of the drivers' here, if it has one.
pub(in crate::platform::desktop) type Otherwise<D> = Box<dyn FnOnce(D, &Line) + Send>;

/// How often a thread that waits looks whether it is still wanted. One whose controller says only what is new waits no
/// longer either, to see whose it is now.
pub(super) const LOOKS: Duration = Duration::from_millis(500);

impl<'a> Controller<'a> {
    fn new(info: Info, pad_type: PadType, device: &'a mut dyn Device, line: &'a Line) -> Controller<'a> {
        Controller { info, pad_type, device, line, found: false, here: false, player: None }
    }

    /// Wait for a report that says something wanted, for so long at most. The others are left.
    pub fn hear<T>(&mut self, wait: Duration, mut said: impl FnMut(&[u8]) -> Option<T>) -> Result<Option<T>, Gone> {
        let until = self.device.now().checked_add(wait);
        while self.line.wanted() {
            let left = until.map_or(LOOKS, |until| until.saturating_duration_since(self.device.now()));
            match self.device.read(left.min(LOOKS)).map_err(|_| Gone)? {
                Some(report) => {
                    if let Some(said) = said(&report) {
                        return Ok(Some(said));
                    }
                }
                None if until.is_some_and(|until| self.device.now() >= until) => return Ok(None),
                None => {}
            }
        }
        Err(Gone)
    }

    /// Wait for a report, for so long at most.
    pub fn read(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Gone> {
        self.hear(wait, |report| Some(report.to_vec()))
    }

    /// Wait for so long, whatever it says.
    pub fn sleep(&mut self, wait: Duration) -> Result<(), Gone> {
        self.hear(wait, |_| None::<()>).map(drop)
    }

    pub fn now(&self) -> Instant {
        self.device.now()
    }

    /// Send an output report, whose first byte is its number, or 0 if the device doesn't number them.
    pub fn write(&mut self, report: &[u8]) -> io::Result<()> {
        self.device.write(report)
    }

    /// Ask for a feature report, of `length` bytes at most with its number.
    pub fn feature(&mut self, number: u8, length: usize) -> io::Result<Vec<u8>> {
        self.device.feature(number, length)
    }

    /// Send a feature report, whose first byte is its number.
    pub fn set_feature(&mut self, report: &[u8]) -> io::Result<()> {
        self.device.set_feature(report)
    }

    /// Send a command to the USB interface some have for that beside their HID one, and wait for the answer. There may
    /// be none, which is empty.
    pub fn command(&mut self, command: &[u8]) -> io::Result<Vec<u8>> {
        self.device.command(command)
    }

    /// This driver is the one for the controller. `serial` is the number it says is its own however it is attached, if
    /// it was asked. A driver that returns without this leaves the controller to the next.
    pub fn found(&mut self, serial: Option<String>) {
        self.found_half(serial, None);
    }

    pub fn found_half(&mut self, serial: Option<String>, half: Option<Half>) {
        self.found = true;
        self.line.tell(0, News::Found { bluetooth: self.info.bluetooth, serial: plain(serial.as_ref().unwrap_or(&self.info.serial)), half });
    }

    /// The same for a device that has so many controllers.
    pub fn found_several(&mut self, controllers: u8) {
        self.found = true;
        (0..controllers).for_each(|which| self.line.tell(which, News::Found { bluetooth: self.info.bluetooth, serial: String::new(), half: None }));
    }

    pub fn holds(&mut self, pad: Pad) {
        self.holds_in(0, pad);
    }

    /// What one of several holds.
    pub fn holds_in(&mut self, which: u8, pad: Pad) {
        self.here |= which == 0;
        self.line.tell(which, News::Holds(pad));
    }

    pub fn away(&mut self) {
        self.away_in(0);
    }

    /// One of several is away.
    pub fn away_in(&mut self, which: u8) {
        if which == 0 {
            (self.here, self.player) = (false, None);
        }
        self.line.tell(which, News::Away);
    }

    /// Which player's it is now, from 0, if this hasn't said so yet. One with lights shows it.
    pub fn new_player(&mut self) -> Option<u8> {
        let player = self.line.player(0).filter(|player| self.here && self.player != Some(*player))?;
        self.player = Some(player);
        Some(player)
    }

    /// Whether anybody still wants to hear of it. If not, and it isn't gone, it can be put back as it was.
    pub fn wanted(&self) -> bool {
        self.line.wanted()
    }

    /// See [`Line::changed`].
    pub fn changed(&self) -> Changed {
        self.line.changed()
    }

    /// Have the first driver that is the one for it read it, till it is gone. It is none's if this says no.
    fn run(mut self) -> bool {
        self.info.for_games() && DRIVERS.iter().any(|kind| (kind.may_be)(&self.info, self.pad_type) && ((kind.run)(&mut self).is_err() || self.found))
    }
}

/// A serial number without what each system and controller puts between its digits.
fn plain(serial: &str) -> String {
    serial.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase()
}

impl Reader {
    /// Read a HID device just found, if it may be a controller. `open` runs on the thread that reads it, and so does
    /// `otherwise` if no driver is the one for it.
    pub fn attach<D: Device + 'static>(&self, info: Info, open: impl FnOnce() -> io::Result<D> + Send + 'static, otherwise: Option<Otherwise<D>>) {
        let name = info.name();
        log::debug!("gamepad: a device: {name}, {:04x}:{:04x}, usages {:02x?}", info.id.0, info.id.1, info.usages);
        if devices::ignored(System::HERE, &self.steam, info.id, info.version, &name) {
            return;
        }
        let pad_type = info.pad_type();
        let may_be = info.for_games() && DRIVERS.iter().any(|kind| (kind.may_be)(&info, pad_type));
        if !may_be && otherwise.is_none() {
            return;
        }
        let line = self.line();
        if may_be {
            line.tell(0, News::Tried { id: info.id, pad_type });
        }
        line.thread(move |line| {
            std::thread::sleep(SETTLES);
            // (It may have been found, or have settled, after nobody wanted it.)
            if !line.wanted() {
                return;
            }
            match open() {
                Ok(mut device) => {
                    if !Controller::new(info, pad_type, &mut device, &line).run()
                        && let Some(otherwise) = otherwise
                    {
                        otherwise(device, &line);
                    }
                }
                Err(why) => log::warn!("gamepad: opening {name}: {why}"),
            }
        });
    }
}

/// A controller that isn't there, for the tests. Its driver runs on a thread as any other does, and time passes when
/// they say so: one of the two always waits for the other.
#[cfg(test)]
pub(super) mod bench {
    use super::*;
    use crate::platform::desktop::reader::Told;
    use crate::platform::desktop::steam::Steam;
    use std::collections::{HashMap, VecDeque};
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, Sender, channel};

    /// What the controller says when it is asked.
    #[derive(Default)]
    pub struct Script {
        pub features: HashMap<u8, Vec<u8>>,
        /// What it answers an output report with that starts with this, in hexadecimal. Dots are any digits.
        pub answers: Vec<(String, Vec<u8>)>,
        /// The same for commands. One with none of these has no interface for them.
        pub commands: Vec<(String, Vec<u8>)>,
    }

    /// The answer among these to what starts with its pattern.
    pub fn answer<'a>(answers: &'a [(String, Vec<u8>)], said: &[u8]) -> Option<&'a Vec<u8>> {
        let said = hex(said);
        let matches = |pattern: &str| pattern.len() <= said.len() && pattern.bytes().zip(said.bytes()).all(|(wanted, digit)| wanted == b'.' || wanted == digit);
        answers.iter().find(|(pattern, _)| matches(pattern)).map(|(_, answer)| answer)
    }

    pub fn hex(report: &[u8]) -> String {
        report.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    enum Step {
        Says(Vec<u8>),
        Waits(Duration),
        Goes,
    }

    struct Scripted {
        script: Script,
        reports: VecDeque<Vec<u8>>,
        written: Sender<Vec<u8>>,
        now: Instant,
        /// Till when the test has let time pass.
        till: Instant,
        steps: Receiver<Step>,
        /// Told when there is nothing more to do till then.
        done: Sender<()>,
    }

    impl Device for Scripted {
        fn read(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
            let until = self.now + wait;
            loop {
                if let Some(report) = self.reports.pop_front() {
                    return Ok(Some(report));
                }
                if until <= self.till {
                    self.now = until;
                    return Ok(None);
                }
                self.now = self.till;
                let _ = self.done.send(());
                match self.steps.recv() {
                    Ok(Step::Says(report)) => self.reports.push_back(report),
                    Ok(Step::Waits(time)) => self.till += time,
                    Ok(Step::Goes) | Err(_) => return Err(io::ErrorKind::NotConnected.into()),
                }
            }
        }

        fn write(&mut self, report: &[u8]) -> io::Result<()> {
            match answer(&self.script.answers, report) {
                Some(answer) => self.reports.push_back(answer.clone()),
                None => drop(self.written.send(report.into())),
            }
            Ok(())
        }

        fn feature(&mut self, number: u8, _length: usize) -> io::Result<Vec<u8>> {
            self.script.features.get(&number).cloned().ok_or_else(|| io::ErrorKind::Unsupported.into())
        }

        fn set_feature(&mut self, _report: &[u8]) -> io::Result<()> {
            Ok(())
        }

        fn command(&mut self, command: &[u8]) -> io::Result<Vec<u8>> {
            if self.script.commands.is_empty() {
                return Err(io::ErrorKind::Unsupported.into());
            }
            let _ = self.written.send(command.into());
            Ok(answer(&self.script.commands, command).cloned().unwrap_or_default())
        }

        fn now(&self) -> Instant {
            self.now
        }
    }

    pub struct Bench {
        steps: Sender<Step>,
        done: Receiver<()>,
        told: Arc<Told>,
        writes: Receiver<Vec<u8>>,
        wanting: Option<Arc<()>>,
        runs: bool,
        /// What has been written to it and not answered.
        pub written: Vec<Vec<u8>>,
        pub found: Option<(String, Option<Half>)>,
        pub pad: Option<Pad>,
        /// What each of several holds, the first of which is [`Self::pad`].
        pub pads: [Option<Pad>; 4],
    }

    impl Bench {
        /// Attach a controller that has sent these reports by the time it is opened, and wait till it is found, or
        /// till it is left.
        pub fn new(info: Info, script: Script, first: &[Vec<u8>]) -> Bench {
            let ((steps, to_do), (doing, done), (written, writes)) = (channel(), channel(), channel());
            let (reader, told, wanting) = Reader::new(Steam::default());
            let (now, reports, line) = (Instant::now(), first.to_vec().into(), reader.line());
            let pad_type = info.pad_type();
            std::thread::spawn(move || {
                let mut device = Scripted { script, reports, written, now, till: now, steps: to_do, done: doing };
                Controller::new(info, pad_type, &mut device, &line).run();
                // (Whoever waits for it is told that it is gone first.)
                drop(line);
            });
            let mut bench = Bench { steps, done, told, writes, wanting: Some(wanting), runs: true, written: Vec::new(), found: None, pad: None, pads: [None; 4] };
            bench.catch_up();
            while bench.runs && bench.found.is_none() {
                bench.wait(Duration::from_millis(1));
            }
            bench
        }

        fn step(&mut self, step: Step) {
            let _ = self.steps.send(step);
            self.catch_up();
        }

        /// Let the driver do all there is to do.
        fn catch_up(&mut self) {
            self.runs = self.done.recv().is_ok();
            self.written.extend(self.writes.try_iter());
            for sent in self.told.take() {
                let pad = &mut self.pads[usize::from(sent.key.1)];
                match sent.news {
                    News::Found { serial, half, .. } => self.found = Some((serial, half)),
                    News::Holds(held) => *pad = Some(held),
                    News::Away => *pad = None,
                    News::Gone => self.pads = [None; 4],
                    News::Tried { .. } | News::Joystick { .. } => {}
                }
            }
            self.pad = self.pads[0];
        }

        pub fn wait(&mut self, time: Duration) {
            self.step(Step::Waits(time));
        }

        /// The controller sends a report, and this is what it holds then.
        pub fn says(&mut self, report: &[u8]) -> Option<Pad> {
            self.step(Step::Says(report.into()));
            self.pad
        }

        /// It is this player's from now on.
        pub fn is_players(&mut self, player: u8) {
            self.told.set_players(vec![((0, 0), player)]);
        }

        /// Nobody wants it any more.
        pub fn is_left(&mut self) {
            self.wanting = None;
            self.wait(LOOKS);
        }

        pub fn goes(&mut self) {
            self.step(Step::Goes);
        }

        pub fn runs(&self) -> bool {
            self.runs
        }
    }
}

#[cfg(test)]
mod tests {
    use super::bench::{Bench, Script};
    use super::*;
    use crate::Button;
    use crate::platform::desktop::devices::{Twins, UsbId};
    use crate::platform::desktop::ids::*;
    use crate::platform::desktop::steam::Steam;
    use std::sync::mpsc::channel;

    #[test]
    fn a_controller_is_read_till_it_is_gone() {
        let info = Info { id: (VENDOR_SONY, 0x09cc), serial: "AA-bb:01".into(), ..Info::default() };
        let mut bench = Bench::new(info, Script::default(), &[]);
        assert_eq!(bench.found, Some(("aabb01".into(), None)));
        let mut report = vec![0; 64];
        (report[0], report[5]) = (1, 0x28);
        assert!(bench.says(&report).is_some_and(|pad| pad.held(Button::South)));
        bench.goes();
        assert!(bench.pad.is_none() && !bench.runs());
    }

    /// A controller that says nothing.
    struct Silent;
    impl Device for Silent {
        fn read(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
            std::thread::sleep(wait);
            Ok(None)
        }
        fn write(&mut self, _: &[u8]) -> io::Result<()> {
            Ok(())
        }
        fn feature(&mut self, _: u8, _: usize) -> io::Result<Vec<u8>> {
            Err(io::ErrorKind::Unsupported.into())
        }
        fn set_feature(&mut self, _: &[u8]) -> io::Result<()> {
            Ok(())
        }
        fn command(&mut self, _: &[u8]) -> io::Result<Vec<u8>> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }

    const STADIA: UsbId = (VENDOR_GOOGLE, PRODUCT_GOOGLE_STADIA_CONTROLLER);

    /// A device may be found after nobody wants any more. It isn't opened, which would start it.
    #[test]
    fn nothing_is_opened_that_is_not_wanted() {
        let (reader, _, wanting) = Reader::new(Steam::default());
        let (opens, opened) = channel();
        drop(wanting);
        reader.attach(Info { id: STADIA, ..Info::default() }, move || {
            let _ = opens.send(());
            Ok(Silent)
        }, None);
        assert!(opened.recv().is_err());
    }

    /// What no driver is for is the system's to read, on the same thread. One that may be a driver's is tried first.
    #[test]
    fn a_device_of_no_driver_is_the_systems() {
        let (reader, told, _wanting) = Reader::new(Steam::default());
        let (reads, read) = channel();
        for id in [(0x1234, 0x5678), (VENDOR_SONY, 0x7fff)] {
            let reads = reads.clone();
            let otherwise = move |_, line: &Line| {
                line.tell(0, News::Joystick { twins: Twins::None });
                let _ = reads.send(());
            };
            reader.attach(Info { id, ..Info::default() }, || Ok(Silent), Some(Box::new(otherwise)));
            read.recv().unwrap();
        }
        let joysticks = told.take().iter().filter(|sent| sent.news == News::Joystick { twins: Twins::None }).count();
        assert_eq!(joysticks, 2);
    }

    /// A thread ends soon after nobody wants it, though its controller stays and says nothing.
    #[test]
    fn a_thread_ends_when_it_is_not_wanted() {
        let (reader, told, wanting) = Reader::new(Steam::default());
        let wait = |wanted: fn(&News) -> bool| while !told.take().iter().any(|sent| wanted(&sent.news)) {
            std::thread::sleep(Duration::from_millis(1));
        };
        reader.attach(Info { id: STADIA, ..Info::default() }, || Ok(Silent), None);
        wait(|news| matches!(news, News::Found { .. }));
        drop((reader, wanting));
        wait(|news| *news == News::Gone);
    }
}
