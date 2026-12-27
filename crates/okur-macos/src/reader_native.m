// AllAloud macOS native reader seam: public Apple APIs only.
// Scoped AX acquisition (with pre-acquisition privacy), AXObserver lifecycle,
// persistent generation-fenced AVSpeechSynthesizer driver, and opt-in fail-open CGEventTap.
#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#include <sys/sysctl.h>

enum {
    AAR_OK = 0,
    AAR_PERMISSION = 1,
    AAR_PROTECTED = 2,
    AAR_WRONG_TARGET = 3,
    AAR_STALE = 4,
    AAR_OVERSIZE = 5,
    AAR_MALFORMED = 6,
    AAR_UNAVAILABLE = 7,
    AAR_MAX_UNITS = 16384,
    AAR_MAX_META = 512,
};

typedef struct {
    int32_t pid;
    uint64_t launch_epoch_ms;
    bool is_protected;
    bool has_text;
    bool enabled;
    bool focused;
    int8_t checked; // -1 none, 0 off, 1 on
    int8_t selected; // -1 none, 0 false, 1 true
    uint16_t app_name[AAR_MAX_META];
    size_t app_name_len;
    uint16_t window_title[AAR_MAX_META];
    size_t window_title_len;
    uint16_t role[AAR_MAX_META];
    size_t role_len;
    uint16_t subrole[AAR_MAX_META];
    size_t subrole_len;
    uint16_t name[AAR_MAX_META];
    size_t name_len;
    uint16_t description[AAR_MAX_META];
    size_t description_len;
    uint16_t text_units[AAR_MAX_UNITS];
    size_t text_count;
    size_t sel_start;
    size_t sel_length;
    bool has_line;
    size_t line_start;
    size_t line_length;
} AAReaderSnapshot;

static size_t aar_copy_cfstring(CFStringRef src, uint16_t *dst, size_t max_units) {
    if (!src || !dst || max_units == 0) return 0;
    CFIndex len = CFStringGetLength(src);
    if (len <= 0) return 0;
    size_t n = (size_t)len;
    if (n > max_units) n = max_units;
    CFStringGetCharacters(src, CFRangeMake(0, (CFIndex)n), dst);
    return n;
}

static size_t aar_copy_nsstring(NSString *src, uint16_t *dst, size_t max_units) {
    if (!src || !dst || max_units == 0) return 0;
    return aar_copy_cfstring((__bridge CFStringRef)src, dst, max_units);
}

static CFTypeRef aar_attr(AXUIElementRef element, CFStringRef key) {
    CFTypeRef value = NULL;
    AXError status = AXUIElementCopyAttributeValue(element, key, &value);
    if (status != kAXErrorSuccess) {
        if (value) CFRelease(value);
        return NULL;
    }
    return value;
}

static bool aar_owner(AXUIElementRef value, pid_t pid) {
    pid_t owner = 0;
    return value && CFGetTypeID(value) == AXUIElementGetTypeID() &&
           AXUIElementGetPid(value, &owner) == kAXErrorSuccess && owner == pid;
}

static bool aar_cfstr_eq(CFTypeRef value, CFStringRef expected) {
    return value && CFGetTypeID(value) == CFStringGetTypeID() && CFEqual(value, expected);
}

static bool aar_cfbool(CFTypeRef value, bool fallback) {
    if (!value || CFGetTypeID(value) != CFBooleanGetTypeID()) return fallback;
    return CFBooleanGetValue((CFBooleanRef)value) ? true : false;
}

static int8_t aar_cfbool_tri(CFTypeRef value) {
    if (!value || CFGetTypeID(value) != CFBooleanGetTypeID()) return -1;
    return CFBooleanGetValue((CFBooleanRef)value) ? 1 : 0;
}

static bool aar_range(AXUIElementRef focus, CFRange *out) {
    CFTypeRef raw = aar_attr(focus, kAXSelectedTextRangeAttribute);
    if (!raw) return false;
    @try {
        return CFGetTypeID(raw) == AXValueGetTypeID() &&
               AXValueGetType((AXValueRef)raw) == kAXValueCFRangeType &&
               AXValueGetValue((AXValueRef)raw, kAXValueCFRangeType, out) &&
               out->location >= 0 && out->length >= 0;
    } @finally {
        CFRelease(raw);
    }
}

static bool aar_count(AXUIElementRef focus, int64_t *out) {
    CFTypeRef raw = aar_attr(focus, kAXNumberOfCharactersAttribute);
    if (!raw) return false;
    @try {
        return CFGetTypeID(raw) == CFNumberGetTypeID() &&
               CFNumberGetValue((CFNumberRef)raw, kCFNumberSInt64Type, out) && *out >= 0;
    } @finally {
        CFRelease(raw);
    }
}

