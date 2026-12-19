/* A dinput8.dll with one made-up joystick, for SDL and the tests alike. `made_up` is told of it, a line at a time with
   tabs between:
     joystick <path> <vendor> <product> <name> <object>...   there is one, with these: x y z X Y Z (the turns) s (a
                                                             slider) b p (a hat) ? (an axis of no kind), and a ! after
                                                             one that can't be set up, and =<number> where it is. And
                                                             f if it has motors
     set <number>...                                         where each of them is now
     gone                                                    it is unplugged
   `made_up_did` says what its motors do. */
#define COBJMACROS
#define DIRECTINPUT_VERSION 0x0800
#include <dinput.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

#define MOST 256
#define KEPT 128

typedef struct {
    const GUID *kind;
    DWORD type;
    BOOL fixed;
    LONG at;
} Object;

static CRITICAL_SECTION lock;
static struct {
    BOOL there;
    GUID id;
    WCHAR path[MAX_PATH], name[MAX_PATH];
    DWORD ids;
    Object objects[MOST];
    int count;
    BOOL forces;
} made;

/* (Each that is opened has its own format and its own changes.) */
typedef struct {
    IDirectInputDevice8W face;
    LONG references;
    DWORD offsets[MOST], size, kept, length, sequence;
    BOOL exclusive, acquired;
    HANDLE changed;
    DIDEVICEOBJECTDATA changes[KEPT];
} Opened;

static Opened *opened[16];

static DIEFFECT effect;
static DIPERIODIC wave;
static DWORD axes[2], commands, starts, centers;
static LONG directions[2];
static BOOL is_sine;
static Opened *effects;

