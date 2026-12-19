/* SDL, reading a controller that isn't there: everything of it is real but its HID devices and its clock.
 *
 *   oracle <vendor> <product> <version> <bluetooth> <usage page> <usage> <serial> <maker> <product> [<what it says>...]
 *
 * What the controller says: f<hex> is a feature report, r<hex> an input report it has sent before it is opened. Then
 * each line of input is r<hex>, an input report, or w<milliseconds>, a wait. Each is answered with the gamepad's state:
 * "-" if there is none, or its buttons' bits and its six axes.
 */
#include "SDL_internal.h"
#include <SDL3/SDL.h>
#include <SDL3/SDL_hidapi.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

typedef struct { int length; Uint8 data[512]; } Report;

static Uint64 now = SDL_NS_PER_SECOND;
static struct SDL_hid_device_info info;
static Report features[256], queue[64];
static int queued;
static int handle;

Uint64 SDL_GetTicksNS(void) { return now; }
Uint64 SDL_GetTicks(void) { return SDL_NS_TO_MS(now); }
void SDL_DelayNS(Uint64 ns) { now += ns; }
void SDL_DelayPrecise(Uint64 ns) { now += ns; }
void SDL_Delay(Uint32 ms) { now += SDL_MS_TO_NS(ms); }

int SDL_hid_init(void) { return 0; }
int SDL_hid_exit(void) { return 0; }
Uint32 SDL_hid_device_change_count(void) { return 1; }
struct SDL_hid_device_info *SDL_hid_enumerate(unsigned short vendor, unsigned short product)
{
    struct SDL_hid_device_info *copy = (struct SDL_hid_device_info *)malloc(sizeof(info));
    *copy = info;
    return copy;
}
void SDL_hid_free_enumeration(struct SDL_hid_device_info *devs) { free(devs); }
SDL_hid_device *SDL_hid_open_path(const char *path) { return (SDL_hid_device *)&handle; }
SDL_hid_device *SDL_hid_open(unsigned short vendor, unsigned short product, const wchar_t *serial) { return NULL; }
int SDL_hid_close(SDL_hid_device *dev) { return 0; }
int SDL_hid_set_nonblocking(SDL_hid_device *dev, int nonblock) { return 0; }
int SDL_hid_write(SDL_hid_device *dev, const unsigned char *data, size_t length) { return (int)length; }
int SDL_hid_send_feature_report(SDL_hid_device *dev, const unsigned char *data, size_t length) { return (int)length; }
int SDL_hid_get_feature_report(SDL_hid_device *dev, unsigned char *data, size_t length)
{
    Report *feature = &features[data[0]];
    if (!feature->length) {
        return -1;
    }
    length = SDL_min(length, (size_t)feature->length);
    memcpy(data, feature->data, length);
    return (int)length;
}
int SDL_hid_get_input_report(SDL_hid_device *dev, unsigned char *data, size_t length) { return -1; }
int SDL_hid_get_report_descriptor(SDL_hid_device *dev, unsigned char *buf, size_t size) { return -1; }
int SDL_hid_read_timeout(SDL_hid_device *dev, unsigned char *data, size_t length, int milliseconds)
{
    if (!queued) {
        return 0;
    }
    length = SDL_min(length, (size_t)queue[0].length);
    memcpy(data, queue[0].data, length);
    memmove(queue, queue + 1, --queued * sizeof(*queue));
    return (int)length;
}
int SDL_hid_read(SDL_hid_device *dev, unsigned char *data, size_t length) { return SDL_hid_read_timeout(dev, data, length, 0); }
struct SDL_hid_device_info *SDL_hid_get_device_info(SDL_hid_device *dev) { return &info; }
SDL_PropertiesID SDL_hid_get_properties(SDL_hid_device *dev) { return 0; }

static Report read_hex(const char *hex)
{
    Report report = { 0 };
    unsigned byte;
    while (sscanf(hex, "%2x", &byte) == 1) {
        report.data[report.length++] = (Uint8)byte;
        hex += 2;
    }
    return report;
}

static wchar_t *wide(const char *text)
{
    size_t size = strlen(text) + 1;
    wchar_t *copy = (wchar_t *)calloc(size, sizeof(*copy));
    for (size_t i = 0; i < size; ++i) {
        copy[i] = (unsigned char)text[i];
    }
    return copy;
}

static void answer(void)
{
    static SDL_Gamepad *pad;
    static SDL_JoystickID id;
    int count = 0;
    SDL_JoystickID *ids;

    SDL_UpdateGamepads();
    ids = SDL_GetGamepads(&count);
    if (pad && (count == 0 || ids[0] != id)) {
        SDL_CloseGamepad(pad);
        pad = NULL;
    }
    if (!pad && count) {
        id = ids[0];
        pad = SDL_OpenGamepad(id);
    }
    SDL_free(ids);
    SDL_FlushEvents(SDL_EVENT_FIRST, SDL_EVENT_LAST);
    if (!pad) {
        puts("-");
    } else {
        unsigned held = 0;
        for (int button = 0; button < SDL_GAMEPAD_BUTTON_COUNT; ++button) {
            held |= (unsigned)SDL_GetGamepadButton(pad, (SDL_GamepadButton)button) << button;
        }
        printf("%x", held);
        for (int axis = 0; axis < SDL_GAMEPAD_AXIS_COUNT; ++axis) {
            printf(" %d", SDL_GetGamepadAxis(pad, (SDL_GamepadAxis)axis));
        }
        putchar('\n');
    }
    fflush(stdout);
}

int main(int argc, char **argv)
{
    static char line[2048];

    if (argc < 10) {
        return 2;
    }
    info.path = "there";
    info.vendor_id = (unsigned short)strtoul(argv[1], NULL, 16);
    info.product_id = (unsigned short)strtoul(argv[2], NULL, 16);
    info.release_number = (unsigned short)strtoul(argv[3], NULL, 16);
    info.bus_type = atoi(argv[4]) ? SDL_HID_API_BUS_BLUETOOTH : SDL_HID_API_BUS_USB;
    info.usage_page = (unsigned short)strtoul(argv[5], NULL, 16);
    info.usage = (unsigned short)strtoul(argv[6], NULL, 16);
    info.serial_number = wide(argv[7]);
    info.manufacturer_string = wide(argv[8]);
    info.product_string = wide(argv[9]);
    info.interface_number = -1;
    for (int i = 10; i < argc; ++i) {
        Report report = read_hex(argv[i] + 1);
        if (argv[i][0] == 'f') {
            features[report.data[0]] = report;
        } else {
            queue[queued++] = report;
        }
    }

    SDL_SetHint(SDL_HINT_JOYSTICK_MFI, "0");
    SDL_SetHint(SDL_HINT_JOYSTICK_IOKIT, "0");
    SDL_SetHint(SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, "1");
    SDL_SetMainReady();
    if (!SDL_Init(SDL_INIT_GAMEPAD)) {
        fprintf(stderr, "SDL_Init: %s\n", SDL_GetError());
        return 1;
    }
    answer();
    while (fgets(line, sizeof(line), stdin)) {
        if (line[0] == 'r') {
            /* (Long enough after the last that no button is held back, and too short to seem gone.) */
            now += SDL_MS_TO_NS(300);
            queue[queued++] = read_hex(line + 1);
        } else {
            now += SDL_MS_TO_NS(atoi(line + 1));
        }
        answer();
    }
    return 0;
}