static bool aar_visual_line(AXUIElementRef focus, CFIndex caret, int64_t total_count, CFRange *out_line) {
    CFNumberRef idx = CFNumberCreate(kCFAllocatorDefault, kCFNumberCFIndexType, &caret);
    if (!idx) return false;
    CFTypeRef line_num = NULL;
    CFTypeRef line_range_val = NULL;
    @try {
        if (AXUIElementCopyParameterizedAttributeValue(
                focus, kAXLineForIndexParameterizedAttribute, idx, &line_num) != kAXErrorSuccess ||
            !line_num || CFGetTypeID(line_num) != CFNumberGetTypeID()) {
            return false;
        }
        if (AXUIElementCopyParameterizedAttributeValue(
                focus, kAXRangeForLineParameterizedAttribute, line_num, &line_range_val) != kAXErrorSuccess ||
            !line_range_val || CFGetTypeID(line_range_val) != AXValueGetTypeID() ||
            AXValueGetType((AXValueRef)line_range_val) != kAXValueCFRangeType) {
            return false;
        }
        CFRange r = {0, 0};
        if (!AXValueGetValue((AXValueRef)line_range_val, kAXValueCFRangeType, &r)) {
            return false;
        }
        if (r.location < 0 || r.length < 0 || r.location > total_count || r.length > total_count - r.location) {
            return false;
        }
        *out_line = r;
        return true;
    } @finally {
        if (line_range_val) CFRelease(line_range_val);
        if (line_num) CFRelease(line_num);
        CFRelease(idx);
    }
}

static bool aar_is_text_bearing_role(CFTypeRef role) {
    return aar_cfstr_eq(role, CFSTR("AXTextArea")) ||
           aar_cfstr_eq(role, CFSTR("AXTextField")) ||
           aar_cfstr_eq(role, CFSTR("AXComboBox")) ||
           aar_cfstr_eq(role, CFSTR("AXSearchField"));
}

// Pre-acquisition privacy gate: classify protected or uncertain editable controls
// BEFORE querying text, value, title, or description.
static bool aar_element_is_protected(AXUIElementRef focus, CFTypeRef role, CFTypeRef *out_subrole) {
    CFTypeRef subrole = NULL;
    AXError substatus = AXUIElementCopyAttributeValue(focus, kAXSubroleAttribute, &subrole);
    if (substatus == kAXErrorSuccess) {
        if (out_subrole) {
            CFRetain(subrole);
            *out_subrole = subrole;
        }
        if (aar_cfstr_eq(subrole, CFSTR("AXSecureTextField"))) {
            CFRelease(subrole);
            return true;
        }
        if (aar_is_text_bearing_role(role)) {
            bool known_safe = aar_cfstr_eq(subrole, CFSTR("AXUnknown")) ||
                              aar_cfstr_eq(subrole, CFSTR("AXSearchField")) ||
                              aar_cfstr_eq(subrole, CFSTR("AXTextField")) ||
                              aar_cfstr_eq(subrole, CFSTR("AXTextArea")) ||
                              aar_cfstr_eq(subrole, CFSTR("AXStandardWindow"));
            CFRelease(subrole);
            return !known_safe;
        }
        CFRelease(subrole);
        return false;
    }
    if (subrole) CFRelease(subrole);
    if (substatus == kAXErrorNoValue || substatus == kAXErrorAttributeUnsupported) {
        return false;
    }
    // Fail closed on any unexpected AX error for text-bearing controls.
    return aar_is_text_bearing_role(role);
}

static uint64_t aar_proc_start_ms(pid_t pid) {
    int mib[4] = { CTL_KERN, KERN_PROC, KERN_PROC_PID, pid };
    struct kinfo_proc kp;
    size_t len = sizeof(kp);
    memset(&kp, 0, sizeof(kp));
    if (sysctl(mib, 4, &kp, &len, NULL, 0) != 0 || len == 0) return 0;
    uint64_t sec = (uint64_t)kp.kp_proc.p_starttime.tv_sec;
    uint64_t usec = (uint64_t)kp.kp_proc.p_starttime.tv_usec;
    if (sec == 0) return 0;
    return sec * 1000ULL + (usec / 1000ULL);
}

uint64_t aa_macos_app_launch_epoch_ms(pid_t pid) {
    if (pid <= 0) return 0;
    @autoreleasepool {
        @try {
            NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
            if (!app || app.terminated) return 0;
            if (app.launchDate) {
                NSTimeInterval sec = [app.launchDate timeIntervalSince1970];
                if (sec > 0.0) return (uint64_t)(sec * 1000.0);
            }
            return aar_proc_start_ms(pid);
        } @catch (NSException *ex) {
            (void)ex;
            return 0;
        }
    }
}

pid_t aa_macos_frontmost_pid(void) {
    @autoreleasepool {
        @try {
            NSRunningApplication *front = NSWorkspace.sharedWorkspace.frontmostApplication;
            if (!front || front.terminated) return 0;
            return front.processIdentifier;
        } @catch (NSException *ex) {
            (void)ex;
            return 0;
        }
    }
}

