// The targets by name: `#[cfg(web)]`, `#[cfg(ios)]`, `#[cfg(android)]`, `#[cfg(phone)]` (either) and
// `#[cfg(desktop)]` (Windows, macOS and Linux).
fn main() {
    cfg_aliases::cfg_aliases! {
        web: { target_arch = "wasm32" },
        ios: { target_os = "ios" },
        android: { target_os = "android" },
        phone: { any(ios, android) },
        desktop: { any(windows, target_os = "macos", target_os = "linux") },
    }
}
