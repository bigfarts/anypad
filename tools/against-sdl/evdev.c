/* What SDL makes of Linux's event devices: it says so after every line it is told. The devices are
   src/platform/desktop/linux/evdev/against_sdl.rs's. */
#include "events.h"

int main(void)
{
    char line[64];
    if (!start()) {
        return 1;
    }
    while (fgets(line, sizeof(line), stdin)) {
        answer();
    }
    SDL_Quit();
    return 0;
}