int aa_macos_scoped_read(pid_t pid, uint64_t expected_launch_ms, bool require_foreground, AAReaderSnapshot *out) {
    if (!out) return AAR_MALFORMED;
    memset(out, 0, sizeof(*out));
    out->checked = -1;
    out->selected = -1;
    if (pid <= 0) return AAR_WRONG_TARGET;
    @autoreleasepool {
        AXUIElementRef app_el = NULL;
        AXUIElementRef win_el = NULL;
        AXUIElementRef focus_el = NULL;
        CFTypeRef role = NULL;
        CFTypeRef subrole = NULL;
        CFTypeRef title = NULL;
        CFTypeRef el_name = NULL;
        CFTypeRef el_desc = NULL;
        CFTypeRef enabled_val = NULL;
        CFTypeRef selected_val = NULL;
        CFTypeRef value_bool = NULL;
        AXValueRef range_param = NULL;
        CFTypeRef text_val = NULL;
        @try {
            if (!AXIsProcessTrusted()) return AAR_PERMISSION;
            if (IsSecureEventInputEnabled()) {
                out->is_protected = true;
                return AAR_PROTECTED;
            }
            NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
            if (!app || app.terminated) return AAR_WRONG_TARGET;
            uint64_t actual_launch = aa_macos_app_launch_epoch_ms(pid);
            if (actual_launch == 0) return AAR_WRONG_TARGET;
            if (expected_launch_ms != 0 && actual_launch != expected_launch_ms) return AAR_STALE;
            if (require_foreground) {
                NSRunningApplication *front = NSWorkspace.sharedWorkspace.frontmostApplication;
                if (!front || front.terminated || front.processIdentifier != pid ||
                    aa_macos_app_launch_epoch_ms(front.processIdentifier) != actual_launch) {
                    return AAR_WRONG_TARGET;
                }
            }

            NSTimeInterval deadline = NSProcessInfo.processInfo.systemUptime + 2.0;
            app_el = AXUIElementCreateApplication(pid);
            if (!app_el || AXUIElementSetMessagingTimeout(app_el, 0.15f) != kAXErrorSuccess) {
                return AAR_UNAVAILABLE;
            }

            out->pid = pid;
            out->launch_epoch_ms = actual_launch;
            out->app_name_len = aar_copy_nsstring(app.localizedName, out->app_name, AAR_MAX_META);

            win_el = (AXUIElementRef)aar_attr(app_el, kAXFocusedWindowAttribute);
            if (aar_owner(win_el, pid)) {
                title = aar_attr(win_el, kAXTitleAttribute);
                if (title && CFGetTypeID(title) == CFStringGetTypeID()) {
                    out->window_title_len = aar_copy_cfstring((CFStringRef)title, out->window_title, AAR_MAX_META);
                }
            }

            focus_el = (AXUIElementRef)aar_attr(app_el, kAXFocusedUIElementAttribute);
            if (!aar_owner(focus_el, pid)) {
                // If no focused UI element yet, fall back to window metadata only (no text).
                if (aar_owner(win_el, pid)) {
                    out->role_len = aar_copy_cfstring(CFSTR("AXWindow"), out->role, AAR_MAX_META);
                    out->enabled = true;
                    out->focused = true;
                    return AAR_OK;
                }
                return AAR_STALE;
            }

            if (NSProcessInfo.processInfo.systemUptime >= deadline) return AAR_UNAVAILABLE;
            if (!AXIsProcessTrusted()) return AAR_PERMISSION;
            if (IsSecureEventInputEnabled()) {
                out->is_protected = true;
                return AAR_PROTECTED;
            }

            role = aar_attr(focus_el, kAXRoleAttribute);
            if (role && CFGetTypeID(role) == CFStringGetTypeID()) {
                out->role_len = aar_copy_cfstring((CFStringRef)role, out->role, AAR_MAX_META);
            }

            if (aar_element_is_protected(focus_el, role, &subrole)) {
                if (subrole && CFGetTypeID(subrole) == CFStringGetTypeID()) {
                    out->subrole_len = aar_copy_cfstring((CFStringRef)subrole, out->subrole, AAR_MAX_META);
                }
                out->is_protected = true;
                return AAR_PROTECTED;
            }
            if (subrole && CFGetTypeID(subrole) == CFStringGetTypeID()) {
                out->subrole_len = aar_copy_cfstring((CFStringRef)subrole, out->subrole, AAR_MAX_META);
            }

            enabled_val = aar_attr(focus_el, kAXEnabledAttribute);
            out->enabled = aar_cfbool(enabled_val, true);
            out->focused = true;

            selected_val = aar_attr(focus_el, kAXSelectedAttribute);
            out->selected = aar_cfbool_tri(selected_val);

            if (aar_cfstr_eq(role, CFSTR("AXCheckBox")) || aar_cfstr_eq(role, CFSTR("AXRadioButton"))) {
                value_bool = aar_attr(focus_el, kAXValueAttribute);
                if (value_bool && CFGetTypeID(value_bool) == CFNumberGetTypeID()) {
                    int32_t num = 0;
                    if (CFNumberGetValue((CFNumberRef)value_bool, kCFNumberSInt32Type, &num)) {
                        out->checked = num != 0 ? 1 : 0;
                    }
                }
            }

            el_name = aar_attr(focus_el, kAXTitleAttribute);
            if (!el_name || CFGetTypeID(el_name) != CFStringGetTypeID() || CFStringGetLength((CFStringRef)el_name) == 0) {
                if (el_name) { CFRelease(el_name); el_name = NULL; }
                el_name = aar_attr(focus_el, kAXDescriptionAttribute);
            }
            if (el_name && CFGetTypeID(el_name) == CFStringGetTypeID()) {
                out->name_len = aar_copy_cfstring((CFStringRef)el_name, out->name, AAR_MAX_META);
            }

            el_desc = aar_attr(focus_el, kAXHelpAttribute);
            if (el_desc && CFGetTypeID(el_desc) == CFStringGetTypeID()) {
                out->description_len = aar_copy_cfstring((CFStringRef)el_desc, out->description, AAR_MAX_META);
            }

            if (aar_is_text_bearing_role(role)) {
                int64_t count = 0;
                CFRange selected = {0, 0};
                if (aar_count(focus_el, &count) && aar_range(focus_el, &selected)) {
                    if (count > AAR_MAX_UNITS) return AAR_OVERSIZE;
                    if (selected.location > count || selected.length > count - selected.location) {
                        return AAR_MALFORMED;
                    }
                    // Revalidate permission & secure input right before reading string range.
                    if (NSProcessInfo.processInfo.systemUptime >= deadline) return AAR_UNAVAILABLE;
                    if (!AXIsProcessTrusted()) return AAR_PERMISSION;
                    if (IsSecureEventInputEnabled()) {
                        out->is_protected = true;
                        return AAR_PROTECTED;
                    }
                    if (count > 0) {
                        CFRange all = CFRangeMake(0, (CFIndex)count);
                        range_param = AXValueCreate(kAXValueCFRangeType, &all);
                        if (range_param &&
                            AXUIElementCopyParameterizedAttributeValue(
                                focus_el, kAXStringForRangeParameterizedAttribute, range_param, &text_val) == kAXErrorSuccess &&
                            text_val && CFGetTypeID(text_val) == CFStringGetTypeID() &&
                            CFStringGetLength((CFStringRef)text_val) == count) {
                            CFStringGetCharacters((CFStringRef)text_val, CFRangeMake(0, (CFIndex)count), out->text_units);
                            out->text_count = (size_t)count;
                            out->sel_start = (size_t)selected.location;
                            out->sel_length = (size_t)selected.length;
                            out->has_text = true;
                        }
                    } else {
                        out->text_count = 0;
                        out->sel_start = 0;
                        out->sel_length = 0;
                        out->has_text = true;
                    }
                    if (out->has_text && selected.length == 0) {
                        CFRange line_r = {0, 0};
                        if (aar_visual_line(focus_el, selected.location, count, &line_r)) {
                            out->has_line = true;
                            out->line_start = (size_t)line_r.location;
                            out->line_length = (size_t)line_r.length;
                        }
                    }
                }
            }

            // Final revalidation before returning content.
            if (!AXIsProcessTrusted()) return AAR_PERMISSION;
            if (IsSecureEventInputEnabled()) {
                memset(out, 0, sizeof(*out));
                out->is_protected = true;
                return AAR_PROTECTED;
            }
            if (require_foreground) {
                NSRunningApplication *front = NSWorkspace.sharedWorkspace.frontmostApplication;
                if (!front || front.terminated || front.processIdentifier != pid ||
                    aa_macos_app_launch_epoch_ms(front.processIdentifier) != actual_launch) {
                    memset(out, 0, sizeof(*out));
                    return AAR_STALE;
                }
            }
            return AAR_OK;
        } @catch (NSException *ex) {
            (void)ex;
            memset(out, 0, sizeof(*out));
            return AAR_UNAVAILABLE;
        } @finally {
            if (text_val) CFRelease(text_val);
            if (range_param) CFRelease(range_param);
            if (value_bool) CFRelease(value_bool);
            if (selected_val) CFRelease(selected_val);
            if (enabled_val) CFRelease(enabled_val);
            if (el_desc) CFRelease(el_desc);
            if (el_name) CFRelease(el_name);
            if (title) CFRelease(title);
            if (subrole) CFRelease(subrole);
            if (role) CFRelease(role);
            if (focus_el) CFRelease(focus_el);
            if (win_el) CFRelease(win_el);
            if (app_el) CFRelease(app_el);
        }
    }
}

