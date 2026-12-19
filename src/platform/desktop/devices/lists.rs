//! Devices with something particular about them. Made from SDL 3.4.14's SDL_joystick.c by tools/import-sdl.py (LICENSE-SDL.txt): change it there.

use crate::platform::desktop::devices::UsbId;

/// Xbox One controllers from before the share button.
pub static OLD_XBOX_ONE: &[UsbId] = &[
    (0x0000, 0x6686), // Unknown Controller
    (0x0079, 0x18a1), // Unknown Controller
    (0x0079, 0x18c2), // Unknown Controller
    (0x0079, 0x18c8), // Unknown Controller
    (0x0079, 0x18cf), // Unknown Controller
    (0x03f0, 0x0495), // HP HyperX Clutch Gladiate
    (0x045e, 0x02d1), // Microsoft Xbox One Controller
    (0x045e, 0x02dd), // Microsoft Xbox One Controller (Firmware 2015)
    (0x045e, 0x02e0), // Microsoft Xbox One S Controller (Bluetooth)
    (0x045e, 0x02e3), // Microsoft Xbox One Elite Controller
    (0x045e, 0x02ea), // Microsoft Xbox One S Controller
    (0x045e, 0x02fd), // Microsoft Xbox One S Controller (Bluetooth)
    (0x045e, 0x02ff), // Microsoft Xbox One Controller with XBOXGIP driver on Windows
    (0x045e, 0x0867), // Unknown Controller
    (0x045e, 0x0b00), // Microsoft Xbox One Elite Series 2 Controller
    (0x045e, 0x0b05), // Microsoft Xbox One Elite Series 2 Controller (Bluetooth)
    (0x045e, 0x0b0a), // Microsoft Xbox Adaptive Controller
    (0x045e, 0x0b0c), // Microsoft Xbox Adaptive Controller (Bluetooth)
    (0x045e, 0x0b20), // Microsoft Xbox One S Controller (BLE)
    (0x045e, 0x0b21), // Microsoft Xbox Adaptive Controller (BLE)
    (0x045e, 0x0b22), // Microsoft Xbox One Elite Series 2 Controller (BLE)
    (0x046d, 0x0000), // Unknown Controller
    (0x046d, 0x1004), // Unknown Controller
    (0x046d, 0x1007), // Unknown Controller
    (0x046d, 0x1008), // Unknown Controller
    (0x046d, 0xf301), // Unknown Controller
    (0x0738, 0x02a0), // Unknown Controller
    (0x0738, 0x4a01), // Mad Catz FightStick TE 2
    (0x0738, 0x7263), // Unknown Controller
    (0x0738, 0xb738), // Unknown Controller
    (0x0738, 0xcb29), // Unknown Controller
    (0x0738, 0xf401), // Unknown Controller
    (0x0c12, 0x0e17), // Unknown Controller
    (0x0c12, 0x0e1c), // Unknown Controller
    (0x0c12, 0x0e22), // Unknown Controller
    (0x0c12, 0x0e30), // Unknown Controller
    (0x0d62, 0x9a1a), // Unknown Controller
    (0x0d62, 0x9a1b), // Unknown Controller
    (0x0e00, 0x0e00), // Unknown Controller
    (0x0e6f, 0x012a), // Unknown Controller
    (0x0e6f, 0x0139), // PDP Afterglow Wired Controller for Xbox One
    (0x0e6f, 0x013b), // PDP Face-Off Gamepad for Xbox One
    (0x0e6f, 0x013a), // PDP Xbox One Controller (unlisted)
    (0x0e6f, 0x0145), // PDP MK X Fight Pad for Xbox One
    (0x0e6f, 0x0146), // PDP Rock Candy Wired Controller for Xbox One
    (0x0e6f, 0x0152), // Unknown Controller
    (0x0e6f, 0x015b), // PDP Fallout 4 Vault Boy Wired Controller for Xbox One
    (0x0e6f, 0x015c), // PDP @Play Wired Controller for Xbox One
    (0x0e6f, 0x015d), // PDP Mirror's Edge Wired Controller for Xbox One
    (0x0e6f, 0x015f), // PDP Metallic Wired Controller for Xbox One
    (0x0e6f, 0x0160), // PDP NFL Official Face-Off Wired Controller for Xbox One
    (0x0e6f, 0x0161), // PDP Camo Wired Controller for Xbox One
    (0x0e6f, 0x0162), // PDP Wired Controller for Xbox One
    (0x0e6f, 0x0163), // PDP Legendary Collection: Deliverer of Truth
    (0x0e6f, 0x0164), // PDP Battlefield 1 Official Wired Controller for Xbox One
    (0x0e6f, 0x0165), // PDP Titanfall 2 Official Wired Controller for Xbox One
    (0x0e6f, 0x0166), // PDP Mass Effect: Andromeda Official Wired Controller for Xbox One
    (0x0e6f, 0x0167), // PDP Halo Wars 2 Official Face-Off Wired Controller for Xbox One
    (0x0e6f, 0x0205), // PDP Victrix Pro Fight Stick
    (0x0e6f, 0x0206), // PDP Mortal Kombat 25 Anniversary Edition Stick (Xbox One)
    (0x0e6f, 0x0246), // PDP Rock Candy Wired Controller for Xbox One
    (0x0e6f, 0x0261), // PDP Camo Wired Controller
    (0x0e6f, 0x0262), // PDP Wired Controller
    (0x0e6f, 0x02a0), // PDP Wired Controller for Xbox One - Midnight Blue
    (0x0e6f, 0x02a1), // PDP Wired Controller for Xbox One - Verdant Green
    (0x0e6f, 0x02a2), // PDP Wired Controller for Xbox One - Crimson Red
    (0x0e6f, 0x02a3), // PDP Wired Controller for Xbox One - Arctic White
    (0x0e6f, 0x02a4), // PDP Wired Controller for Xbox One - Stealth Series | Phantom Black
    (0x0e6f, 0x02a5), // PDP Wired Controller for Xbox One - Stealth Series | Ghost White
    (0x0e6f, 0x02a6), // PDP Wired Controller for Xbox One - Stealth Series | Revenant Blue
    (0x0e6f, 0x02a7), // PDP Wired Controller for Xbox One - Raven Black
    (0x0e6f, 0x02a8), // PDP Wired Controller for Xbox One - Arctic White
    (0x0e6f, 0x02a9), // PDP Wired Controller for Xbox One - Midnight Blue
    (0x0e6f, 0x02aa), // PDP Wired Controller for Xbox One - Verdant Green
    (0x0e6f, 0x02ab), // PDP Wired Controller for Xbox One - Crimson Red
    (0x0e6f, 0x02ac), // PDP Wired Controller for Xbox One - Ember Orange
    (0x0e6f, 0x02ad), // PDP Wired Controller for Xbox One - Stealth Series | Phantom Black
    (0x0e6f, 0x02ae), // PDP Wired Controller for Xbox One - Stealth Series | Ghost White
    (0x0e6f, 0x02af), // PDP Wired Controller for Xbox One - Stealth Series | Revenant Blue
    (0x0e6f, 0x02b0), // PDP Wired Controller for Xbox One - Raven Black
    (0x0e6f, 0x02b1), // PDP Wired Controller for Xbox One - Arctic White
    (0x0e6f, 0x02b2), // Unknown Controller
    (0x0e6f, 0x02b3), // PDP Afterglow Prismatic Wired Controller
    (0x0e6f, 0x02b5), // PDP GAMEware Wired Controller Xbox One
    (0x0e6f, 0x02b6), // PDP One-Handed Joystick Adaptive Controller
    (0x0e6f, 0x02b8), // Unknown Controller
    (0x0e6f, 0x02bd), // PDP Wired Controller for Xbox One - Royal Purple
    (0x0e6f, 0x02be), // PDP Deluxe Wired Controller for Xbox One - Raven Black
    (0x0e6f, 0x02bf), // PDP Deluxe Wired Controller for Xbox One - Midnight Blue
    (0x0e6f, 0x02c0), // PDP Deluxe Wired Controller for Xbox One - Stealth Series | Phantom Black
    (0x0e6f, 0x02c1), // PDP Deluxe Wired Controller for Xbox One - Stealth Series | Ghost White
    (0x0e6f, 0x02c2), // PDP Deluxe Wired Controller for Xbox One - Stealth Series | Revenant Blue
    (0x0e6f, 0x02c3), // PDP Deluxe Wired Controller for Xbox One - Verdant Green
    (0x0e6f, 0x02c4), // PDP Deluxe Wired Controller for Xbox One - Ember Orange
    (0x0e6f, 0x02c5), // PDP Deluxe Wired Controller for Xbox One - Royal Purple
    (0x0e6f, 0x02c6), // PDP Deluxe Wired Controller for Xbox One - Crimson Red
    (0x0e6f, 0x02c7), // PDP Deluxe Wired Controller for Xbox One - Arctic White
    (0x0e6f, 0x02c8), // PDP Kingdom Hearts Wired Controller
    (0x0e6f, 0x02c9), // PDP Deluxe Wired Controller for Xbox One - Stealth Series | Phantasm Red
    (0x0e6f, 0x02ca), // PDP Deluxe Wired Controller for Xbox One - Stealth Series | Specter Violet
    (0x0e6f, 0x02cb), // PDP Wired Controller for Xbox One - Stealth Series | Specter Violet
    (0x0e6f, 0x02cd), // PDP Rock Candy Wired Controller for Xbox One - Blu-merang
    (0x0e6f, 0x02ce), // PDP Rock Candy Wired Controller for Xbox One - Cranblast
    (0x0e6f, 0x02cf), // PDP Rock Candy Wired Controller for Xbox One - Aqualime
    (0x0e6f, 0x02d5), // PDP Wired Controller for Xbox One - Red Camo
    (0x0e6f, 0x0346), // PDP RC Gamepad for Xbox One
    (0x0e6f, 0x0446), // PDP RC Gamepad for Xbox One
    (0x0e6f, 0xf501), // Unknown Controller
    (0x0f0d, 0x0063), // Hori Real Arcade Pro Hayabusa (USA) Xbox One
    (0x0f0d, 0x0067), // HORIPAD ONE
    (0x0f0d, 0x0078), // Hori Real Arcade Pro V Kai Xbox One
    (0x0f0d, 0x0097), // Unknown Controller
    (0x0f0d, 0x00ba), // Unknown Controller
    (0x0f0d, 0x00c0), // Unknown Controller
    (0x0f0d, 0x00c5), // HORI Fighting Commander
    (0x0f0d, 0x00d8), // Unknown Controller
    (0x0f0d, 0x00ed), // Hori Fighting Stick mini 4 kai - becomes an Xbox 360 controller on PC
    (0x0fff, 0x02a1), // Unknown Controller
    (0x12ab, 0x0304), // Unknown Controller
    (0x1430, 0x0291), // Unknown Controller
    (0x1430, 0x02a9), // Unknown Controller
    (0x1430, 0x070b), // Unknown Controller
    (0x1430, 0x0719), // Unknown Controller
    (0x146b, 0x0611), // Xbox Controller Mode for NACON Revolution 3
    (0x1532, 0x0a00), // Razer Atrox Arcade Stick
    (0x1532, 0x0a03), // Razer Wildcat
    (0x1532, 0x0a14), // Razer Wolverine Ultimate
    (0x1532, 0x0a15), // Razer Wolverine Tournament Edition
    (0x16d0, 0x0f3f), // Unknown Controller
    (0x1bad, 0x028e), // Unknown Controller
    (0x1bad, 0x02a0), // Unknown Controller
    (0x1bad, 0x5500), // Unknown Controller
    (0x20ab, 0x55ef), // Unknown Controller
    (0x24c6, 0x541a), // PowerA Xbox One Mini Wired Controller
    (0x24c6, 0x542a), // Xbox ONE spectra
    (0x24c6, 0x543a), // PowerA Xbox ONE liquid metal controller
    (0x24c6, 0x5509), // Unknown Controller
    (0x24c6, 0x551a), // PowerA FUSION Pro Controller
    (0x24c6, 0x561a), // PowerA FUSION Controller
    (0x24c6, 0x581a), // BDA XB1 Classic Controller
    (0x24c6, 0x591a), // PowerA FUSION Pro Controller
    (0x24c6, 0x592a), // BDA XB1 Spectra Pro
    (0x24c6, 0x791a), // PowerA Fusion Fight Pad
    (0x2516, 0x0069), // Unknown Controller
    (0x25b1, 0x0360), // Unknown Controller
    (0x2c22, 0x2203), // Unknown Controller
    (0x2e24, 0x0652), // Hyperkin Duke
    (0x2e24, 0x1618), // Hyperkin Duke
    (0x2e24, 0x1688), // Hyperkin X91
    (0x2f24, 0x0011), // Unknown Controller
    (0x2f24, 0x002e), // Unknown Controller
    (0x2f24, 0x0050), // Unknown Controller
    (0x2f24, 0x0053), // Unknown Controller
    (0x2f24, 0x008f), // Unknown Controller
    (0x2f24, 0x0091), // Unknown Controller
    (0x2f24, 0x00b7), // Unknown Controller
    (0xd2d2, 0xd2d2), // Unknown Controller
];