static HRESULT WINAPI device_query(IDirectInputDevice8W *face, REFIID id, void **out) { *out = NULL; return E_NOINTERFACE; }
static ULONG WINAPI device_add(IDirectInputDevice8W *face) { return InterlockedIncrement(&((Opened *)face)->references); }
static ULONG WINAPI device_release(IDirectInputDevice8W *face)
{
    Opened *this = (Opened *)face;
    ULONG left = InterlockedDecrement(&this->references);
    if (!left) {
        EnterCriticalSection(&lock);
        for (int i = 0; i < 16; ++i) {
            if (opened[i] == this) {
                opened[i] = NULL;
            }
        }
        LeaveCriticalSection(&lock);
        free(this);
    }
    return left;
}
static HRESULT WINAPI device_capabilities(IDirectInputDevice8W *face, DIDEVCAPS *capabilities)
{
    if (capabilities->dwSize != sizeof(*capabilities)) {
        return DIERR_INVALIDPARAM;
    }
    capabilities->dwFlags = DIDC_ATTACHED | (made.forces ? DIDC_FORCEFEEDBACK : 0);
    return DI_OK;
}
static HRESULT WINAPI device_objects(IDirectInputDevice8W *face, LPDIENUMDEVICEOBJECTSCALLBACKW found, void *context, DWORD kinds)
{
    for (int i = 0; i < made.count; ++i) {
        DIDEVICEOBJECTINSTANCEW about = { sizeof(about) };
        about.guidType = *made.objects[i].kind;
        about.dwType = made.objects[i].type;
        if ((about.dwType & kinds & 0xff) && found(&about, context) == DIENUM_STOP) {
            break;
        }
    }
    return DI_OK;
}
static HRESULT WINAPI device_get(IDirectInputDevice8W *face, REFGUID what, DIPROPHEADER *header)
{
    if (what == DIPROP_GUIDANDPATH) {
        wcscpy(((DIPROPGUIDANDPATH *)header)->wszPath, made.path);
    } else if (what == DIPROP_PRODUCTNAME) {
        wcscpy(((DIPROPSTRING *)header)->wsz, made.name);
    } else if (what == DIPROP_VIDPID) {
        ((DIPROPDWORD *)header)->dwData = made.ids;
    } else {
        return DIERR_UNSUPPORTED;
    }
    return DI_OK;
}
static HRESULT WINAPI device_set(IDirectInputDevice8W *face, REFGUID what, const DIPROPHEADER *header)
{
    if (what == DIPROP_BUFFERSIZE) {
        ((Opened *)face)->kept = min(((const DIPROPDWORD *)header)->dwData, KEPT);
        return DI_OK;
    }
    if (what == DIPROP_AUTOCENTER && made.forces) {
        centers = ((const DIPROPDWORD *)header)->dwData;
        return DI_OK;
    }
    if (what != DIPROP_RANGE && what != DIPROP_DEADZONE) {
        return DIERR_UNSUPPORTED;
    }
    if (header->dwHow != DIPH_BYID) {
        return DIERR_INVALIDPARAM;
    }
    /* (Nothing here has any other range.) */
    if (what == DIPROP_RANGE && (((const DIPROPRANGE *)header)->lMin != -32768 || ((const DIPROPRANGE *)header)->lMax != 32767)) {
        return DIERR_INVALIDPARAM;
    }
    for (int i = 0; i < made.count; ++i) {
        if (made.objects[i].type == header->dwObj) {
            return made.objects[i].fixed ? DIERR_UNSUPPORTED : DI_OK;
        }
    }
    return DIERR_OBJECTNOTFOUND;
}
static HRESULT WINAPI device_acquire(IDirectInputDevice8W *face)
{
    Opened *this = (Opened *)face;
    if (!made.there) {
        return DIERR_UNPLUGGED;
    }
    if (!this->size) {
        return DIERR_INVALIDPARAM;
    }
    HRESULT result = this->acquired ? S_FALSE : DI_OK;
    this->acquired = TRUE;
    return result;
}
static HRESULT WINAPI device_unacquire(IDirectInputDevice8W *face) { ((Opened *)face)->acquired = FALSE; return DI_OK; }
static HRESULT ready(Opened *this)
{
    if (this->acquired && !made.there) {
        this->acquired = FALSE;
        return DIERR_INPUTLOST;
    }
    return this->acquired ? DI_OK : DIERR_NOTACQUIRED;
}
static HRESULT WINAPI device_state(IDirectInputDevice8W *face, DWORD size, void *state)
{
    Opened *this = (Opened *)face;
    HRESULT result = ready(this);
    if (FAILED(result)) {
        return result;
    }
    if (size != this->size) {
        return DIERR_INVALIDPARAM;
    }
    EnterCriticalSection(&lock);
    memset(state, 0, size);
    /* (Hats that aren't there are in their middle.) */
    memset((char *)state + DIJOFS_POV(0), 0xff, 4 * sizeof(DWORD));
    for (int i = 0; i < made.count; ++i) {
        if (this->offsets[i] == ~0u) {
            continue;
        }
        if (made.objects[i].type & DIDFT_BUTTON) {
            ((BYTE *)state)[this->offsets[i]] = made.objects[i].at ? 0x80 : 0;
        } else {
            memcpy((char *)state + this->offsets[i], &made.objects[i].at, sizeof(LONG));
        }
    }
    LeaveCriticalSection(&lock);
    return DI_OK;
}
static HRESULT WINAPI device_data(IDirectInputDevice8W *face, DWORD size, DIDEVICEOBJECTDATA *data, DWORD *count, DWORD flags)
{
    Opened *this = (Opened *)face;
    HRESULT result = ready(this);
    if (FAILED(result)) {
        return result;
    }
    if (!this->kept) {
        return DIERR_NOTBUFFERED;
    }
    EnterCriticalSection(&lock);
    DWORD given = min(*count, this->length);
    memcpy(data, this->changes, given * sizeof(*data));
    memmove(this->changes, this->changes + given, (this->length - given) * sizeof(*data));
    this->length -= given;
    *count = given;
    LeaveCriticalSection(&lock);
    return DI_OK;
}
static HRESULT WINAPI device_format(IDirectInputDevice8W *face, const DIDATAFORMAT *format)
{
    Opened *this = (Opened *)face;
    memset(this->offsets, 0xff, sizeof(this->offsets));
    this->size = format->dwDataSize;
    /* Each place is for the first there is of its kind that has none. */
    for (DWORD place = 0; place < format->dwNumObjs; ++place) {
        const DIOBJECTDATAFORMAT *wanted = &format->rgodf[place];
        DWORD aspect = wanted->dwFlags & DIDOI_ASPECTMASK;
        int i;
        for (i = 0; i < made.count; ++i) {
            const Object *object = &made.objects[i];
            if (this->offsets[i] == ~0u && (object->type & wanted->dwType & 0xff) && (!wanted->pguid || IsEqualGUID(wanted->pguid, object->kind)) &&
                (!aspect || ((object->type & DIDFT_AXIS) && aspect == DIDOI_ASPECTPOSITION))) {
                this->offsets[i] = wanted->dwOfs;
                break;
            }
        }
        if (i == made.count && !(wanted->dwType & 0x80000000)) {
            return DIERR_INVALIDPARAM;
        }
    }
    return DI_OK;
}
static HRESULT WINAPI device_notify(IDirectInputDevice8W *face, HANDLE changed) { ((Opened *)face)->changed = changed; return DI_OK; }
static HRESULT WINAPI device_level(IDirectInputDevice8W *face, HWND window, DWORD flags)
{
    /* (As Windows does.) */
    ((Opened *)face)->exclusive = (flags & DISCL_EXCLUSIVE) != 0;
    return flags == (DISCL_NONEXCLUSIVE | DISCL_BACKGROUND) || IsWindow(window) ? DI_OK : E_HANDLE;
}
static HRESULT WINAPI device_poll(IDirectInputDevice8W *face) { return ready((Opened *)face); }

