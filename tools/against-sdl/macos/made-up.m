#import "made-up.h"
#import <CoreHaptics/CoreHaptics.h>
#import <ForceFeedback/ForceFeedback.h>
#import <objc/runtime.h>

/* The elements. */

@interface Axis : GCControllerAxisInput
@property float at;
@property BOOL inParts;
@end
@implementation Axis
- (float)value { return self.at; }
- (BOOL)isAnalog { return self.inParts; }
- (BOOL)isBoundToSystemGesture { return NO; }
@end

@interface Button : GCControllerButtonInput
@property float at;
@property BOOL inParts;
@property GCSystemGestureState gesture;
@property BOOL isTheSystems;
@end
@implementation Button
- (float)value { return self.at; }
- (BOOL)isPressed { return self.at > 0; }
- (BOOL)isAnalog { return self.inParts; }
- (BOOL)isBoundToSystemGesture { return self.isTheSystems; }
- (GCSystemGestureState)preferredSystemGestureState { return self.gesture; }
- (void)setPreferredSystemGestureState:(GCSystemGestureState)state { self.gesture = state; }
@end

@interface Finger : GCControllerDirectionPad
@property(strong) Axis *x;
@property(strong) Axis *y;
@end
@implementation Finger
- (GCControllerAxisInput *)xAxis { return self.x; }
- (GCControllerAxisInput *)yAxis { return self.y; }
@end

@interface Profile : GCPhysicalInputProfile
@property(strong) NSMutableDictionary *all;
@property(strong) NSMutableDictionary *fingers;
@end
@implementation Profile
- (NSDictionary *)elements { return self.all; }
- (NSDictionary *)only:(Class)class
{
    NSMutableDictionary *some = [NSMutableDictionary new];
    for (NSString *key in self.all) {
        if ([self.all[key] isKindOfClass:class]) {
            some[key] = self.all[key];
        }
    }
    return some;
}
- (NSDictionary *)buttons { return [self only:[GCControllerButtonInput class]]; }
- (NSDictionary *)axes { return [self only:[GCControllerAxisInput class]]; }
- (NSDictionary *)dpads { return self.fingers; }
@end

/* What else it has. Each number is an axis's place. */

@interface Motion : GCMotion
@property(strong) NSMutableDictionary<NSString *, Axis *> *turns;
@property(strong) NSMutableDictionary<NSString *, Axis *> *moves;
@property BOOL says;
@end
@implementation Motion
- (BOOL)hasRotationRate { return self.turns.count > 0; }
- (BOOL)hasGravityAndUserAcceleration { return self.moves.count > 0; }
- (BOOL)sensorsActive { return self.says; }
- (void)setSensorsActive:(BOOL)active { self.says = active; }
- (GCRotationRate)rotationRate { return (GCRotationRate){ self.turns[@"x"].at, self.turns[@"y"].at, self.turns[@"z"].at }; }
- (GCAcceleration)acceleration { return (GCAcceleration){ self.moves[@"x"].at, self.moves[@"y"].at, self.moves[@"z"].at }; }
@end

@interface Battery : GCDeviceBattery
@property(strong) NSMutableDictionary<NSString *, Axis *> *says;
@end
@implementation Battery
- (float)batteryLevel { return self.says[@"level"].at; }
- (GCDeviceBatteryState)batteryState { return (GCDeviceBatteryState)self.says[@"state"].at; }
@end

@interface Light : GCDeviceLight
@property(strong) GCColor *now;
@end
@implementation Light
- (GCColor *)color { return self.now; }
- (void)setColor:(GCColor *)color { self.now = color; }
@end

/* What is played on its motors. A player is what it plays, and how loud. */

