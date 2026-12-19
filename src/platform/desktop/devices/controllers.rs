//! The controllers known, in order. Made from SDL 3.4.14's controller_list.h by tools/import-sdl.py (LICENSE-SDL.txt): change it there.

use crate::platform::desktop::devices::{Kind::{self, *}, UsbId};

pub static CONTROLLERS: &[(UsbId, Kind, Option<&str>)] = &[
    ((0x0000, 0x11fb), Unknown, None), // Streaming mobile touch virtual controls
    ((0x0000, 0x6686), XboxOne, None), // Unknown Controller
    ((0x0079, 0x0006), Unknown, None), // DragonRise Generic USB PCB, sometimes configured as a PC Twin Shock Controller - looks like a DS3 but the face buttons are 1-4 instead of symbols
    ((0x0079, 0x181a), Ps3, None), // Venom Arcade Stick
    ((0x0079, 0x181b), Ps4, None), // Venom Arcade Stick - XXX:this may not work and may need to be called a ps3 controller
    ((0x0079, 0x1832), Xbox360, None), // Unknown Controller
    ((0x0079, 0x1874), Xbox360, None), // Unknown Controller
    ((0x0079, 0x187c), Xbox360, None), // Unknown Controller
    ((0x0079, 0x187f), Xbox360, None), // Unknown Controller
    ((0x0079, 0x1883), Xbox360, None), // Unknown Controller
    ((0x0079, 0x188e), Xbox360, None), // Unknown Controller
    ((0x0079, 0x189c), Xbox360, None), // Unknown Controller
    ((0x0079, 0x18a1), XboxOne, None), // Unknown Controller
    ((0x0079, 0x18c2), XboxOne, None), // Unknown Controller
    ((0x0079, 0x18c8), XboxOne, None), // Unknown Controller
    ((0x0079, 0x18cf), XboxOne, None), // Unknown Controller
    ((0x0079, 0x18d3), Xbox360, None), // Unknown Controller
    ((0x0079, 0x18d4), Xbox360, None), // GPD Win 2 X-Box Controller
    ((0x03eb, 0xff01), Xbox360, None), // Unknown Controller
    ((0x03eb, 0xff02), Xbox360, None), // Wooting Two
    ((0x03f0, 0x0495), XboxOne, None), // HP HyperX Clutch Gladiate
    ((0x044f, 0xb315), Ps3, None), // Firestorm Dual Analog 3
    ((0x044f, 0xb326), Xbox360, None), // Thrustmaster Gamepad GP XID
    ((0x044f, 0xd007), Ps3, None), // Thrustmaster wireless 3-1
    ((0x044f, 0xd00e), Ps4, None), // Thrustmaster Eswap Pro - No gyro and lightbar doesn't change color. Works otherwise
    ((0x044f, 0xd012), XboxOne, None), // ThrustMaster eSwap PRO Controller Xbox
    ((0x045e, 0x028e), Xbox360, Some("Xbox 360 Controller")), // Microsoft Xbox 360 Wired Controller
    ((0x045e, 0x028f), Xbox360, Some("Xbox 360 Controller")), // Microsoft Xbox 360 Play and Charge Cable
    ((0x045e, 0x0291), Xbox360, Some("Xbox 360 Wireless Controller")), // X-box 360 Wireless Receiver (third party knockoff)
    ((0x045e, 0x02a0), Xbox360, None), // Microsoft Xbox 360 Big Button IR
    ((0x045e, 0x02a1), Xbox360, Some("Xbox 360 Wireless Controller")), // Microsoft Xbox 360 Wireless Controller with XUSB driver on Windows
    ((0x045e, 0x02a2), Xbox360, None), // Unknown Controller - Microsoft VID
    ((0x045e, 0x02a9), Xbox360, Some("Xbox 360 Wireless Controller")), // X-box 360 Wireless Receiver (third party knockoff)
    ((0x045e, 0x02d1), XboxOne, Some("Xbox One Controller")), // Microsoft Xbox One Controller
    ((0x045e, 0x02dd), XboxOne, Some("Xbox One Controller")), // Microsoft Xbox One Controller (Firmware 2015)
    ((0x045e, 0x02e0), XboxOne, Some("Xbox One S Controller")), // Microsoft Xbox One S Controller (Bluetooth)
    ((0x045e, 0x02e3), XboxOne, Some("Xbox One Elite Controller")), // Microsoft Xbox One Elite Controller
    ((0x045e, 0x02ea), XboxOne, Some("Xbox One S Controller")), // Microsoft Xbox One S Controller
    ((0x045e, 0x02fd), XboxOne, Some("Xbox One S Controller")), // Microsoft Xbox One S Controller (Bluetooth)
    ((0x045e, 0x02ff), XboxOne, Some("Xbox One Controller")), // Microsoft Xbox One Controller with XBOXGIP driver on Windows
    ((0x045e, 0x0719), Xbox360, Some("Xbox 360 Wireless Controller")), // Microsoft Xbox 360 Wireless Receiver
    ((0x045e, 0x0867), XboxOne, None), // Unknown Controller
    ((0x045e, 0x0b00), XboxOne, Some("Xbox One Elite 2 Controller")), // Microsoft Xbox One Elite Series 2 Controller
    ((0x045e, 0x0b05), XboxOne, Some("Xbox One Elite 2 Controller")), // Microsoft Xbox One Elite Series 2 Controller (Bluetooth)
    ((0x045e, 0x0b0a), XboxOne, Some("Xbox Adaptive Controller")), // Microsoft Xbox Adaptive Controller
    ((0x045e, 0x0b0c), XboxOne, Some("Xbox Adaptive Controller")), // Microsoft Xbox Adaptive Controller (Bluetooth)
    ((0x045e, 0x0b12), XboxOne, Some("Xbox Series X Controller")), // Microsoft Xbox Series X Controller
    ((0x045e, 0x0b13), XboxOne, Some("Xbox Series X Controller")), // Microsoft Xbox Series X Controller (BLE)
    ((0x045e, 0x0b20), XboxOne, Some("Xbox One S Controller")), // Microsoft Xbox One S Controller (BLE)
    ((0x045e, 0x0b21), XboxOne, Some("Xbox Adaptive Controller")), // Microsoft Xbox Adaptive Controller (BLE)
    ((0x045e, 0x0b22), XboxOne, Some("Xbox One Elite 2 Controller")), // Microsoft Xbox One Elite Series 2 Controller (BLE)
    ((0x046d, 0x0000), XboxOne, None), // Unknown Controller
    ((0x046d, 0x0291), Xbox360, None), // logitech xinput
    ((0x046d, 0x0301), Xbox360, None), // logitech xinput
    ((0x046d, 0x0401), Xbox360, None), // logitech xinput
    ((0x046d, 0x1000), Xbox360, None), // Unknown Controller
    ((0x046d, 0x1004), XboxOne, None), // Unknown Controller
    ((0x046d, 0x1007), XboxOne, None), // Unknown Controller
    ((0x046d, 0x1008), XboxOne, None), // Unknown Controller
    ((0x046d, 0xc21d), Xbox360, None), // Logitech Gamepad F310
    ((0x046d, 0xc21e), Xbox360, None), // Logitech Gamepad F510
    ((0x046d, 0xc21f), Xbox360, None), // Logitech Gamepad F710
    ((0x046d, 0xc242), Xbox360, None), // Logitech Chillstream Controller
    ((0x046d, 0xc261), Xbox360, None), // logitech xinput
    ((0x046d, 0xcaa3), Xbox360, None), // logitech xinput
    ((0x046d, 0xcad1), Ps3, None), // Logitech Chillstream
    ((0x046d, 0xf301), XboxOne, None), // Unknown Controller
    ((0x054c, 0x0268), Ps3, None), // Sony PS3 Controller
    ((0x054c, 0x05c4), Ps4, None), // Sony PS4 Controller
    ((0x054c, 0x05c5), Ps4, None), // STRIKEPAD PS4 Grip Add-on
    ((0x054c, 0x09cc), Ps4, None), // Sony PS4 Slim Controller
    ((0x054c, 0x0ba0), Ps4, None), // Sony PS4 Controller (Wireless dongle)
    ((0x054c, 0x0ce6), Ps5, None), // Sony DualSense Controller
    ((0x054c, 0x0df2), Ps5, None), // Sony DualSense Edge Controller
    ((0x054c, 0x0e5f), Ps5, None), // Access Controller for PS5
    ((0x056e, 0x2004), Xbox360, None), // Elecom JC-U3613M
    ((0x056e, 0x200f), Ps3, None), // From SDL
    ((0x056e, 0x2012), Xbox360, None), // Unknown Controller
    ((0x056e, 0x2013), Ps3, None), // JC-U4113SBK
    ((0x057e, 0x2006), Unknown, None), // Nintendo Switch Joy-Con (Left)
    ((0x057e, 0x2007), Unknown, None), // Nintendo Switch Joy-Con (Right)
    ((0x057e, 0x2008), Unknown, None), // Nintendo Switch Joy-Con (Left+Right Combined)
    ((0x057e, 0x2009), SwitchPro, None), // Nintendo Switch Pro Controller
    ((0x057e, 0x2066), Unknown, None), // Nintendo Switch 2 Joy-Con (Right)
    ((0x057e, 0x2067), Unknown, None), // Nintendo Switch 2 Joy-Con (Left)
    ((0x057e, 0x2068), Unknown, None), // Nintendo Switch 2 Joy-Con (Left+Right Combined)
    ((0x057e, 0x2069), SwitchPro, None), // Nintendo Switch 2 Pro Controller
    ((0x05ac, 0x0001), Unknown, None), // MFI Extended Gamepad (generic entry for iOS/tvOS)
    ((0x05ac, 0x0002), Unknown, None), // MFI Standard Gamepad (generic entry for iOS/tvOS)
    ((0x05b8, 0x1004), Ps3, None), // From SDL
    ((0x05b8, 0x1006), Ps3, None), // JC-U3412SBK
    ((0x06a3, 0xf622), Ps3, None), // Cyborg V3
    ((0x0738, 0x02a0), XboxOne, None), // Unknown Controller
    ((0x0738, 0x3180), Ps3, None), // Mad Catz Alpha PS3 mode
    ((0x0738, 0x3250), Ps3, None), // madcats fightpad pro ps3
    ((0x0738, 0x3481), Ps3, None), // Mad Catz FightStick TE 2+ PS3
    ((0x0738, 0x4716), Xbox360, None), // Mad Catz Wired Xbox 360 Controller
    ((0x0738, 0x4718), Xbox360, None), // Mad Catz Street Fighter IV FightStick SE
    ((0x0738, 0x4726), Xbox360, None), // Mad Catz Xbox 360 Controller
    ((0x0738, 0x4728), Xbox360, None), // Mad Catz Street Fighter IV FightPad
    ((0x0738, 0x4736), Xbox360, None), // Mad Catz MicroCon Gamepad
    ((0x0738, 0x4738), Xbox360, None), // Mad Catz Wired Xbox 360 Controller (SFIV)
    ((0x0738, 0x4740), Xbox360, None), // Mad Catz Beat Pad
    ((0x0738, 0x4a01), XboxOne, None), // Mad Catz FightStick TE 2
    ((0x0738, 0x7263), XboxOne, None), // Unknown Controller
    ((0x0738, 0x8180), Ps3, None), // Mad Catz Alpha PS4 mode (no touchpad on device)
    ((0x0738, 0x8250), Ps4, None), // Mad Catz FightPad Pro PS4
    ((0x0738, 0x8384), Ps4, None), // Mad Catz FightStick TE S+ PS4
    ((0x0738, 0x8480), Ps4, None), // Mad Catz FightStick TE 2 PS4
    ((0x0738, 0x8481), Ps4, None), // Mad Catz FightStick TE 2+ PS4
    ((0x0738, 0x8838), Ps3, None), // Madcatz Fightstick Pro
    ((0x0738, 0xb726), Xbox360, None), // Mad Catz Xbox controller - MW2
    ((0x0738, 0xb738), XboxOne, None), // Unknown Controller
    ((0x0738, 0xbeef), Xbox360, None), // Mad Catz JOYTECH NEO SE Advanced GamePad
    ((0x0738, 0xcb02), Xbox360, None), // Saitek Cyborg Rumble Pad - PC/Xbox 360
    ((0x0738, 0xcb03), Xbox360, None), // Saitek P3200 Rumble Pad - PC/Xbox 360
    ((0x0738, 0xcb29), XboxOne, None), // Unknown Controller
    ((0x0738, 0xf401), XboxOne, None), // Unknown Controller
    ((0x0738, 0xf738), Xbox360, None), // Super SFIV FightStick TE S
    ((0x0810, 0x0001), Ps3, None), // actually ps2 - maybe break out later
    ((0x0810, 0x0003), Ps3, None), // actually ps2 - maybe break out later
    ((0x0925, 0x0005), Ps3, None), // Sony PS3 Controller
    ((0x0925, 0x8866), Ps3, None), // PS2 maybe break out later
    ((0x0925, 0x8888), Ps3, None), // Actually ps2 -maybe break out later Lakeview Research WiseGroup Ltd, MP-8866 Dual Joypad
    ((0x0955, 0x7210), Xbox360, None), // Nvidia Shield local controller
    ((0x0955, 0xb400), Xbox360, None), // NVIDIA Shield streaming controller
    ((0x0b05, 0x1b4c), Xbox360, None), // ASUS ROG Ally X built-in controller
    ((0x0c12, 0x0e10), Ps4, None), // Armor Armor 3 Pad PS4
    ((0x0c12, 0x0e13), Ps4, None), // ZEROPLUS P4 Wired Gamepad
    ((0x0c12, 0x0e15), Ps4, None), // Game:Pad 4
    ((0x0c12, 0x0e17), XboxOne, None), // Unknown Controller
    ((0x0c12, 0x0e1c), XboxOne, None), // Unknown Controller
    ((0x0c12, 0x0e20), Ps4, None), // Brook Mars Controller - needs FW update to show up as Ps4 controller on PC. Has Gyro but touchpad is a single button.
    ((0x0c12, 0x0e22), XboxOne, None), // Unknown Controller
    ((0x0c12, 0x0e30), XboxOne, None), // Unknown Controller
    ((0x0c12, 0x0ef6), Ps4, None), // Hitbox Arcade Stick
    ((0x0c12, 0x0ef8), Xbox360, None), // Homemade fightstick based on brook pcb (with XInput driver??)
    ((0x0c12, 0x1cf6), Ps4, None), // EMIO PS4 Elite Controller
    ((0x0c12, 0x1e10), Ps4, None), // P4 Wired Gamepad generic knock off - lightbar but not trackpad or gyro
    ((0x0c12, 0x2e18), Ps4, None), // ZEROPLUS P4 Wired Gamepad
    ((0x0d62, 0x9a1a), XboxOne, None), // Unknown Controller
    ((0x0d62, 0x9a1b), XboxOne, None), // Unknown Controller
    ((0x0e00, 0x0e00), XboxOne, None), // Unknown Controller
    ((0x0e6f, 0x0105), Xbox360, None), // HSM3 Xbox360 dancepad
    ((0x0e6f, 0x0109), Ps3, None), // PDP Versus Fighting Pad
    ((0x0e6f, 0x0113), Xbox360, Some("PDP Xbox 360 Afterglow")), // PDP Afterglow Gamepad for Xbox 360
    ((0x0e6f, 0x011e), Ps3, None), // Rock Candy PS4
    ((0x0e6f, 0x011f), Xbox360, Some("PDP Xbox 360 Rock Candy")), // PDP Rock Candy Gamepad for Xbox 360
    ((0x0e6f, 0x0125), Xbox360, Some("PDP INJUSTICE FightStick")), // PDP INJUSTICE FightStick for Xbox 360
    ((0x0e6f, 0x0127), Xbox360, Some("PDP INJUSTICE FightPad")), // PDP INJUSTICE FightPad for Xbox 360
    ((0x0e6f, 0x0128), Ps3, None), // Rock Candy PS3
    ((0x0e6f, 0x012a), XboxOne, None), // Unknown Controller
    ((0x0e6f, 0x0131), Xbox360, Some("PDP EA Soccer Controller")), // PDP EA Soccer Gamepad
    ((0x0e6f, 0x0133), Xbox360, Some("PDP Battlefield 4 Controller")), // PDP Battlefield 4 Gamepad
    ((0x0e6f, 0x0139), XboxOne, Some("PDP Xbox One Afterglow")), // PDP Afterglow Wired Controller for Xbox One
    ((0x0e6f, 0x013a), XboxOne, None), // PDP Xbox One Controller (unlisted)
    ((0x0e6f, 0x013b), XboxOne, Some("PDP Xbox One Face-Off Controller")), // PDP Face-Off Gamepad for Xbox One
    ((0x0e6f, 0x0143), Xbox360, Some("PDP MK X Fight Stick")), // PDP MK X Fight Stick for Xbox 360
    ((0x0e6f, 0x0145), XboxOne, Some("PDP MK X Fight Pad")), // PDP MK X Fight Pad for Xbox One
    ((0x0e6f, 0x0146), XboxOne, Some("PDP Xbox One Rock Candy")), // PDP Rock Candy Wired Controller for Xbox One
    ((0x0e6f, 0x0147), Xbox360, Some("PDP Xbox 360 Marvel Controller")), // PDP Marvel Controller for Xbox 360
    ((0x0e6f, 0x0152), XboxOne, None), // Unknown Controller
    ((0x0e6f, 0x0159), Xbox360, None), // Unknown Controller
    ((0x0e6f, 0x015b), XboxOne, Some("PDP Fallout 4 Vault Boy Controller")), // PDP Fallout 4 Vault Boy Wired Controller for Xbox One
    ((0x0e6f, 0x015c), XboxOne, Some("PDP Xbox One @Play Controller")), // PDP @Play Wired Controller for Xbox One
    ((0x0e6f, 0x015d), XboxOne, Some("PDP Mirror's Edge Controller")), // PDP Mirror's Edge Wired Controller for Xbox One
    ((0x0e6f, 0x015f), XboxOne, Some("PDP Metallic Controller")), // PDP Metallic Wired Controller for Xbox One
    ((0x0e6f, 0x0160), XboxOne, Some("PDP NFL Face-Off Controller")), // PDP NFL Official Face-Off Wired Controller for Xbox One
    ((0x0e6f, 0x0161), XboxOne, Some("PDP Xbox One Camo")), // PDP Camo Wired Controller for Xbox One
    ((0x0e6f, 0x0162), XboxOne, Some("PDP Xbox One Controller")), // PDP Wired Controller for Xbox One
    ((0x0e6f, 0x0163), XboxOne, Some("PDP Deliverer of Truth")), // PDP Legendary Collection: Deliverer of Truth
    ((0x0e6f, 0x0164), XboxOne, Some("PDP Battlefield 1 Controller")), // PDP Battlefield 1 Official Wired Controller for Xbox One
    ((0x0e6f, 0x0165), XboxOne, Some("PDP Titanfall 2 Controller")), // PDP Titanfall 2 Official Wired Controller for Xbox One
    ((0x0e6f, 0x0166), XboxOne, Some("PDP Mass Effect: Andromeda Controller")), // PDP Mass Effect: Andromeda Official Wired Controller for Xbox One
    ((0x0e6f, 0x0167), XboxOne, Some("PDP Halo Wars 2 Face-Off Controller")), // PDP Halo Wars 2 Official Face-Off Wired Controller for Xbox One
    ((0x0e6f, 0x0180), SwitchInputOnly, None), // PDP Faceoff Wired Pro Controller for Nintendo Switch
    ((0x0e6f, 0x0181), SwitchInputOnly, None), // PDP Faceoff Deluxe Wired Pro Controller for Nintendo Switch
    ((0x0e6f, 0x0184), SwitchInputOnly, None), // PDP Faceoff Wired Deluxe+ Audio Controller
    ((0x0e6f, 0x0185), SwitchInputOnly, None), // PDP Wired Fight Pad Pro for Nintendo Switch
    ((0x0e6f, 0x0186), SwitchPro, None), // PDP Afterglow Wireless Switch Controller - working gyro. USB is for charging only. Many later "Wireless" line devices w/ gyro also use this vid/pid
    ((0x0e6f, 0x0187), SwitchInputOnly, None), // PDP Rockcandy Wired Controller
    ((0x0e6f, 0x0188), SwitchInputOnly, None), // PDP Afterglow Wired Deluxe+ Audio Controller
    ((0x0e6f, 0x018b), SwitchPro, None), // PDP Afterglow Wave Wireless Controller for Switch
    ((0x0e6f, 0x018c), SwitchPro, Some("PDP REALMz Wireless Controller")), // PDP REALMz Wireless Controller for Switch
    ((0x0e6f, 0x0201), Xbox360, Some("PDP Xbox 360 Controller")), // PDP Gamepad for Xbox 360
    ((0x0e6f, 0x0203), Ps4, None), // Victrix Pro FS (PS4 peripheral but no trackpad/lightbar)
    ((0x0e6f, 0x0205), XboxOne, Some("PDP Victrix Pro Fight Stick")), // PDP Victrix Pro Fight Stick
    ((0x0e6f, 0x0206), XboxOne, Some("PDP Mortal Kombat Controller")), // PDP Mortal Kombat 25 Anniversary Edition Stick (Xbox One)
    ((0x0e6f, 0x0207), Ps4, None), // Victrix Pro FS V2 w/ Touchpad for PS4
    ((0x0e6f, 0x0209), Ps5, None), // Victrix Pro FS PS4/PS5 (PS5 mode)
    ((0x0e6f, 0x020a), Ps4, None), // Victrix Pro FS PS4/PS5 (PS4 mode)
    ((0x0e6f, 0x0213), Xbox360, Some("PDP Xbox 360 Afterglow")), // PDP Afterglow Gamepad for Xbox 360
    ((0x0e6f, 0x0214), Ps3, None), // afterglow ps3
    ((0x0e6f, 0x021f), Xbox360, Some("PDP Xbox 360 Rock Candy")), // PDP Rock Candy Gamepad for Xbox 360
    ((0x0e6f, 0x0246), XboxOne, Some("PDP Xbox One Rock Candy")), // PDP Rock Candy Wired Controller for Xbox One
    ((0x0e6f, 0x0261), XboxOne, Some("PDP Xbox One Camo")), // PDP Camo Wired Controller
    ((0x0e6f, 0x0262), XboxOne, Some("PDP Xbox One Controller")), // PDP Wired Controller
    ((0x0e6f, 0x02a0), XboxOne, Some("PDP Xbox One Midnight Blue")), // PDP Wired Controller for Xbox One - Midnight Blue
    ((0x0e6f, 0x02a1), XboxOne, Some("PDP Xbox One Verdant Green")), // PDP Wired Controller for Xbox One - Verdant Green
    ((0x0e6f, 0x02a2), XboxOne, Some("PDP Xbox One Crimson Red")), // PDP Wired Controller for Xbox One - Crimson Red
    ((0x0e6f, 0x02a3), XboxOne, Some("PDP Xbox One Arctic White")), // PDP Wired Controller for Xbox One - Arctic White
    ((0x0e6f, 0x02a4), XboxOne, Some("PDP Xbox One Phantom Black")), // PDP Wired Controller for Xbox One - Stealth Series | Phantom Black
    ((0x0e6f, 0x02a5), XboxOne, Some("PDP Xbox One Ghost White")), // PDP Wired Controller for Xbox One - Stealth Series | Ghost White
    ((0x0e6f, 0x02a6), XboxOne, Some("PDP Xbox One Revenant Blue")), // PDP Wired Controller for Xbox One - Stealth Series | Revenant Blue
    ((0x0e6f, 0x02a7), XboxOne, Some("PDP Xbox One Raven Black")), // PDP Wired Controller for Xbox One - Raven Black
    ((0x0e6f, 0x02a8), XboxOne, Some("PDP Xbox One Arctic White")), // PDP Wired Controller for Xbox One - Arctic White
    ((0x0e6f, 0x02a9), XboxOne, Some("PDP Xbox One Midnight Blue")), // PDP Wired Controller for Xbox One - Midnight Blue
    ((0x0e6f, 0x02aa), XboxOne, Some("PDP Xbox One Verdant Green")), // PDP Wired Controller for Xbox One - Verdant Green
    ((0x0e6f, 0x02ab), XboxOne, Some("PDP Xbox One Crimson Red")), // PDP Wired Controller for Xbox One - Crimson Red
    ((0x0e6f, 0x02ac), XboxOne, Some("PDP Xbox One Ember Orange")), // PDP Wired Controller for Xbox One - Ember Orange
    ((0x0e6f, 0x02ad), XboxOne, Some("PDP Xbox One Phantom Black")), // PDP Wired Controller for Xbox One - Stealth Series | Phantom Black
    ((0x0e6f, 0x02ae), XboxOne, Some("PDP Xbox One Ghost White")), // PDP Wired Controller for Xbox One - Stealth Series | Ghost White
    ((0x0e6f, 0x02af), XboxOne, Some("PDP Xbox One Revenant Blue")), // PDP Wired Controller for Xbox One - Stealth Series | Revenant Blue
    ((0x0e6f, 0x02b0), XboxOne, Some("PDP Xbox One Raven Black")), // PDP Wired Controller for Xbox One - Raven Black
    ((0x0e6f, 0x02b1), XboxOne, Some("PDP Xbox One Arctic White")), // PDP Wired Controller for Xbox One - Arctic White
    ((0x0e6f, 0x02b2), XboxOne, None), // Unknown Controller
    ((0x0e6f, 0x02b3), XboxOne, Some("PDP Xbox One Afterglow")), // PDP Afterglow Prismatic Wired Controller
    ((0x0e6f, 0x02b5), XboxOne, Some("PDP Xbox One GAMEware Controller")), // PDP GAMEware Wired Controller Xbox One
    ((0x0e6f, 0x02b6), XboxOne, None), // PDP One-Handed Joystick Adaptive Controller
    ((0x0e6f, 0x02b8), XboxOne, None), // Unknown Controller
    ((0x0e6f, 0x02bd), XboxOne, Some("PDP Xbox One Royal Purple")), // PDP Wired Controller for Xbox One - Royal Purple
    ((0x0e6f, 0x02be), XboxOne, Some("PDP Xbox One Raven Black")), // PDP Deluxe Wired Controller for Xbox One - Raven Black
    ((0x0e6f, 0x02bf), XboxOne, Some("PDP Xbox One Midnight Blue")), // PDP Deluxe Wired Controller for Xbox One - Midnight Blue
    ((0x0e6f, 0x02c0), XboxOne, Some("PDP Xbox One Phantom Black")), // PDP Deluxe Wired Controller for Xbox One - Stealth Series | Phantom Black
    ((0x0e6f, 0x02c1), XboxOne, Some("PDP Xbox One Ghost White")), // PDP Deluxe Wired Controller for Xbox One - Stealth Series | Ghost White
    ((0x0e6f, 0x02c2), XboxOne, Some("PDP Xbox One Revenant Blue")), // PDP Deluxe Wired Controller for Xbox One - Stealth Series | Revenant Blue
    ((0x0e6f, 0x02c3), XboxOne, Some("PDP Xbox One Verdant Green")), // PDP Deluxe Wired Controller for Xbox One - Verdant Green
    ((0x0e6f, 0x02c4), XboxOne, Some("PDP Xbox One Ember Orange")), // PDP Deluxe Wired Controller for Xbox One - Ember Orange
    ((0x0e6f, 0x02c5), XboxOne, Some("PDP Xbox One Royal Purple")), // PDP Deluxe Wired Controller for Xbox One - Royal Purple
    ((0x0e6f, 0x02c6), XboxOne, Some("PDP Xbox One Crimson Red")), // PDP Deluxe Wired Controller for Xbox One - Crimson Red
    ((0x0e6f, 0x02c7), XboxOne, Some("PDP Xbox One Arctic White")), // PDP Deluxe Wired Controller for Xbox One - Arctic White
    ((0x0e6f, 0x02c8), XboxOne, Some("PDP Kingdom Hearts Controller")), // PDP Kingdom Hearts Wired Controller
    ((0x0e6f, 0x02c9), XboxOne, Some("PDP Xbox One Phantasm Red")), // PDP Deluxe Wired Controller for Xbox One - Stealth Series | Phantasm Red
    ((0x0e6f, 0x02ca), XboxOne, Some("PDP Xbox One Specter Violet")), // PDP Deluxe Wired Controller for Xbox One - Stealth Series | Specter Violet
    ((0x0e6f, 0x02cb), XboxOne, Some("PDP Xbox One Specter Violet")), // PDP Wired Controller for Xbox One - Stealth Series | Specter Violet
    ((0x0e6f, 0x02cd), XboxOne, Some("PDP Xbox One Blu-merang")), // PDP Rock Candy Wired Controller for Xbox One - Blu-merang
    ((0x0e6f, 0x02ce), XboxOne, Some("PDP Xbox One Cranblast")), // PDP Rock Candy Wired Controller for Xbox One - Cranblast
    ((0x0e6f, 0x02cf), XboxOne, Some("PDP Xbox One Aqualime")), // PDP Rock Candy Wired Controller for Xbox One - Aqualime
    ((0x0e6f, 0x02d5), XboxOne, Some("PDP Xbox One Red Camo")), // PDP Wired Controller for Xbox One - Red Camo
    ((0x0e6f, 0x02d6), XboxOne, Some("Victrix Gambit Tournament Controller")), // Victrix Gambit Tournament Controller
    ((0x0e6f, 0x02d9), XboxOne, Some("PDP Xbox Series X Midnight Blue")), // PDP Xbox Series X Midnight Blue
    ((0x0e6f, 0x02da), XboxOne, Some("PDP Xbox Series X Afterglow")), // PDP Xbox Series X Afterglow
    ((0x0e6f, 0x0301), Xbox360, Some("PDP Xbox 360 Controller")), // PDP Gamepad for Xbox 360
    ((0x0e6f, 0x0313), Xbox360, Some("PDP Xbox 360 Afterglow")), // PDP Afterglow Gamepad for Xbox 360
    ((0x0e6f, 0x0314), Xbox360, Some("PDP Xbox 360 Afterglow")), // PDP Afterglow Gamepad for Xbox 360
    ((0x0e6f, 0x0346), XboxOne, Some("PDP Xbox One RC Gamepad")), // PDP RC Gamepad for Xbox One
    ((0x0e6f, 0x0401), Xbox360, Some("PDP Xbox 360 Controller")), // PDP Gamepad for Xbox 360
    ((0x0e6f, 0x0413), Xbox360, None), // PDP Afterglow AX.1 (unlisted)
    ((0x0e6f, 0x0446), XboxOne, Some("PDP Xbox One RC Gamepad")), // PDP RC Gamepad for Xbox One
    ((0x0e6f, 0x0501), Xbox360, None), // PDP Xbox 360 Controller (unlisted)
    ((0x0e6f, 0x1314), Ps3, None), // PDP Afterglow Wireless PS3 controller
    ((0x0e6f, 0x1414), Xbox360, None), // Unknown Controller
    ((0x0e6f, 0x6302), Ps3, None), // From SDL
    ((0x0e6f, 0xf501), XboxOne, None), // Unknown Controller
    ((0x0e6f, 0xf900), Xbox360, None), // PDP Afterglow AX.1 (unlisted)
    ((0x0e8f, 0x0008), Ps3, None), // Green Asia
    ((0x0e8f, 0x3075), Ps3, None), // SpeedLink Strike FX
    ((0x0e8f, 0x310d), Ps3, None), // From SDL
    ((0x0f0d, 0x0009), Ps3, None), // HORI BDA GP1
    ((0x0f0d, 0x000a), Xbox360, None), // Hori Co. DOA4 FightStick
    ((0x0f0d, 0x000c), Xbox360, None), // Hori PadEX Turbo
    ((0x0f0d, 0x000d), Xbox360, None), // Hori Fighting Stick EX2
    ((0x0f0d, 0x0016), Xbox360, None), // Hori Real Arcade Pro.EX
    ((0x0f0d, 0x001b), Xbox360, None), // Hori Real Arcade Pro VX
    ((0x0f0d, 0x004d), Ps3, None), // Horipad 3
    ((0x0f0d, 0x0055), Ps4, None), // HORIPAD 4 FPS
    ((0x0f0d, 0x005e), Ps4, None), // HORI Fighting Commander 4 PS4
    ((0x0f0d, 0x005f), Ps3, None), // HORI Fighting Commander 4 PS3
    ((0x0f0d, 0x0063), XboxOne, None), // Hori Real Arcade Pro Hayabusa (USA) Xbox One
    ((0x0f0d, 0x0066), Ps4, None), // HORIPAD 4 FPS Plus
    ((0x0f0d, 0x0067), XboxOne, None), // HORIPAD ONE
    ((0x0f0d, 0x006a), Ps3, None), // Real Arcade Pro 4
    ((0x0f0d, 0x006d), Xbox360, None), // Unknown Controller
    ((0x0f0d, 0x006e), Ps3, None), // HORI horipad4 ps3
    ((0x0f0d, 0x0078), XboxOne, None), // Hori Real Arcade Pro V Kai Xbox One
    ((0x0f0d, 0x0084), Ps4, None), // HORI Fighting Commander PS4
    ((0x0f0d, 0x0085), Ps3, None), // HORI Fighting Commander PS3
    ((0x0f0d, 0x0086), Ps3, None), // HORI Fighting Commander PC (Uses the Xbox 360 protocol, but has PS3 buttons)
    ((0x0f0d, 0x0087), Ps4, None), // HORI Fighting Stick mini 4
    ((0x0f0d, 0x0088), Ps3, None), // HORI Fighting Stick mini 4
    ((0x0f0d, 0x008a), Ps4, None), // HORI Real Arcade Pro 4
    ((0x0f0d, 0x008c), Xbox360, None), // Hori Real Arcade Pro 4
    ((0x0f0d, 0x0092), SwitchInputOnly, None), // HORI Pokken Tournament DX Pro Pad
    ((0x0f0d, 0x0097), XboxOne, None), // Unknown Controller
    ((0x0f0d, 0x009c), Ps4, None), // HORI TAC PRO mousething
    ((0x0f0d, 0x00a0), Ps4, None), // HORI TAC4 mousething
    ((0x0f0d, 0x00a4), Xbox360, None), // Unknown Controller
    ((0x0f0d, 0x00aa), SwitchInputOnly, None), // HORI Real Arcade Pro V Hayabusa in Switch Mode
    ((0x0f0d, 0x00ae), Xbox360, None), // Unknown Controller
    ((0x0f0d, 0x00b1), Xbox360, None), // Unknown Controller
    ((0x0f0d, 0x00ba), XboxOne, None), // Unknown Controller
    ((0x0f0d, 0x00c0), XboxOne, None), // Unknown Controller
    ((0x0f0d, 0x00c1), SwitchInputOnly, None), // HORIPAD for Nintendo Switch
    ((0x0f0d, 0x00c5), XboxOne, None), // HORI Fighting Commander
    ((0x0f0d, 0x00d8), XboxOne, None), // Unknown Controller
    ((0x0f0d, 0x00db), Xbox360, Some("HORI Slime Controller")), // Hori Dragon Quest Slime Controller
    ((0x0f0d, 0x00dc), XInputSwitch, None), // HORIPAD S - Looks like a Switch controller but uses the Xbox 360 controller protocol, there is also a version of this that looks like a GameCube controller
    ((0x0f0d, 0x00ed), XInputPs4, None), // Hori Fighting Stick mini 4 kai - becomes an Xbox 360 controller on PC
    ((0x0f0d, 0x00ee), Ps4, None), // Hori mini wired https://www.playstation.com/en-us/explore/accessories/gaming-controllers/mini-wired-gamepad/
    ((0x0f0d, 0x00f0), SwitchInputOnly, None), // HORI Taiko Controller For Switch
    ((0x0f0d, 0x00f6), SwitchPro, None), // HORI Wireless Switch Pad
    ((0x0f0d, 0x011c), Ps4, None), // Hori Fighting Stick α
    ((0x0f0d, 0x011e), Xbox360, None), // Hori Fighting Stick α
    ((0x0f0d, 0x0123), Ps4, None), // HORI Wireless Controller Light (Japan only) - only over bt- over usb is xbox and pid 0x0124
    ((0x0f0d, 0x0150), XboxOne, None), // HORI Fighting Commander OCTA for Xbox Series X
    ((0x0f0d, 0x0162), Ps4, None), // HORI Fighting Commander OCTA
    ((0x0f0d, 0x0163), Ps5, None), // HORI Fighting Commander OCTA
    ((0x0f0d, 0x0164), XInputPs4, None), // HORI Fighting Commander OCTA
    ((0x0f0d, 0x0184), Ps5, None), // Hori Fighting Stick α
    ((0x0f30, 0x1100), Ps3, None), // Qanba Q1 fight stick
    ((0x0fff, 0x02a1), XboxOne, None), // Unknown Controller
    ((0x1038, 0x1430), Xbox360, Some("SteelSeries Stratus Duo")), // SteelSeries Stratus Duo
    ((0x1038, 0x1431), Xbox360, Some("SteelSeries Stratus Duo")), // SteelSeries Stratus Duo
    ((0x1038, 0xb360), Xbox360, None), // SteelSeries Nimbus/Stratus XL
    ((0x10f5, 0x7009), XboxOne, None), // Turtle Beach Recon Controller
    ((0x10f5, 0x7013), XboxOne, None), // Turtle Beach REACT-R
    ((0x11c0, 0x4001), Ps4, None), // "PS4 Fun Controller" added from user log
    ((0x11c9, 0x55f0), Xbox360, None), // Nacon GC-100XF
    ((0x11ff, 0x0511), Xbox360, None), // PXN V900
    ((0x11ff, 0x3331), Ps3, None), // SRXJ-PH2400
    ((0x12ab, 0x0004), Xbox360, None), // Honey Bee Xbox360 dancepad
    ((0x12ab, 0x0301), Xbox360, None), // PDP AFTERGLOW AX.1
    ((0x12ab, 0x0303), Xbox360, None), // Mortal Kombat Klassic FightStick
    ((0x12ab, 0x0304), XboxOne, None), // Unknown Controller
    ((0x12ba, 0x0100), Ps3, None), // PS3 Guitar Hero Guitar
    ((0x12ba, 0x0120), Ps3, None), // PS3 Guitar Hero Drums
    ((0x12ba, 0x0140), Ps3, None), // PS3 DJ Hero Turntable
    ((0x12ba, 0x0200), Ps3, None), // PS3 Rock Band Guitar
    ((0x12ba, 0x0210), Ps3, None), // PS3 Rock Band Drums
    ((0x12ba, 0x0218), Ps3, None), // PS3 Midi Pro Adapter - Drums Mode
    ((0x12ba, 0x074b), Ps3, None), // PS3 / Wii U Guitar Hero Live Guitar
    ((0x12ba, 0x2330), Ps3, None), // PS3 Rock Band Keyboard
    ((0x12ba, 0x2338), Ps3, None), // PS3 Midi Pro Adapter - Keyboard Mode
    ((0x12ba, 0x2430), Ps3, None), // PS3 Mustang Guitar
    ((0x12ba, 0x2438), Ps3, None), // PS3 Midi Pro Adapter - Mustang Guitar Mode
    ((0x12ba, 0x2530), Ps3, None), // PS3 Squire Guitar
    ((0x12ba, 0x2538), Ps3, None), // PS3 Midi Pro Adapter - Squire Guitar Mode
    ((0x1345, 0x1000), Ps3, None), // PS2 ACME GA-D5
    ((0x1345, 0x6005), Ps3, None), // ps2 maybe break out later
    ((0x1345, 0x6006), Xbox360, None), // Unknown Controller
    ((0x1430, 0x0291), XboxOne, None), // Unknown Controller
    ((0x1430, 0x02a0), Xbox360, None), // RedOctane Controller Adapter
    ((0x1430, 0x02a9), XboxOne, None), // Unknown Controller
    ((0x1430, 0x070b), XboxOne, None), // Unknown Controller
    ((0x1430, 0x0719), XboxOne, None), // Unknown Controller
    ((0x1430, 0x4748), Xbox360, None), // RedOctane Guitar Hero X-plorer
    ((0x1430, 0xf801), Xbox360, None), // RedOctane Controller
    ((0x146b, 0x0601), Xbox360, None), // BigBen Interactive XBOX 360 Controller
    ((0x146b, 0x0602), Xbox360, None), // Unknown Controller
    ((0x146b, 0x0603), XInputPs4, None), // Nacon PS4 Compact Controller
    ((0x146b, 0x0604), XInputPs4, None), // NACON Daija Arcade Stick
    ((0x146b, 0x0605), XInputPs4, None), // NACON PS4 controller in Xbox mode - might also be other bigben brand xbox controllers
    ((0x146b, 0x0606), XInputPs4, None), // NACON Unknown Controller
    ((0x146b, 0x0609), XInputPs4, None), // NACON Wireless Controller for PS4
    ((0x146b, 0x0611), XboxOne, None), // Xbox Controller Mode for NACON Revolution 3
    ((0x146b, 0x0d01), Ps4, None), // Nacon Revolution Pro Controller - has gyro
    ((0x146b, 0x0d02), Ps4, None), // Nacon Revolution Pro Controller v2 - has gyro
    ((0x146b, 0x0d06), Ps4, None), // NACON Asymmetric Controller Wireless Dongle -- show up as ps4 until you connect controller to it then it reboots into Xbox controller with different vvid/pid
    ((0x146b, 0x0d08), Ps4, None), // NACON Revolution Unlimited Wireless Dongle
    ((0x146b, 0x0d09), Ps4, None), // NACON Daija Fight Stick - touchpad but no gyro/rumble
    ((0x146b, 0x0d10), Ps4, None), // NACON Revolution Infinite - has gyro
    ((0x146b, 0x0d13), Ps4, None), // NACON Revolution Pro Controller 3
    ((0x146b, 0x1103), Ps4, None), // NACON Asymmetric Controller -- on windows this doesn't enumerate
    ((0x146b, 0x5500), Ps3, None), // From SDL
    ((0x1532, 0x0401), Ps4, None), // Razer Panthera PS4 Controller
    ((0x1532, 0x0a00), XboxOne, None), // Razer Atrox Arcade Stick
    ((0x1532, 0x0a03), XboxOne, None), // Razer Wildcat
    ((0x1532, 0x0a14), XboxOne, None), // Razer Wolverine Ultimate
    ((0x1532, 0x0a15), XboxOne, None), // Razer Wolverine Tournament Edition
    ((0x1532, 0x1000), Ps4, None), // Razer Raiju PS4 Controller
    ((0x1532, 0x1004), Ps4, None), // Razer Raiju 2 Ultimate USB
    ((0x1532, 0x1007), Ps4, None), // Razer Raiju 2 Tournament edition USB
    ((0x1532, 0x1008), Ps4, None), // Razer Panthera Evo Fightstick
    ((0x1532, 0x1009), Ps4, None), // Razer Raiju 2 Ultimate BT
    ((0x1532, 0x100a), Ps4, None), // Razer Raiju 2 Tournament edition BT
    ((0x1532, 0x100b), Ps5, None), // Razer Wolverine V2 Pro (Wired)
    ((0x1532, 0x100c), Ps5, None), // Razer Wolverine V2 Pro (Wireless)
    ((0x1532, 0x1012), Ps5, None), // Razer Kitsune
    ((0x1532, 0x1024), Ps5, None), // Razer Raiju V3 Pro (PS5 mode wired)
    ((0x1532, 0x1026), Ps5, None), // Razer Raiju V3 Pro (PS5 mode with dongle)
    ((0x1532, 0x1100), Ps4, None), // Razer RAION Fightpad - Trackpad, no gyro, lightbar hardcoded to green
    ((0x15e4, 0x3f00), Xbox360, None), // Power A Mini Pro Elite
    ((0x15e4, 0x3f0a), Xbox360, None), // Xbox Airflo wired controller
    ((0x15e4, 0x3f10), Xbox360, None), // Batarang Xbox 360 controller
    ((0x162e, 0xbeef), Xbox360, None), // Joytech Neo-Se Take2
    ((0x1689, 0xfd00), Xbox360, None), // Razer Onza Tournament Edition
    ((0x1689, 0xfd01), Xbox360, None), // Razer Onza Classic Edition
    ((0x1689, 0xfe00), Xbox360, None), // Razer Sabertooth
    ((0x16d0, 0x0f3f), XboxOne, None), // Unknown Controller
    ((0x1949, 0x041a), Xbox360, Some("Amazon Luna Controller")), // Amazon Luna Controller
    ((0x1a34, 0x0836), Ps3, None), // Afterglow PS3
    ((0x1bad, 0x0002), Xbox360, None), // Harmonix Rock Band Guitar
    ((0x1bad, 0x0003), Xbox360, None), // Harmonix Rock Band Drumkit
    ((0x1bad, 0x0004), Ps3, None), // Wii RB1 Guitar (Uses PS3 protocol)
    ((0x1bad, 0x0005), Ps3, None), // Wii RB1 Drums (Uses PS3 protocol)
    ((0x1bad, 0x028e), XboxOne, None), // Unknown Controller
    ((0x1bad, 0x02a0), XboxOne, None), // Unknown Controller
    ((0x1bad, 0x3010), Ps3, None), // Wii RB2 Guitar (Uses PS3 protocol)
    ((0x1bad, 0x3110), Ps3, None), // Wii RB2 Drums (Uses PS3 protocol)
    ((0x1bad, 0x3138), Ps3, None), // Wii RB3 Midi Pro Adapter - Drums Mode (Uses PS3 protocol)
    ((0x1bad, 0x3330), Ps3, None), // Wii RB3 Keyboard (Uses PS3 protocol)
    ((0x1bad, 0x3338), Ps3, None), // Wii RB3 Midi Pro Adapter - Keyboard Mode (Uses PS3 protocol)
    ((0x1bad, 0x3430), Ps3, None), // Wii RB3 Mustang Guitar (Uses PS3 protocol)
    ((0x1bad, 0x3438), Ps3, None), // Wii RB3 Midi Pro Adapter - Mustang Guitar Mode (Uses PS3 protocol)
    ((0x1bad, 0x3530), Ps3, None), // Wii RB3 Squire Guitar (Uses PS3 protocol)
    ((0x1bad, 0x3538), Ps3, None), // Wii RB3 Midi Pro Adapter - Squire Guitar Mode (Uses PS3 protocol)
    ((0x1bad, 0x5500), XboxOne, None), // Unknown Controller
    ((0x1bad, 0xf016), Xbox360, None), // Mad Catz Xbox 360 Controller
    ((0x1bad, 0xf018), Xbox360, None), // Mad Catz Street Fighter IV SE Fighting Stick
    ((0x1bad, 0xf019), Xbox360, None), // Mad Catz Brawlstick for Xbox 360
    ((0x1bad, 0xf021), Xbox360, None), // Mad Cats Ghost Recon FS GamePad
    ((0x1bad, 0xf023), Xbox360, None), // MLG Pro Circuit Controller (Xbox)
    ((0x1bad, 0xf025), Xbox360, None), // Mad Catz Call Of Duty
    ((0x1bad, 0xf027), Xbox360, None), // Mad Catz FPS Pro
    ((0x1bad, 0xf028), Xbox360, None), // Street Fighter IV FightPad
    ((0x1bad, 0xf02e), Xbox360, None), // Mad Catz Fightpad
    ((0x1bad, 0xf036), Xbox360, None), // Mad Catz MicroCon GamePad Pro
    ((0x1bad, 0xf038), Xbox360, None), // Street Fighter IV FightStick TE
    ((0x1bad, 0xf039), Xbox360, None), // Mad Catz MvC2 TE
    ((0x1bad, 0xf03a), Xbox360, None), // Mad Catz SFxT Fightstick Pro
    ((0x1bad, 0xf03d), Xbox360, None), // Street Fighter IV Arcade Stick TE - Chun Li
    ((0x1bad, 0xf03e), Xbox360, None), // Mad Catz MLG FightStick TE
    ((0x1bad, 0xf03f), Xbox360, None), // Mad Catz FightStick SoulCaliber
    ((0x1bad, 0xf042), Xbox360, None), // Mad Catz FightStick TES+
    ((0x1bad, 0xf080), Xbox360, None), // Mad Catz FightStick TE2
    ((0x1bad, 0xf501), Xbox360, None), // HoriPad EX2 Turbo
    ((0x1bad, 0xf502), Xbox360, None), // Hori Real Arcade Pro.VX SA
    ((0x1bad, 0xf503), Xbox360, None), // Hori Fighting Stick VX
    ((0x1bad, 0xf504), Xbox360, None), // Hori Real Arcade Pro. EX
    ((0x1bad, 0xf505), Xbox360, None), // Hori Fighting Stick EX2B
    ((0x1bad, 0xf506), Xbox360, None), // Hori Real Arcade Pro.EX Premium VLX
    ((0x1bad, 0xf900), Xbox360, None), // Harmonix Xbox 360 Controller
    ((0x1bad, 0xf901), Xbox360, None), // Gamestop Xbox 360 Controller
    ((0x1bad, 0xf902), Xbox360, None), // Mad Catz Gamepad2
    ((0x1bad, 0xf903), Xbox360, None), // Tron Xbox 360 controller
    ((0x1bad, 0xf904), Xbox360, None), // PDP Versus Fighting Pad
    ((0x1bad, 0xf906), Xbox360, None), // MortalKombat FightStick
    ((0x1bad, 0xfa01), Xbox360, None), // MadCatz GamePad
    ((0x1bad, 0xfd00), Xbox360, None), // Razer Onza TE
    ((0x1bad, 0xfd01), Xbox360, None), // Razer Onza
    ((0x20ab, 0x55ef), XboxOne, None), // Unknown Controller
    ((0x20bc, 0x5500), Ps3, None), // ShanWan PS3
    ((0x20d6, 0x2001), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller - Black Inline
    ((0x20d6, 0x2002), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller Gray/White Inline
    ((0x20d6, 0x2003), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller Green Inline
    ((0x20d6, 0x2004), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller Pink inline
    ((0x20d6, 0x2005), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X Wired Controller Core - Black
    ((0x20d6, 0x2006), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X Wired Controller Core - White
    ((0x20d6, 0x2009), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller Red inline
    ((0x20d6, 0x200a), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller Blue inline
    ((0x20d6, 0x200b), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller Camo Metallic Red
    ((0x20d6, 0x200c), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller Camo Metallic Blue
    ((0x20d6, 0x200d), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller Seafoam Fade
    ((0x20d6, 0x200e), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller Midnight Blue
    ((0x20d6, 0x200f), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Soldier Green
    ((0x20d6, 0x2011), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired - Metallic Ice
    ((0x20d6, 0x2012), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X Cuphead EnWired Controller - Mugman
    ((0x20d6, 0x2015), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller - Blue Hint
    ((0x20d6, 0x2016), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller - Green Hint
    ((0x20d6, 0x2017), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller - Arctic Camo
    ((0x20d6, 0x2018), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller Arc Lightning
    ((0x20d6, 0x2019), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller Royal Purple
    ((0x20d6, 0x201a), XboxOne, Some("PowerA Xbox Series X Controller")), // PowerA Xbox Series X EnWired Controller Nebula
    ((0x20d6, 0x4001), XboxOne, Some("PowerA Fusion Pro 2 Controller")), // PowerA Fusion Pro 2 Wired Controller (Xbox Series X style)
    ((0x20d6, 0x4002), XboxOne, Some("PowerA Spectra Infinity Controller")), // PowerA Spectra Infinity Wired Controller (Xbox Series X style)
    ((0x20d6, 0x576d), Ps3, None), // Power A PS3
    ((0x20d6, 0x792a), Ps4, None), // PowerA Fusion Fight Pad
    ((0x20d6, 0x890b), XboxOne, None), // PowerA MOGA XP-Ultra Controller (Xbox Series X style)
    ((0x20d6, 0xa711), SwitchInputOnly, None), // PowerA Wired Controller Plus/PowerA Wired Controller Nintendo GameCube Style
    ((0x20d6, 0xa712), SwitchInputOnly, None), // PowerA Nintendo Switch Fusion Fight Pad
    ((0x20d6, 0xa713), SwitchInputOnly, None), // PowerA Super Mario Controller
    ((0x20d6, 0xa714), SwitchInputOnly, None), // PowerA Nintendo Switch Spectra Controller
    ((0x20d6, 0xa715), SwitchInputOnly, None), // Power A Fusion Wireless Arcade Stick (USB Mode) Over BT is shows up as 057e 2009
    ((0x20d6, 0xa716), SwitchInputOnly, None), // PowerA Nintendo Switch Fusion Pro Controller - USB requires toggling switch on back of device
    ((0x20d6, 0xa718), SwitchInputOnly, None), // PowerA Nintendo Switch Nano Wired Controller
    ((0x20d6, 0xca6d), Ps3, None), // BDA Pro Ex
    ((0x24c6, 0x5000), Xbox360, None), // Razer Atrox Arcade Stick
    ((0x24c6, 0x5300), Xbox360, None), // PowerA MINI PROEX Controller
    ((0x24c6, 0x5303), Xbox360, None), // Xbox Airflo wired controller
    ((0x24c6, 0x530a), Xbox360, None), // Xbox 360 Pro EX Controller
    ((0x24c6, 0x531a), Xbox360, None), // PowerA Pro Ex
    ((0x24c6, 0x5397), Xbox360, None), // FUS1ON Tournament Controller
    ((0x24c6, 0x541a), XboxOne, None), // PowerA Xbox One Mini Wired Controller
    ((0x24c6, 0x542a), XboxOne, None), // Xbox ONE spectra
    ((0x24c6, 0x543a), XboxOne, Some("PowerA Xbox One Controller")), // PowerA Xbox ONE liquid metal controller
    ((0x24c6, 0x5500), Xbox360, None), // Hori XBOX 360 EX 2 with Turbo
    ((0x24c6, 0x5501), Xbox360, None), // Hori Real Arcade Pro VX-SA
    ((0x24c6, 0x5502), Xbox360, None), // Hori Fighting Stick VX Alt
    ((0x24c6, 0x5503), Xbox360, None), // Hori Fighting Edge
    ((0x24c6, 0x5506), Xbox360, None), // Hori SOULCALIBUR V Stick
    ((0x24c6, 0x5508), Xbox360, None), // Hori PAD A
    ((0x24c6, 0x5509), XboxOne, None), // Unknown Controller
    ((0x24c6, 0x550d), Xbox360, None), // Hori GEM Xbox controller
    ((0x24c6, 0x550e), Xbox360, None), // Hori Real Arcade Pro V Kai 360
    ((0x24c6, 0x5510), Xbox360, None), // Hori Fighting Commander ONE
    ((0x24c6, 0x551a), XboxOne, None), // PowerA FUSION Pro Controller
    ((0x24c6, 0x561a), XboxOne, None), // PowerA FUSION Controller
    ((0x24c6, 0x581a), XboxOne, None), // BDA XB1 Classic Controller
    ((0x24c6, 0x591a), XboxOne, None), // PowerA FUSION Pro Controller
    ((0x24c6, 0x592a), XboxOne, None), // BDA XB1 Spectra Pro
    ((0x24c6, 0x5b00), Xbox360, None), // ThrustMaster Ferrari Italia 458 Racing Wheel
    ((0x24c6, 0x5b02), Xbox360, None), // Thrustmaster, Inc. GPX Controller
    ((0x24c6, 0x5b03), Xbox360, None), // Thrustmaster Ferrari 458 Racing Wheel
    ((0x24c6, 0x5d04), Xbox360, None), // Razer Sabertooth
    ((0x24c6, 0x791a), XboxOne, None), // PowerA Fusion Fight Pad
    ((0x24c6, 0xfafa), Xbox360, None), // Aplay Controller
    ((0x24c6, 0xfafb), Xbox360, None), // Aplay Controller
    ((0x24c6, 0xfafc), Xbox360, None), // Afterglow Gamepad 1
    ((0x24c6, 0xfafd), Xbox360, None), // Afterglow Gamepad 3
    ((0x24c6, 0xfafe), Xbox360, None), // Rock Candy Gamepad for Xbox 360
    ((0x24c6, 0xfaff), Xbox360, None), // Unknown Controller
    ((0x2516, 0x0069), XboxOne, None), // Unknown Controller
    ((0x2563, 0x0523), Ps3, None), // Digiflip GP006
    ((0x2563, 0x0575), Ps3, Some("Retro Controller")), // SWITCH CO., LTD. Retro-bit, Retro Fighters Controllers
    ((0x25b1, 0x0360), XboxOne, None), // Unknown Controller
    ((0x25f0, 0x83c3), Ps3, None), // gioteck vx2
    ((0x25f0, 0xc121), Ps3, None),
    ((0x28de, 0x1101), SteamController, None), // Valve Legacy Steam Controller (CHELL)
    ((0x28de, 0x1102), SteamController, None), // Valve wired Steam Controller (D0G)
    ((0x28de, 0x1105), SteamController, None), // Valve Bluetooth Steam Controller (D0G)
    ((0x28de, 0x1106), SteamController, None), // Valve Bluetooth Steam Controller (D0G)
    ((0x28de, 0x1142), SteamController, None), // Valve wireless Steam Controller
    ((0x28de, 0x11ff), Unknown, None), // Steam Virtual Gamepad
    ((0x28de, 0x1201), SteamController, None), // Valve wired Steam Controller (HEADCRAB)
    ((0x28de, 0x1202), SteamController, None), // Valve Bluetooth Steam Controller (HEADCRAB)
    ((0x28de, 0x1205), SteamDeck, None), // Valve Steam Deck Builtin Controller
    ((0x28de, 0x1302), SteamTriton, None), // Valve Steam Triton Controller
    ((0x28de, 0x1303), SteamTriton, None), // Valve Steam Triton Controller (BLE)
    ((0x28de, 0x1304), SteamTriton, None), // Valve Steam Proteus Dongle (Proprietary)
    ((0x28de, 0x1305), SteamTriton, None), // Valve Steam Nereid Dongle (Proprietary)
    ((0x2c22, 0x2000), Ps4, None), // Qanba Drone
    ((0x2c22, 0x2003), Ps3, None), // Qanba Drone
    ((0x2c22, 0x2203), XboxOne, None), // Unknown Controller
    ((0x2c22, 0x2300), Ps4, None), // Qanba Obsidian
    ((0x2c22, 0x2302), Ps3, None), // Qanba Obsidian
    ((0x2c22, 0x2303), XInputPs4, None), // Qanba Obsidian Arcade Joystick
    ((0x2c22, 0x2500), Ps4, None), // Qanba Dragon
    ((0x2c22, 0x2502), Ps3, None), // Qanba Dragon
    ((0x2c22, 0x2503), XInputPs4, None), // Qanba Dragon Arcade Joystick
    ((0x2dc8, 0x2002), XboxOne, None), // 8BitDo Ultimate Wired Controller for Xbox
    ((0x2dc8, 0x3106), XboxOne, None), // 8BitDo Ultimate Wired Controller. Windows, Android, Switch.
    ((0x2dc8, 0x310a), XboxOne, None), // 8BitDo Ultimate 2C Wireless Controller
    ((0x2e24, 0x0652), XboxOne, None), // Hyperkin Duke
    ((0x2e24, 0x1618), XboxOne, None), // Hyperkin Duke
    ((0x2e24, 0x1688), XboxOne, None), // Hyperkin X91
    ((0x2f24, 0x0011), XboxOne, None), // Unknown Controller
    ((0x2f24, 0x002e), XboxOne, None), // Unknown Controller
    ((0x2f24, 0x0050), XboxOne, None), // Unknown Controller
    ((0x2f24, 0x0053), XboxOne, None), // Unknown Controller
    ((0x2f24, 0x008f), XboxOne, None), // Unknown Controller
    ((0x2f24, 0x0091), XboxOne, None), // Unknown Controller
    ((0x2f24, 0x00b7), XboxOne, None), // Unknown Controller
    ((0x3285, 0x0d16), Ps4, None), // NACON Revolution 5 Pro (PS4 mode with dongle)
    ((0x3285, 0x0d17), Ps4, None), // NACON Revolution 5 Pro (PS4 mode wired)
    ((0x3285, 0x0d18), Ps5, None), // NACON Revolution 5 Pro (PS5 mode with dongle)
    ((0x3285, 0x0d19), Ps5, None), // NACON Revolution 5 Pro (PS5 mode wired)
    ((0x33dd, 0x0001), SwitchInputOnly, None), // ZUIKI MasCon for Nintendo Switch Black
    ((0x33dd, 0x0002), SwitchInputOnly, None), // ZUIKI MasCon for Nintendo Switch ??
    ((0x33dd, 0x0003), SwitchInputOnly, None), // ZUIKI MasCon for Nintendo Switch Red
    ((0x3537, 0x103e), Xbox360, Some("Gamesir Xbox Controller")), // Gamesir dongle for Supernova (and maybe others) in Xinput mode
    ((0x358a, 0x0104), Ps5, None), // Backbone One PlayStation Edition for iOS
    ((0x358a, 0x0304), Ps5, None), // Backbone One PlayStation Edition Gen 2
    ((0x7545, 0x0104), Ps4, None), // Armor 3 or Level Up Cobra - At least one variant has gyro
    ((0x8380, 0x0003), Ps3, None), // BTP 2163
    ((0x8888, 0x0308), Ps3, None), // Sony PS3 Controller
    ((0x9886, 0x0024), XInputPs4, None), // Astro C40 in Xbox 360 mode
    ((0x9886, 0x0025), Ps4, None), // Astro C40
    ((0xd2d2, 0xd2d2), XboxOne, None), // Unknown Controller
];
