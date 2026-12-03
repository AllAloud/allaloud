// Original AllAloud native adapter. Public Apple APIs only.
#import <ApplicationServices/ApplicationServices.h>
#import <AVFoundation/AVFoundation.h>
#import <Foundation/Foundation.h>
#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#import <dispatch/dispatch.h>

typedef bool (*AAKey)(void *, uint16_t, uint64_t);
typedef bool (*AARunning)(void *);
typedef void (*AAReady)(void *, bool);
typedef struct {
    void *context;
    AAKey key;
    AARunning running;
    bool disabled;
    // Track only allowlisted command keys; never store ordinary typing.
    bool consumed[11];
} AATap;

bool aa_secure_input_active(void) {
    return IsSecureEventInputEnabled();
}

bool aa_input_permission(void) {
    return CGPreflightListenEventAccess();
}

bool aa_text_pilot_allowed(int32_t pid) {
    @autoreleasepool {
        @try {
            if (IsSecureEventInputEnabled()) return false;
            NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
            NSString *identifier = app.bundleIdentifier;
            return [identifier isEqualToString:@"com.apple.TextEdit"] || [identifier isEqualToString:@"org.allaloud.validation"];
        } @catch (NSException *exception) { (void)exception; return false; }
    }
}

bool aa_lab_fixture_allowed(int32_t pid) {
    @autoreleasepool {
        @try {
            NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
            return [app.bundleIdentifier isEqualToString:@"org.allaloud.validation"];
        } @catch (NSException *exception) { (void)exception; return false; }
    }
}

// Fixture-only foreground diagnostic; never exports another application's identity.
bool aa_lab_fixture_frontmost(int32_t pid) {
    @autoreleasepool {
        @try {
            NSRunningApplication *app = NSWorkspace.sharedWorkspace.frontmostApplication;
            return app.processIdentifier == pid;
        } @catch (NSException *exception) { (void)exception; return false; }
    }
}