@interface Player : NSObject <CHHapticPatternPlayer>
@property(strong) CHHapticPattern *pattern;
@property float loud;
@property BOOL plays;
@property(getter=isMuted) BOOL isMuted;
@end
@implementation Player
- (BOOL)startAtTime:(NSTimeInterval)time error:(NSError **)error { return self.plays = YES; }
- (BOOL)stopAtTime:(NSTimeInterval)time error:(NSError **)error { self.plays = NO; return YES; }
- (BOOL)cancelAndReturnError:(NSError **)error { self.plays = NO; return YES; }
- (BOOL)scheduleParameterCurve:(CHHapticParameterCurve *)curve atTime:(NSTimeInterval)time error:(NSError **)error { return YES; }
- (BOOL)sendParameters:(NSArray<CHHapticDynamicParameter *> *)parameters atTime:(NSTimeInterval)time error:(NSError **)error
{
    for (CHHapticDynamicParameter *parameter in parameters) {
        if ([parameter.parameterID isEqual:CHHapticDynamicParameterIDHapticIntensityControl]) {
            self.loud = parameter.value;
        }
    }
    return YES;
}
@end

@interface Engine : CHHapticEngine
@property(strong) NSString *place;
@property BOOL runs;
@property(strong) NSMutableArray<Player *> *players;
@property(copy) CHHapticEngineStoppedHandler stopped;
@property(copy) CHHapticEngineResetHandler reset;
@end
@implementation Engine
- (BOOL)startAndReturnError:(NSError **)error { return self.runs = YES; }
- (void)stopWithCompletionHandler:(CHHapticCompletionHandler)handler { self.runs = NO; }
- (void)setStoppedHandler:(CHHapticEngineStoppedHandler)handler { self.stopped = handler; }
- (CHHapticEngineStoppedHandler)stoppedHandler { return self.stopped; }
- (void)setResetHandler:(CHHapticEngineResetHandler)handler { self.reset = handler; }
- (CHHapticEngineResetHandler)resetHandler { return self.reset; }
- (id<CHHapticPatternPlayer>)createPlayerWithPattern:(CHHapticPattern *)pattern error:(NSError **)error
{
    Player *player = [Player new];
    player.pattern = pattern;
    player.loud = 1;
    [self.players addObject:player];
    return player;
}
@end

@interface Haptics : GCDeviceHaptics
@property(strong) NSMutableSet<NSString *> *places;
@property(strong) NSMutableArray<Engine *> *engines;
@end
@implementation Haptics
- (NSSet<GCHapticsLocality> *)supportedLocalities { return self.places; }
- (CHHapticEngine *)createEngineWithLocality:(GCHapticsLocality)place
{
    Engine *engine = class_createInstance([Engine class], 0);
    engine.place = place;
    engine.players = [NSMutableArray new];
    [self.engines addObject:engine];
    return engine;
}
@end

@interface Controller : GCController
@property(strong) NSString *name;
@property(strong) NSString *category;
@property(strong) Profile *profile;
@property(strong) Motion *moved;
@property(strong) Light *lit;
@property(strong) Haptics *felt;
@property(strong) Battery *power;
@property NSInteger player;
@end
@implementation Controller
- (NSString *)vendorName { return self.name; }
- (NSString *)productCategory { return self.category; }
- (GCPhysicalInputProfile *)physicalInputProfile { return self.profile; }
- (GCExtendedGamepad *)extendedGamepad { return nil; }
- (GCMicroGamepad *)microGamepad { return nil; }
- (GCMotion *)motion { return self.moved; }
- (GCDeviceLight *)light { return self.lit; }
- (GCDeviceHaptics *)haptics { return self.felt; }
- (GCDeviceBattery *)battery { return self.power; }
- (void)setPlayerIndex:(GCControllerPlayerIndex)index { self.player = index; }
- (GCControllerPlayerIndex)playerIndex { return self.player; }
@end

static Controller *controller;
static NSMutableArray *parts;

/* One of a dictionary's, which is made with the first of them. */
static Axis *within(NSMutableDictionary<NSString *, Axis *> *__strong *all, NSString *key)
{
    if (!*all) {
        *all = [NSMutableDictionary new];
    }
    return (*all)[key] = [Axis new];
}

