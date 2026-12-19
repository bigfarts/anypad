/* What SDL makes of Linux's event devices: it says so after every line it is told. The devices are
   src/platform/desktop/linux/evdev/against_sdl.rs's. */
#include <SDL3/SDL.h>
#include <stdio.h>

static SDL_Gamepad *pad;
/* What it holds by SDL's events. (Asked for an axis, SDL says where it is though it has never moved, which may be where
   no hand has put it.) */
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
        putchar('\n');
    }
    fflush(stdout);
}

int main(void)
{
    char line[64];
    /* (No device here has a HID one.) */
    SDL_SetHint(SDL_HINT_JOYSTICK_HIDAPI, "0");
    SDL_SetHint(SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, "1");
    if (!SDL_Init(SDL_INIT_GAMEPAD)) {
        fprintf(stderr, "SDL_Init: %s\n", SDL_GetError());
        return 1;
    }
    while (fgets(line, sizeof(line), stdin)) {
        answer();
    }
    SDL_Quit();
    return 0;
}