/// Devices that say they are joysticks and are none.
pub static NO_JOYSTICK: &[UsbId] = &[
    // Microsoft Microsoft Wireless Optical Desktop 2.10
    // Microsoft Wireless Desktop - Comfort Edition
    (0x045e, 0x009d),
    // Microsoft Microsoft Digital Media Pro Keyboard
    // Microsoft Corp. Digital Media Pro Keyboard
    (0x045e, 0x00b0),
    // Microsoft Microsoft Digital Media Keyboard
    // Microsoft Corp. Digital Media Keyboard 1.0A
    (0x045e, 0x00b4),
    // Microsoft Microsoft Digital Media Keyboard 3000
    (0x045e, 0x0730),
    // Microsoft Microsoft 2.4GHz Transceiver v6.0
    // Microsoft Microsoft 2.4GHz Transceiver v8.0
    // Microsoft Corp. Nano Transceiver v1.0 for Bluetooth
    // Microsoft Wireless Mobile Mouse 1000
    // Microsoft Wireless Desktop 3000
    (0x045e, 0x0745),
    // Microsoft SideWinder(TM) 2.4GHz Transceiver
    (0x045e, 0x0748),
    // Microsoft Corp. Wired Keyboard 600
    (0x045e, 0x0750),
    // Microsoft Corp. Sidewinder X4 keyboard
    (0x045e, 0x0768),
    // Microsoft Corp. Arc Touch Mouse Transceiver
    (0x045e, 0x0773),
    // Microsoft 2.4GHz Transceiver v9.0
    // Microsoft Nano Transceiver v2.1
    // Microsoft Sculpt Ergonomic Keyboard (5KV-00001)
    (0x045e, 0x07a5),
    // Microsoft Nano Transceiver v1.0
    // Microsoft Wireless Keyboard 800
    (0x045e, 0x07b2),
    // Microsoft Nano Transceiver v2.0
    (0x045e, 0x0800),
    (0x046d, 0xc30a), // Logitech, Inc. iTouch Composite keyboard
    (0x04d9, 0xa0df), // Tek Syndicate Mouse (E-Signal USB Gaming Mouse)
    (0x056a, 0x0010), // Wacom ET-0405 Graphire
    (0x056a, 0x0011), // Wacom ET-0405A Graphire2 (4x5)
    (0x056a, 0x0012), // Wacom ET-0507A Graphire2 (5x7)
    (0x056a, 0x0013), // Wacom CTE-430 Graphire3 (4x5)
    (0x056a, 0x0014), // Wacom CTE-630 Graphire3 (6x8)
    (0x056a, 0x0015), // Wacom CTE-440 Graphire4 (4x5)
    (0x056a, 0x0016), // Wacom CTE-640 Graphire4 (6x8)
    (0x056a, 0x0017), // Wacom CTE-450 Bamboo Fun (4x5)
    (0x056a, 0x0018), // Wacom CTE-650 Bamboo Fun 6x8
    (0x056a, 0x0019), // Wacom CTE-631 Bamboo One
    (0x056a, 0x00d1), // Wacom Bamboo Pen and Touch CTH-460
    (0x056a, 0x030e), // Wacom Intuos Pen (S) CTL-480
    (0x09da, 0x054f), // A4 Tech Co., G7 750 mouse
    (0x09da, 0x1410), // A4 Tech Co., Ltd Bloody AL9 mouse
    (0x09da, 0x3043), // A4 Tech Co., Ltd Bloody R8A Gaming Mouse
    (0x09da, 0x31b5), // A4 Tech Co., Ltd Bloody TL80 Terminator Laser Gaming Mouse
    (0x09da, 0x3997), // A4 Tech Co., Ltd Bloody RT7 Terminator Wireless
    (0x09da, 0x3f8b), // A4 Tech Co., Ltd Bloody V8 mouse
    (0x09da, 0x51f4), // Modecom MC-5006 Keyboard
    (0x09da, 0x5589), // A4 Tech Co., Ltd Terminator TL9 Laser Gaming Mouse
    (0x09da, 0x7b22), // A4 Tech Co., Ltd Bloody V5
    (0x09da, 0x7f2d), // A4 Tech Co., Ltd Bloody R3 mouse
    (0x09da, 0x8090), // A4 Tech Co., Ltd X-718BK Oscar Optical Gaming Mouse
    (0x09da, 0x9033), // A4 Tech Co., X7 X-705K
    (0x09da, 0x9066), // A4 Tech Co., Sharkoon Fireglider Optical
    (0x09da, 0x9090), // A4 Tech Co., Ltd XL-730K / XL-750BK / XL-755BK Laser Mouse
    (0x09da, 0x90c0), // A4 Tech Co., Ltd X7 G800V keyboard
    (0x09da, 0xf012), // A4 Tech Co., Ltd Bloody V7 mouse
    (0x09da, 0xf32a), // A4 Tech Co., Ltd Bloody B540 keyboard
    (0x09da, 0xf613), // A4 Tech Co., Ltd Bloody V2 mouse
    (0x09da, 0xf624), // A4 Tech Co., Ltd Bloody B120 Keyboard
    (0x1b1c, 0x1b3c), // Corsair Harpoon RGB gaming mouse
    (0x1d57, 0xad03), // [T3] 2.4GHz and IR Air Mouse Remote Control
    (0x1e7d, 0x2e4a), // Roccat Tyon Mouse
    (0x20a0, 0x422d), // Winkeyless.kr Keyboards
    (0x2516, 0x001f), // Cooler Master Storm Mizar Mouse
    (0x2516, 0x0028), // Cooler Master Storm Alcor Mouse
    (0x04d9, 0x8008), // OBINLB USB-HID Keyboard (Anne Pro II)
    (0x04d9, 0x8009), // OBINLB USB-HID Keyboard (Anne Pro II)
    (0x04d9, 0xa292), // OBINLB USB-HID Keyboard (Anne Pro II)
    (0x04d9, 0xa293), // OBINLB USB-HID Keyboard (Anne Pro II)
    (0x04f2, 0xa13c), // HP Deluxe Webcam KQ246AA
    (0x0e6f, 0x018a), // PDP REALMz Wireless Controller for Switch, USB charging
    (0x1532, 0x0266), // Razer Huntsman V2 Analog, non-functional DInput device
    (0x1532, 0x0282), // Razer Huntsman Mini Analog, non-functional DInput device
    (0x20d6, 0x0002), // PowerA Enhanced Wireless Controller for Nintendo Switch (charging port only)
    (0x256c, 0x006d), // Huion Tablet_GS1331, Huion Tablet_GS1331 Touch Strip
    (0x256c, 0x006e), // Huion Tablet Kamvas Pro 22, Huion Tablet Kamvas Pro 22 Touch Strip
    (0x26ce, 0x01a2), // ASRock LED Controller
    (0x3297, 0x1969), // Moonlander MK1 Keyboard
    (0x3434, 0x0121), // Keychron Q3 System Control
    (0x3434, 0x0211), // Keychron K1 Pro System Control
    (0x3434, 0x02a0), // Keychron K10 Pro System Control
    (0x3434, 0x0353), // Keychron V5 System Control
    (0x3434, 0xd030), // Keychron Link
];