GCController *made_up_controller(const char *line)
{
    NSArray<NSString *> *fields = [@(line) componentsSeparatedByString:@"\t"];
    NSMutableDictionary *turns, *moves, *power;

    parts = [NSMutableArray new];
    controller = [Controller new];
    controller.category = fields[1];
    controller.name = fields[2].length ? fields[2] : nil;
    controller.player = GCControllerPlayerIndexUnset;
    controller.profile = [Profile new];
    controller.profile.all = [NSMutableDictionary new];
    controller.profile.fingers = [NSMutableDictionary new];
    for (NSUInteger at = 3; at < fields.count; ++at) {
        unichar kind = [fields[at] characterAtIndex:0];
        NSString *name = [fields[at] substringFromIndex:1];
        id part = [Axis new];
        if (kind == 'a' || kind == 'A') {
            [part setInParts:kind == 'A'];
            controller.profile.all[name] = part;
        } else if (kind == 'b' || kind == 'B') {
            part = [Button new];
            [part setInParts:kind == 'B'];
            [part setIsTheSystems:[name isEqual:@"Button Home"] || [name isEqual:@"Button Share"]];
            controller.profile.all[name] = part;
        } else if (kind == 'o') {
            controller.profile.all[name] = [GCControllerDirectionPad new];
        } else if (kind == 'f') {
            NSString *pad = [@"Touchpad " stringByAppendingString:[name substringToIndex:1]];
            Finger *finger = controller.profile.fingers[pad] ?: [Finger new];
            controller.profile.fingers[pad] = finger;
            if ([name hasSuffix:@"x"]) {
                finger.x = part;
            } else {
                finger.y = part;
            }
        } else if (kind == 'r') {
            part = within(&turns, name);
        } else if (kind == 'g') {
            part = within(&moves, name);
        } else if (kind == 'p') {
            part = within(&power, name);
        } else if (kind == 'c') {
            controller.lit = class_createInstance([Light class], 0);
        } else if (kind == 'h') {
            if (!controller.felt) {
                controller.felt = [Haptics new];
                controller.felt.places = [NSMutableSet new];
                controller.felt.engines = [NSMutableArray new];
            }
            [controller.felt.places addObject:name];
        }
        [parts addObject:part];
    }
    if (turns || moves) {
        controller.moved = [Motion new];
        controller.moved.turns = turns;
        controller.moved.moves = moves;
    }
    if (power) {
        controller.power = class_createInstance([Battery class], 0);
        controller.power.says = power;
    }
    return controller;
}

void made_up_set(const char *line)
{
    NSArray<NSString *> *fields = [@(line) componentsSeparatedByString:@"\t"];
    for (NSUInteger at = 1; at < fields.count; ++at) {
        [parts[at - 1] setAt:fields[at].floatValue];
    }
}

void made_up_stop(void)
{
    for (Engine *engine in [controller.felt.engines copy]) {
        engine.runs = NO;
        for (Player *player in engine.players) {
            player.plays = NO;
        }
        if (engine.stopped) {
            engine.stopped(CHHapticEngineStoppedReasonSystemError);
        }
    }
}

/* A joystick's motors, by the ForceFeedback framework. There is one effect, or none. */

static FFEFFECT effect;
static FFPERIODIC wave;
static DWORD axes[2];
static LONG directions[2];
static int commands, starts;
static bool is_sine;

static void copy_effect(const FFEFFECT *from)
{
    effect = *from;
    memset(&wave, 0, sizeof(wave));
    memcpy(&wave, from->lpvTypeSpecificParams, MIN(sizeof(wave), from->cbTypeSpecificParams));
    memcpy(axes, from->rgdwAxes, sizeof(DWORD) * MIN(2, from->cAxes));
    memcpy(directions, from->rglDirection, sizeof(LONG) * MIN(2, from->cAxes));
}

