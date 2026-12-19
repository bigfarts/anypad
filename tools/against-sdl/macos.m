/* What SDL makes of macOS's joysticks and of its GameController framework's: it says so after every line it is told.
   There are none attached. The lines say what IOKit and the framework have, and the functions and classes of theirs
   that SDL uses for that are here. The devices are src/platform/desktop/macos/against_sdl.rs's. */
#import <Foundation/Foundation.h>
#import <GameController/GameController.h>
#import <IOKit/hid/IOHIDLib.h>
#import <objc/runtime.h>
#include "events.h"

/* IOKit. A device is a dictionary of its properties, and so is an element. */

static IOHIDDeviceCallback found;
static IOHIDCallback gone;
static void *gones;
static NSMutableDictionary *device;
static NSMutableArray<NSMutableDictionary *> *elements;

IOHIDManagerRef IOHIDManagerCreate(CFAllocatorRef allocator, IOOptionBits options) { return (IOHIDManagerRef)CFRetain(CFSTR("the manager")); }
IOReturn IOHIDManagerOpen(IOHIDManagerRef manager, IOOptionBits options) { return kIOReturnSuccess; }
IOReturn IOHIDManagerClose(IOHIDManagerRef manager, IOOptionBits options) { return kIOReturnSuccess; }
/* (SDL's HID layer starts with one though it isn't used, and finds nothing.) */
void IOHIDManagerSetDeviceMatching(IOHIDManagerRef manager, CFDictionaryRef matching) {}
CFSetRef IOHIDManagerCopyDevices(IOHIDManagerRef manager) { return NULL; }
void IOHIDManagerSetDeviceMatchingMultiple(IOHIDManagerRef manager, CFArrayRef multiple) {}
void IOHIDManagerRegisterDeviceMatchingCallback(IOHIDManagerRef manager, IOHIDDeviceCallback callback, void *context) { found = callback; }
void IOHIDManagerScheduleWithRunLoop(IOHIDManagerRef manager, CFRunLoopRef loop, CFStringRef mode) {}
void IOHIDManagerUnscheduleFromRunLoop(IOHIDManagerRef manager, CFRunLoopRef loop, CFStringRef mode) {}
void IOHIDDeviceScheduleWithRunLoop(IOHIDDeviceRef it, CFRunLoopRef loop, CFStringRef mode) {}
void IOHIDDeviceUnscheduleFromRunLoop(IOHIDDeviceRef it, CFRunLoopRef loop, CFStringRef mode) {}
void IOHIDDeviceRegisterRemovalCallback(IOHIDDeviceRef it, IOHIDCallback callback, void *context) { gone = callback; gones = context; }
io_service_t IOHIDDeviceGetService(IOHIDDeviceRef it) { return MACH_PORT_NULL; }
CFTypeRef IOHIDDeviceGetProperty(IOHIDDeviceRef it, CFStringRef key) { return CFDictionaryGetValue((CFDictionaryRef)it, key); }
CFArrayRef IOHIDDeviceCopyMatchingElements(IOHIDDeviceRef it, CFDictionaryRef matching, IOOptionBits options) { return CFBridgingRetain([elements copy]); }
IOReturn IOHIDDeviceGetValue(IOHIDDeviceRef it, IOHIDElementRef element, IOHIDValueRef *value) { *value = (IOHIDValueRef)element; return kIOReturnSuccess; }

static long of(const void *element, NSString *key) { return [((__bridge NSDictionary *)element)[key] longValue]; }
CFIndex IOHIDValueGetIntegerValue(IOHIDValueRef value) { return of(value, @"value"); }
CFTypeID IOHIDElementGetTypeID(void) { return CFDictionaryGetTypeID(); }
IOHIDElementCookie IOHIDElementGetCookie(IOHIDElementRef element) { return (IOHIDElementCookie)of(element, @"cookie"); }
uint32_t IOHIDElementGetUsagePage(IOHIDElementRef element) { return (uint32_t)of(element, @"page"); }
uint32_t IOHIDElementGetUsage(IOHIDElementRef element) { return (uint32_t)of(element, @"usage"); }
IOHIDElementType IOHIDElementGetType(IOHIDElementRef element) { return (IOHIDElementType)of(element, @"type"); }
CFIndex IOHIDElementGetLogicalMin(IOHIDElementRef element) { return of(element, @"low"); }
CFIndex IOHIDElementGetLogicalMax(IOHIDElementRef element) { return of(element, @"high"); }
CFArrayRef IOHIDElementGetChildren(IOHIDElementRef element) { return (__bridge CFArrayRef)((__bridge NSDictionary *)element)[@"children"]; }

/* The GameController framework. */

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
@end
@implementation Button
- (float)value { return self.at; }
- (BOOL)isPressed { return self.at > 0; }
- (BOOL)isAnalog { return self.inParts; }
- (BOOL)isBoundToSystemGesture { return NO; }
@end

@interface Profile : GCPhysicalInputProfile
@property(strong) NSMutableDictionary *all;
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
- (NSDictionary *)dpads { return @{}; }
@end

