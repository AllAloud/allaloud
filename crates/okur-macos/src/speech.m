// One-shot, fixed synthetic AVSpeech test. Public Apple APIs only.
// The process has no global input hook, desktop capture or persistent service.
#import <AVFoundation/AVFoundation.h>
#import <Foundation/Foundation.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

enum {
    AA_STARTED = 1, AA_CANCELLED = 2, AA_RECOVERY_STARTED = 4,
    AA_RECOVERY_FINISHED = 8, AA_NATIVE_IDLE = 16
};
typedef struct {
    uint32_t observations;
    uint64_t first_onset_ms;
    uint64_t recovery_onset_ms;
} AASpeechProbe;

@interface AASpeechProbeDelegate : NSObject <AVSpeechSynthesizerDelegate>
@property(nonatomic,strong) AVSpeechUtterance *first;
@property(nonatomic,strong) AVSpeechUtterance *recovery;
@property(nonatomic) uint32_t observations;
@property(nonatomic) NSTimeInterval firstSubmitted;
@property(nonatomic) NSTimeInterval recoverySubmitted;
@property(nonatomic) uint64_t firstOnset;
@property(nonatomic) uint64_t recoveryOnset;
- (AASpeechProbe)receipt;
@end

@implementation AASpeechProbeDelegate
- (void)speechSynthesizer:(AVSpeechSynthesizer *)synth didStartSpeechUtterance:(AVSpeechUtterance *)utterance {
    (void)synth;
    @synchronized(self) {
        NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
        if (utterance == self.first && !(self.observations & AA_STARTED) && now >= self.firstSubmitted) {
            self.firstOnset = (uint64_t)((now - self.firstSubmitted) * 1000.0);
            self.observations |= AA_STARTED;
        } else if (utterance == self.recovery && !(self.observations & AA_RECOVERY_STARTED) &&
                   now >= self.recoverySubmitted) {
            self.recoveryOnset = (uint64_t)((now - self.recoverySubmitted) * 1000.0);
            self.observations |= AA_RECOVERY_STARTED;
        }
    }
}

- (void)speechSynthesizer:(AVSpeechSynthesizer *)synth didCancelSpeechUtterance:(AVSpeechUtterance *)utterance {
    (void)synth;
    @synchronized(self) {
        if (utterance == self.first && (self.observations & AA_STARTED))
            self.observations |= AA_CANCELLED;
    }
}

- (void)speechSynthesizer:(AVSpeechSynthesizer *)synth didFinishSpeechUtterance:(AVSpeechUtterance *)utterance {
    (void)synth;
    @synchronized(self) {
        if (utterance == self.recovery && (self.observations & AA_RECOVERY_STARTED))
            self.observations |= AA_RECOVERY_FINISHED;
    }
}

- (AASpeechProbe)receipt {
    @synchronized(self) {
        return (AASpeechProbe) {
            .observations = self.observations,
            .first_onset_ms = self.firstOnset,
            .recovery_onset_ms = self.recoveryOnset
        };
    }
}
@end

// The main thread services native callbacks while waiting. Deadlines bound
// the polling loop; they cannot preempt an OS API that blocks synchronously.
static bool aa_wait(AASpeechProbeDelegate *delegate, uint32_t mask, NSTimeInterval seconds) {
    NSTimeInterval until = NSProcessInfo.processInfo.systemUptime + seconds;
    do {
        if (([delegate receipt].observations & mask) == mask) return true;
        if (NSProcessInfo.processInfo.systemUptime >= until) return false;
        @autoreleasepool {
            BOOL serviced = [NSRunLoop.currentRunLoop runMode:NSDefaultRunLoopMode
                beforeDate:[NSDate dateWithTimeIntervalSinceNow:0.02]];
            if (!serviced) [NSThread sleepForTimeInterval:0.005];
        }
    } while (true);
}

static bool aa_wait_idle(AVSpeechSynthesizer *synth, NSTimeInterval seconds) {
    NSTimeInterval until = NSProcessInfo.processInfo.systemUptime + seconds;
    while (synth.isSpeaking || synth.isPaused) {
        if (NSProcessInfo.processInfo.systemUptime >= until) return false;
        @autoreleasepool {
            BOOL serviced = [NSRunLoop.currentRunLoop runMode:NSDefaultRunLoopMode
                beforeDate:[NSDate dateWithTimeIntervalSinceNow:0.02]];
            if (!serviced) [NSThread sleepForTimeInterval:0.005];
        }
    }
    return true;
}

int aa_macos_synthetic_speech(AASpeechProbe *output) {
    if (!output) return 2;
    memset(output, 0, sizeof(*output));
    // No dispatch_sync to the main queue from a worker that might deadlock.
    if (![NSThread isMainThread]) return 2;
    @autoreleasepool {
        AVSpeechSynthesizer *synth = nil;
        AASpeechProbeDelegate *delegate = nil;
        int status = 1;
        @try {
            synth = [AVSpeechSynthesizer new];
            delegate = [AASpeechProbeDelegate new];
            if (!synth || !delegate) return 1;
            synth.delegate = delegate;
            // Deliberately long to establish real cancellation rather than
            // a natural finish racing the first start callback.
            delegate.first = [AVSpeechUtterance speechUtteranceWithString:
                @"AllAloud synthetic interruption test. This sentence is fixed and contains no private information. "
                @"It is intentionally long enough to be cancelled after its start event."];
            delegate.recovery = [AVSpeechUtterance speechUtteranceWithString:@"AllAloud speech recovery."];
            if (!delegate.first || !delegate.recovery) return 1;
            @synchronized(delegate) {
                delegate.firstSubmitted = NSProcessInfo.processInfo.systemUptime;
            }
            [synth speakUtterance:delegate.first];
            if (!aa_wait(delegate, AA_STARTED, 4.0)) return 1;
            BOOL accepted = [synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
            if (!accepted || !aa_wait(delegate, AA_CANCELLED, 3.0) ||
                !aa_wait_idle(synth, 2.0)) return 1;
            @synchronized(delegate) {
                delegate.recoverySubmitted = NSProcessInfo.processInfo.systemUptime;
            }
            [synth speakUtterance:delegate.recovery];
            if (!aa_wait(delegate, AA_RECOVERY_STARTED | AA_RECOVERY_FINISHED, 8.0)) return 1;
            status = 0;
        } @catch (NSException *exception) {
            (void)exception;
            status = 1;
        } @finally {
            // Always retire the one-shot synth, even on an early failure.
            // Delegate receipt is taken before teardown, then native-idle
            // must independently be observed. No live worker or object remains.
            @try {
                if (delegate) *output = [delegate receipt];
                if (synth) {
                    [synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
                    if (aa_wait_idle(synth, 2.0)) output->observations |= AA_NATIVE_IDLE;
                    synth.delegate = nil;
                }
            } @catch (NSException *exception) {
                (void)exception;
                output->observations &= ~AA_NATIVE_IDLE;
                status = 1;
            }
            delegate = nil;
            synth = nil;
        }
        return status;
    }
}
