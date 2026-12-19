/* What SDL makes of Linux's event devices: it says so after every line it is told, which may ask something of one
   (state.h), or be i for what it is. The devices are src/platform/linux/evdev/against_sdl.rs's. */
#include "events.h"

int main(void)
{
    char line[64];
    if (!start()) {
        return 1;
    }
    while (fgets(line, sizeof(line), stdin)) {
        if (line[0] == 'i') {
            print_about(pad);
            continue;
        }
        ask(pad, line);
        answer();
    }
    SDL_Quit();
    return 0;
}
