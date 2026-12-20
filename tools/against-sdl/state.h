/* What an oracle says of SDL's gamepad, and asks of it.
 *
 * A state is "-" if there is no gamepad, or its buttons' bits and its six axes, and then, with a space before each:
 * b<power>,<percent>, its battery; f<touchpad>,<finger>,<x>,<y>,<pressure> for each finger that is on one; and
 * s<sensor>,<x>,<y>,<z>,<nanoseconds> for each thing a sensor has said since the last.
 */
static SDL_Event felt[256];
static int feelings;

/* All but its buttons and its axes. */
static void print_rest(SDL_Gamepad *pad)
{
    int percent;
    SDL_PowerState power = SDL_GetGamepadPowerInfo(pad, &percent);
    printf(" b%d,%d", (int)power, percent);
    for (int touchpad = 0; touchpad < SDL_GetNumGamepadTouchpads(pad); ++touchpad) {
        for (int finger = 0; finger < SDL_GetNumGamepadTouchpadFingers(pad, touchpad); ++finger) {
            bool down;
            float x, y, pressure;
            if (SDL_GetGamepadTouchpadFinger(pad, touchpad, finger, &down, &x, &y, &pressure) && down) {
                printf(" f%d,%d,%.9g,%.9g,%.9g", touchpad, finger, x, y, pressure);
            }
        }
    }
    for (int i = 0; i < feelings; ++i) {
        const SDL_GamepadSensorEvent *sensor = &felt[i].gsensor;
        printf(" s%d,%.9g,%.9g,%.9g,%llu", (int)sensor->sensor, sensor->data[0], sensor->data[1], sensor->data[2], (unsigned long long)sensor->sensor_timestamp);
    }
    feelings = 0;
}

static void print_state(SDL_Gamepad *pad)
{
    unsigned held = 0;

    feelings = SDL_PeepEvents(felt, SDL_arraysize(felt), SDL_GETEVENT, SDL_EVENT_GAMEPAD_SENSOR_UPDATE, SDL_EVENT_GAMEPAD_SENSOR_UPDATE);
    SDL_FlushEvents(SDL_EVENT_FIRST, SDL_EVENT_LAST);
    if (!pad) {
        puts("-");
        fflush(stdout);
        return;
    }
    for (int button = 0; button < SDL_GAMEPAD_BUTTON_COUNT; ++button) {
        held |= (unsigned)SDL_GetGamepadButton(pad, (SDL_GamepadButton)button) << button;
    }
    printf("%x", held);
    for (int axis = 0; axis < SDL_GAMEPAD_AXIS_COUNT; ++axis) {
        printf(" %d", SDL_GetGamepadAxis(pad, (SDL_GamepadAxis)axis));
    }
    print_rest(pad);
    putchar('\n');
    fflush(stdout);
}

/* With a tab between each: its name, type, vendor, product, version, firmware, id and serial number; how it is
 * connected; what it can do; each touchpad's fingers; each sensor with its rate; its buttons' and its axes' bits;
 * what is on its first four buttons; what Steam knows it by; and which player's it is. */