/* What its motors play. There is one effect, or none. */
static HRESULT forceful(Opened *this)
{
    HRESULT result = ready(this);
    if (!made.forces) {
        return DIERR_UNSUPPORTED;
    }
    return result == DIERR_INPUTLOST ? result : this->exclusive && SUCCEEDED(result) ? DI_OK : DIERR_NOTEXCLUSIVEACQUIRED;
}
static HRESULT WINAPI device_command(IDirectInputDevice8W *face, DWORD command)
{
    HRESULT result = forceful((Opened *)face);
    if (SUCCEEDED(result)) {
        commands = command == DISFFC_RESET ? command : commands * 256 + command;
        starts = 0;
    }
    return result;
}

static void copy_effect(const DIEFFECT *from)
{
    effect = *from;
    memset(&wave, 0, sizeof(wave));
    memcpy(&wave, from->lpvTypeSpecificParams, min(sizeof(wave), from->cbTypeSpecificParams));
    memcpy(axes, from->rgdwAxes, sizeof(DWORD) * min(2, from->cAxes));
    memcpy(directions, from->rglDirection, sizeof(LONG) * min(2, from->cAxes));
}
static ULONG WINAPI effect_add(IDirectInputEffect *face) { return 2; }
static ULONG WINAPI effect_release(IDirectInputEffect *face) { return 1; }
static HRESULT WINAPI effect_set(IDirectInputEffect *face, const DIEFFECT *from, DWORD which)
{
    HRESULT result = forceful(effects);
    if (SUCCEEDED(result) && which != (DIEP_DURATION | DIEP_TYPESPECIFICPARAMS)) {
        return DIERR_INVALIDPARAM;
    }
    if (SUCCEEDED(result)) {
        copy_effect(from);
    }
    return result;
}
static HRESULT WINAPI effect_start(IDirectInputEffect *face, DWORD times, DWORD flags)
{
    HRESULT result = forceful(effects);
    if (SUCCEEDED(result)) {
        starts += times;
    }
    return result;
}
static HRESULT WINAPI effect_unload(IDirectInputEffect *face) { starts = 0; return DI_OK; }
static IDirectInputEffectVtbl effect_functions = {
    .AddRef = effect_add, .Release = effect_release, .SetParameters = effect_set, .Start = effect_start, .Unload = effect_unload,
};
static IDirectInputEffect the_effect = { &effect_functions };
static HRESULT WINAPI device_effect(IDirectInputDevice8W *face, REFGUID kind, const DIEFFECT *from, IDirectInputEffect **out, IUnknown *outer)
{
    HRESULT result = forceful((Opened *)face);
    if (SUCCEEDED(result)) {
        is_sine = IsEqualGUID(kind, &GUID_Sine);
        effects = (Opened *)face;
        copy_effect(from);
        *out = &the_effect;
    }
    return result;
}

