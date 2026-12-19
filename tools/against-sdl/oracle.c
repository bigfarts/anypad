/* SDL, reading a controller that isn't there: everything of it is real but its HID devices, its clock and its thread
 * for writing, without which it does the same every time.
 *
 *   oracle <vendor> <product> <version> <bluetooth> <usage page> <usage> <serial> <maker> <product>
 *          <interface> <its class> <subclass> <protocol> [<what it says>...]
 *
 * What the controller says: f<hex> is a feature report, r<hex> an input report it has sent before it is opened, and
 * a<hex>=<hex> an input report it answers an output report with that starts with the first, in which dots are any
 * digits. c<hex>=<hex> is the same for the commands it takes on its second USB interface, and d<hex> is its report
 * descriptor. Then each line of input is r<hex>, an input report 150 ms after the last line, w<milliseconds>,
 * a wait, or something that is asked of the gamepad: p<number>, the player whose it is from now on, m<low> <high> <milliseconds> and t<left> <right>
 * <milliseconds>, its rumble and its triggers', c<red> <green> <blue>, its light, s<0 or 1>, its sensors, and e<hex>, a
 * report of its own kind. x stops SDL from asking for the last rumble again by itself. Each is answered with the gamepad's state (see state.h). i is answered with what the gamepad
 * is, n with how many milliseconds have passed and which gamepad it is, by a number, and l with what it has been sent since the last one and hasn't answered: w<hex> is a report and f<hex> a feature
 * report.
 */
#include "SDL_internal.h"
#include <SDL3/SDL.h>
#include <SDL3/SDL_hidapi.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "joystick/SDL_sysjoystick.h"
#include "joystick/hidapi/SDL_hidapijoystick_c.h"
#include "joystick/hidapi/SDL_hidapi_rumble.h"
#include "misc/SDL_libusb.h"
#include <wchar.h>
#include "state.h"

typedef struct { int length; Uint8 data[512]; } Report;
typedef struct { const char *asked; Report said; } Answer;

static Uint64 now = SDL_NS_PER_SECOND;
static struct SDL_hid_device_info info;
static Report features[256], queue[64], descriptor;
static Answer answers[32], commands[32];
static int queued, answering, commanding;
/* What the second interface has still to say. */
static Report answered;
static int handle;
/* What it has been sent and hasn't answered. */
static struct { char kind; Report report; } sent[256];
static int sending;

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
static void log_sent(char kind, const unsigned char *data, size_t length)
{
    if (sending == SDL_arraysize(sent)) {
        memmove(sent, sent + 1, --sending * sizeof(*sent));
    }
    sent[sending].kind = kind;
    sent[sending].report.length = (int)SDL_min(length, sizeof(sent->report.data));
    memcpy(sent[sending].report.data, data, sent[sending].report.length);
    ++sending;
}
static const Report *find(const Answer *answers, int count, const unsigned char *data, size_t length)
{
    for (int i = 0; i < count; ++i) {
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
            return &answers[i].said;
        }
    }
    return NULL;
}
int SDL_hid_write(SDL_hid_device *dev, const unsigned char *data, size_t length)
{
    const Report *said = find(answers, answering, data, length);
    if (said) {
        push(*said);
    } else {
        log_sent('w', data, length);
    }
    return (int)length;
}
int SDL_hid_send_feature_report(SDL_hid_device *dev, const unsigned char *data, size_t length)
{
    log_sent('f', data, length);
    return (int)length;
}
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
int SDL_hid_get_report_descriptor(SDL_hid_device *dev, unsigned char *buf, size_t size)
{
    memcpy(buf, descriptor.data, descriptor.length);
    return descriptor.length ? descriptor.length : -1;
}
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
SDL_PropertiesID SDL_hid_get_properties(SDL_hid_device *dev)
{
    static SDL_PropertiesID properties;
    if (!properties) {
        properties = SDL_CreateProperties();
        SDL_SetPointerProperty(properties, SDL_PROP_HIDAPI_LIBUSB_DEVICE_HANDLE_POINTER, &handle);
    }
    return properties;
}

