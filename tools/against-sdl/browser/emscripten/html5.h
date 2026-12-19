/* As much of Emscripten's as SDL's joystick driver uses. SDL's JavaScript is handed on as it is written, with what it
   is called with. */
#pragma once
#include <stdbool.h>
#include <stdint.h>

#define EM_BOOL bool
#define EMSCRIPTEN_RESULT_SUCCESS 0
#define EMSCRIPTEN_RESULT_NOT_SUPPORTED -1
#define EMSCRIPTEN_RESULT_NO_DATA -7
#define EMSCRIPTEN_EVENT_GAMEPADCONNECTED 26
#define EMSCRIPTEN_EVENT_GAMEPADDISCONNECTED 27

typedef struct EmscriptenGamepadEvent
{
    double timestamp;
    int numAxes;
    int numButtons;
    double axis[64];
    double analogButton[64];
    EM_BOOL digitalButton[64];
    EM_BOOL connected;
    int index;
    char id[128];
    char mapping[64];
} EmscriptenGamepadEvent;

typedef EM_BOOL (*em_gamepad_callback_func)(int type, const EmscriptenGamepadEvent *event, void *data);
int emscripten_sample_gamepad_data(void);
int emscripten_get_num_gamepads(void);
int emscripten_get_gamepad_status(int index, EmscriptenGamepadEvent *event);
int emscripten_set_gamepadconnected_callback(void *data, bool capture, em_gamepad_callback_func callback);
int emscripten_set_gamepaddisconnected_callback(void *data, bool capture, em_gamepad_callback_func callback);

int page_runs(const char *code, const intptr_t *arguments, int count);

#define EM_JS_DEPS(...)
#define EM_0() 0
#define EM_1(a) (intptr_t)(a)
#define EM_2(a, ...) (intptr_t)(a), EM_1(__VA_ARGS__)
#define EM_3(a, ...) (intptr_t)(a), EM_2(__VA_ARGS__)
#define EM_4(a, ...) (intptr_t)(a), EM_3(__VA_ARGS__)
#define EM_5(a, ...) (intptr_t)(a), EM_4(__VA_ARGS__)
#define EM_PICK(_0, _1, _2, _3, _4, _5, it, ...) it
#define EM_ARGUMENTS(...) EM_PICK(0, ##__VA_ARGS__, EM_5, EM_4, EM_3, EM_2, EM_1, EM_0)(__VA_ARGS__)
#define MAIN_THREAD_EM_ASM_INT(code, ...) page_runs(#code, (const intptr_t[]) { EM_ARGUMENTS(__VA_ARGS__) }, 5)
#define MAIN_THREAD_EM_ASM(code, ...) (void)MAIN_THREAD_EM_ASM_INT(code, ##__VA_ARGS__)