// ---------------------------------------------------------------------------
// Scoped AXObserver on dedicated CFRunLoop thread
// ---------------------------------------------------------------------------

typedef void (*AAObserverCallback)(uint32_t event_kind, uint64_t timestamp_ms, void *ctx);

typedef struct {
    pid_t pid;
    AAObserverCallback cb;
    void *ctx;
    pthread_t thread;
    pthread_mutex_t lock;
    pthread_cond_t ready_cond;
    bool ready;
    bool started_ok;
    bool stopping;
    CFRunLoopRef run_loop;
} AAObserverHandle;

static uint32_t aar_notif_kind(CFStringRef notif) {
    if (CFEqual(notif, kAXFocusedUIElementChangedNotification)) return 1;
    if (CFEqual(notif, kAXFocusedWindowChangedNotification)) return 2;
    if (CFEqual(notif, kAXTitleChangedNotification)) return 3;
    if (CFEqual(notif, kAXSelectedTextChangedNotification)) return 4;
    if (CFEqual(notif, kAXValueChangedNotification)) return 5;
    return 0;
}

static void aar_ax_callback(AXObserverRef observer, AXUIElementRef element, CFStringRef notification, void *refcon) {
    (void)observer;
    (void)element;
    AAObserverHandle *h = (AAObserverHandle *)refcon;
    if (!h || !h->cb) return;
    uint32_t kind = aar_notif_kind(notification);
    if (kind == 0) return;
    uint64_t ts = (uint64_t)(NSProcessInfo.processInfo.systemUptime * 1000.0);
    h->cb(kind, ts, h->ctx);
}

