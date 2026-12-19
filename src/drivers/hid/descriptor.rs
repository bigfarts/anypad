//! HID report descriptors, which say what a device's reports have. Only Linux hands them over.

/// A thing and its kind: a usage page and a usage of it.
pub type Usage = (u16, u16);

/// Where a report says one thing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Field {
    /// The report's number, or 0 if they have none.
    pub report: u8,
    pub usage: Usage,
    /// The bits it is in, from the first after the report's number.
    pub at: usize,
    pub bits: usize,
}

impl Field {
    /// What a report says there, if it has it. The report starts with its number, if they have any.
    pub fn of(&self, report: &[u8]) -> Option<u32> {
        let said = match self.report {
            0 => report,
            number => report.strip_prefix(&[number])?,
        };
        let bytes = said.get(self.at / 8..(self.at + self.bits).div_ceil(8))?;
        let all = bytes.iter().rev().fold(0, |all, byte| all << 8 | u64::from(*byte));
        Some((all >> (self.at % 8) & ((1 << self.bits) - 1)) as u32)
    }
}

/// A report no longer than this is read. (Linux takes none that is.)
const LONGEST: usize = 16384 * 8;

/// What each item is, by its kind, its number and how many bytes that is. One cut off ends them.
fn items(mut descriptor: &[u8]) -> impl Iterator<Item = (u8, u32, usize)> {
    std::iter::from_fn(move || {
        let (&first, mut rest) = descriptor.split_first()?;
        let mut length = [0, 1, 2, 4][usize::from(first & 3)];
        if first == 0xfe {
            // (A long one, of which there are none to know.)
            (length, rest) = (usize::from(*rest.first()?), rest.get(2..)?);
        }
        let (number, rest) = rest.split_at_checked(length)?;
        descriptor = rest;
        Some((first & 0xfc, number.iter().take(4).rev().fold(0, |all, byte| all << 8 | u32::from(*byte)), length))
    })
}

const INPUT: u8 = 0x80;
const OUTPUT: u8 = 0x90;
const FEATURE: u8 = 0xb0;
const COLLECTION: u8 = 0xa0;
const END_COLLECTION: u8 = 0xc0;
const USAGE_PAGE: u8 = 0x04;
const REPORT_SIZE: u8 = 0x74;
const REPORT_ID: u8 = 0x84;
const REPORT_COUNT: u8 = 0x94;
const PUSH: u8 = 0xa4;
const POP: u8 = 0xb4;
const USAGE: u8 = 0x08;
const USAGE_MINIMUM: u8 = 0x18;
const USAGE_MAXIMUM: u8 = 0x28;

/// What holds till it is said anew.
#[derive(Clone, Copy, Default)]
struct Global {
    page: u16,
    bits: usize,
    count: usize,
    report: u8,
}

/// Go over a descriptor, and tell of what the device is, by each collection that is in no other, and of every field of
/// its input reports.
fn read(descriptor: &[u8], mut is: impl FnMut(Usage), mut has: impl FnMut(Field)) {
    let (mut global, mut pushed, mut depth, mut at) = (Global::default(), Vec::new(), 0, 0);
    // What is said of the next collection or fields only: what they are, or from which to which.
    let (mut usages, mut range) = (Vec::new(), (0, 0));
    for (kind, number, length) in items(descriptor) {
        // (One of four bytes has its page in it.)
        let usage = |page| if length == 4 { ((number >> 16) as u16, number as u16) } else { (page, number as u16) };
        match kind {
            USAGE_PAGE => global.page = number as u16,
            REPORT_SIZE => global.bits = number as usize,
            REPORT_COUNT => global.count = number as usize,
            REPORT_ID => (global.report, at) = (number as u8, 0),
            PUSH => pushed.push(global),
            POP => global = pushed.pop().unwrap_or(global),
            USAGE => usages.push(usage(global.page)),
            USAGE_MINIMUM => range.0 = number as u16,
            USAGE_MAXIMUM => range.1 = number as u16,
            INPUT if global.bits > 0 => {
                for one in 0..global.count.min((LONGEST - at.min(LONGEST)) / global.bits) {
                    // (The last is what all that are left are.)
                    let usage = match usages.get(one).or(usages.last()) {
                        Some(usage) => Some(*usage),
                        None if range.0 > 0 && range.0 <= range.1 => Some((global.page, range.0 + one.min((range.1 - range.0).into()) as u16)),
                        // (Nothing, to fill it up.)
                        None => None,
                    };
                    if let Some(usage) = usage.filter(|_| global.bits <= 32) {
                        has(Field { report: global.report, usage, at, bits: global.bits });
                    }
                    at += global.bits;
                }
            }
            COLLECTION => {
                if let (0, Some(usage)) = (depth, usages.last()) {
                    is(*usage);
                }
                depth += 1;
            }
            END_COLLECTION => depth -= 1,
            _ => {}
        }
        if matches!(kind, INPUT | OUTPUT | FEATURE | COLLECTION | END_COLLECTION) {
            usages.clear();
            range = (0, 0);
        }
    }
}

