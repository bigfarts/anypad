/* What SDL's first gamepad holds by its events, said as a line (state.h). (Asked for an axis,
   SDL says where it is though it has never moved, which may be where no hand has put it.) */
#include <SDL3/SDL.h>
#include <stdio.h>
#include <stdlib.h>
#include "state.h"

static SDL_Gamepad *pad;
static unsigned held;
static int axes[SDL_GAMEPAD_AXIS_COUNT];

static void take_events(void)
{
    SDL_Event event;
    while (SDL_PollEvent(&event)) {
        if (event.type == SDL_EVENT_GAMEPAD_AXIS_MOTION) {
            axes[event.gaxis.axis] = event.gaxis.value;
        } else if (event.type == SDL_EVENT_GAMEPAD_BUTTON_DOWN) {
            held |= 1u << event.gbutton.button;
        } else if (event.type == SDL_EVENT_GAMEPAD_BUTTON_UP) {
            held &= ~(1u << event.gbutton.button);
        } else if (event.type == SDL_EVENT_GAMEPAD_SENSOR_UPDATE && feelings < SDL_arraysize(felt)) {
            felt[feelings++] = event;
        }
    }
}

static void answer(void)
{
    /* (It looks for devices and reads them when it is updated, and one just opened the next time.) */
    SDL_UpdateGamepads();
    take_events();
    if (pad && !SDL_GamepadConnected(pad)) {
        SDL_CloseGamepad(pad);
        pad = NULL;
    }
    if (!pad) {
        int count = 0;
        SDL_JoystickID *ids = SDL_GetGamepads(&count);
        if (count > 0) {
            held = 0;
            SDL_zeroa(axes);
            feelings = 0;
            pad = SDL_OpenGamepad(ids[0]);
            SDL_UpdateGamepads();
            take_events();
        }
        SDL_free(ids);
    }
    if (!pad) {
        puts("-");
    } else {
        printf("%x", held);
        for (int axis = 0; axis < SDL_GAMEPAD_AXIS_COUNT; ++axis) {
            printf(" %d", axes[axis]);
        }
        print_rest(pad);
        putchar('\n');
    }
    fflush(stdout);
}

/* What the gamepad is: its id for mappings, its vendor, its product, its type and its name. */
static inline void about(void)
{
    char id[33] = "";
    if (!pad) {
        puts("-");
    } else {
        SDL_GUIDToString(SDL_GetGamepadGUIDForID(SDL_GetGamepadID(pad)), id, sizeof(id));
        printf("%s\t%x\t%x\t%s\t%s\n", id, SDL_GetGamepadVendor(pad), SDL_GetGamepadProduct(pad),
               SDL_GetGamepadStringForType(SDL_GetGamepadType(pad)), SDL_GetJoystickName(SDL_GetGamepadJoystick(pad)));
    }
    fflush(stdout);
}

static bool start(void)
{
    /* (No device here has a HID driver of SDL's.) */
    SDL_SetHint(SDL_HINT_JOYSTICK_HIDAPI, "0");
    SDL_SetHint(SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, "1");
    if (!SDL_Init(SDL_INIT_GAMEPAD)) {
        fprintf(stderr, "SDL_Init: %s\n", SDL_GetError());
        return false;
    }
    return true;
}

static inline void stop(void) { SDL_QuitSubSystem(SDL_INIT_GAMEPAD); }