/// GameCube controllers, and pads made like them.
pub static GAMECUBE: &[UsbId] = &[
    (0x0079, 0x1843), // DragonRise GameCube Controller Adapter
    (0x0079, 0x1844), // DragonRise GameCube Controller Adapter
    (0x0079, 0x1846), // DragonRise GameCube Controller Adapter
    (0x057e, 0x0337), // Nintendo Wii U GameCube Controller Adapter
    (0x057e, 0x2073), // Nintendo Switch 2 NSO GameCube Controller
    (0x05e3, 0x0681), // Austgame GameCube to USB convertor
    (0x0926, 0x8888), // Cyber Gadget GameCube Controller
    (0x0e6f, 0x0185), // PDP Wired Fight Pad Pro for Nintendo Switch
    (0x1a34, 0xf705), // GameCube {HuiJia USB box}
    (0x20d6, 0xa711), // PowerA Wired Controller Nintendo GameCube Style
];

/// Mice that say they are joysticks too.
pub static ROG_MICE: &[UsbId] = &[
    (0x0b05, 0x18e3), // ROG Chakram (wired) Mouse
    (0x0b05, 0x18e5), // ROG Chakram (wireless) Mouse
    (0x0b05, 0x1906), // ROG Pugio II
    (0x0b05, 0x1958), // ROG Chakram Core Mouse
    (0x0b05, 0x1a18), // ROG Chakram X (wired) Mouse
    (0x0b05, 0x1a1a), // ROG Chakram X (wireless) Mouse
    (0x0b05, 0x1a1c), // ROG Chakram X (Bluetooth) Mouse
];

