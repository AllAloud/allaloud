// Original AllAloud fixture acquisition: public Apple APIs, no hooks/actions.
// App-specific admission, not a second generic accessibility provider.
#import <ApplicationServices/ApplicationServices.h>
#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

enum {
    AA_OK = 0, AA_PERMISSION = 1, AA_PROTECTED = 2, AA_WRONG_TARGET = 3,
    AA_STALE = 4, AA_OVERSIZE = 5, AA_MALFORMED = 6, AA_UNAVAILABLE = 7,
    AA_MAX_UNITS = 16384
};
typedef struct {
    uint16_t units[AA_MAX_UNITS];
    size_t count, start, length;
    uint32_t title_verified;
} AAFixtureSample;

void aa_macos_preflight(bool *accessibility, bool *input, bool *secure) {
    *accessibility = false;
    *input = false;
    *secure = true;
    @autoreleasepool {
        @try {
            *accessibility = AXIsProcessTrusted();
            *input = CGPreflightListenEventAccess();
            *secure = IsSecureEventInputEnabled();
        } @catch (NSException *exception) {
            (void)exception;
            *accessibility = false;
            *input = false;
            *secure = true;
        }
    }
}

static int aa_permission(void) {
    if (!AXIsProcessTrusted()) return AA_PERMISSION;
    if (IsSecureEventInputEnabled()) return AA_PROTECTED;
    return AA_OK;
}

static NSRunningApplication *aa_fixture_app(pid_t pid) {
    NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
    NSRunningApplication *front = NSWorkspace.sharedWorkspace.frontmostApplication;
    if (!app || !front || app.terminated || front.terminated ||
        app.processIdentifier != pid || front.processIdentifier != pid ||
        ![app.bundleIdentifier isEqualToString:@"org.allaloud.validation"] ||
        ![front.bundleIdentifier isEqualToString:@"org.allaloud.validation"] ||
        !app.launchDate || ![app.launchDate isEqualToDate:front.launchDate]) return nil;
    return app;
}

static CFTypeRef aa_attr(AXUIElementRef element, CFStringRef key) {
    CFTypeRef value = NULL;
    AXError status = AXUIElementCopyAttributeValue(element, key, &value);
    if (status != kAXErrorSuccess) {
        if (value) CFRelease(value);
        return NULL;
    }
    return value;
}

static bool aa_owner(AXUIElementRef value, pid_t pid) {
    pid_t owner = 0;
    return value && CFGetTypeID(value) == AXUIElementGetTypeID() &&
        AXUIElementGetPid(value, &owner) == kAXErrorSuccess && owner == pid;
}

static bool aa_string_equal(CFTypeRef value, CFStringRef expected) {
    return value && CFGetTypeID(value) == CFStringGetTypeID() && CFEqual(value, expected);
}

// Only the specifically marked ordinary AppKit synthetic text area. No value
// or content IPC is used to determine admission. This is not a general
// proof of non-sensitivity for arbitrary apps.
static bool aa_fixture_text_role(AXUIElementRef focus) {
    CFTypeRef role = NULL, subrole = NULL, identifier = NULL;
    @try {
        role = aa_attr(focus, kAXRoleAttribute);
        if (!aa_string_equal(role, CFSTR("AXTextArea"))) return false;
        AXError substatus = AXUIElementCopyAttributeValue(focus, kAXSubroleAttribute, &subrole);
        // AppKit's ordinary text area may not implement a subrole. Reject
        // unexpected subroles and any unclassified error.
        if (substatus == kAXErrorSuccess) {
            if (!aa_string_equal(subrole, CFSTR("AXUnknown"))) return false;
        } else if (substatus != kAXErrorNoValue && substatus != kAXErrorAttributeUnsupported) {
            return false;
        }
        identifier = aa_attr(focus, kAXIdentifierAttribute);
        return aa_string_equal(identifier, CFSTR("allaloud.fixture.text"));
    } @finally {
        if (role) CFRelease(role);
        if (subrole) CFRelease(subrole);
        if (identifier) CFRelease(identifier);
    }
}

typedef struct {
    AXUIElementRef app, window, focus;
} AAWitness;

static void aa_release_witness(AAWitness *w) {
    if (w->focus) CFRelease(w->focus);
    if (w->window) CFRelease(w->window);
    if (w->app) CFRelease(w->app);
    memset(w, 0, sizeof(*w));
}

static bool aa_witness(AXUIElementRef system, pid_t pid, AAWitness *w) {
    w->app = (AXUIElementRef)aa_attr(system, kAXFocusedApplicationAttribute);
    if (!aa_owner(w->app, pid)) return false;
    w->window = (AXUIElementRef)aa_attr(w->app, kAXFocusedWindowAttribute);
    w->focus = (AXUIElementRef)aa_attr(w->app, kAXFocusedUIElementAttribute);
    return aa_owner(w->window, pid) && aa_owner(w->focus, pid);
}