@interface Controller : GCController
@property(strong) NSString *name;
@property(strong) NSString *category;
@property(strong) Profile *profile;
@end
@implementation Controller
- (NSString *)vendorName { return self.name; }
- (NSString *)productCategory { return self.category; }
- (GCPhysicalInputProfile *)physicalInputProfile { return self.profile; }
- (GCExtendedGamepad *)extendedGamepad { return nil; }
- (GCMicroGamepad *)microGamepad { return nil; }
- (GCMotion *)motion { return nil; }
- (GCDeviceLight *)light { return nil; }
- (GCDeviceHaptics *)haptics { return nil; }
- (GCDeviceBattery *)battery { return nil; }
- (void)setPlayerIndex:(GCControllerPlayerIndex)index {}
- (GCControllerPlayerIndex)playerIndex { return GCControllerPlayerIndexUnset; }
@end

static Controller *controller;
static NSMutableArray *inputs;

static BOOL none_supported(id self, SEL name, void *it) { return NO; }

/* What the lines say. Their fields have tabs between them. */

/* `hid`, the vendor, the product, the version, what it is first of all, whether a program made it up, the maker's name,
   its own, and then each element: its page, usage, type, ends and value, and which it is a child of. */
static void attach_hid(NSArray<NSString *> *fields)
{
    device = [@{
        @"VendorID" : @(fields[1].intValue), @"ProductID" : @(fields[2].intValue), @"VersionNumber" : @(fields[3].intValue),
        @"PrimaryUsagePage" : @1, @"PrimaryUsage" : @(fields[4].intValue), @"Manufacturer" : fields[6], @"Product" : fields[7],
    } mutableCopy];
    if (fields[5].intValue) {
        device[@"HIDVirtualDevice"] = (__bridge id)kCFBooleanTrue;
    }
    elements = [NSMutableArray new];
    for (NSUInteger at = 8; at < fields.count; ++at) {
        NSArray<NSString *> *numbers = [fields[at] componentsSeparatedByString:@","];
        NSMutableDictionary *element = [NSMutableDictionary new];
        NSArray *keys = @[ @"page", @"usage", @"type", @"low", @"high", @"value" ];
        for (NSUInteger key = 0; key < keys.count; ++key) {
            element[keys[key]] = @(numbers[key].longLongValue);
        }
        element[@"cookie"] = @(at);
        element[@"children"] = [NSMutableArray new];
        if (numbers[6].intValue >= 0) {
            [elements[numbers[6].intValue][@"children"] addObject:element];
        }
        [elements addObject:element];
    }
    found(NULL, kIOReturnSuccess, NULL, (__bridge IOHIDDeviceRef)device);
}

/* `gc`, what the framework says it is, its name, and then each element: a, b or o for an axis, a button or another, in
   capitals if it is analog, and its name. */
static void attach_gc(NSArray<NSString *> *fields)
{
    controller = [Controller new];
    controller.category = fields[1];
    controller.name = fields[2].length ? fields[2] : nil;
    controller.profile = [Profile new];
    controller.profile.all = [NSMutableDictionary new];
    inputs = [NSMutableArray new];
    for (NSUInteger at = 3; at < fields.count; ++at) {
        unichar kind = [fields[at] characterAtIndex:0];
        id input;
        if (kind == 'a' || kind == 'A') {
            input = [Axis new];
            [input setInParts:kind == 'A'];
        } else if (kind == 'b' || kind == 'B') {
            input = [Button new];
            [input setInParts:kind == 'B'];
        } else {
            input = [GCControllerDirectionPad new];
        }
        controller.profile.all[[fields[at] substringFromIndex:1]] = input;
        [inputs addObject:input];
    }
    [[NSNotificationCenter defaultCenter] postNotificationName:GCControllerDidConnectNotification object:controller];
}

/* `set`, and the value of each element. */
static void set(NSArray<NSString *> *fields)
{
    for (NSUInteger at = 1; at < fields.count; ++at) {
        if (device) {
            elements[at - 1][@"value"] = @(fields[at].longLongValue);
        } else if (![inputs[at - 1] isKindOfClass:[GCControllerDirectionPad class]]) {
            [inputs[at - 1] setAt:fields[at].floatValue];
        }
    }
}

static void detach(void)
{
    if (device) {
        if (gone) {
            gone(gones, kIOReturnSuccess, NULL);
        }
        gone = NULL;
        /* (SDL may have let go of it already. It is kept for what is left of that.) */
        device = nil;
    } else {
        [[NSNotificationCenter defaultCenter] postNotificationName:GCControllerDidDisconnectNotification object:controller];
        controller = nil;
    }
}

int main(void)
{
    static char line[65536];
    method_setImplementation(class_getClassMethod([GCController class], @selector(supportsHIDDevice:)), (IMP)none_supported);
    if (!start()) {
        return 1;
    }
    while (fgets(line, sizeof(line), stdin)) {
        @autoreleasepool {
            line[strcspn(line, "\n")] = '\0';
            NSArray<NSString *> *fields = [@(line) componentsSeparatedByString:@"\t"];
            if ([fields[0] isEqual:@"hid"]) {
                attach_hid(fields);
            } else if ([fields[0] isEqual:@"gc"]) {
                attach_gc(fields);
            } else if ([fields[0] isEqual:@"set"]) {
                set(fields);
            } else {
                detach();
            }
            /* (An axis beyond its ends is on the other side of them the first time SDL reads it there.) */
            SDL_UpdateGamepads();
            answer();
        }
    }
    SDL_Quit();
    return 0;
}