static int command_index(CGKeyCode code) {
    switch (code) {
        case 48: return 0;
        case 17: return 1;
        case 49: return 2;
        case 53: return 3;
        case 43: return 4;
        case 40: return 5;
        case 34: return 6;
        case 35: return 7;
        case 1: return 8;
        case 0: return 9;
        case 11: return 10;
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
    if (IsSecureEventInputEnabled()) { memset(tap->consumed, 0, sizeof(tap->consumed)); return event; }
    if (slot < 0) {
        if (type == kCGEventKeyDown && (code == 123 || code == 124 || code == 125 || code == 126 || code == 51 || code == 117))
            (void)tap->key(tap->context, code, (uint64_t)CGEventGetFlags(event));
        return event;
    }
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

// AVSpeechSynthesizer is owned by the main native run loop.
// Delegate callbacks may arrive on another thread; synchronize metadata only,
// never hold a lock while calling the synthesizer.
@interface AASpeechSession : NSObject <AVSpeechSynthesizerDelegate>
@property(nonatomic,strong) AVSpeechSynthesizer *synth;
@property(nonatomic,strong) AVSpeechUtterance *current;
@property(nonatomic) BOOL hasMark;
@property(nonatomic) uint64_t mark;
@property(nonatomic) BOOL reached;
@property(nonatomic) uint64_t reachedMark;
@end

@implementation AASpeechSession
- (void)speechSynthesizer:(AVSpeechSynthesizer *)synth didStartSpeechUtterance:(AVSpeechUtterance *)utterance {
    (void)synth;
    @synchronized(self) {
        if (self.current == utterance && self.hasMark) {
            self.reachedMark = self.mark;
            self.reached = YES;
        }
    }
}
- (void)speechSynthesizer:(AVSpeechSynthesizer *)synth didFinishSpeechUtterance:(AVSpeechUtterance *)utterance {
    (void)synth;
    @synchronized(self) {
        if (self.current == utterance) { self.current = nil; self.hasMark = NO; }
    }
}
- (void)speechSynthesizer:(AVSpeechSynthesizer *)synth didCancelSpeechUtterance:(AVSpeechUtterance *)utterance {
    [self speechSynthesizer:synth didFinishSpeechUtterance:utterance];
}
@end

static void *aa_speech_new_main(void) {
    @autoreleasepool {
        @try {
            AASpeechSession *session = [[AASpeechSession alloc] init];
            session.synth = [[AVSpeechSynthesizer alloc] init];
            if (!session.synth) return NULL;
            session.synth.delegate = session;
            return (__bridge_retained void *)session;
        } @catch (NSException *exception) { (void)exception; return NULL; }
    }
}
static bool aa_speech_say_main(void *handle, const uint8_t *bytes, size_t len, int32_t rate,
                   uint16_t volume, int32_t pitch, bool interrupt, bool has_mark, uint64_t mark) {
    @autoreleasepool {
        @try {
            AASpeechSession *session = (__bridge AASpeechSession *)handle;
            NSString *text = [[NSString alloc] initWithBytes:bytes length:len encoding:NSUTF8StringEncoding];
            if (!text || !session) return false;
            if (interrupt) {
                @synchronized(session) {
                    session.current = nil; session.hasMark = NO; session.reached = NO;
                }
                [session.synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
            }
            // An empty formatted marked part has no native utterance; advance it explicitly.
            if (text.length == 0) {
                @synchronized(session) {
                    if (has_mark) { session.reached = YES; session.reachedMark = mark; }
                }
                return true;
            }
            AVSpeechUtterance *utterance = [[AVSpeechUtterance alloc] initWithString:text];
            float base = AVSpeechUtteranceDefaultSpeechRate;
            utterance.rate = rate < 0
                ? base + (base - AVSpeechUtteranceMinimumSpeechRate) * rate / 10.0f
                : base + (AVSpeechUtteranceMaximumSpeechRate - base) * rate / 10.0f;
            utterance.volume = volume / 100.0f;
            utterance.pitchMultiplier = pitch < 0 ? 1.0f + pitch * 0.05f : 1.0f + pitch * 0.1f;
            @synchronized(session) {
                session.current = utterance;
                session.hasMark = has_mark;
                session.mark = mark;
            }
            [session.synth speakUtterance:utterance];
            return true;
        } @catch (NSException *exception) { (void)exception; return false; }
    }
}
static bool aa_speech_control_main(void *handle, int action) {
    @autoreleasepool {
        @try {
            AASpeechSession *session = (__bridge AASpeechSession *)handle;
            if (!session) return false;
            if (action == 0) {
                @synchronized(session) {
                    session.current = nil; session.hasMark = NO; session.reached = NO;
                }
                [session.synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
                return true;
            }
            if (action == 1) { [session.synth pauseSpeakingAtBoundary:AVSpeechBoundaryImmediate]; return true; }
            if (action == 2) { [session.synth continueSpeaking]; return true; }
            return false;
        } @catch (NSException *exception) { (void)exception; return false; }
    }
}
static int aa_speech_status_main(void *handle) {
    @autoreleasepool {
        @try {
            AASpeechSession *session = (__bridge AASpeechSession *)handle;
            if (!session) return -1;
            if (session.synth.isSpeaking) return 1;
            // A submitted utterance without active audio may be starting or
            // awaiting its completion callback. The Rust worker bounds this state.
            @synchronized(session) { return session.current ? 2 : 0; }
        } @catch (NSException *exception) { (void)exception; return -1; }
    }
}
static bool aa_speech_take_mark_main(void *handle, uint64_t *out) {
    @autoreleasepool {
        @try {
            AASpeechSession *session = (__bridge AASpeechSession *)handle;
            if (!session || !out) return false;
            @synchronized(session) {
                if (!session.reached) return false;
                *out = session.reachedMark;
                session.reached = NO;
                return true;
            }
        } @catch (NSException *exception) { (void)exception; return false; }
    }
}
void aa_main_pump(void) {
    @autoreleasepool {
        SInt32 result = CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.02, false);
        if (result == kCFRunLoopRunFinished) [NSThread sleepForTimeInterval:0.005];
    }
}
void aa_speech_pump(void) {
    // The actual native run loop is serviced by the main executable thread.
    [NSThread sleepForTimeInterval:0.005];
}
static void aa_speech_free_main(void *handle) {
    @autoreleasepool {
        @try {
            AASpeechSession *session = (__bridge_transfer AASpeechSession *)handle;
            session.synth.delegate = nil;
            [session.synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
        } @catch (NSException *exception) { (void)exception; }
    }
}


// Native calls never execute on a keyboard or AX callback thread. The
// dedicated Rust speech worker marshals only synthesizer operations here.
#define AA_ON_MAIN(type, expression) \
    if ([NSThread isMainThread]) return (expression); \
    __block type result; \
    dispatch_sync(dispatch_get_main_queue(), ^{ result = (expression); }); \
    return result

void *aa_speech_new(void) {
    AA_ON_MAIN(void *, aa_speech_new_main());
}
bool aa_speech_say(void *handle, const uint8_t *bytes, size_t len, int32_t rate,
                   uint16_t volume, int32_t pitch, bool interrupt, bool has_mark, uint64_t mark) {
    AA_ON_MAIN(bool, aa_speech_say_main(handle, bytes, len, rate, volume, pitch, interrupt, has_mark, mark));
}
bool aa_speech_control(void *handle, int action) {
    AA_ON_MAIN(bool, aa_speech_control_main(handle, action));
}
int aa_speech_status(void *handle) {
    AA_ON_MAIN(int, aa_speech_status_main(handle));
}
bool aa_speech_take_mark(void *handle, uint64_t *out) {
    AA_ON_MAIN(bool, aa_speech_take_mark_main(handle, out));
}
void aa_speech_free(void *handle) {
    if ([NSThread isMainThread]) { aa_speech_free_main(handle); return; }
    dispatch_sync(dispatch_get_main_queue(), ^{ aa_speech_free_main(handle); });
}
#undef AA_ON_MAIN
