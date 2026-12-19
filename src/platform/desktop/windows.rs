//! Windows's own part.

#[rustfmt::skip]
mod mappings;

/// Hand `reader` every HID device. (Not in yet: it finds none.)
pub(super) fn watch(_reader: super::hid::Reader) -> std::io::Result<()> {
    Ok(())
}