__declspec(dllexport) const char *made_up_did(void)
{
    static char did[1024];
    strcpy(did, "nothing");
    if (starts) {
        snprintf(did, sizeof(did), "%s %lx %lu: %lu %lx %lu %lu %lu %lx %lu, %lu %ld %lu %ld, %d %lu, %lu %ld %lu %lu", is_sine ? "sine" : "other", commands, centers, effect.dwSize,
                 effect.dwFlags, effect.dwDuration, effect.dwSamplePeriod, effect.dwGain, effect.dwTriggerButton, effect.cAxes, axes[0], directions[0], axes[1],
                 directions[1], effect.lpEnvelope != NULL, effect.dwStartDelay, wave.dwMagnitude, wave.lOffset, wave.dwPhase, wave.dwPeriod);
    }
    return did;
}

static IDirectInputDevice8WVtbl device_functions = {
    .QueryInterface = device_query, .AddRef = device_add, .Release = device_release, .GetCapabilities = device_capabilities,
    .EnumObjects = device_objects, .GetProperty = device_get, .SetProperty = device_set, .Acquire = device_acquire,
    .Unacquire = device_unacquire, .GetDeviceState = device_state, .GetDeviceData = device_data, .SetDataFormat = device_format,
    .SetEventNotification = device_notify, .SetCooperativeLevel = device_level, .SendForceFeedbackCommand = device_command, .Poll = device_poll,
    .CreateEffect = device_effect,
};

static HRESULT WINAPI query(IDirectInput8W *face, REFIID id, void **out) { *out = face; return S_OK; }
static ULONG WINAPI add(IDirectInput8W *face) { return 2; }
static ULONG WINAPI release(IDirectInput8W *face) { return 1; }
static HRESULT WINAPI create(IDirectInput8W *face, REFGUID id, IDirectInputDevice8W **device, IUnknown *outer)
{
    if (!made.there || !IsEqualGUID(id, &made.id)) {
        return DIERR_DEVICENOTREG;
    }
    Opened *new = calloc(1, sizeof(*new));
    new->face.lpVtbl = &device_functions;
    new->references = 1;
    memset(new->offsets, 0xff, sizeof(new->offsets));
    EnterCriticalSection(&lock);
    for (int i = 0; i < 16; ++i) {
        if (!opened[i]) {
            opened[i] = new;
            break;
        }
    }
    LeaveCriticalSection(&lock);
    *device = &new->face;
    return DI_OK;
}
static HRESULT WINAPI devices(IDirectInput8W *face, DWORD kind, LPDIENUMDEVICESCALLBACKW found, void *context, DWORD flags)
{
    if (made.there && kind == DI8DEVCLASS_GAMECTRL) {
        DIDEVICEINSTANCEW about = { sizeof(about) };
        about.guidInstance = made.id;
        about.dwDevType = DI8DEVTYPE_GAMEPAD | DIDEVTYPE_HID;
        wcscpy(about.tszProductName, made.name);
        found(&about, context);
    }
    return DI_OK;
}
static HRESULT WINAPI initialize(IDirectInput8W *face, HINSTANCE program, DWORD version) { return version == DIRECTINPUT_VERSION ? DI_OK : DIERR_OLDDIRECTINPUTVERSION; }

static IDirectInput8WVtbl functions = {
    .QueryInterface = query, .AddRef = add, .Release = release, .CreateDevice = create, .EnumDevices = devices, .Initialize = initialize,
};
static IDirectInput8W direct_input = { &functions };

__declspec(dllexport) HRESULT WINAPI DirectInput8Create(HINSTANCE program, DWORD version, REFIID id, void **out, IUnknown *outer)
{
    *out = &direct_input;
    return DI_OK;
}

