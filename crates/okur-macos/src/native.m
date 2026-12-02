// Original AllAloud native adapter. Public Apple APIs only.
#import <ApplicationServices/ApplicationServices.h>
#import <AVFoundation/AVFoundation.h>
#import <Foundation/Foundation.h>
#include <stdbool.h>
#include <stdint.h>

typedef bool (*AAKey)(void *, uint16_t, uint64_t);
typedef bool (*AARunning)(void *);
typedef void (*AAReady)(void *, bool);
typedef struct {
    void *context;
    AAKey key;
    AARunning running;
    bool disabled;
    // Track only the four explicit command keys, never ordinary typing.
    bool consumed[4];
} AATap;

bool aa_input_permission(void) {
    return CGPreflightListenEventAccess();
}

static int command_index(CGKeyCode code) {
    switch (code) {
        case 48: return 0;
        case 17: return 1;
        case 49: return 2;
        case 53: return 3;
        default: return -1;
    }
}

static CGEventRef tap_callback(CGEventTapProxy proxy, CGEventType type,
                               CGEventRef event, void *opaque) {
    (void)proxy;
    AATap *tap = opaque;
    if (type == kCGEventTapDisabledByTimeout || type == kCGEventTapDisabledByUserInput) {
        tap->disabled = true;
        return event;
    }
    if (!tap->running(tap->context) || event == NULL) return event;
    CGKeyCode code = (CGKeyCode)CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode);
    int slot = command_index(code);
    if (slot < 0) return event;
    if (type == kCGEventKeyUp) {
        bool consumed = tap->consumed[slot];
        tap->consumed[slot] = false;
        return consumed ? NULL : event;
    }
    if (type != kCGEventKeyDown) return event;
    if (CGEventGetIntegerValueField(event, kCGKeyboardEventAutorepeat))
        return tap->consumed[slot] ? NULL : event;
    bool accepted = tap->key(tap->context, code, (uint64_t)CGEventGetFlags(event));
    tap->consumed[slot] = accepted;
    return accepted ? NULL : event;
}

void aa_run_tap(void *context, AAKey key, AARunning running, AAReady ready) {
    @autoreleasepool {
        AATap state = { .context = context, .key = key, .running = running };
        CGEventMask mask = CGEventMaskBit(kCGEventKeyDown) | CGEventMaskBit(kCGEventKeyUp);
        CFMachPortRef tap = CGEventTapCreate(kCGSessionEventTap, kCGHeadInsertEventTap,
                                            kCGEventTapOptionDefault, mask, tap_callback, &state);
        if (!tap) { ready(context, false); return; }
        CFRunLoopSourceRef source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, tap, 0);
        if (!source) { CFMachPortInvalidate(tap); CFRelease(tap); ready(context, false); return; }
        CFRunLoopRef loop = CFRunLoopGetCurrent();
        CFRunLoopAddSource(loop, source, kCFRunLoopDefaultMode);
        CGEventTapEnable(tap, true);
        ready(context, CGEventTapIsEnabled(tap));
        while (running(context) && !state.disabled && CGEventTapIsEnabled(tap))
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, true);
        CGEventTapEnable(tap, false);
        CFRunLoopRemoveSource(loop, source, kCFRunLoopDefaultMode);
        CFMachPortInvalidate(tap);
        CFRelease(source);
        CFRelease(tap);
    }
}

// AVSpeechSynthesizer is owned by a dedicated native run-loop thread.
void *aa_speech_new(void) {
    @autoreleasepool {
        @try {
            AVSpeechSynthesizer *synth = [[AVSpeechSynthesizer alloc] init];
            return (__bridge_retained void *)synth;
        } @catch (NSException *exception) { (void)exception; return NULL; }
    }
}
bool aa_speech_say(void *handle, const uint8_t *bytes, size_t len, int32_t rate,
                   uint16_t volume, bool interrupt) {
    @autoreleasepool {
        @try {
            AVSpeechSynthesizer *synth = (__bridge AVSpeechSynthesizer *)handle;
            NSString *text = [[NSString alloc] initWithBytes:bytes length:len encoding:NSUTF8StringEncoding];
            if (!text || !synth) return false;
            if (interrupt) [synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
            AVSpeechUtterance *utterance = [[AVSpeechUtterance alloc] initWithString:text];
            float base = AVSpeechUtteranceDefaultSpeechRate;
            utterance.rate = rate < 0
                ? base + (base - AVSpeechUtteranceMinimumSpeechRate) * rate / 10.0f
                : base + (AVSpeechUtteranceMaximumSpeechRate - base) * rate / 10.0f;
            utterance.volume = volume / 100.0f;
            [synth speakUtterance:utterance];
            return true;
        } @catch (NSException *exception) { (void)exception; return false; }
    }
}
bool aa_speech_control(void *handle, int action) {
    @autoreleasepool {
        @try {
            AVSpeechSynthesizer *synth = (__bridge AVSpeechSynthesizer *)handle;
            if (action == 0) { [synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate]; return true; }
            if (action == 1) return [synth pauseSpeakingAtBoundary:AVSpeechBoundaryImmediate];
            if (action == 2) return [synth continueSpeaking];
            return synth.isSpeaking;
        } @catch (NSException *exception) { (void)exception; return false; }
    }
}
void aa_speech_pump(void) {
    @autoreleasepool { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.01, false); }
}
void aa_speech_free(void *handle) {
    @autoreleasepool {
        @try {
            AVSpeechSynthesizer *synth = (__bridge_transfer AVSpeechSynthesizer *)handle;
            [synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
        } @catch (NSException *exception) { (void)exception; }
    }
}