static void *aar_observer_thread(void *arg) {
    AAObserverHandle *h = (AAObserverHandle *)arg;
    @autoreleasepool {
        AXObserverRef observer = NULL;
        AXUIElementRef app_el = NULL;
        CFRunLoopSourceRef source = NULL;
        CFStringRef notifs[] = {
            kAXFocusedUIElementChangedNotification,
            kAXFocusedWindowChangedNotification,
            kAXTitleChangedNotification,
            kAXSelectedTextChangedNotification,
            kAXValueChangedNotification,
        };
        size_t n_notifs = sizeof(notifs) / sizeof(notifs[0]);
        bool registered_any = false;
        @try {
            if (!AXIsProcessTrusted()) goto done;
            if (AXObserverCreate(h->pid, aar_ax_callback, &observer) != kAXErrorSuccess || !observer) {
                goto done;
            }
            app_el = AXUIElementCreateApplication(h->pid);
            if (!app_el) goto done;
            for (size_t i = 0; i < n_notifs; ++i) {
                AXError err = AXObserverAddNotification(observer, app_el, notifs[i], h);
                if (err == kAXErrorSuccess || err == kAXErrorNotificationAlreadyRegistered) {
                    registered_any = true;
                }
            }
            if (!registered_any) goto done;
            source = AXObserverGetRunLoopSource(observer);
            if (!source) goto done;
            CFRunLoopRef rl = CFRunLoopGetCurrent();
            CFRunLoopAddSource(rl, source, kCFRunLoopDefaultMode);

            pthread_mutex_lock(&h->lock);
            h->run_loop = (CFRunLoopRef)CFRetain(rl);
            h->started_ok = true;
            h->ready = true;
            bool already_stopping = h->stopping;
            pthread_cond_signal(&h->ready_cond);
            pthread_mutex_unlock(&h->lock);

            if (!already_stopping) {
                CFRunLoopRun();
            }
            CFRunLoopRemoveSource(rl, source, kCFRunLoopDefaultMode);
            for (size_t i = 0; i < n_notifs; ++i) {
                AXObserverRemoveNotification(observer, app_el, notifs[i]);
            }
        } @catch (NSException *ex) {
            (void)ex;
        } @finally {
            if (app_el) CFRelease(app_el);
            if (observer) CFRelease(observer);
        }
    done:
        pthread_mutex_lock(&h->lock);
        if (!h->ready) {
            h->ready = true;
            h->started_ok = false;
            pthread_cond_signal(&h->ready_cond);
        }
        pthread_mutex_unlock(&h->lock);
    }
    return NULL;
}

void *aa_macos_observer_start(pid_t pid, AAObserverCallback cb, void *ctx) {
    if (pid <= 0 || !cb) return NULL;
    AAObserverHandle *h = (AAObserverHandle *)calloc(1, sizeof(AAObserverHandle));
    if (!h) return NULL;
    h->pid = pid;
    h->cb = cb;
    h->ctx = ctx;
    pthread_mutex_init(&h->lock, NULL);
    pthread_cond_init(&h->ready_cond, NULL);
    if (pthread_create(&h->thread, NULL, aar_observer_thread, h) != 0) {
        pthread_cond_destroy(&h->ready_cond);
        pthread_mutex_destroy(&h->lock);
        free(h);
        return NULL;
    }
    pthread_mutex_lock(&h->lock);
    while (!h->ready) {
        pthread_cond_wait(&h->ready_cond, &h->lock);
    }
    bool ok = h->started_ok;
    pthread_mutex_unlock(&h->lock);
    if (!ok) {
        pthread_join(h->thread, NULL);
        if (h->run_loop) CFRelease(h->run_loop);
        pthread_cond_destroy(&h->ready_cond);
        pthread_mutex_destroy(&h->lock);
        free(h);
        return NULL;
    }
    return h;
}

void aa_macos_observer_stop(void *handle) {
    AAObserverHandle *h = (AAObserverHandle *)handle;
    if (!h) return;
    pthread_mutex_lock(&h->lock);
    h->stopping = true;
    CFRunLoopRef rl = h->run_loop;
    pthread_mutex_unlock(&h->lock);
    if (rl) {
        CFRunLoopStop(rl);
    }
    pthread_join(h->thread, NULL);
    if (h->run_loop) CFRelease(h->run_loop);
    pthread_cond_destroy(&h->ready_cond);
    pthread_mutex_destroy(&h->lock);
    free(h);
}

