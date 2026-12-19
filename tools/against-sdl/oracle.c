/* SDL, reading a controller that isn't there: everything of it is real but its HID devices, its clock and its thread
 * for writing, without which it does the same every time.
 *
 *   oracle <vendor> <product> <version> <bluetooth> <usage page> <usage> <serial> <maker> <product> <interface> [<what it says>...]
 *
 * What the controller says: f<hex> is a feature report, r<hex> an input report it has sent before it is opened, and
 * a<hex>=<hex> an input report it answers an output report with that starts with the first, in which dots are any
 * digits. Then each line of input is r<hex>, an input report, or w<milliseconds>, a wait. Each is answered with the
 * gamepad's state: "-" if there is none, or its buttons' bits and its six axes.
 */
#include "SDL_internal.h"
#include <SDL3/SDL.h>
#include <SDL3/SDL_hidapi.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "joystick/hidapi/SDL_hidapijoystick_c.h"
#include "joystick/hidapi/SDL_hidapi_rumble.h"
#include <wchar.h>

typedef struct { int length; Uint8 data[512]; } Report;
typedef struct { const char *asked; Report said; } Answer;

static Uint64 now = SDL_NS_PER_SECOND;
static struct SDL_hid_device_info info;
static Report features[256], queue[64];
static Answer answers[32];
static int queued, answering;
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
static void push(Report report)
{
    if (queued == SDL_arraysize(queue)) {
        fputs("too many reports wait\n", stderr);
        exit(1);
    }
    queue[queued++] = report;
}
int SDL_hid_write(SDL_hid_device *dev, const unsigned char *data, size_t length)
{
    for (int i = 0; i < answering; ++i) {
        const char *asked = answers[i].asked;
        size_t at = 0;
        for (; asked[at * 2] != '=' && at < length; ++at) {
            char byte[3];
            snprintf(byte, sizeof(byte), "%02x", data[at]);
            if (asked[at * 2] != '.' && memcmp(byte, asked + at * 2, 2) != 0) {
                break;
            }
        }
        if (asked[at * 2] == '=') {
            push(answers[i].said);
            break;
        }
    }
    return (int)length;
}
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
        now += SDL_MS_TO_NS(SDL_max(milliseconds, 0));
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

bool SDL_HIDAPI_LockRumble(void) { return true; }
void SDL_HIDAPI_UnlockRumble(void) {}
void SDL_HIDAPI_QuitRumble(void) {}
bool SDL_HIDAPI_GetPendingRumbleLocked(SDL_HIDAPI_Device *device, Uint8 **data, int **size, int *maximum_size) { return false; }
int SDL_HIDAPI_SendRumble(SDL_HIDAPI_Device *device, const Uint8 *data, int size) { return SDL_hid_write(device->dev, data, size); }
int SDL_HIDAPI_SendRumbleAndUnlock(SDL_HIDAPI_Device *device, const Uint8 *data, int size) { return SDL_hid_write(device->dev, data, size); }
int SDL_HIDAPI_SendRumbleWithCallbackAndUnlock(SDL_HIDAPI_Device *device, const Uint8 *data, int size, SDL_HIDAPI_RumbleSentCallback callback, void *userdata)
{
    SDL_hid_write(device->dev, data, size);
    if (callback) {
        callback(userdata);
    }
    return size;
}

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

    if (argc < 11) {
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
    info.interface_number = atoi(argv[10]);
    for (int i = 11; i < argc; ++i) {
        Report report = read_hex(argv[i] + 1);
        if (argv[i][0] == 'f') {
            features[report.data[0]] = report;
        } else if (argv[i][0] == 'a') {
            answers[answering++] = (Answer){ argv[i] + 1, read_hex(strchr(argv[i], '=') + 1) };
        } else {
            push(report);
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
            push(read_hex(line + 1));
        } else {
            now += SDL_MS_TO_NS(atoi(line + 1));
        }
        answer();
    }
    return 0;
}