// A locally observed deadline bounds repeated stages in addition to the
// platform's per-AX-message timeout. It cannot preempt a synchronous OS call.
static int aa_revalidate(AXUIElementRef system, pid_t pid, NSDate *birth, AAWitness *before, NSTimeInterval deadline) {
    if (NSProcessInfo.processInfo.systemUptime >= deadline) return AA_UNAVAILABLE;
    int permission = aa_permission();
    if (permission != AA_OK) return permission;
    NSRunningApplication *app = aa_fixture_app(pid);
    if (!app || ![birth isEqualToDate:app.launchDate]) return AA_STALE;
    AAWitness now = {0};
    @try {
        if (!aa_witness(system, pid, &now) || !CFEqual(before->app, now.app) ||
            !CFEqual(before->window, now.window) || !CFEqual(before->focus, now.focus))
            return AA_STALE;
        if (!aa_fixture_text_role(now.focus)) return AA_PROTECTED;
        if (NSProcessInfo.processInfo.systemUptime >= deadline) return AA_UNAVAILABLE;
        return aa_permission();
    } @finally {
        aa_release_witness(&now);
    }
}

// A title is acquired only from the revalidated known fixture window.
// The only result retained is equality to the fixture's constant title.
static bool aa_title_expected(AXUIElementRef window) {
    CFTypeRef title = aa_attr(window, kAXTitleAttribute);
    @try {
        return aa_string_equal(title, CFSTR("AllAloud synthetic validation"));
    } @finally {
        if (title) CFRelease(title);
    }
}

static bool aa_range(AXUIElementRef focus, CFRange *out) {
    CFTypeRef raw = aa_attr(focus, kAXSelectedTextRangeAttribute);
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

static bool aa_count(AXUIElementRef focus, int64_t *out) {
    CFTypeRef raw = aa_attr(focus, kAXNumberOfCharactersAttribute);
    if (!raw) return false;
    @try {
        return CFGetTypeID(raw) == CFNumberGetTypeID() &&
               CFNumberGetValue((CFNumberRef)raw, kCFNumberSInt64Type, out) && *out >= 0;
    } @finally {
        CFRelease(raw);
    }
}

// A single observation, not a transactional text revision. No handles retained,
// no auto-retry, no process activation, no input/content logging.
int aa_macos_fixture_read(pid_t pid, AAFixtureSample *output) {
    if (!output) return AA_MALFORMED;
    memset(output, 0, sizeof(*output));
    if (pid <= 0) return AA_WRONG_TARGET;
    @autoreleasepool {
        AXUIElementRef system = NULL;
        AAWitness before = {0};
        AXValueRef parameter = NULL;
        CFTypeRef value = NULL;
        @try {
            int status = aa_permission();
            if (status != AA_OK) return status;
            NSRunningApplication *app = aa_fixture_app(pid);
            if (!app) return AA_WRONG_TARGET;
            NSDate *birth = app.launchDate;
            NSTimeInterval deadline = NSProcessInfo.processInfo.systemUptime + 2.0;
            system = AXUIElementCreateSystemWide();
            if (!system || AXUIElementSetMessagingTimeout(system, 0.15f) != kAXErrorSuccess)
                return AA_UNAVAILABLE;
            if (!aa_witness(system, pid, &before)) return AA_STALE;
            if (!aa_fixture_text_role(before.focus)) return AA_PROTECTED;
            status = aa_revalidate(system, pid, birth, &before, deadline);
            if (status != AA_OK) return status;
            if (!aa_title_expected(before.window)) return AA_STALE;
            int64_t count = 0;
            CFRange selected = {0};
            if (!aa_count(before.focus, &count) || !aa_range(before.focus, &selected))
                return AA_UNAVAILABLE;
            if (count > AA_MAX_UNITS) return AA_OVERSIZE;
            if (selected.location > count || selected.length > count - selected.location)
                return AA_MALFORMED;
            status = aa_revalidate(system, pid, birth, &before, deadline);
            if (status != AA_OK) return status;
            if (count != 0) {
                CFRange all = CFRangeMake(0, (CFIndex)count);
                parameter = AXValueCreate(kAXValueCFRangeType, &all);
                if (!parameter) return AA_UNAVAILABLE;
                if (AXUIElementCopyParameterizedAttributeValue(before.focus,
                    kAXStringForRangeParameterizedAttribute, parameter, &value) != kAXErrorSuccess ||
                    !value) return AA_UNAVAILABLE;
                if (CFGetTypeID(value) != CFStringGetTypeID() ||
                    CFStringGetLength((CFStringRef)value) != count) return AA_MALFORMED;
            }
            status = aa_revalidate(system, pid, birth, &before, deadline);
            if (status != AA_OK) return status;
            int64_t after_count = 0;
            CFRange after = {0};
            if (!aa_count(before.focus, &after_count) || !aa_range(before.focus, &after) ||
                after_count != count || after.location != selected.location ||
                after.length != selected.length) return AA_STALE;
            status = aa_revalidate(system, pid, birth, &before, deadline);
            if (status != AA_OK) return status;
            if (!aa_title_expected(before.window)) return AA_STALE;
            status = aa_revalidate(system, pid, birth, &before, deadline);
            if (status != AA_OK) return status;
            if (value) CFStringGetCharacters((CFStringRef)value, CFRangeMake(0, (CFIndex)count), output->units);
            output->count = (size_t)count;
            output->start = (size_t)selected.location;
            output->length = (size_t)selected.length;
            output->title_verified = 1;
            return AA_OK;
        } @catch (NSException *exception) {
            (void)exception;
            memset(output, 0, sizeof(*output));
            return AA_UNAVAILABLE;
        } @finally {
            if (value) CFRelease(value);
            if (parameter) CFRelease(parameter);
            aa_release_witness(&before);
            if (system) CFRelease(system);
        }
    }
}
