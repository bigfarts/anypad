//! Whose controllers may speak Xbox's protocols. Made from SDL 3.4.14's SDL_hidapijoystick.c by tools/import-sdl.py (LICENSE-SDL.txt): change it there.

/// The Xbox 360's.
pub static XBOX_360: &[u16] = &[
    0x0079, // GPD Win 2
    0x0351, // CRKD
    0x044f, // Thrustmaster
    0x045e, // Microsoft
    0x046d, // Logitech
    0x056e, // Elecom
    0x06a3, // Saitek
    0x0738, // Mad Catz
    0x07ff, // Mad Catz
    0x0e6f, // PDP
    0x0f0d, // Hori
    0x1038, // SteelSeries
    0x11c9, // Nacon
    0x1209, // Generic
    0x12ab, // Unknown
    0x1430, // RedOctane
    0x146b, // BigBen
    0x1532, // Razer
    0x15e4, // Numark
    0x162e, // Joytech
    0x1689, // Razer Onza
    0x1949, // Lab126, Inc.
    0x1bad, // Harmonix
    0x20d6, // PowerA
    0x24c6, // PowerA
    0x2c22, // Qanba
    0x2dc8, // 8BitDo
    0x3537, // GameSir
    0x3651, // CRKD
    0x37d7, // Flydigi
    0x3958, // Red Octane Games
    0x9886, // ASTRO Gaming
];

/// The Xbox One's.
pub static XBOX_ONE: &[u16] = &[
    0x0351, // CRKD
    0x03f0, // HP
    0x044f, // Thrustmaster
    0x045e, // Microsoft
    0x0738, // Mad Catz
    0x0b05, // ASUS
    0x0e6f, // PDP
    0x0f0d, // Hori
    0x10f5, // Turtle Beach
    0x1209, // Generic
    0x1532, // Razer
    0x20d6, // PowerA
    0x24c6, // PowerA
    0x294b, // Snakebyte
    0x2dc8, // 8BitDo
    0x2e24, // Hyperkin
    0x2e95, // SCUF
    0x3285, // Nacon
    0x3537, // GameSir
    0x3651, // CRKD
    0x366c, // ByoWave
    0x3958, // Red Octane Games
];