/// Wheels.
pub static WHEELS: &[UsbId] = &[
    (0x0079, 0x1864), // DragonRise Inc. Wired Wheel (active mode) (also known as PXN V900 (PS3), Superdrive SV-750, or a Genesis Seaborg 400)
    (0x044f, 0xb65d), // Thrustmaster Wheel FFB
    (0x044f, 0xb65e), // Thrustmaster T500RS
    (0x044f, 0xb664), // Thrustmaster TX (initial mode)
    (0x044f, 0xb669), // Thrustmaster TX (active mode)
    (0x044f, 0xb66d), // Thrustmaster T300RS (PS4 mode)
    (0x044f, 0xb66d), // Thrustmaster Wheel FFB
    (0x044f, 0xb66e), // Thrustmaster T300RS (normal mode)
    (0x044f, 0xb66f), // Thrustmaster T300RS (advanced mode)
    (0x044f, 0xb677), // Thrustmaster T150
    (0x044f, 0xb67f), // Thrustmaster TMX
    (0x044f, 0xb691), // Thrustmaster TS-XW (initial mode)
    (0x044f, 0xb692), // Thrustmaster TS-XW (active mode)
    (0x044f, 0xb696), // Thrustmaster T248
    (0x046d, 0xc24f), // Logitech G29 (PS3)
    (0x046d, 0xc260), // Logitech G29 (PS4)
    (0x046d, 0xc261), // Logitech G920 (initial mode)
    (0x046d, 0xc262), // Logitech G920 (active mode)
    (0x046d, 0xc266), // Logitech G923 for Playstation 4 and PC (PC mode)
    (0x046d, 0xc267), // Logitech G923 for Playstation 4 and PC (PS4 mode)
    (0x046d, 0xc268), // Logitech PRO Racing Wheel (PC mode)
    (0x046d, 0xc269), // Logitech PRO Racing Wheel (PS4/PS5 mode)
    (0x046d, 0xc26d), // Logitech G923 (Xbox)
    (0x046d, 0xc26e), // Logitech G923
    (0x046d, 0xc272), // Logitech PRO Racing Wheel for Xbox (PC mode)
    (0x046d, 0xc294), // Logitech generic wheel
    (0x046d, 0xc295), // Logitech Momo Force
    (0x046d, 0xc298), // Logitech Driving Force Pro
    (0x046d, 0xc299), // Logitech G25
    (0x046d, 0xc29a), // Logitech Driving Force GT
    (0x046d, 0xc29b), // Logitech G27
    (0x046d, 0xca03), // Logitech Momo Racing
    (0x0483, 0x0522), // Simagic Wheelbase (including M10, Alpha Mini, Alpha, Alpha U)
    (0x0483, 0xa355), // VRS DirectForce Pro Wheel Base
    (0x0583, 0xa132), // Padix USB Wireless 2.4GHz Wheelpad
    (0x0583, 0xa133), // Padix USB Wireless 2.4GHz Wheel
    (0x0583, 0xa202), // Padix Force Feedback Wheel
    (0x0583, 0xb002), // Padix Vibration USB Wheel
    (0x0583, 0xb005), // Padix USB Wheel
    (0x0583, 0xb008), // Padix USB Wireless 2.4GHz Wheel
    (0x0583, 0xb009), // Padix USB Wheel
    (0x0583, 0xb018), // Padix TW6 Wheel
    (0x0eb7, 0x0001), // Fanatec ClubSport Wheel Base V2
    (0x0eb7, 0x0004), // Fanatec ClubSport Wheel Base V2.5
    (0x0eb7, 0x0005), // Fanatec CSL Elite Wheel Base+ (PS4)
    (0x0eb7, 0x0006), // Fanatec Podium Wheel Base DD1
    (0x0eb7, 0x0007), // Fanatec Podium Wheel Base DD2
    (0x0eb7, 0x0011), // Fanatec Forza Motorsport (CSR Wheel / CSR Elite Wheel)
    (0x0eb7, 0x0020), // Fanatec generic wheel / CSL DD / GT DD Pro
    (0x0eb7, 0x0197), // Fanatec Porsche Wheel (Turbo / GT3 RS / Turbo S / GT3 V2 / GT2)
    (0x0eb7, 0x038e), // Fanatec ClubSport Wheel Base V1
    (0x0eb7, 0x0e03), // Fanatec CSL Elite Wheel Base
    (0x11ff, 0x0511), // DragonRise Inc. Wired Wheel (initial mode) (also known as PXN V900 (PS3), Superdrive SV-750, or a Genesis Seaborg 400)
    (0x1209, 0xffb0), // Generic FFBoard OpenFFBoard universal forcefeedback wheel
    (0x16d0, 0x0d5a), // Simucube 1 Wheelbase
    (0x16d0, 0x0d5f), // Simucube 2 Ultimate Wheelbase
    (0x16d0, 0x0d60), // Simucube 2 Pro Wheelbase
    (0x16d0, 0x0d61), // Simucube 2 Sport Wheelbase
    (0x2433, 0xf300), // Asetek SimSports Invicta Wheelbase
    (0x2433, 0xf301), // Asetek SimSports Forte Wheelbase
    (0x2433, 0xf303), // Asetek SimSports La Prima Wheelbase
    (0x2433, 0xf306), // Asetek SimSports Tony Kannan Wheelbase
    (0x3416, 0x0301), // Cammus C5 Wheelbase
    (0x3416, 0x0302), // Cammus C12 Wheelbase
    (0x346e, 0x0000), // Moza R16/R21 Wheelbase
    (0x346e, 0x0002), // Moza R9 Wheelbase
    (0x346e, 0x0004), // Moza R5 Wheelbase
    (0x346e, 0x0005), // Moza R3 Wheelbase
    (0x346e, 0x0006), // Moza R12 Wheelbase
    (0x36e6, 0x400f), // PXN VD6 Wheelbase
];

/// Joysticks whose every axis rests at 0.
pub static ZERO_CENTERED: &[UsbId] = &[
    (0x05a0, 0x3232), // 8Bitdo Zero Gamepad
    (0x0e8f, 0x3013), // HuiJia SNES USB adapter
];