static void print_about(SDL_Gamepad *pad)
{
    static const struct { SDL_SensorType type; } sensors[] = {
        { SDL_SENSOR_ACCEL }, { SDL_SENSOR_GYRO }, { SDL_SENSOR_ACCEL_L }, { SDL_SENSOR_GYRO_L }, { SDL_SENSOR_ACCEL_R }, { SDL_SENSOR_GYRO_R },
    };
    static const char *const can[] = {
        SDL_PROP_GAMEPAD_CAP_RUMBLE_BOOLEAN, SDL_PROP_GAMEPAD_CAP_TRIGGER_RUMBLE_BOOLEAN, SDL_PROP_GAMEPAD_CAP_MONO_LED_BOOLEAN,
        SDL_PROP_GAMEPAD_CAP_RGB_LED_BOOLEAN, SDL_PROP_GAMEPAD_CAP_PLAYER_LED_BOOLEAN,
    };
    SDL_PropertiesID properties = SDL_GetGamepadProperties(pad);
    const char *serial;
    char guid[33];
    unsigned buttons = 0, axes = 0;

    if (!pad) {
        puts("-");
        fflush(stdout);
        return;
    }
    serial = SDL_GetGamepadSerial(pad);
    SDL_GUIDToString(SDL_GetJoystickGUID(SDL_GetGamepadJoystick(pad)), guid, sizeof(guid));
    printf("%s\t%s\t%x\t%x\t%x\t%x\t%s\t%s\t%d\t", SDL_GetGamepadName(pad), SDL_GetGamepadStringForType(SDL_GetGamepadType(pad)), SDL_GetGamepadVendor(pad),
           SDL_GetGamepadProduct(pad), SDL_GetGamepadProductVersion(pad), SDL_GetGamepadFirmwareVersion(pad), guid, serial ? serial : "", (int)SDL_GetGamepadConnectionState(pad));
    for (int i = 0; i < SDL_arraysize(can); ++i) {
        putchar(SDL_GetBooleanProperty(properties, can[i], false) ? '1' : '0');
    }
    putchar('\t');
    for (int touchpad = 0; touchpad < SDL_GetNumGamepadTouchpads(pad); ++touchpad) {
        printf("%d ", SDL_GetNumGamepadTouchpadFingers(pad, touchpad));
    }
    putchar('\t');
    for (int i = 0; i < SDL_arraysize(sensors); ++i) {
        if (SDL_GamepadHasSensor(pad, sensors[i].type)) {
            printf("%d:%.1f ", (int)sensors[i].type, SDL_GetGamepadSensorDataRate(pad, sensors[i].type));
        }
    }
    for (int button = 0; button < SDL_GAMEPAD_BUTTON_COUNT; ++button) {
        buttons |= (unsigned)SDL_GamepadHasButton(pad, (SDL_GamepadButton)button) << button;
    }
    for (int axis = 0; axis < SDL_GAMEPAD_AXIS_COUNT; ++axis) {
        axes |= (unsigned)SDL_GamepadHasAxis(pad, (SDL_GamepadAxis)axis) << axis;
    }
    printf("\t%x\t%x\t", buttons, axes);
    for (int button = SDL_GAMEPAD_BUTTON_SOUTH; button <= SDL_GAMEPAD_BUTTON_NORTH; ++button) {
        printf("%d ", (int)SDL_GetGamepadButtonLabel(pad, (SDL_GamepadButton)button));
    }
    printf("\t%llx\t%d\n", (unsigned long long)SDL_GetGamepadSteamHandle(pad), SDL_GetGamepadPlayerIndex(pad));
    fflush(stdout);
}

/* Ask something of it, if the line is that. */
static bool ask(SDL_Gamepad *pad, const char *line)
{
    static const SDL_SensorType sensors[] = { SDL_SENSOR_ACCEL, SDL_SENSOR_GYRO, SDL_SENSOR_ACCEL_L, SDL_SENSOR_GYRO_L, SDL_SENSOR_ACCEL_R, SDL_SENSOR_GYRO_R };
    unsigned numbers[3] = { 0 };

    sscanf(line + 1, "%u %u %u", &numbers[0], &numbers[1], &numbers[2]);
    switch (line[0]) {
    case 'p':
        SDL_SetGamepadPlayerIndex(pad, atoi(line + 1));
        return true;
    case 'm':
        SDL_RumbleGamepad(pad, (Uint16)numbers[0], (Uint16)numbers[1], numbers[2]);
        return true;
    case 't':
        SDL_RumbleGamepadTriggers(pad, (Uint16)numbers[0], (Uint16)numbers[1], numbers[2]);
        return true;
    case 'c':
        SDL_SetGamepadLED(pad, (Uint8)numbers[0], (Uint8)numbers[1], (Uint8)numbers[2]);
        return true;
    case 's':
        for (int i = 0; i < SDL_arraysize(sensors); ++i) {
            SDL_SetGamepadSensorEnabled(pad, sensors[i], numbers[0] != 0);
        }
        return true;
    default:
        return false;
    }
}