// ---------------------------------------------------------------------------
// Persistent generation-fenced AVSpeechSynthesizer driver + voice enumeration
// ---------------------------------------------------------------------------

typedef void (*AASpeechEventCallback)(uint32_t event_kind, uint64_t generation, uint64_t mark, uint64_t onset_ms, void *ctx);
// event_kind: 1=started, 2=finished, 3=cancelled

@interface AAReaderSpeechDelegate : NSObject <AVSpeechSynthesizerDelegate>
@property(nonatomic) AASpeechEventCallback cb;
@property(nonatomic) void *ctx;
@property(nonatomic, strong) NSMutableDictionary<NSValue *, NSDictionary *> *meta;
@end

@implementation AAReaderSpeechDelegate
- (instancetype)init {
    self = [super init];
    if (self) {
        _meta = [NSMutableDictionary new];
    }
    return self;
}
- (void)track:(AVSpeechUtterance *)utterance generation:(uint64_t)gen mark:(uint64_t)mark {
    @synchronized(self) {
        NSValue *key = [NSValue valueWithPointer:(__bridge const void *)utterance];
        self.meta[key] = @{
            @"gen": @(gen),
            @"mark": @(mark),
            @"ts": @(NSProcessInfo.processInfo.systemUptime),
        };
    }
}
- (void)speechSynthesizer:(AVSpeechSynthesizer *)synth didStartSpeechUtterance:(AVSpeechUtterance *)utterance {
    (void)synth;
    uint64_t gen = 0, mark = 0, onset = 0;
    bool found = false;
    @synchronized(self) {
        NSValue *key = [NSValue valueWithPointer:(__bridge const void *)utterance];
        NSDictionary *d = self.meta[key];
        if (d) {
            gen = [d[@"gen"] unsignedLongLongValue];
            mark = [d[@"mark"] unsignedLongLongValue];
            NSTimeInterval sub = [d[@"ts"] doubleValue];
            NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
            onset = now >= sub ? (uint64_t)((now - sub) * 1000.0) : 0;
            found = true;
        }
    }
    if (found && self.cb) self.cb(1, gen, mark, onset, self.ctx);
}
- (void)speechSynthesizer:(AVSpeechSynthesizer *)synth didFinishSpeechUtterance:(AVSpeechUtterance *)utterance {
    (void)synth;
    uint64_t gen = 0, mark = 0;
    bool found = false;
    @synchronized(self) {
        NSValue *key = [NSValue valueWithPointer:(__bridge const void *)utterance];
        NSDictionary *d = self.meta[key];
        if (d) {
            gen = [d[@"gen"] unsignedLongLongValue];
            mark = [d[@"mark"] unsignedLongLongValue];
            [self.meta removeObjectForKey:key];
            found = true;
        }
    }
    if (found && self.cb) self.cb(2, gen, mark, 0, self.ctx);
}
- (void)speechSynthesizer:(AVSpeechSynthesizer *)synth didCancelSpeechUtterance:(AVSpeechUtterance *)utterance {
    (void)synth;
    uint64_t gen = 0, mark = 0;
    bool found = false;
    @synchronized(self) {
        NSValue *key = [NSValue valueWithPointer:(__bridge const void *)utterance];
        NSDictionary *d = self.meta[key];
        if (d) {
            gen = [d[@"gen"] unsignedLongLongValue];
            mark = [d[@"mark"] unsignedLongLongValue];
            [self.meta removeObjectForKey:key];
            found = true;
        }
    }
    if (found && self.cb) self.cb(3, gen, mark, 0, self.ctx);
}
@end

typedef struct {
    AVSpeechSynthesizer *synth;
    AAReaderSpeechDelegate *delegate;
    dispatch_queue_t queue;
} AASpeechHandle;

void *aa_macos_speech_create(AASpeechEventCallback cb, void *ctx) {
    @autoreleasepool {
        @try {
            AASpeechHandle *h = (AASpeechHandle *)calloc(1, sizeof(AASpeechHandle));
            if (!h) return NULL;
            h->queue = dispatch_queue_create("org.allaloud.macos.speech", DISPATCH_QUEUE_SERIAL);
            if (!h->queue) {
                free(h);
                return NULL;
            }
            __block bool ok = false;
            dispatch_sync(h->queue, ^{
                @autoreleasepool {
                    h->synth = [AVSpeechSynthesizer new];
                    h->delegate = [AAReaderSpeechDelegate new];
                    if (h->synth && h->delegate) {
                        h->delegate.cb = cb;
                        h->delegate.ctx = ctx;
                        h->synth.delegate = h->delegate;
                        ok = true;
                    }
                }
            });
            if (!ok) {
                h->delegate = nil;
                h->synth = nil;
                h->queue = nil;
                free(h);
                return NULL;
            }
            return h;
        } @catch (NSException *ex) {
            (void)ex;
            return NULL;
        }
    }
}