/* The second interface, with an endpoint each way. */
static const struct libusb_endpoint_descriptor endpoints[] = {
    { .bEndpointAddress = LIBUSB_ENDPOINT_OUT | 2, .bmAttributes = LIBUSB_TRANSFER_TYPE_BULK },
    { .bEndpointAddress = LIBUSB_ENDPOINT_IN | 2, .bmAttributes = LIBUSB_TRANSFER_TYPE_BULK },
};
static const struct libusb_interface_descriptor second = { .bInterfaceNumber = 1, .bNumEndpoints = 2, .endpoint = endpoints };
static const struct libusb_interface interfaces[] = { { &second, 1 } };
static struct libusb_config_descriptor configuration = { .bNumInterfaces = 1, .interface = interfaces };
static int no_usb(libusb_context **context) { return LIBUSB_ERROR_OTHER; }
static libusb_device *usb_device(libusb_device_handle *handle) { return NULL; }
static int usb_configuration(libusb_device *device, uint8_t index, struct libusb_config_descriptor **config) { *config = &configuration; return 0; }
static void usb_free(struct libusb_config_descriptor *config) {}
static int usb_detach(libusb_device_handle *handle, int on) { return 0; }
static int usb_claim(libusb_device_handle *handle, int number) { return 0; }
static int usb_bulk(libusb_device_handle *handle, unsigned char endpoint, unsigned char *data, int length, int *moved, unsigned int timeout)
{
    if (!(endpoint & LIBUSB_ENDPOINT_IN)) {
        const Report *said = find(commands, commanding, data, length);
        answered = said ? *said : (Report){ 0 };
        log_sent('w', data, length);
        *moved = length;
        return 0;
    }
    if (!answered.length) {
        return LIBUSB_ERROR_TIMEOUT;
    }
    *moved = SDL_min(length, answered.length);
    memcpy(data, answered.data, *moved);
    memmove(answered.data, answered.data + *moved, answered.length -= *moved);
    return 0;
}
bool SDL_InitLibUSB(SDL_LibUSBContext **context)
{
    static SDL_LibUSBContext usb = {
        .init = no_usb, .get_device = usb_device, .get_config_descriptor = usb_configuration, .free_config_descriptor = usb_free,
        .set_auto_detach_kernel_driver = usb_detach, .claim_interface = usb_claim, .release_interface = usb_claim, .bulk_transfer = usb_bulk,
    };
    *context = &usb;
    return true;
}
void SDL_QuitLibUSB(void) {}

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

static SDL_Gamepad *pad;

/* Which gamepad there is now. */
static SDL_JoystickID id;

static void update(void)
{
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
}

/* Let time pass, as a game does that looks 100 times a second. */
static void pass(int milliseconds)
{
    for (; milliseconds > 0; milliseconds -= 10) {
        now += SDL_MS_TO_NS(SDL_min(milliseconds, 10));
        update();
    }
}

static void answer(void)
{
    update();
    print_state(pad);
}

int main(int argc, char **argv)
{
    static char line[2048];

    if (argc < 14) {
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
    info.interface_class = atoi(argv[11]);
    info.interface_subclass = atoi(argv[12]);
    info.interface_protocol = atoi(argv[13]);
    for (int i = 14; i < argc; ++i) {
        Report report = read_hex(argv[i] + 1);
        if (argv[i][0] == 'f') {
            features[report.data[0]] = report;
        } else if (argv[i][0] == 'a') {
            answers[answering++] = (Answer){ argv[i] + 1, read_hex(strchr(argv[i], '=') + 1) };
        } else if (argv[i][0] == 'd') {
            descriptor = report;
        } else if (argv[i][0] == 'c') {
            commands[commanding++] = (Answer){ argv[i] + 1, read_hex(strchr(argv[i], '=') + 1) };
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
        if (line[0] == 'i') {
            print_about(pad);
            continue;
        }
        if (line[0] == 'n') {
            printf("%llu %u\n", (unsigned long long)SDL_NS_TO_MS(now), (unsigned)id);
            fflush(stdout);
            continue;
        }
        if (line[0] == 'l') {
            for (int i = 0; i < sending; ++i) {
                putchar(sent[i].kind);
                for (int at = 0; at < sent[i].report.length; ++at) {
                    printf("%02x", sent[i].report.data[at]);
                }
                putchar(' ');
            }
            putchar('\n');
            fflush(stdout);
            sending = 0;
            continue;
        }
        if (ask(pad, line)) {
            /* (Its state comes next.) */
        } else if (line[0] == 'x') {
            SDL_Joystick *joystick = SDL_GetGamepadJoystick(pad);
            if (joystick) {
                joystick->rumble_resend = 0;
            }
        } else if (line[0] == 'e') {
            Report effect = read_hex(line + 1);
            SDL_SendGamepadEffect(pad, effect.data, effect.length);
        } else if (line[0] == 'r') {
            /* (Long enough after the last that no button is held back, and too short to seem gone.) */
            pass(150);
            push(read_hex(line + 1));
        } else {
            pass(atoi(line + 1));
        }
        answer();
    }
    return 0;
}
