/* As much of SDL's as its joystick driver uses. (The rest of it needs Android's own headers.) */
#pragma once
void Android_JNI_PollInputDevices(void);
void Android_JNI_HapticRumble(int device_id, float low_frequency_intensity, float high_frequency_intensity, int length);
void Android_JNI_JoystickSetLED(int device_id, int red, int green, int blue);
void Android_JNI_JoystickSetSensorsEnabled(int device_id, bool enabled);
