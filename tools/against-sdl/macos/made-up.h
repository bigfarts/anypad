/* A controller of the GameController framework's and a joystick's motors, for SDL and for the tests. */
#import <GameController/GameController.h>

/* The only IOKit service that has motors. */
#define WITH_MOTORS 77

/* Make a controller up by a line with tabs between its fields: `gc`, what the framework says it is, its name, and then
   each part: a letter for what it is, and its name.
     a, b, o   an axis, a button or another element, the first two in capitals if they are analog
     f         where a finger is on a touchpad: `1x`, `1y`, `2x` or `2y`
     r, g      how fast it turns and how it is moved, along `x`, `y` or `z`
     p         its battery's `level` or `state`
     c         its light
     h         a place it has motors in */
GCController *made_up_controller(const char *line);

/* Where its parts are now: `set`, and a number for each. */
void made_up_set(const char *line);

/* What it, and the joystick's motors, do now. */
const char *made_up_did(void);

/* The system stops every engine of its. */
void made_up_stop(void);