bool aa_macos_speech_speak(
    void *handle,
    const uint8_t *text_utf8,
    size_t text_len,
    const uint8_t *voice_utf8,
    size_t voice_len,
    float rate,
    float volume,
    float pitch,
    bool interrupt,
    uint64_t generation,
    uint64_t mark
) {
    AASpeechHandle *h = (AASpeechHandle *)handle;
    if (!h || !text_utf8 || text_len == 0) return false;
    NSString *text = [[NSString alloc] initWithBytes:text_utf8 length:text_len encoding:NSUTF8StringEncoding];
    if (!text) return false;
    NSString *voice_id = nil;
    if (voice_utf8 && voice_len > 0) {
        voice_id = [[NSString alloc] initWithBytes:voice_utf8 length:voice_len encoding:NSUTF8StringEncoding];
    }
    __block bool ok = false;
    dispatch_sync(h->queue, ^{
        @autoreleasepool {
            @try {
                if (interrupt) {
                    [h->synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
                }
                AVSpeechUtterance *utt = [AVSpeechUtterance speechUtteranceWithString:text];
                if (!utt) return;
                if (voice_id) {
                    AVSpeechSynthesisVoice *v = [AVSpeechSynthesisVoice voiceWithIdentifier:voice_id];
                    if (!v) v = [AVSpeechSynthesisVoice voiceWithLanguage:voice_id];
                    if (v) utt.voice = v;
                }
                if (rate > 0.0f) utt.rate = rate;
                if (volume >= 0.0f && volume <= 1.0f) utt.volume = volume;
                if (pitch >= 0.5f && pitch <= 2.0f) utt.pitchMultiplier = pitch;
                [h->delegate track:utt generation:generation mark:mark];
                [h->synth speakUtterance:utt];
                ok = true;
            } @catch (NSException *ex) {
                (void)ex;
                ok = false;
            }
        }
    });
    return ok;
}

bool aa_macos_speech_stop(void *handle) {
    AASpeechHandle *h = (AASpeechHandle *)handle;
    if (!h) return false;
    __block bool ok = false;
    dispatch_sync(h->queue, ^{
        @autoreleasepool {
            @try {
                [h->synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
                ok = true;
            } @catch (NSException *ex) {
                (void)ex;
                ok = false;
            }
        }
    });
    return ok;
}

bool aa_macos_speech_is_speaking(void *handle) {
    AASpeechHandle *h = (AASpeechHandle *)handle;
    if (!h) return false;
    __block bool speaking = false;
    dispatch_sync(h->queue, ^{
        speaking = h->synth.isSpeaking || h->synth.isPaused;
    });
    return speaking;
}

bool aa_macos_speech_destroy(void *handle) {
    AASpeechHandle *h = (AASpeechHandle *)handle;
    if (!h) return true;
    __block bool idle = false;
    dispatch_sync(h->queue, ^{
        @autoreleasepool {
            @try {
                [h->synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
                NSTimeInterval until = NSProcessInfo.processInfo.systemUptime + 2.0;
                while ((h->synth.isSpeaking || h->synth.isPaused) &&
                       NSProcessInfo.processInfo.systemUptime < until) {
                    [NSThread sleepForTimeInterval:0.01];
                }
                idle = !(h->synth.isSpeaking || h->synth.isPaused);
                h->synth.delegate = nil;
            } @catch (NSException *ex) {
                (void)ex;
                idle = false;
            }
            h->delegate = nil;
            h->synth = nil;
        }
    });
    h->queue = nil;
    free(h);
    return idle;
}

typedef void (*AAVoiceEnumCallback)(const char *id_utf8, const char *name_utf8, const char *lang_utf8, void *ctx);

void aa_macos_list_voices(AAVoiceEnumCallback cb, void *ctx) {
    if (!cb) return;
    @autoreleasepool {
        @try {
            NSArray<AVSpeechSynthesisVoice *> *voices = [AVSpeechSynthesisVoice speechVoices];
            for (AVSpeechSynthesisVoice *v in voices) {
                const char *vid = v.identifier.UTF8String;
                const char *vname = v.name.UTF8String;
                const char *vlang = v.language.UTF8String;
                if (vid && vname && vlang) {
                    cb(vid, vname, vlang, ctx);
                }
            }
        } @catch (NSException *ex) {
            (void)ex;
        }
    }
}

// ---------------------------------------------------------------------------
// Opt-in fail-open CGEventTap (never installed unless explicitly authorized)
// ---------------------------------------------------------------------------

// Returns true ONLY if the event should be consumed; false always passes through.
typedef bool (*AATapKeyCallback)(uint16_t keycode, uint64_t flags, bool is_down, bool is_repeat, void *ctx);

typedef struct {
    AATapKeyCallback cb;
    void *ctx;
    atomic_bool enabled;
    pthread_t thread;
    pthread_mutex_t lock;
    pthread_cond_t ready_cond;
    bool ready;
    bool started_ok;
    bool stopping;
    CFMachPortRef tap;
    CFRunLoopRef run_loop;
} AATapHandle;

static CGEventRef aar_tap_callback(CGEventTapProxy proxy, CGEventType type, CGEventRef event, void *userInfo) {
    (void)proxy;
    AATapHandle *h = (AATapHandle *)userInfo;
    if (!h) return event;
    if (type == kCGEventTapDisabledByTimeout || type == kCGEventTapDisabledByUserInput) {
        if (atomic_load(&h->enabled) && h->tap) {
            CGEventTapEnable(h->tap, true);
        }
        return event;
    }
    if (!atomic_load(&h->enabled)) return event;
    if (IsSecureEventInputEnabled()) return event;
    if (type != kCGEventKeyDown && type != kCGEventKeyUp) return event;
    int64_t keycode = CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode);
    if (keycode < 0 || keycode > 65535) return event;
    uint64_t flags = (uint64_t)CGEventGetFlags(event);
    bool is_down = (type == kCGEventKeyDown);
    bool is_repeat = CGEventGetIntegerValueField(event, kCGKeyboardEventAutorepeat) != 0;
    if (h->cb && h->cb((uint16_t)keycode, flags, is_down, is_repeat, h->ctx)) {
        return NULL; // Explicitly consumed command chord or its paired key-up
    }
    return event;
}

static void *aar_tap_thread(void *arg) {
    AATapHandle *h = (AATapHandle *)arg;
    @autoreleasepool {
        CFRunLoopSourceRef source = NULL;
        @try {
            if (!CGPreflightListenEventAccess()) goto done;
            CGEventMask mask = CGEventMaskBit(kCGEventKeyDown) | CGEventMaskBit(kCGEventKeyUp);
            CFMachPortRef tap = CGEventTapCreate(
                kCGHIDEventTap,
                kCGHeadInsertEventTap,
                kCGEventTapOptionDefault,
                mask,
                aar_tap_callback,
                h
            );
            if (!tap) goto done;
            source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, tap, 0);
            if (!source) {
                CFRelease(tap);
                goto done;
            }
            CFRunLoopRef rl = CFRunLoopGetCurrent();
            CFRunLoopAddSource(rl, source, kCFRunLoopCommonModes);
            CGEventTapEnable(tap, true);

            pthread_mutex_lock(&h->lock);
            h->tap = tap;
            h->run_loop = (CFRunLoopRef)CFRetain(rl);
            h->started_ok = true;
            h->ready = true;
            bool already_stopping = h->stopping;
            pthread_cond_signal(&h->ready_cond);
            pthread_mutex_unlock(&h->lock);

            if (!already_stopping) {
                CFRunLoopRun();
            }
            CGEventTapEnable(tap, false);
            CFRunLoopRemoveSource(rl, source, kCFRunLoopCommonModes);
            CFMachPortInvalidate(tap);
            CFRelease(source);
            CFRelease(tap);
        } @catch (NSException *ex) {
            (void)ex;
        }
    done:
        pthread_mutex_lock(&h->lock);
        if (!h->ready) {
            h->ready = true;
            h->started_ok = false;
            pthread_cond_signal(&h->ready_cond);
        }
        pthread_mutex_unlock(&h->lock);
    }
    return NULL;
}

void *aa_macos_tap_start(AATapKeyCallback cb, void *ctx) {
    if (!cb || !CGPreflightListenEventAccess()) return NULL;
    AATapHandle *h = (AATapHandle *)calloc(1, sizeof(AATapHandle));
    if (!h) return NULL;
    h->cb = cb;
    h->ctx = ctx;
    atomic_init(&h->enabled, true);
    pthread_mutex_init(&h->lock, NULL);
    pthread_cond_init(&h->ready_cond, NULL);
    if (pthread_create(&h->thread, NULL, aar_tap_thread, h) != 0) {
        pthread_cond_destroy(&h->ready_cond);
        pthread_mutex_destroy(&h->lock);
        free(h);
        return NULL;
    }
    pthread_mutex_lock(&h->lock);
    while (!h->ready) {
        pthread_cond_wait(&h->ready_cond, &h->lock);
    }
    bool ok = h->started_ok;
    pthread_mutex_unlock(&h->lock);
    if (!ok) {
        pthread_join(h->thread, NULL);
        if (h->run_loop) CFRelease(h->run_loop);
        pthread_cond_destroy(&h->ready_cond);
        pthread_mutex_destroy(&h->lock);
        free(h);
        return NULL;
    }
    return h;
}

void aa_macos_tap_disable(void *handle) {
    AATapHandle *h = (AATapHandle *)handle;
    if (!h) return;
    atomic_store(&h->enabled, false);
    pthread_mutex_lock(&h->lock);
    CFMachPortRef tap = h->tap;
    pthread_mutex_unlock(&h->lock);
    if (tap) {
        CGEventTapEnable(tap, false);
    }
}

void aa_macos_tap_stop(void *handle) {
    AATapHandle *h = (AATapHandle *)handle;
    if (!h) return;
    atomic_store(&h->enabled, false);
    pthread_mutex_lock(&h->lock);
    h->stopping = true;
    CFMachPortRef tap = h->tap;
    CFRunLoopRef rl = h->run_loop;
    pthread_mutex_unlock(&h->lock);
    if (tap) CGEventTapEnable(tap, false);
    if (rl) CFRunLoopStop(rl);
    pthread_join(h->thread, NULL);
    if (h->run_loop) CFRelease(h->run_loop);
    pthread_cond_destroy(&h->ready_cond);
    pthread_mutex_destroy(&h->lock);
    free(h);
}
