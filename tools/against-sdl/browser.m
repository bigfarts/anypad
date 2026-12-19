/* What SDL makes of a browser's gamepads: it says so after every line it is told. SDL's part for the browser is built
   for this system, and its JavaScript runs in this system's engine, on a page whose gamepads are what the lines say.
   They are src/platform/web/against_sdl.rs's. */
#import <Foundation/Foundation.h>
#import <JavaScriptCore/JavaScriptCore.h>
#include <emscripten/html5.h>
#include "events.h"

static JSContext *page;
static EmscriptenGamepadEvent now;
static em_gamepad_callback_func connected, disconnected;

int emscripten_sample_gamepad_data(void) { return EMSCRIPTEN_RESULT_SUCCESS; }
int emscripten_get_num_gamepads(void) { return now.connected; }
int emscripten_get_gamepad_status(int index, EmscriptenGamepadEvent *event)
{
    if (!now.connected || index != now.index) {
        return EMSCRIPTEN_RESULT_NO_DATA;
    }
    *event = now;
    return EMSCRIPTEN_RESULT_SUCCESS;
}
int emscripten_set_gamepadconnected_callback(void *data, bool capture, em_gamepad_callback_func callback) { connected = callback; return 0; }
int emscripten_set_gamepaddisconnected_callback(void *data, bool capture, em_gamepad_callback_func callback) { disconnected = callback; return 0; }

int page_runs(const char *code, const intptr_t *arguments, int count)
{
    static NSMutableDictionary<NSString *, JSValue *> *functions;
    if (!functions) {
        functions = [NSMutableDictionary new];
    }
    JSValue *function = functions[@(code)];
    if (!function) {
        function = functions[@(code)] = [page evaluateScript:[NSString stringWithFormat:@"(function($0, $1, $2, $3, $4) %s)", code]];
    }
    NSMutableArray *with = [NSMutableArray new];
    for (int at = 0; at < count; ++at) {
        [with addObject:@((double)arguments[at])];
    }
    return [[function callWithArguments:with] toInt32];
}

/* `pad`, the browser's userAgent, its id, its mapping, the effects it has (or -), its axes and its buttons. */
static void attach(NSArray<NSString *> *fields)
{
    page[@"says"] = @[ fields[1], fields[2], fields[4] ];
    [page evaluateScript:@"navigator.userAgent = says[0];"
                          "navigator.gamepad = { id: says[1], vibrationActuator: says[2] === '-' ? null : {"
                          "  effects: says[2].split(' '), playEffect: (kind, how) => { effects.push([kind, JSON.stringify(how)].join(' ')); } } };"];
    memset(&now, 0, sizeof(now));
    now.connected = true;
    now.numAxes = fields[5].intValue;
    now.numButtons = fields[6].intValue;
    strlcpy(now.mapping, fields[3].UTF8String, sizeof(now.mapping));
}

/* `set`, where each axis is, and then each button: whether it is pressed, and its value. */
static void set(NSArray<NSString *> *fields)
{
    for (int axis = 0; axis < now.numAxes; ++axis) {
        now.axis[axis] = fields[1 + axis].doubleValue;
    }
    for (int button = 0; button < now.numButtons; ++button) {
        NSArray<NSString *> *two = [fields[1 + now.numAxes + button] componentsSeparatedByString:@" "];
        now.digitalButton[button] = two[0].intValue;
        now.analogButton[button] = two[1].doubleValue;
    }
}

int main(void)
{
    static char line[65536];
    page = [JSContext new];
    page.exceptionHandler = ^(JSContext *context, JSValue *exception) {
        fprintf(stderr, "SDL's JavaScript: %s\n", exception.toString.UTF8String);
        exit(1);
    };
    page[@"stringToUTF8"] = ^(NSString *text, double to, int room) {
        NSUInteger used = 0;
        [text getBytes:(void *)(intptr_t)to maxLength:room - 1 usedLength:&used encoding:NSUTF8StringEncoding options:0 range:NSMakeRange(0, text.length) remainingRange:NULL];
        ((char *)(intptr_t)to)[used] = '\0';
    };
    [page evaluateScript:@"var effects = []; var navigator = { gamepad: null, getGamepads() { return [this.gamepad]; } };"];
    if (!start()) {
        return 1;
    }
    while (fgets(line, sizeof(line), stdin)) {
        @autoreleasepool {
            line[strcspn(line, "\n")] = '\0';
            NSArray<NSString *> *fields = [@(line) componentsSeparatedByString:@"\t"];
            if ([fields[0] isEqual:@"pad"]) {
                attach(fields);
                connected(EMSCRIPTEN_EVENT_GAMEPADCONNECTED, &now, NULL);
            } else if ([fields[0] isEqual:@"set"]) {
                set(fields);
            } else if ([fields[0] isEqual:@"about"]) {
                about();
                continue;
            } else if ([fields[0] isEqual:@"i"]) {
                print_about(pad);
                continue;
            } else if ([fields[0] isEqual:@"did"]) {
                /* (The last it was asked for, and how many there were.) */
                puts([[page evaluateScript:@"effects.length + ' ' + effects.at(-1)"] toString].UTF8String);
                fflush(stdout);
                continue;
            } else if (ask(pad, line)) {
            } else {
                now.connected = false;
                disconnected(EMSCRIPTEN_EVENT_GAMEPADDISCONNECTED, &now, NULL);
            }
            answer();
        }
    }
    SDL_Quit();
    return 0;
}
