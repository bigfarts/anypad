/* What is between SDL's Java for Android and its C, as src/core/android/SDL_android.c has it, and what Oracle.java asks
   SDL. */
#include "events.h"
#include <jni.h>
#include "joystick/android/SDL_sysjoystick_c.h"

#define FROM_JAVA(type, name) JNIEXPORT type JNICALL Java_org_libsdl_app_##name

static JavaVM *vm;
static int sdk;

int android_version(void) { return sdk; }

static JNIEnv *java(void)
{
    JNIEnv *env = NULL;
    (*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6);
    return env;
}

static jclass manager(JNIEnv *env) { return (*env)->FindClass(env, "org/libsdl/app/SDLControllerManager"); }

void Android_JNI_PollInputDevices(void)
{
    JNIEnv *env = java();
    jclass class = manager(env);
    (*env)->CallStaticVoidMethod(env, class, (*env)->GetStaticMethodID(env, class, "pollInputDevices", "()V"));
}

void Android_JNI_HapticRumble(int device, float low, float high, int length)
{
    JNIEnv *env = java();
    jclass class = manager(env);
    (*env)->CallStaticVoidMethod(env, class, (*env)->GetStaticMethodID(env, class, "hapticRumble", "(IFFI)V"), device, low, high, length);
}

void Android_JNI_JoystickSetLED(int device, int red, int green, int blue)
{
    JNIEnv *env = java();
    jclass class = manager(env);
    (*env)->CallStaticVoidMethod(env, class, (*env)->GetStaticMethodID(env, class, "joystickSetLED", "(IIII)V"), device, red, green, blue);
}

void Android_JNI_JoystickSetSensorsEnabled(int device, bool enabled)
{
    JNIEnv *env = java();
    jclass class = manager(env);
    (*env)->CallStaticVoidMethod(env, class, (*env)->GetStaticMethodID(env, class, "joystickSetSensorsEnabled", "(IZ)V"), device, enabled);
}

FROM_JAVA(void, SDLControllerManager_nativeAddJoystick)(JNIEnv *env, jclass class, jint device, jstring name, jstring about, jint vendor, jint product,
    jint buttons, jint axes, jint axis_mask, jint hats, jboolean rumble, jboolean light, jboolean accelerometer, jboolean gyroscope)
{
    const char *name_text = (*env)->GetStringUTFChars(env, name, NULL), *about_text = (*env)->GetStringUTFChars(env, about, NULL);
    Android_AddJoystick(device, name_text, about_text, vendor, product, buttons, axes, axis_mask, hats, rumble, light, accelerometer, gyroscope);
    (*env)->ReleaseStringUTFChars(env, name, name_text);
    (*env)->ReleaseStringUTFChars(env, about, about_text);
}
FROM_JAVA(void, SDLControllerManager_nativeRemoveJoystick)(JNIEnv *env, jclass class, jint device) { Android_RemoveJoystick(device); }
FROM_JAVA(jboolean, SDLControllerManager_onNativePadDown)(JNIEnv *env, jclass class, jint device, jint key, jint scan) { return Android_OnPadDown(device, key, scan); }
FROM_JAVA(jboolean, SDLControllerManager_onNativePadUp)(JNIEnv *env, jclass class, jint device, jint key, jint scan) { return Android_OnPadUp(device, key, scan); }
FROM_JAVA(void, SDLControllerManager_onNativeJoy)(JNIEnv *env, jclass class, jint device, jint axis, jfloat value) { Android_OnJoy(device, axis, value); }
FROM_JAVA(void, SDLControllerManager_onNativeHat)(JNIEnv *env, jclass class, jint device, jint hat, jint x, jint y) { Android_OnHat(device, hat, x, y); }
FROM_JAVA(void, SDLControllerManager_onNativeJoySensor)(JNIEnv *env, jclass class, jint device, jint sensor, jlong when, jfloat x, jfloat y, jfloat z)
{
    Android_OnJoySensor(device, sensor, when, x, y, z);
}

FROM_JAVA(jboolean, Oracle_start)(JNIEnv *env, jclass class) { (*env)->GetJavaVM(env, &vm); return start(); }
/* (It reads its mappings as it starts, and some are for some versions only.) */
FROM_JAVA(void, Oracle_sdk)(JNIEnv *env, jclass class, jint is)
{
    if (sdk != is) {
        stop();
        sdk = is;
        start();
    }
}
FROM_JAVA(void, Oracle_answer)(JNIEnv *env, jclass class) { answer(); }
FROM_JAVA(void, Oracle_about)(JNIEnv *env, jclass class) { about(); }
FROM_JAVA(void, Oracle_print)(JNIEnv *env, jclass class) { print_about(pad); }
FROM_JAVA(void, Oracle_ask)(JNIEnv *env, jclass class, jstring what)
{
    const char *text = (*env)->GetStringUTFChars(env, what, NULL);
    ask(pad, text);
    (*env)->ReleaseStringUTFChars(env, what, text);
}

/* What anypad's says one of the sensors felt, which is something it has done. */
JNIEXPORT void JNICALL Java_anypad_Gamepads_sensed(JNIEnv *env, jclass class, jint device, jint sensor, jlong at, jfloat x, jfloat y, jfloat z)
{
    char text[256];
    jclass log = (*env)->FindClass(env, "android/util/Log");
    snprintf(text, sizeof(text), "felt %d %d %lld %.9g %.9g %.9g", device, sensor, (long long)at, x, y, z);
    (*env)->CallStaticVoidMethod(env, log, (*env)->GetStaticMethodID(env, log, "did", "(Ljava/lang/String;)V"), (*env)->NewStringUTF(env, text));
}