/// What a device says it is. It may be several things.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn usages(descriptor: &[u8]) -> Vec<Usage> {
    let mut usages = Vec::new();
    read(descriptor, |usage| usages.push(usage), |_| {});
    usages
}

/// Every field of its input reports, in their order.
pub(super) fn fields(descriptor: &[u8]) -> Vec<Field> {
    let mut fields = Vec::new();
    read(descriptor, |_| {}, |field| fields.push(field));
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pad with a stick of two bytes each way, a hat of four bits, filled up, and three buttons; and a keyboard.
    const BOTH: [u8; 63] = [
        5, 1, 9, 5, 0xa1, 1, 0x85, 3, 0xa1, 0, 9, 0x30, 9, 0x31, 0x75, 16, 0x95, 2, 0x81, 2, 0xc0, 9, 0x39, 0x75, 4, 0x95, 1, 0x81, 2, 0x81, 3, 5, 9,
        0x19, 1, 0x29, 3, 0x75, 1, 0x95, 3, 0x81, 2, 0xb, 0x24, 2, 0xc, 0, 0x95, 1, 0x81, 2, 0xc0, 5, 1, 9, 6, 0xa1, 1, 0x75, 8, 0xc0, 0xfd,
    ];

    #[test]
    fn it_says_what_a_device_is_and_has() {
        assert_eq!(usages(&BOTH), [(1, 5), (1, 6)]);
        let field = |usage, at, bits| Field { report: 3, usage, at, bits };
        let fields = fields(&BOTH);
        assert_eq!(
            fields,
            [
                field((1, 0x30), 0, 16),
                field((1, 0x31), 16, 16),
                field((1, 0x39), 32, 4),
                field((9, 1), 40, 1),
                field((9, 2), 41, 1),
                field((9, 3), 42, 1),
                field((0xc, 0x224), 43, 1)
            ]
        );
        let says = |report: &[u8]| fields.iter().map(|field| field.of(report)).collect::<Vec<_>>();
        assert_eq!(says(&[3, 0x34, 0x12, 0xff, 0xff, 0xf8, 0b1010]), [0x1234, 0xffff, 8, 0, 1, 0, 1].map(Some));
        assert_eq!(says(&[3, 0x34, 0x12]), [Some(0x1234), None, None, None, None, None, None]);
        assert_eq!(says(&[4, 0x34, 0x12]), [None; 7]);
    }

    /// A device can say anything. None of it takes long, or goes wrong.
    #[test]
    fn nonsense_is_read_too() {
        fields(&[0x77, 1, 0, 0, 0, 0x97, 0xff, 0xff, 0xff, 0xff, 9, 1, 0x81, 2]);
        assert!(fields(&[0x77, 0xff, 0xff, 0xff, 0xff, 0x97, 0xff, 0xff, 0xff, 0xff, 9, 1, 0x81, 2]).is_empty());
        let mut state = 1_u32;
        for length in 0..2000 {
            let nonsense: Vec<u8> = (0..length % 80)
                .map(|_| {
                    state = state.wrapping_mul(0x0019_660d).wrapping_add(0x3c6e_f35f);
                    (state >> 24) as u8
                })
                .collect();
            for field in fields(&nonsense) {
                let _ = field.of(&nonsense);
            }
        }
    }
}