static void set(char *numbers)
{
    LONG before[MOST];
    EnterCriticalSection(&lock);
    for (int i = 0; i < made.count; ++i) {
        before[i] = made.objects[i].at;
        made.objects[i].at = (LONG)strtoll(numbers ? strtok(i ? NULL : numbers, "\t") : "0", NULL, 10);
    }
    for (int one = 0; one < 16; ++one) {
        Opened *this = opened[one];
        if (!this || !this->acquired) {
            continue;
        }
        ++this->sequence;
        for (int i = 0; i < made.count; ++i) {
            if (made.objects[i].at != before[i] && this->offsets[i] != ~0u && this->length < this->kept) {
                DIDEVICEOBJECTDATA change = { this->offsets[i], made.objects[i].at, 0, this->sequence };
                if (made.objects[i].type & DIDFT_BUTTON) {
                    change.dwData = made.objects[i].at ? 0x80 : 0;
                }
                this->changes[this->length++] = change;
            }
        }
        if (this->changed) {
            SetEvent(this->changed);
        }
    }
    LeaveCriticalSection(&lock);
}

__declspec(dllexport) void made_up(const char *line)
{
    static const struct { char letter; const GUID *kind; DWORD type; } KINDS[] = {
        { 'x', &GUID_XAxis, DIDFT_ABSAXIS }, { 'y', &GUID_YAxis, DIDFT_ABSAXIS }, { 'z', &GUID_ZAxis, DIDFT_ABSAXIS },
        { 'X', &GUID_RxAxis, DIDFT_ABSAXIS }, { 'Y', &GUID_RyAxis, DIDFT_ABSAXIS }, { 'Z', &GUID_RzAxis, DIDFT_ABSAXIS },
        { 's', &GUID_Slider, DIDFT_ABSAXIS }, { '?', &GUID_Unknown, DIDFT_ABSAXIS }, { 'b', &GUID_Button, DIDFT_PSHBUTTON }, { 'p', &GUID_POV, DIDFT_POV },
    };
    char *copy = strdup(line), *rest = strchr(copy, '\t');
    if (rest) {
        *rest++ = 0;
    }
    if (!strcmp(copy, "joystick")) {
        made.there = FALSE;
        made.count = 0;
        made.forces = FALSE;
        starts = commands = centers = 0;
        ++made.id.Data1;
        char *path = strtok(rest, "\t"), *vendor = strtok(NULL, "\t"), *product = strtok(NULL, "\t"), *name = strtok(NULL, "\t"), *object;
        MultiByteToWideChar(CP_UTF8, 0, path, -1, made.path, MAX_PATH);
        MultiByteToWideChar(CP_UTF8, 0, name, -1, made.name, MAX_PATH);
        made.ids = MAKELONG(strtoul(vendor, NULL, 16), strtoul(product, NULL, 16));
        while ((object = strtok(NULL, "\t")) && made.count < MOST) {
            made.forces |= object[0] == 'f';
            for (int i = 0; i < ARRAYSIZE(KINDS); ++i) {
                if (KINDS[i].letter == object[0]) {
                    const char *at = strchr(object, '=');
                    Object new = { KINDS[i].kind, KINDS[i].type | DIDFT_MAKEINSTANCE(made.count), object[1] == '!', at ? (LONG)strtoll(at + 1, NULL, 10) : 0 };
                    made.objects[made.count++] = new;
                }
            }
        }
        made.there = TRUE;
    } else if (!strcmp(copy, "set")) {
        set(rest);
    } else if (!strcmp(copy, "gone")) {
        made.there = FALSE;
        for (int i = 0; i < 16; ++i) {
            if (opened[i] && opened[i]->changed) {
                SetEvent(opened[i]->changed);
            }
        }
    }
    free(copy);
}

BOOL WINAPI DllMain(HINSTANCE library, DWORD why, void *reserved)
{
    if (why == DLL_PROCESS_ATTACH) {
        InitializeCriticalSection(&lock);
    }
    return TRUE;
}