static HRESULT has_motors(io_service_t service) { return service == WITH_MOTORS ? FF_OK : FFERR_NOINTERFACE; }
static HRESULT create_device(io_service_t service, FFDeviceObjectReference *device)
{
    *device = (FFDeviceObjectReference)&effect;
    commands = starts = 0;
    memset(&effect, 0, sizeof(effect));
    return has_motors(service);
}
static HRESULT release_device(FFDeviceObjectReference device) { starts = 0; return FF_OK; }
static HRESULT command(FFDeviceObjectReference device, FFCommandFlag flags) { commands = commands * 256 + flags; return FF_OK; }
static HRESULT create_effect(FFDeviceObjectReference device, CFUUIDRef kind, FFEFFECT *from, FFEffectObjectReference *made)
{
    is_sine = CFEqual(kind, kFFEffectType_Sine_ID);
    copy_effect(from);
    *made = (FFEffectObjectReference)&wave;
    return FF_OK;
}
static HRESULT set_effect(FFEffectObjectReference made, FFEFFECT *from, FFEffectParameterFlag which)
{
    if (which != (FFEP_DURATION | FFEP_TYPESPECIFICPARAMS)) {
        return FFERR_INVALIDPARAM;
    }
    copy_effect(from);
    return FF_OK;
}
static HRESULT start_effect(FFEffectObjectReference made, UInt32 times, FFEffectStartFlag flags) { starts += times; return FF_OK; }

/* They stand in for the framework's, for everything but this, if DYLD_INSERT_LIBRARIES names it. */
#define INSTEAD(with, of) __attribute__((used, section("__DATA,__interpose"))) static const struct { const void *new, *old; } instead_##of = { with, of }
INSTEAD(has_motors, FFIsForceFeedback);
INSTEAD(create_device, FFCreateDevice);
INSTEAD(release_device, FFReleaseDevice);
INSTEAD(command, FFDeviceSendForceFeedbackCommand);
INSTEAD(create_effect, FFDeviceCreateEffect);
INSTEAD(set_effect, FFEffectSetParameters);
INSTEAD(start_effect, FFEffectStart);

const char *made_up_did(void)
{
    static char did[4096];
    @autoreleasepool {
        NSMutableString *all = [NSMutableString new];
        NSMutableDictionary<NSString *, NSString *> *loud = [NSMutableDictionary new];
        int gestures = 0;
        for (Engine *engine in controller.felt.engines) {
            for (Player *player in engine.players) {
                if (engine.runs && player.plays) {
                    NSDictionary *pattern = [player.pattern exportDictionaryAndReturnError:nil];
                    NSString *what = [[pattern.description componentsSeparatedByCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet] componentsJoinedByString:@""];
                    loud[engine.place] = [NSString stringWithFormat:@"%@ %.5f of %@", loud[engine.place] ?: @"", player.loud, what];
                }
            }
        }
        for (NSString *place in [loud.allKeys sortedArrayUsingSelector:@selector(compare:)]) {
            [all appendFormat:@"%@:%@ ", place, loud[place]];
        }
        for (Button *button in controller.profile.buttons.allValues) {
            gestures += button.isTheSystems && button.gesture != GCSystemGestureStateDisabled;
        }
        GCColor *color = controller.lit.now;
        [all appendFormat:@"player %ld, light %.4f %.4f %.4f, sensors %d, gestures %d", (long)controller.player, color.red, color.green, color.blue, controller.moved.says, gestures];
        if (starts) {
            [all appendFormat:@", %s %x: %u %x %u %u %u %x %u, %u %d %u %d, %d %u, %u %d %u %u", is_sine ? "sine" : "other", commands, effect.dwSize, effect.dwFlags,
                effect.dwDuration, effect.dwSamplePeriod, effect.dwGain, effect.dwTriggerButton, effect.cAxes, axes[0], directions[0], axes[1], directions[1],
                effect.lpEnvelope != NULL, effect.dwStartDelay, wave.dwMagnitude, wave.lOffset, wave.dwPhase, wave.dwPeriod];
        }
        strlcpy(did, all.UTF8String, sizeof(did));
    }
    return did;
}
