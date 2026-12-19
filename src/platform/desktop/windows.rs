//! Windows's own part.

#[rustfmt::skip]
mod mappings;

/// Hand `reader` every HID device. (Not in yet: it finds none.)
pub(super) fn watch(_reader: std::sync::Arc<super::reader::Reader>) -> std::io::Result<()> {
    Ok(())
}
