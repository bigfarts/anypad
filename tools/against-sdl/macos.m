/* What SDL makes of macOS's joysticks and of its GameController framework's: it says so after every line it is told.
   There are none attached. The lines say what IOKit and the framework have, and the functions and classes of theirs
   that SDL uses for that are here and in macos/made-up.m, which the tests ask too. The devices are
   src/platform/macos/against_sdl.rs's. */
#import <Foundation/Foundation.h>
#import <GameController/GameController.h>
#import <IOKit/hid/IOHIDLib.h>
#import <objc/runtime.h>
#include "events.h"
#include "macos/made-up.h"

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
io_service_t IOHIDDeviceGetService(IOHIDDeviceRef it) { return ((__bridge NSDictionary *)it)[@"Motors"] ? WITH_MOTORS : MACH_PORT_NULL; }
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

static GCController *controller;

static BOOL none_supported(id self, SEL name, void *it) { return NO; }

/* What the lines say. Their fields have tabs between them. */

/* `hid`, the vendor, the product, the version, what it is first of all, whether a program made it up (1) and whether it
   has motors (2), the maker's name, its own, and then each element: its page, usage, type, ends and value, and which it is a child of. */
static void attach_hid(NSArray<NSString *> *fields)
{
    device = [@{
        @"VendorID" : @(fields[1].intValue), @"ProductID" : @(fields[2].intValue), @"VersionNumber" : @(fields[3].intValue),
        @"PrimaryUsagePage" : @1, @"PrimaryUsage" : @(fields[4].intValue), @"Manufacturer" : fields[6], @"Product" : fields[7],
    } mutableCopy];
    if (fields[5].intValue & 1) {
        device[@"HIDVirtualDevice"] = (__bridge id)kCFBooleanTrue;
    }
    if (fields[5].intValue & 2) {
        device[@"Motors"] = @YES;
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

/* `set`, and the value of each element. */
static void set(NSArray<NSString *> *fields)
{
    for (NSUInteger at = 1; at < fields.count; ++at) {
        elements[at - 1][@"value"] = @(fields[at].longLongValue);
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
                controller = made_up_controller(line);
                [[NSNotificationCenter defaultCenter] postNotificationName:GCControllerDidConnectNotification object:controller];
            } else if ([fields[0] isEqual:@"set"] && device) {
                set(fields);
            } else if ([fields[0] isEqual:@"set"]) {
                made_up_set(line);
            } else if ([fields[0] isEqual:@"gone"]) {
                detach();
            } else if ([fields[0] isEqual:@"i"]) {
                print_about(pad);
                continue;
            } else if ([fields[0] isEqual:@"did"]) {
                puts(made_up_did());
                fflush(stdout);
                continue;
            } else {
                ask(pad, line);
            }
            /* (An axis beyond its ends is on the other side of them the first time SDL reads it there.) */
            SDL_UpdateGamepads();
            answer();
        }
    }
    SDL_Quit();
    return 0;
}
