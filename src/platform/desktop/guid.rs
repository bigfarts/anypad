//! A controller's id, as the mapping database has it.
//!
//! In bytes: the bus (2), a CRC-16 of its name (2), vendor (2), 0 (2), product (2), 0 (2), version (2), the driver
//! that read it (1: `h` for HIDAPI, `x` for XInput and so on) and a byte of that driver's own. Each pair is little
//! endian. One without a vendor holds its name from the fifth byte on instead.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Guid(pub [u8; 16]);

/// What a [`Guid`] says of its device; zeros where it says nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Info {
    pub vendor: u16,
    pub product: u16,
    pub version: u16,
    pub crc: u16,
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(super) mod bus {
    pub const USB: u16 = 0x03;
    pub const BLUETOOTH: u16 = 0x05;
}

impl Guid {
    pub fn new(bus: u16, ids: (u16, u16, u16), maker: Option<&str>, product: Option<&str>, driver: u8, data: u8) -> Guid {
        let (vendor, product_id, version) = ids;
        let name = product.unwrap_or_default();
        let crc = match maker.filter(|m| !m.is_empty() && !name.is_empty()) {
            Some(maker) => crc16(crc16(crc16(0, maker.as_bytes()), b" "), name.as_bytes()),
            None => crc16(0, name.as_bytes()),
        };
        let mut guid = Guid::default();
        guid.put(0, bus);
        guid.put(1, crc);
        if vendor != 0 {
            guid.put(2, vendor);
            guid.put(4, product_id);
            guid.put(6, version);
            guid.0[14] = driver;
            guid.0[15] = data;
        } else {
            let mut room = 12;
            if driver != 0 {
                room -= 2;
                guid.0[14] = driver;
                guid.0[15] = data;
            }
            // (The last byte of the room is a C string's end.)
            let name = &name.as_bytes()[..name.len().min(room - 1)];
            guid.0[4..4 + name.len()].copy_from_slice(name);
        }
        guid
    }

    /// One written out as its 32 hex digits.
    pub const fn hex(digits: u128) -> Guid {
        Guid(digits.to_be_bytes())
    }

    /// Read from hex digits, as SDL does: a digit that is none counts as 0.
    pub fn parse(text: &str) -> Guid {
        let digit = |b: u8| (b as char).to_digit(16).unwrap_or(0) as u8;
        let mut guid = Guid::default();
        for (byte, pair) in guid.0.iter_mut().zip(text.as_bytes().as_chunks::<2>().0) {
            *byte = digit(pair[0]) << 4 | digit(pair[1]);
        }
        guid
    }

    pub fn info(&self) -> Info {
        if self.get(0) >= 0x20 {
            return Info::default();
        }
        if self.get(3) != 0 || self.get(5) != 0 {
            return Info { crc: self.get(1), ..Info::default() };
        }
        Info { vendor: self.get(2), product: self.get(4), version: self.get(6), crc: self.get(1) }
    }

    /// The driver that read the device.
    pub fn driver(&self) -> u8 {
        self.0[14]
    }

    pub fn with_crc(mut self, crc: u16) -> Guid {
        self.put(1, crc);
        self
    }

    pub fn with_version(mut self, version: u16) -> Guid {
        self.put(6, version);
        self
    }

    fn get(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.0[at * 2], self.0[at * 2 + 1]])
    }

    fn put(&mut self, at: usize, value: u16) {
        self.0[at * 2..at * 2 + 2].copy_from_slice(&value.to_le_bytes());
    }
}

/// CRC-16/ARC, carried on from `crc`.
pub(super) fn crc16(crc: u16, data: &[u8]) -> u16 {
    data.iter().fold(crc, |crc, byte| {
        (0..8).fold(crc ^ u16::from(*byte), |crc, _| if crc & 1 != 0 { crc >> 1 ^ 0xa001 } else { crc >> 1 })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crc_is_arc() {
        assert_eq!(crc16(0, b"123456789"), 0xbb3d);
        assert_eq!(crc16(crc16(0, b"1234"), b"56789"), 0xbb3d, "carried on");
    }

    #[test]
    fn a_guid_says_what_it_was_made_of() {
        let guid = Guid::new(bus::USB, (0x054c, 0x0ce6, 0x0100), Some("Sony"), Some("DualSense"), b'h', 7);
        let crc = crc16(0, b"Sony DualSense");
        assert_eq!(guid.info(), Info { vendor: 0x054c, product: 0x0ce6, version: 0x0100, crc });
        assert_eq!((guid.driver(), guid.0[15]), (b'h', 7));
        assert_eq!(guid.with_crc(0), Guid::parse("030000004c050000e60c000000016807"));
    }

    #[test]
    fn one_without_a_vendor_holds_its_name() {
        let guid = Guid::new(bus::BLUETOOTH, (0, 5, 5), None, Some("A name too long for it"), 0, 0);
        assert_eq!(&guid.0[4..], b"A name too \0");
        assert_eq!(guid.info(), Info { crc: crc16(0, b"A name too long for it"), ..Info::default() });
    }
}
