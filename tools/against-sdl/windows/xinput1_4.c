/* An XInput1_4.dll with made-up controllers, for SDL and the tests alike. `made_up` is told of them, a line at a time with
   tabs between:
     controller <slot> <kind> <flags> <vendor> <product> <version> <which of Steam's>     there is one
     holds <slot> <packet> <buttons> <left trigger> <right trigger> <x> <y> <x> <y>       what it holds now
     battery <slot> <kind> <how full>                                                     what powers it
     away <slot>                                                                          it is gone
   `made_up_did` says how each shakes. */
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <xinput.h>

typedef struct {
    XINPUT_CAPABILITIES capabilities;
    WORD vendor, product, version, unknown;
    DWORD steams;
} About;

static struct {
    volatile LONG there;
    About about;
    XINPUT_STATE state;
    XINPUT_VIBRATION shakes;
    XINPUT_BATTERY_INFORMATION battery;
} slots[XUSER_MAX_COUNT];

__declspec(dllexport) DWORD WINAPI XInputGetCapabilities(DWORD slot, DWORD flags, XINPUT_CAPABILITIES *capabilities)
{
    if (slot >= XUSER_MAX_COUNT || !slots[slot].there) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    *capabilities = slots[slot].about.capabilities;
    return ERROR_SUCCESS;
}
/* (Windows's header has another idea of what this fills in. The .def file gives it its number.) */
DWORD WINAPI capabilities_and_ids(DWORD one, DWORD slot, DWORD flags, About *about)
{
    if (one != 1 || slot >= XUSER_MAX_COUNT || !slots[slot].there) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    /* (A vendor of ffff is one it doesn't know.) */
    if (slots[slot].about.vendor == 0xffff) {
        return ERROR_GEN_FAILURE;
    }
    *about = slots[slot].about;
    return ERROR_SUCCESS;
}
__declspec(dllexport) DWORD WINAPI XInputGetStateEx(DWORD slot, XINPUT_STATE *state)
{
    if (slot >= XUSER_MAX_COUNT || !slots[slot].there) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    *state = slots[slot].state;
    return ERROR_SUCCESS;
}
__declspec(dllexport) DWORD WINAPI XInputGetState(DWORD slot, XINPUT_STATE *state)
{
    DWORD result = XInputGetStateEx(slot, state);
    state->Gamepad.wButtons &= ~0x0400;
    return result;
}
__declspec(dllexport) DWORD WINAPI XInputSetState(DWORD slot, XINPUT_VIBRATION *vibration)
{
    if (slot >= XUSER_MAX_COUNT || !slots[slot].there) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    slots[slot].shakes = *vibration;
    return ERROR_SUCCESS;
}
__declspec(dllexport) DWORD WINAPI XInputGetBatteryInformation(DWORD slot, BYTE of, XINPUT_BATTERY_INFORMATION *battery)
{
    if (slot >= XUSER_MAX_COUNT || !slots[slot].there || of != BATTERY_DEVTYPE_GAMEPAD) {
        return ERROR_DEVICE_NOT_CONNECTED;
    }
    *battery = slots[slot].battery;
    return ERROR_SUCCESS;
}

__declspec(dllexport) const char *made_up_did(void)
{
    static char did[256];
    int length = 0;
    for (int slot = 0; slot < XUSER_MAX_COUNT; ++slot) {
        length += sprintf(did + length, "%d %d ", slots[slot].shakes.wLeftMotorSpeed, slots[slot].shakes.wRightMotorSpeed);
    }
    return did;
}

__declspec(dllexport) void made_up(const char *line)
{
    unsigned slot, n[7];
    int at[6];
    if (sscanf(line, "controller %u %u %x %x %x %x %u", &slot, &n[0], &n[1], &n[2], &n[3], &n[4], &n[5]) == 7) {
        About about = { { XINPUT_DEVTYPE_GAMEPAD, n[0], n[1] }, n[2], n[3], n[4], 0, n[5] };
        slots[slot].about = about;
        memset(&slots[slot].state, 0, sizeof(slots[slot].state));
        memset(&slots[slot].shakes, 0, sizeof(slots[slot].shakes));
        memset(&slots[slot].battery, 0, sizeof(slots[slot].battery));
        slots[slot].there = TRUE;
    } else if (sscanf(line, "holds %u %u %x %d %d %d %d %d %d", &slot, &n[0], &n[1], &at[0], &at[1], &at[2], &at[3], &at[4], &at[5]) == 9) {
        XINPUT_STATE state = { n[0], { n[1], at[0], at[1], at[2], at[3], at[4], at[5] } };
        slots[slot].state = state;
    } else if (sscanf(line, "battery %u %u %u", &slot, &n[0], &n[1]) == 3) {
        slots[slot].battery.BatteryType = n[0];
        slots[slot].battery.BatteryLevel = n[1];
    } else if (sscanf(line, "away %u", &slot) == 1) {
        memset(&slots[slot], 0, sizeof(slots[slot]));
    }
}
