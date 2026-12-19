/* SDL on Windows with made-up controllers, which dinput8.dll and XInput1_4.dll beside it have (windows/): each line of the
   input is for one of them, and is answered with what the first gamepad holds. */
#include "events.h"
#include <string.h>
#include <windows.h>

/* SDL's own, which has it look for joysticks anew. (It is told of devices by Windows else.) */
extern void WINDOWS_RAWINPUTEnabledChanged(void);

/* SDL has Windows make it a DirectInput, which would be Windows's own. (There is nothing else: it asks for sensors too.) */
static HRESULT WINAPI create(REFCLSID class, IUnknown *outer, DWORD where, REFIID id, void **out)
{
    static const GUID DIRECT_INPUT = { 0x25e609e4, 0xb259, 0x11cf, { 0xbf, 0xc7, 0x44, 0x45, 0x53, 0x54, 0x00, 0x00 } };
    if (!IsEqualGUID(class, &DIRECT_INPUT)) {
        return REGDB_E_CLASSNOTREG;
    }
    HRESULT(WINAPI * make)(HINSTANCE, DWORD, REFIID, void **, IUnknown *) = (void *)GetProcAddress(LoadLibraryA("dinput8.dll"), "DirectInput8Create");
    return make(GetModuleHandle(NULL), 0x0800, id, out, outer);
}
HRESULT WINAPI CoCreateInstance(REFCLSID class, IUnknown *outer, DWORD where, REFIID id, void **out) { return create(class, outer, where, id, out); }
void *__imp_CoCreateInstance = create;

/* A crash ends this, where Wine would wait for someone with a debugger. */
static LONG WINAPI crashed(EXCEPTION_POINTERS *how)
{
    fprintf(stderr, "crashed at %p, called from %p, with the program at %p\n", how->ExceptionRecord->ExceptionAddress,
            *(void **)how->ContextRecord->Rsp, (void *)GetModuleHandle(NULL));
    fflush(stderr);
    TerminateProcess(GetCurrentProcess(), 3);
    return EXCEPTION_EXECUTE_HANDLER;
}

typedef void (*MadeUp)(const char *line);

int main(void)
{
    SetUnhandledExceptionFilter(crashed);
    static char line[65536];
    MadeUp direct_input = (MadeUp)GetProcAddress(LoadLibraryA("dinput8.dll"), "made_up");
    MadeUp xinput = (MadeUp)GetProcAddress(LoadLibraryA("XInput1_4.dll"), "made_up");
    if (!direct_input || !xinput) {
        fputs("these are Windows's own dinput8.dll and XInput1_4.dll\n", stderr);
        return 1;
    }
    if (!start()) {
        return 1;
    }
    while (fgets(line, sizeof(line), stdin)) {
        line[strcspn(line, "\r\n")] = 0;
        direct_input(line);
        xinput(line);
        if (strncmp(line, "set", 3) && strncmp(line, "holds", 5)) {
            WINDOWS_RAWINPUTEnabledChanged();
        }
        answer();
    }
    return 0;
}
