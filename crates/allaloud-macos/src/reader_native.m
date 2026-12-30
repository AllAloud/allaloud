// AllAloud macOS native reader seam: public Apple APIs only.
// Scoped AX acquisition (explicit text-role/subrole allowlist, pre/post-read
// incarnation/foreground/focus/text-revision witnesses, cumulative deadline),
// strict all-required AXObserver, strict-voice AVSpeechSynthesizer driver,
// and race-free opt-in fail-open CGEventTap.
#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#import <CoreAudio/CoreAudio.h>
#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>
#include <errno.h>
#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#include <sys/sysctl.h>
#include <time.h>
#include <sys/time.h>

enum {
    AAR_OK = 0,
    AAR_PERMISSION = 1,
    AAR_PROTECTED = 2,
    AAR_WRONG_TARGET = 3,
    AAR_STALE = 4,
    AAR_OVERSIZE = 5,
    AAR_MALFORMED = 6,
    AAR_UNAVAILABLE = 7,
    AAR_INVALID_VOICE = 8,
    AAR_BOUNDARY = 9,
    AAR_MAX_UNITS = 16384,
    AAR_MAX_META = 512,
};

typedef struct {
    int32_t pid;
    uint64_t launch_epoch_ms;
    uint64_t element_hash;
    bool is_protected;
    bool has_text;
    bool enabled;
    bool focused;
    int8_t checked;  // -1 none, 0 off, 1 on, 2 mixed
    int8_t selected; // -1 none, 0 false, 1 true
    int8_t expanded; // -1 none, 0 collapsed, 1 expanded
    bool in_menu_bar;
    bool in_menu;
    bool has_submenu;
    bool in_web_area;
    bool in_dialog;
    bool ime_composing;
    uint8_t level;
    uint32_t pos_in_set;
    uint32_t size_of_set;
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

static struct timespec aar_deadline_from_now(int seconds) {
    struct timeval tv;
    gettimeofday(&tv, NULL);
    struct timespec ts;
    ts.tv_sec = tv.tv_sec + seconds;
    ts.tv_nsec = (long)tv.tv_usec * 1000L;
    return ts;
}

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

// Conservative pre-acquisition privacy gate: classify protected or uncertain
// editable controls BEFORE querying text, value, title, or description.
// Never admits AXUnknown subrole on text-bearing controls.
static bool aar_element_is_protected(AXUIElementRef focus, CFTypeRef role, CFTypeRef *out_subrole) {
    if (!role || CFGetTypeID(role) != CFStringGetTypeID()) {
        return true; // Unknown role fails closed.
    }
    CFTypeRef subrole = NULL;
    AXError substatus = AXUIElementCopyAttributeValue(focus, kAXSubroleAttribute, &subrole);
    if (substatus == kAXErrorSuccess) {
        if (out_subrole && subrole) {
            CFRetain(subrole);
            *out_subrole = subrole;
        }
        if (!subrole || CFGetTypeID(subrole) != CFStringGetTypeID()) {
            if (subrole) CFRelease(subrole);
            return aar_is_text_bearing_role(role);
        }
        NSString *sr = (__bridge NSString *)subrole;
        if ([sr isEqualToString:@"AXSecureTextField"] ||
            [sr rangeOfString:@"Secure" options:NSCaseInsensitiveSearch].location != NSNotFound ||
            [sr rangeOfString:@"Password" options:NSCaseInsensitiveSearch].location != NSNotFound) {
            CFRelease(subrole);
            return true;
        }
        if (aar_is_text_bearing_role(role)) {
            // Explicit allowlist of admitted non-secure text subroles.
            // AXUnknown is intentionally NOT admitted.
            bool explicitly_safe = [sr isEqualToString:@"AXSearchField"] ||
                                   [sr isEqualToString:@"AXTextField"] ||
                                   [sr isEqualToString:@"AXTextArea"];
            CFRelease(subrole);
            return !explicitly_safe;
        }
        CFRelease(subrole);
        return false;
    }
    if (subrole) CFRelease(subrole);
    if (substatus == kAXErrorNoValue || substatus == kAXErrorAttributeUnsupported) {
        // Standard AppKit NSTextView (AXTextArea), ordinary NSTextField (AXTextField),
        // NSSearchField (AXSearchField), and NSComboBox (AXComboBox) omit AXSubrole
        // when non-secure; NSSecureTextField always sets AXSecureTextField.
        if (aar_is_text_bearing_role(role)) {
            return !(aar_cfstr_eq(role, CFSTR("AXTextArea")) ||
                     aar_cfstr_eq(role, CFSTR("AXTextField")) ||
                     aar_cfstr_eq(role, CFSTR("AXSearchField")) ||
                     aar_cfstr_eq(role, CFSTR("AXComboBox")));
        }
        return false;
    }
    // Fail closed on any unexpected AX error.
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
    // Use kernel sysctl(KERN_PROC_PID) p_starttime as the single canonical,
    // thread-safe, AppKit-cache-free process incarnation witness.
    return aar_proc_start_ms(pid);
}

// Authoritative, zero-cache live frontmost check for `expected_pid`.
// Never falls back to cached NSWorkspace.sharedWorkspace.frontmostApplication.
// Returns true ONLY when Accessibility is trusted and either:
//  - System-wide AXFocusedApplication resolves directly to `expected_pid`, OR
//  - System-wide AX returns kAXErrorCannotComplete (non-GUI CLI process) AND
//    the target application's own live `kAXFrontmostAttribute` is Boolean true
//    within a bounded 50 ms AX messaging timeout.
bool aa_macos_is_pid_frontmost(pid_t expected_pid) {
    if (expected_pid <= 0) return false;
    @autoreleasepool {
        AXUIElementRef sys = NULL;
        CFTypeRef focused_app = NULL;
        AXUIElementRef app_el = NULL;
        CFTypeRef frontmost = NULL;
        @try {
            if (!AXIsProcessTrusted()) return false;
            sys = AXUIElementCreateSystemWide();
            if (sys && AXUIElementSetMessagingTimeout(sys, 0.05f) == kAXErrorSuccess) {
                AXError status = AXUIElementCopyAttributeValue(sys, kAXFocusedApplicationAttribute, &focused_app);
                if (status == kAXErrorSuccess && focused_app && CFGetTypeID(focused_app) == AXUIElementGetTypeID()) {
                    pid_t ax_pid = 0;
                    return AXUIElementGetPid((AXUIElementRef)focused_app, &ax_pid) == kAXErrorSuccess &&
                           ax_pid == expected_pid;
                }
                // Any explicit timeout or permission failure fails closed immediately.
                if (status != kAXErrorCannotComplete && status != kAXErrorAttributeUnsupported) {
                    return false;
                }
            }
            // Live per-application AXFrontmost query (uncached, bounded 50 ms).
            app_el = AXUIElementCreateApplication(expected_pid);
            if (!app_el || AXUIElementSetMessagingTimeout(app_el, 0.05f) != kAXErrorSuccess) {
                return false;
            }
            if (AXUIElementCopyAttributeValue(app_el, kAXFrontmostAttribute, &frontmost) != kAXErrorSuccess) {
                return false;
            }
            return frontmost && CFGetTypeID(frontmost) == CFBooleanGetTypeID() &&
                   CFBooleanGetValue((CFBooleanRef)frontmost);
        } @catch (NSException *ex) {
            (void)ex;
            return false;
        } @finally {
            if (frontmost) CFRelease(frontmost);
            if (app_el) CFRelease(app_el);
            if (focused_app) CFRelease(focused_app);
            if (sys) CFRelease(sys);
        }
    }
}

pid_t aa_macos_frontmost_pid(void) {
    @autoreleasepool {
        AXUIElementRef sys = NULL;
        CFTypeRef focused_app = NULL;
        @try {
            if (!AXIsProcessTrusted()) return 0;
            sys = AXUIElementCreateSystemWide();
            if (!sys) return 0;
            if (AXUIElementSetMessagingTimeout(sys, 0.05f) != kAXErrorSuccess) return 0;
            focused_app = aar_attr(sys, kAXFocusedApplicationAttribute);
            if (!focused_app || CFGetTypeID(focused_app) != AXUIElementGetTypeID()) return 0;
            pid_t ax_pid = 0;
            if (AXUIElementGetPid((AXUIElementRef)focused_app, &ax_pid) != kAXErrorSuccess || ax_pid <= 0) {
                return 0;
            }
            return ax_pid;
        } @catch (NSException *ex) {
            (void)ex;
            return 0;
        } @finally {
            if (focused_app) CFRelease(focused_app);
            if (sys) CFRelease(sys);
        }
    }
}

// Fast bounded focused-element identity check for tap admission and pre-command
// revalidation. Verifies Accessibility permission, no secure input, live
// frontmost app PID + launch incarnation, owned focused AX element, and
// non-protected role/subrole. Fails closed (returns false) on any uncertainty.
bool aa_macos_live_focus_identity(pid_t expected_pid, uint64_t expected_launch_ms, uint64_t *out_element_hash) {
    if (out_element_hash) *out_element_hash = 0;
    if (expected_pid <= 0 || expected_launch_ms == 0 || !out_element_hash) return false;
    @autoreleasepool {
        AXUIElementRef app_el = NULL;
        AXUIElementRef focus_el = NULL;
        CFTypeRef role = NULL;
        @try {
            if (!AXIsProcessTrusted()) return false;
            if (IsSecureEventInputEnabled()) return false;
            if (!aa_macos_is_pid_frontmost(expected_pid)) return false;
            if (aa_macos_app_launch_epoch_ms(expected_pid) != expected_launch_ms) return false;
            app_el = AXUIElementCreateApplication(expected_pid);
            if (!app_el || AXUIElementSetMessagingTimeout(app_el, 0.05f) != kAXErrorSuccess) return false;
            focus_el = (AXUIElementRef)aar_attr(app_el, kAXFocusedUIElementAttribute);
            if (!aar_owner(focus_el, expected_pid)) return false;
            role = aar_attr(focus_el, kAXRoleAttribute);
            if (aar_element_is_protected(focus_el, role, NULL)) return false;
            *out_element_hash = (uint64_t)CFHash(focus_el);
            return *out_element_hash != 0;
        } @catch (NSException *ex) {
            (void)ex;
            return false;
        } @finally {
            if (role) CFRelease(role);
            if (focus_el) CFRelease(focus_el);
            if (app_el) CFRelease(app_el);
        }
    }
}

static int aar_revalidate_witness(
    AXUIElementRef app_el,
    AXUIElementRef expected_win,
    AXUIElementRef expected_focus,
    pid_t pid,
    uint64_t actual_launch,
    bool require_foreground,
    NSTimeInterval deadline
) {
    if (NSProcessInfo.processInfo.systemUptime >= deadline) return AAR_UNAVAILABLE;
    if (!AXIsProcessTrusted()) return AAR_PERMISSION;
    if (IsSecureEventInputEnabled()) return AAR_PROTECTED;
    if (aa_macos_app_launch_epoch_ms(pid) != actual_launch) return AAR_STALE;
    if (require_foreground && !aa_macos_is_pid_frontmost(pid)) {
        return AAR_WRONG_TARGET;
    }
    AXUIElementRef now_win = (AXUIElementRef)aar_attr(app_el, kAXFocusedWindowAttribute);
    AXUIElementRef now_focus = (AXUIElementRef)aar_attr(app_el, kAXFocusedUIElementAttribute);
    @try {
        if (!aar_owner(now_focus, pid) || !CFEqual(expected_focus, now_focus)) {
            return AAR_STALE;
        }
        if (expected_win) {
            if (!aar_owner(now_win, pid) || !CFEqual(expected_win, now_win)) {
                return AAR_STALE;
            }
        }
        return AAR_OK;
    } @finally {
        if (now_focus) CFRelease(now_focus);
        if (now_win) CFRelease(now_win);
    }
}

static uint64_t aar_mix_u16_hash(uint64_t seed, const uint16_t *units, size_t len) {
    uint64_t h = seed ^ 0xcbf29ce484222325ULL;
    for (size_t i = 0; i < len; ++i) {
        h ^= (uint64_t)(units[i] & 0xFF);
        h *= 0x100000001b3ULL;
        h ^= (uint64_t)((units[i] >> 8) & 0xFF);
        h *= 0x100000001b3ULL;
    }
    return h == 0 ? 1ULL : h;
}

static bool aar_is_safe_system_ui_pid(pid_t elem_pid) {
    if (elem_pid <= 0) return false;
    NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:elem_pid];
    if (!app) return false;
    NSString *bid = app.bundleIdentifier;
    if (!bid) return false;
    return [bid isEqualToString:@"com.apple.dock"] ||
           [bid isEqualToString:@"com.apple.Spotlight"] ||
           [bid isEqualToString:@"com.apple.controlcenter"] ||
           [bid isEqualToString:@"com.apple.systemuiserver"] ||
           [bid isEqualToString:@"com.apple.notificationcenterui"] ||
           [bid isEqualToString:@"com.apple.WindowManager"];
}

// Find an open AXMenu child on a menu bar item or menu item (retained).
static AXUIElementRef aar_find_menu_child(AXUIElementRef parent) {
    if (!parent) return NULL;
    CFTypeRef kids = aar_attr(parent, kAXChildrenAttribute);
    if (!kids || CFGetTypeID(kids) != CFArrayGetTypeID()) {
        if (kids) CFRelease(kids);
        return NULL;
    }
    AXUIElementRef found = NULL;
    CFIndex n = CFArrayGetCount((CFArrayRef)kids);
    for (CFIndex i = 0; i < n && i < 16; ++i) {
        AXUIElementRef ch = (AXUIElementRef)CFArrayGetValueAtIndex((CFArrayRef)kids, i);
        if (!ch || CFGetTypeID(ch) != AXUIElementGetTypeID()) continue;
        CFTypeRef role = aar_attr(ch, kAXRoleAttribute);
        bool is_menu = aar_cfstr_eq(role, CFSTR("AXMenu"));
        if (role) CFRelease(role);
        if (is_menu) {
            found = (AXUIElementRef)CFRetain(ch);
            break;
        }
    }
    CFRelease(kids);
    return found;
}

// Descend from an active AXMenuBar / AXExtrasMenuBar / AXMenu into the deepest
// currently selected menu bar item or submenu item (bounded depth 6).
static AXUIElementRef aar_descend_selected_menu(
    AXUIElementRef start_container,
    bool starts_in_menu_bar,
    bool *out_in_menu_bar,
    bool *out_in_menu,
    bool *out_has_submenu
) {
    if (!start_container) return NULL;
    CFTypeRef sel = aar_attr(start_container, kAXSelectedChildrenAttribute);
    if (!sel || CFGetTypeID(sel) != CFArrayGetTypeID() || CFArrayGetCount((CFArrayRef)sel) == 0) {
        if (sel) CFRelease(sel);
        return NULL;
    }
    AXUIElementRef first = (AXUIElementRef)CFArrayGetValueAtIndex((CFArrayRef)sel, 0);
    AXUIElementRef current = (first && CFGetTypeID(first) == AXUIElementGetTypeID())
        ? (AXUIElementRef)CFRetain(first)
        : NULL;
    CFRelease(sel);
    if (!current) return NULL;

    bool in_bar = starts_in_menu_bar;
    bool in_menu = !starts_in_menu_bar;
    bool has_sub = false;

    for (int depth = 0; depth < 6; ++depth) {
        AXUIElementRef sub_menu = aar_find_menu_child(current);
        if (!sub_menu) {
            has_sub = false;
            break;
        }
        CFTypeRef sub_sel = aar_attr(sub_menu, kAXSelectedChildrenAttribute);
        if (sub_sel && CFGetTypeID(sub_sel) == CFArrayGetTypeID() && CFArrayGetCount((CFArrayRef)sub_sel) > 0) {
            AXUIElementRef next_item = (AXUIElementRef)CFArrayGetValueAtIndex((CFArrayRef)sub_sel, 0);
            if (next_item && CFGetTypeID(next_item) == AXUIElementGetTypeID()) {
                CFRetain(next_item);
                CFRelease(current);
                current = next_item;
                in_bar = false;
                in_menu = true;
                has_sub = false;
                CFRelease(sub_sel);
                CFRelease(sub_menu);
                continue;
            }
        }
        if (sub_sel) CFRelease(sub_sel);
        CFRelease(sub_menu);
        // Submenu exists on this item, and no child inside it is highlighted yet.
        has_sub = !in_bar;
        break;
    }

    if (out_in_menu_bar) *out_in_menu_bar = in_bar;
    if (out_in_menu) *out_in_menu = in_menu;
    if (out_has_submenu) *out_has_submenu = has_sub;
    return current;
}

static AXUIElementRef aar_active_menu_item(
    AXUIElementRef app_el,
    bool *out_in_menu_bar,
    bool *out_in_menu,
    bool *out_has_submenu
) {
    if (!app_el) return NULL;
    CFStringRef bars[2] = { kAXMenuBarAttribute, kAXExtrasMenuBarAttribute };
    for (int i = 0; i < 2; ++i) {
        AXUIElementRef bar = (AXUIElementRef)aar_attr(app_el, bars[i]);
        if (!bar) continue;
        if (CFGetTypeID(bar) == AXUIElementGetTypeID()) {
            AXUIElementRef item = aar_descend_selected_menu(
                bar, true, out_in_menu_bar, out_in_menu, out_has_submenu
            );
            CFRelease(bar);
            if (item) return item;
        } else {
            CFRelease(bar);
        }
    }
    return NULL;
}

int aa_macos_scoped_read(pid_t pid, uint64_t expected_launch_ms, bool require_foreground, AAReaderSnapshot *out) {
    if (!out) return AAR_MALFORMED;
    memset(out, 0, sizeof(*out));
    out->checked = -1;
    out->selected = -1;
    out->expanded = -1;
    if (pid <= 0) return AAR_WRONG_TARGET;
    @autoreleasepool {
        AXUIElementRef app_el = NULL;
        AXUIElementRef win_el = NULL;
        AXUIElementRef focus_el = NULL;
        AXUIElementRef sys_el = NULL;
        CFTypeRef role = NULL;
        CFTypeRef subrole = NULL;
        CFTypeRef title = NULL;
        CFTypeRef el_name = NULL;
        CFTypeRef el_desc = NULL;
        CFTypeRef enabled_val = NULL;
        CFTypeRef selected_val = NULL;
        CFTypeRef expanded_val = NULL;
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
            if (require_foreground && !aa_macos_is_pid_frontmost(pid)) {
                return AAR_WRONG_TARGET;
            }

            NSTimeInterval deadline = NSProcessInfo.processInfo.systemUptime + 1.5;
            app_el = AXUIElementCreateApplication(pid);
            if (!app_el || AXUIElementSetMessagingTimeout(app_el, 0.15f) != kAXErrorSuccess) {
                return AAR_UNAVAILABLE;
            }

            bool in_menu_bar = false;
            bool in_menu = false;
            bool has_submenu = false;
            bool strict_focus_witness = true;
            bool replaced_item_hash = false;

            // 1. Check active menu bar / open submenu items first so keyboard
            // menu navigation (Ctrl+F2, Apple menu, File/Edit/Format menus,
            // submenus) announces every highlighted item immediately.
            focus_el = aar_active_menu_item(app_el, &in_menu_bar, &in_menu, &has_submenu);
            if (focus_el) {
                strict_focus_witness = false;
                replaced_item_hash = true;
            }

            // 2. Otherwise inspect the application's owned focused UI element.
            if (!focus_el) {
                AXUIElementRef raw_focus = (AXUIElementRef)aar_attr(app_el, kAXFocusedUIElementAttribute);
                if (aar_owner(raw_focus, pid)) {
                    focus_el = raw_focus;
                } else if (raw_focus) {
                    CFRelease(raw_focus);
                }
            }

            // 3. If focus is on an open context/popup AXMenu, descend to its selected item.
            if (focus_el && !in_menu && !in_menu_bar) {
                CFTypeRef probe_role = aar_attr(focus_el, kAXRoleAttribute);
                if (aar_cfstr_eq(probe_role, CFSTR("AXMenu"))) {
                    AXUIElementRef sel_item = aar_descend_selected_menu(
                        focus_el, false, &in_menu_bar, &in_menu, &has_submenu
                    );
                    if (sel_item) {
                        CFRelease(focus_el);
                        focus_el = sel_item;
                        strict_focus_witness = false;
                        replaced_item_hash = true;
                    }
                } else if (aar_cfstr_eq(probe_role, CFSTR("AXMenuItem"))) {
                    in_menu = true;
                    AXUIElementRef sub = aar_find_menu_child(focus_el);
                    if (sub) {
                        has_submenu = true;
                        CFRelease(sub);
                    }
                } else if (aar_cfstr_eq(probe_role, CFSTR("AXMenuBarItem"))) {
                    in_menu_bar = true;
                }
                if (probe_role) CFRelease(probe_role);
            }

            win_el = (AXUIElementRef)aar_attr(app_el, kAXFocusedWindowAttribute);
            if (win_el && !aar_owner(win_el, pid)) {
                CFRelease(win_el);
                win_el = NULL;
            }

            // 4. Safe fallback for Spotlight, Dock, system sheets, or apps whose
            // focused element lives in a helper/system UI process, or empty windows.
            if (!focus_el) {
                sys_el = AXUIElementCreateSystemWide();
                if (sys_el && AXUIElementSetMessagingTimeout(sys_el, 0.08f) == kAXErrorSuccess) {
                    AXUIElementRef sys_focus = (AXUIElementRef)aar_attr(sys_el, kAXFocusedUIElementAttribute);
                    if (sys_focus && CFGetTypeID(sys_focus) == AXUIElementGetTypeID()) {
                        pid_t sys_pid = 0;
                        if (AXUIElementGetPid(sys_focus, &sys_pid) == kAXErrorSuccess &&
                            (sys_pid == pid || (require_foreground && aar_is_safe_system_ui_pid(sys_pid)))) {
                            focus_el = sys_focus;
                            strict_focus_witness = false;
                        } else {
                            CFRelease(sys_focus);
                        }
                    } else if (sys_focus) {
                        CFRelease(sys_focus);
                    }
                }
            }
            if (!focus_el && win_el && require_foreground) {
                focus_el = (AXUIElementRef)CFRetain(win_el);
                strict_focus_witness = false;
            }
            if (!focus_el) {
                return AAR_STALE;
            }

            if (strict_focus_witness) {
                int rev = aar_revalidate_witness(app_el, win_el, focus_el, pid, actual_launch, require_foreground, deadline);
                if (rev != AAR_OK) return rev;
            } else {
                if (NSProcessInfo.processInfo.systemUptime >= deadline) return AAR_UNAVAILABLE;
                if (!AXIsProcessTrusted()) return AAR_PERMISSION;
                if (IsSecureEventInputEnabled()) {
                    out->is_protected = true;
                    return AAR_PROTECTED;
                }
                if (aa_macos_app_launch_epoch_ms(pid) != actual_launch) return AAR_STALE;
                if (require_foreground && !aa_macos_is_pid_frontmost(pid)) return AAR_WRONG_TARGET;
            }

            role = aar_attr(focus_el, kAXRoleAttribute);
            if (aar_element_is_protected(focus_el, role, &subrole)) {
                if (subrole && CFGetTypeID(subrole) == CFStringGetTypeID()) {
                    out->subrole_len = aar_copy_cfstring((CFStringRef)subrole, out->subrole, AAR_MAX_META);
                }
                out->is_protected = true;
                return AAR_PROTECTED;
            }

            out->pid = pid;
            out->launch_epoch_ms = actual_launch;
            out->element_hash = (uint64_t)CFHash(focus_el);
            out->in_menu_bar = in_menu_bar;
            out->in_menu = in_menu;
            out->has_submenu = has_submenu;
            out->in_web_area = false;
            if (!in_menu_bar && !in_menu) {
                if (aar_cfstr_eq(role, CFSTR("AXWebArea"))) {
                    out->in_web_area = true;
                } else {
                    AXUIElementRef cur = (AXUIElementRef)CFRetain(focus_el);
                    for (int depth = 0; depth < 14 && cur; depth++) {
                        AXUIElementRef parent = (AXUIElementRef)aar_attr(cur, kAXParentAttribute);
                        CFRelease(cur);
                        cur = parent;
                        if (!cur || !aar_owner(cur, pid)) {
                            if (cur) CFRelease(cur);
                            cur = NULL;
                            break;
                        }
                        CFTypeRef pr = aar_attr(cur, kAXRoleAttribute);
                        bool is_web = aar_cfstr_eq(pr, CFSTR("AXWebArea"));
                        bool is_win = aar_cfstr_eq(pr, CFSTR("AXWindow")) || aar_cfstr_eq(pr, CFSTR("AXApplication"));
                        if (pr) CFRelease(pr);
                        if (is_web) {
                            out->in_web_area = true;
                            CFRelease(cur);
                            cur = NULL;
                            break;
                        }
                        if (is_win) {
                            CFRelease(cur);
                            cur = NULL;
                            break;
                        }
                    }
                    if (cur) CFRelease(cur);
                }
            }
            out->app_name_len = aar_copy_nsstring(app.localizedName, out->app_name, AAR_MAX_META);
            if (role && CFGetTypeID(role) == CFStringGetTypeID()) {
                out->role_len = aar_copy_cfstring((CFStringRef)role, out->role, AAR_MAX_META);
            }
            if (subrole && CFGetTypeID(subrole) == CFStringGetTypeID()) {
                out->subrole_len = aar_copy_cfstring((CFStringRef)subrole, out->subrole, AAR_MAX_META);
            }
            if (win_el) {
                title = aar_attr(win_el, kAXTitleAttribute);
                if (title && CFGetTypeID(title) == CFStringGetTypeID()) {
                    out->window_title_len = aar_copy_cfstring((CFStringRef)title, out->window_title, AAR_MAX_META);
                }
                CFTypeRef win_role = aar_attr(win_el, kAXRoleAttribute);
                CFTypeRef win_subrole = aar_attr(win_el, kAXSubroleAttribute);
                if (aar_cfstr_eq(win_role, CFSTR("AXSheet")) ||
                    aar_cfstr_eq(win_subrole, CFSTR("AXDialog")) ||
                    aar_cfstr_eq(win_subrole, CFSTR("AXSystemDialog")) ||
                    aar_cfstr_eq(win_subrole, CFSTR("AXSheet"))) {
                    out->in_dialog = true;
                }
                if (win_subrole) CFRelease(win_subrole);
                if (win_role) CFRelease(win_role);
            }

            enabled_val = aar_attr(focus_el, kAXEnabledAttribute);
            out->enabled = aar_cfbool(enabled_val, true);
            out->focused = true;

            selected_val = aar_attr(focus_el, kAXSelectedAttribute);
            out->selected = aar_cfbool_tri(selected_val);

            expanded_val = aar_attr(focus_el, kAXExpandedAttribute);
            out->expanded = aar_cfbool_tri(expanded_val);

            // Tree/outline disclosure level (1-based when present).
            CFTypeRef disc_level = aar_attr(focus_el, CFSTR("AXDisclosureLevel"));
            if (disc_level && CFGetTypeID(disc_level) == CFNumberGetTypeID()) {
                int32_t lv = 0;
                if (CFNumberGetValue((CFNumberRef)disc_level, kCFNumberSInt32Type, &lv) && lv >= 0 && lv < 32) {
                    out->level = (uint8_t)(lv + 1);
                }
            }
            if (disc_level) CFRelease(disc_level);

            // Bounded set position/size among owned same-role siblings (capped at 64).
            if (aar_cfstr_eq(role, CFSTR("AXRow")) ||
                aar_cfstr_eq(role, CFSTR("AXOutlineRow")) ||
                aar_cfstr_eq(role, CFSTR("AXRadioButton")) ||
                aar_cfstr_eq(role, CFSTR("AXMenuItem"))) {
                AXUIElementRef parent_el = (AXUIElementRef)aar_attr(focus_el, kAXParentAttribute);
                if (parent_el && aar_owner(parent_el, pid)) {
                    CFTypeRef sibs = aar_attr(parent_el, kAXChildrenAttribute);
                    if (sibs && CFGetTypeID(sibs) == CFArrayGetTypeID()) {
                        CFIndex total = CFArrayGetCount((CFArrayRef)sibs);
                        if (total > 0 && total <= 64) {
                            uint32_t same_count = 0;
                            uint32_t found_pos = 0;
                            for (CFIndex i = 0; i < total; i++) {
                                AXUIElementRef s = (AXUIElementRef)CFArrayGetValueAtIndex((CFArrayRef)sibs, i);
                                if (!aar_owner(s, pid)) continue;
                                CFTypeRef sr = aar_attr(s, kAXRoleAttribute);
                                bool same = (sr && role && CFEqual(sr, role));
                                if (sr) CFRelease(sr);
                                if (same) {
                                    same_count++;
                                    if (CFEqual(s, focus_el)) {
                                        found_pos = same_count;
                                    }
                                }
                            }
                            if (found_pos > 0 && same_count > 1) {
                                out->pos_in_set = found_pos;
                                out->size_of_set = same_count;
                            }
                        }
                    }
                    if (sibs) CFRelease(sibs);
                }
                if (parent_el) CFRelease(parent_el);
            }

            if (aar_cfstr_eq(role, CFSTR("AXCheckBox")) || aar_cfstr_eq(role, CFSTR("AXRadioButton"))) {
                value_bool = aar_attr(focus_el, kAXValueAttribute);
                if (value_bool && CFGetTypeID(value_bool) == CFNumberGetTypeID()) {
                    int32_t num = 0;
                    if (CFNumberGetValue((CFNumberRef)value_bool, kCFNumberSInt32Type, &num)) {
                        if (aar_cfstr_eq(role, CFSTR("AXCheckBox")) && (num == 2 || num < 0)) {
                            out->checked = 2; // mixed / indeterminate
                        } else {
                            out->checked = num != 0 ? 1 : 0;
                        }
                    }
                }
            } else if (aar_cfstr_eq(role, CFSTR("AXMenuItem"))) {
                CFTypeRef mark = aar_attr(focus_el, kAXMenuItemMarkCharAttribute);
                if (mark && CFGetTypeID(mark) == CFStringGetTypeID() && CFStringGetLength((CFStringRef)mark) > 0) {
                    out->checked = 1;
                }
                if (mark) CFRelease(mark);
            }

            el_name = aar_attr(focus_el, kAXTitleAttribute);
            if (!el_name || CFGetTypeID(el_name) != CFStringGetTypeID() || CFStringGetLength((CFStringRef)el_name) == 0) {
                if (el_name) { CFRelease(el_name); el_name = NULL; }
                el_name = aar_attr(focus_el, kAXDescriptionAttribute);
            }
            if ((!el_name || CFGetTypeID(el_name) != CFStringGetTypeID() || CFStringGetLength((CFStringRef)el_name) == 0) &&
                (aar_cfstr_eq(role, CFSTR("AXPopUpButton")) || aar_cfstr_eq(role, CFSTR("AXStaticText")))) {
                if (el_name) { CFRelease(el_name); el_name = NULL; }
                el_name = aar_attr(focus_el, kAXValueAttribute);
            }
            if (el_name && CFGetTypeID(el_name) == CFStringGetTypeID()) {
                out->name_len = aar_copy_cfstring((CFStringRef)el_name, out->name, AAR_MAX_META);
            }

            // Finder/list containers: if focus is on an outline/list/table/browser
            // without a direct item name, inspect the first owned non-protected
            // selected row/child to announce the active item and selection state.
            if (out->name_len == 0 && !aar_is_text_bearing_role(role) &&
                (aar_cfstr_eq(role, CFSTR("AXOutline")) ||
                 aar_cfstr_eq(role, CFSTR("AXList")) ||
                 aar_cfstr_eq(role, CFSTR("AXTable")) ||
                 aar_cfstr_eq(role, CFSTR("AXBrowser")) ||
                 aar_cfstr_eq(role, CFSTR("AXGroup")))) {
                CFTypeRef sel_arr = aar_attr(focus_el, kAXSelectedRowsAttribute);
                if (!sel_arr || CFGetTypeID(sel_arr) != CFArrayGetTypeID() || CFArrayGetCount((CFArrayRef)sel_arr) == 0) {
                    if (sel_arr) CFRelease(sel_arr);
                    sel_arr = aar_attr(focus_el, kAXSelectedChildrenAttribute);
                }
                if (sel_arr && CFGetTypeID(sel_arr) == CFArrayGetTypeID() && CFArrayGetCount((CFArrayRef)sel_arr) > 0) {
                    AXUIElementRef item = (AXUIElementRef)CFArrayGetValueAtIndex((CFArrayRef)sel_arr, 0);
                    if (aar_owner(item, pid)) {
                        CFTypeRef item_role = aar_attr(item, kAXRoleAttribute);
                        if (!aar_element_is_protected(item, item_role, NULL)) {
                            CFTypeRef item_name = aar_attr(item, CFSTR("AXFilename"));
                            if (!item_name || CFGetTypeID(item_name) != CFStringGetTypeID() || CFStringGetLength((CFStringRef)item_name) == 0) {
                                if (item_name) CFRelease(item_name);
                                item_name = aar_attr(item, kAXTitleAttribute);
                            }
                            if (!item_name || CFGetTypeID(item_name) != CFStringGetTypeID() || CFStringGetLength((CFStringRef)item_name) == 0) {
                                if (item_name) CFRelease(item_name);
                                item_name = aar_attr(item, kAXDescriptionAttribute);
                            }
                            // Finder list rows often put the filename on a child cell/text element.
                            if ((!item_name || CFGetTypeID(item_name) != CFStringGetTypeID() || CFStringGetLength((CFStringRef)item_name) == 0)) {
                                if (item_name) { CFRelease(item_name); item_name = NULL; }
                                CFTypeRef kids = aar_attr(item, kAXChildrenAttribute);
                                if (kids && CFGetTypeID(kids) == CFArrayGetTypeID()) {
                                    CFIndex n = CFArrayGetCount((CFArrayRef)kids);
                                    for (CFIndex i = 0; i < n && i < 8 && !item_name; i++) {
                                        AXUIElementRef cell = (AXUIElementRef)CFArrayGetValueAtIndex((CFArrayRef)kids, i);
                                        if (!aar_owner(cell, pid)) continue;
                                        CFTypeRef cr = aar_attr(cell, kAXRoleAttribute);
                                        if (!aar_element_is_protected(cell, cr, NULL)) {
                                            CFTypeRef cand = aar_attr(cell, kAXValueAttribute);
                                            if (!cand || CFGetTypeID(cand) != CFStringGetTypeID() || CFStringGetLength((CFStringRef)cand) == 0) {
                                                if (cand) CFRelease(cand);
                                                cand = aar_attr(cell, kAXTitleAttribute);
                                            }
                                            if (cand && CFGetTypeID(cand) == CFStringGetTypeID() && CFStringGetLength((CFStringRef)cand) > 0) {
                                                item_name = cand;
                                            } else if (cand) {
                                                CFRelease(cand);
                                            }
                                        }
                                        if (cr) CFRelease(cr);
                                    }
                                }
                                if (kids) CFRelease(kids);
                            }
                            if (item_name && CFGetTypeID(item_name) == CFStringGetTypeID()) {
                                out->name_len = aar_copy_cfstring((CFStringRef)item_name, out->name, AAR_MAX_META);
                                out->selected = 1;
                                replaced_item_hash = true;
                            }
                            if (item_name) CFRelease(item_name);
                        }
                        if (item_role) CFRelease(item_role);
                    }
                }
                if (sel_arr) CFRelease(sel_arr);
            }

            el_desc = aar_attr(focus_el, kAXHelpAttribute);
            if (el_desc && CFGetTypeID(el_desc) == CFStringGetTypeID()) {
                out->description_len = aar_copy_cfstring((CFStringRef)el_desc, out->description, AAR_MAX_META);
            } else if (aar_cfstr_eq(role, CFSTR("AXPopUpButton")) || aar_cfstr_eq(role, CFSTR("AXSlider"))) {
                CFTypeRef val_attr = aar_attr(focus_el, kAXValueAttribute);
                if (val_attr) {
                    if (CFGetTypeID(val_attr) == CFStringGetTypeID()) {
                        out->description_len = aar_copy_cfstring((CFStringRef)val_attr, out->description, AAR_MAX_META);
                    } else if (CFGetTypeID(val_attr) == CFNumberGetTypeID()) {
                        NSString *numStr = [(__bridge NSNumber *)val_attr stringValue];
                        out->description_len = aar_copy_nsstring(numStr, out->description, AAR_MAX_META);
                    }
                    CFRelease(val_attr);
                }
            }

            if (replaced_item_hash && out->name_len > 0) {
                uint64_t seed = out->element_hash ^ (in_menu_bar ? 0x101ULL : 0ULL) ^ (in_menu ? 0x202ULL : 0ULL);
                out->element_hash = aar_mix_u16_hash(seed, out->name, out->name_len);
            }

            if (aar_is_text_bearing_role(role)) {
                // Detect active IME marked-text composition so runtime can
                // suppress garbled pre-edit echo until composition commits.
                CFTypeRef marked_val = aar_attr(focus_el, CFSTR("AXMarkedTextRange"));
                if (marked_val && CFGetTypeID(marked_val) == AXValueGetTypeID() &&
                    AXValueGetType((AXValueRef)marked_val) == kAXValueCFRangeType) {
                    CFRange mr = {0, 0};
                    if (AXValueGetValue((AXValueRef)marked_val, kAXValueCFRangeType, &mr) && mr.length > 0) {
                        out->ime_composing = true;
                    }
                }
                if (marked_val) CFRelease(marked_val);

                int64_t count = 0;
                CFRange selected = {0, 0};
                if (aar_count(focus_el, &count) && aar_range(focus_el, &selected)) {
                    if (count > AAR_MAX_UNITS) return AAR_OVERSIZE;
                    if (selected.location > count || selected.length > count - selected.location) {
                        return AAR_MALFORMED;
                    }
                    if (strict_focus_witness) {
                        int rev = aar_revalidate_witness(app_el, win_el, focus_el, pid, actual_launch, require_foreground, deadline);
                        if (rev != AAR_OK) {
                            memset(out, 0, sizeof(*out));
                            return rev;
                        }
                    }
                    if (count > 0) {
                        CFRange all = CFRangeMake(0, (CFIndex)count);
                        range_param = AXValueCreate(kAXValueCFRangeType, &all);
                        if (!range_param ||
                            AXUIElementCopyParameterizedAttributeValue(
                                focus_el, kAXStringForRangeParameterizedAttribute, range_param, &text_val) != kAXErrorSuccess ||
                            !text_val || CFGetTypeID(text_val) != CFStringGetTypeID() ||
                            CFStringGetLength((CFStringRef)text_val) != count) {
                            memset(out, 0, sizeof(*out));
                            return AAR_UNAVAILABLE;
                        }
                    }
                    // Post-read text revision & identity witness: verify count and selection did not change.
                    int64_t after_count = 0;
                    CFRange after_sel = {0, 0};
                    if (!aar_count(focus_el, &after_count) || !aar_range(focus_el, &after_sel) ||
                        after_count != count || after_sel.location != selected.location ||
                        after_sel.length != selected.length) {
                        memset(out, 0, sizeof(*out));
                        return AAR_STALE;
                    }
                    if (count > 0 && text_val) {
                        CFStringGetCharacters((CFStringRef)text_val, CFRangeMake(0, (CFIndex)count), out->text_units);
                    }
                    out->text_count = (size_t)count;
                    out->sel_start = (size_t)selected.location;
                    out->sel_length = (size_t)selected.length;
                    out->has_text = true;

                    if (selected.length == 0) {
                        CFRange line_r = {0, 0};
                        if (aar_visual_line(focus_el, selected.location, count, &line_r)) {
                            out->has_line = true;
                            out->line_start = (size_t)line_r.location;
                            out->line_length = (size_t)line_r.length;
                        }
                    }
                }
            }

            // Final post-read revalidation before returning content.
            if (strict_focus_witness) {
                int rev = aar_revalidate_witness(app_el, win_el, focus_el, pid, actual_launch, require_foreground, deadline);
                if (rev != AAR_OK) {
                    memset(out, 0, sizeof(*out));
                    if (rev == AAR_PROTECTED) out->is_protected = true;
                    return rev;
                }
            } else if (IsSecureEventInputEnabled()) {
                memset(out, 0, sizeof(*out));
                out->is_protected = true;
                return AAR_PROTECTED;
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
            if (expanded_val) CFRelease(expanded_val);
            if (selected_val) CFRelease(selected_val);
            if (enabled_val) CFRelease(enabled_val);
            if (el_desc) CFRelease(el_desc);
            if (el_name) CFRelease(el_name);
            if (title) CFRelease(title);
            if (subrole) CFRelease(subrole);
            if (role) CFRelease(role);
            if (sys_el) CFRelease(sys_el);
            if (focus_el) CFRelease(focus_el);
            if (win_el) CFRelease(win_el);
            if (app_el) CFRelease(app_el);
        }
    }
}

// ---------------------------------------------------------------------------
// Scoped AXObserver on dedicated CFRunLoop thread (all required subscriptions)
// ---------------------------------------------------------------------------

typedef void (*AAObserverCallback)(uint32_t event_kind, uint64_t timestamp_ms, void *ctx);
typedef void (*AACtxDropCallback)(void *ctx);

typedef struct {
    pid_t pid;
    AAObserverCallback cb;
    AACtxDropCallback ctx_drop;
    void *ctx;
    pthread_t thread;
    pthread_mutex_t lock;
    pthread_cond_t ready_cond;
    pthread_cond_t exited_cond;
    bool ready;
    bool started_ok;
    bool stopping;
    bool exited;
    atomic_bool alive;
    atomic_int refcount;
    CFRunLoopRef run_loop;
} AAObserverHandle;

static void aar_observer_release(AAObserverHandle *h) {
    if (!h) return;
    if (atomic_fetch_sub(&h->refcount, 1) == 1) {
        if (h->run_loop) CFRelease(h->run_loop);
        if (h->ctx_drop && h->ctx) h->ctx_drop(h->ctx);
        pthread_cond_destroy(&h->exited_cond);
        pthread_cond_destroy(&h->ready_cond);
        pthread_mutex_destroy(&h->lock);
        free(h);
    }
}

static uint32_t aar_notif_kind(CFStringRef notif) {
    if (CFEqual(notif, kAXFocusedUIElementChangedNotification)) return 1;
    if (CFEqual(notif, kAXFocusedWindowChangedNotification)) return 2;
    if (CFEqual(notif, kAXTitleChangedNotification)) return 3;
    if (CFEqual(notif, kAXSelectedTextChangedNotification)) return 4;
    if (CFEqual(notif, kAXValueChangedNotification)) return 5;
    if (CFEqual(notif, kAXSelectedRowsChangedNotification) ||
        CFEqual(notif, kAXSelectedChildrenChangedNotification)) return 6;
    if (CFEqual(notif, kAXMenuOpenedNotification)) return 7;
    if (CFEqual(notif, kAXMenuClosedNotification)) return 8;
    if (CFEqual(notif, kAXMenuItemSelectedNotification)) return 9;
    if (CFEqual(notif, CFSTR("AXLiveRegionChanged")) ||
        CFEqual(notif, CFSTR("AXLiveRegionCreated"))) return 10;
    if (CFEqual(notif, CFSTR("AXLoadComplete"))) return 11;
    if (CFEqual(notif, CFSTR("AXLayoutChanged"))) return 12;
    return 0;
}

static void aar_ax_callback(AXObserverRef observer, AXUIElementRef element, CFStringRef notification, void *refcon) {
    (void)observer;
    (void)element;
    AAObserverHandle *h = (AAObserverHandle *)refcon;
    if (!h || !atomic_load(&h->alive)) return;
    pthread_mutex_lock(&h->lock);
    AAObserverCallback cb = h->stopping ? NULL : h->cb;
    void *ctx = h->ctx;
    pthread_mutex_unlock(&h->lock);
    if (!cb) return;
    uint32_t kind = aar_notif_kind(notification);
    if (kind == 0) return;
    uint64_t ts = (uint64_t)(NSProcessInfo.processInfo.systemUptime * 1000.0);
    cb(kind, ts, ctx);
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
        bool reg_core[5] = {false, false, false, false, false};
        size_t registered_count = 0;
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
                    reg_core[i] = true;
                    registered_count++;
                } else if (err == kAXErrorInvalidUIElement || err == kAXErrorAPIDisabled ||
                           err == kAXErrorNotImplemented) {
                    break;
                }
            }
            if (registered_count == 0) {
                goto done;
            }
            // Optional selection-change, menu-navigation, and web live-region notifications.
            (void)AXObserverAddNotification(observer, app_el, kAXSelectedRowsChangedNotification, h);
            (void)AXObserverAddNotification(observer, app_el, kAXSelectedChildrenChangedNotification, h);
            (void)AXObserverAddNotification(observer, app_el, kAXMenuOpenedNotification, h);
            (void)AXObserverAddNotification(observer, app_el, kAXMenuClosedNotification, h);
            (void)AXObserverAddNotification(observer, app_el, kAXMenuItemSelectedNotification, h);
            (void)AXObserverAddNotification(observer, app_el, CFSTR("AXLiveRegionChanged"), h);
            (void)AXObserverAddNotification(observer, app_el, CFSTR("AXLiveRegionCreated"), h);
            (void)AXObserverAddNotification(observer, app_el, CFSTR("AXLoadComplete"), h);
            (void)AXObserverAddNotification(observer, app_el, CFSTR("AXLayoutChanged"), h);
            source = AXObserverGetRunLoopSource(observer);
            if (!source) goto done;
            CFRunLoopRef rl = CFRunLoopGetCurrent();
            CFRunLoopAddSource(rl, source, kCFRunLoopDefaultMode);

            pthread_mutex_lock(&h->lock);
            h->run_loop = (CFRunLoopRef)CFRetain(rl);
            h->started_ok = true;
            h->ready = true;
            atomic_store(&h->alive, true);
            bool already_stopping = h->stopping;
            pthread_cond_signal(&h->ready_cond);
            pthread_mutex_unlock(&h->lock);

            if (!already_stopping) {
                CFRunLoopRun();
            }
            atomic_store(&h->alive, false);
            CFRunLoopRemoveSource(rl, source, kCFRunLoopDefaultMode);
            for (size_t i = 0; i < n_notifs; ++i) {
                if (reg_core[i]) {
                    AXObserverRemoveNotification(observer, app_el, notifs[i]);
                }
            }
            (void)AXObserverRemoveNotification(observer, app_el, kAXSelectedRowsChangedNotification);
            (void)AXObserverRemoveNotification(observer, app_el, kAXSelectedChildrenChangedNotification);
            (void)AXObserverRemoveNotification(observer, app_el, kAXMenuOpenedNotification);
            (void)AXObserverRemoveNotification(observer, app_el, kAXMenuClosedNotification);
            (void)AXObserverRemoveNotification(observer, app_el, kAXMenuItemSelectedNotification);
            (void)AXObserverRemoveNotification(observer, app_el, CFSTR("AXLiveRegionChanged"));
            (void)AXObserverRemoveNotification(observer, app_el, CFSTR("AXLiveRegionCreated"));
            (void)AXObserverRemoveNotification(observer, app_el, CFSTR("AXLoadComplete"));
            (void)AXObserverRemoveNotification(observer, app_el, CFSTR("AXLayoutChanged"));
        } @catch (NSException *ex) {
            (void)ex;
            atomic_store(&h->alive, false);
        } @finally {
            if (app_el) CFRelease(app_el);
            if (observer) CFRelease(observer);
        }
    done:
        atomic_store(&h->alive, false);
        pthread_mutex_lock(&h->lock);
        if (!h->ready) {
            h->ready = true;
            h->started_ok = false;
            pthread_cond_signal(&h->ready_cond);
        }
        h->exited = true;
        pthread_cond_signal(&h->exited_cond);
        pthread_mutex_unlock(&h->lock);
        aar_observer_release(h);
    }
    return NULL;
}

void *aa_macos_observer_start(pid_t pid, AAObserverCallback cb, AACtxDropCallback ctx_drop, void *ctx) {
    if (pid <= 0 || !cb) return NULL;
    AAObserverHandle *h = (AAObserverHandle *)calloc(1, sizeof(AAObserverHandle));
    if (!h) return NULL;
    h->pid = pid;
    h->cb = cb;
    h->ctx_drop = ctx_drop;
    h->ctx = ctx;
    atomic_init(&h->alive, false);
    atomic_init(&h->refcount, 2); // 1 for caller, 1 for worker thread
    pthread_mutex_init(&h->lock, NULL);
    pthread_cond_init(&h->ready_cond, NULL);
    pthread_cond_init(&h->exited_cond, NULL);
    if (pthread_create(&h->thread, NULL, aar_observer_thread, h) != 0) {
        atomic_store(&h->refcount, 1);
        h->ctx_drop = NULL; // caller retains ownership on spawn failure
        aar_observer_release(h);
        return NULL;
    }
    struct timespec ts = aar_deadline_from_now(2);
    pthread_mutex_lock(&h->lock);
    int wait_rc = 0;
    while (!h->ready && wait_rc == 0) {
        wait_rc = pthread_cond_timedwait(&h->ready_cond, &h->lock, &ts);
    }
    bool ok = h->ready && h->started_ok;
    if (!ok) {
        h->stopping = true;
        h->cb = NULL;
        atomic_store(&h->alive, false);
        if (h->run_loop) CFRunLoopStop(h->run_loop);
        struct timespec stop_ts = aar_deadline_from_now(1);
        int exit_rc = 0;
        while (!h->exited && exit_rc == 0) {
            exit_rc = pthread_cond_timedwait(&h->exited_cond, &h->lock, &stop_ts);
        }
        bool did_exit = h->exited;
        pthread_mutex_unlock(&h->lock);
        if (did_exit) {
            pthread_join(h->thread, NULL);
        } else {
            // Bounded failure path: never block forever in pthread_join.
            // refcount keeps h + ctx alive until the stuck thread unwinds.
            pthread_detach(h->thread);
        }
        aar_observer_release(h);
        return NULL;
    }
    pthread_mutex_unlock(&h->lock);
    return h;
}

bool aa_macos_observer_is_alive(void *handle) {
    AAObserverHandle *h = (AAObserverHandle *)handle;
    return h && atomic_load(&h->alive);
}

// Bounded retirement: waits at most 2s for worker exit. Returns true iff cleanly
// joined; returns false on timeout without blocking forever or freeing ctx early.
bool aa_macos_observer_stop(void *handle) {
    AAObserverHandle *h = (AAObserverHandle *)handle;
    if (!h) return true;
    atomic_store(&h->alive, false);
    pthread_mutex_lock(&h->lock);
    h->stopping = true;
    h->cb = NULL;
    if (h->run_loop) CFRunLoopStop(h->run_loop);
    struct timespec stop_ts = aar_deadline_from_now(2);
    int wait_rc = 0;
    while (!h->exited && wait_rc == 0) {
        wait_rc = pthread_cond_timedwait(&h->exited_cond, &h->lock, &stop_ts);
    }
    bool did_exit = h->exited;
    pthread_mutex_unlock(&h->lock);
    if (did_exit) {
        pthread_join(h->thread, NULL);
    } else {
        pthread_detach(h->thread);
    }
    aar_observer_release(h);
    return did_exit;
}

// ---------------------------------------------------------------------------
// Persistent generation-fenced AVSpeechSynthesizer driver + strict voice check
// ---------------------------------------------------------------------------

typedef void (*AASpeechEventCallback)(uint32_t event_kind, uint64_t generation, uint64_t mark, uint64_t onset_ms, void *ctx);

@interface AAReaderSpeechDelegate : NSObject <AVSpeechSynthesizerDelegate>
@property(nonatomic) AASpeechEventCallback cb;
@property(nonatomic) void *ctx;
@property(nonatomic, strong) NSMutableDictionary<NSValue *, NSDictionary *> *meta;
@property(nonatomic, strong) dispatch_semaphore_t bufferDoneSem;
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
    dispatch_semaphore_t sem = nil;
    @synchronized(self) {
        NSValue *key = [NSValue valueWithPointer:(__bridge const void *)utterance];
        NSDictionary *d = self.meta[key];
        if (d) {
            gen = [d[@"gen"] unsignedLongLongValue];
            mark = [d[@"mark"] unsignedLongLongValue];
            [self.meta removeObjectForKey:key];
            found = true;
        }
        sem = self.bufferDoneSem;
    }
    if (sem) dispatch_semaphore_signal(sem);
    if (found && self.cb) self.cb(2, gen, mark, 0, self.ctx);
}
- (void)speechSynthesizer:(AVSpeechSynthesizer *)synth didCancelSpeechUtterance:(AVSpeechUtterance *)utterance {
    (void)synth;
    uint64_t gen = 0, mark = 0;
    bool found = false;
    dispatch_semaphore_t sem = nil;
    @synchronized(self) {
        NSValue *key = [NSValue valueWithPointer:(__bridge const void *)utterance];
        NSDictionary *d = self.meta[key];
        if (d) {
            gen = [d[@"gen"] unsignedLongLongValue];
            mark = [d[@"mark"] unsignedLongLongValue];
            [self.meta removeObjectForKey:key];
            found = true;
        }
        sem = self.bufferDoneSem;
    }
    if (sem) dispatch_semaphore_signal(sem);
    if (found && self.cb) self.cb(3, gen, mark, 0, self.ctx);
}
@end

typedef struct {
    AVSpeechSynthesizer *synth;
    AVSpeechSynthesizer *active_buf_synth;
    AAReaderSpeechDelegate *delegate;
    dispatch_queue_t queue;
    _Atomic uint64_t device_epoch;
    _Atomic bool suspended;
    AudioObjectPropertyListenerBlock device_listener;
    bool has_device_listener;
} AASpeechHandle;

void aa_macos_pump_runloop_ms(uint32_t ms);

bool aa_macos_voice_exists(const uint8_t *voice_utf8, size_t voice_len) {
    if (!voice_utf8 || voice_len == 0) return false;
    @autoreleasepool {
        @try {
            NSString *voice_id = [[NSString alloc] initWithBytes:voice_utf8 length:voice_len encoding:NSUTF8StringEncoding];
            if (!voice_id) return false;
            AVSpeechSynthesisVoice *v = [AVSpeechSynthesisVoice voiceWithIdentifier:voice_id];
            return v != nil && [v.identifier isEqualToString:voice_id];
        } @catch (NSException *ex) {
            (void)ex;
            return false;
        }
    }
}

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
            atomic_init(&h->device_epoch, 1);
            atomic_init(&h->suspended, false);
            AudioObjectPropertyAddress dev_addr = {
                kAudioHardwarePropertyDefaultOutputDevice,
                kAudioObjectPropertyScopeGlobal,
                kAudioObjectPropertyElementMain
            };
            h->device_listener = ^(UInt32 numAddresses, const AudioObjectPropertyAddress *addresses) {
                (void)numAddresses;
                (void)addresses;
                atomic_fetch_add(&h->device_epoch, 1);
                @try {
                    if (h->synth) {
                        [h->synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
                    }
                    if (h->active_buf_synth) {
                        [h->active_buf_synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
                    }
                } @catch (NSException *ex) {
                    (void)ex;
                }
            };
            OSStatus listener_st = AudioObjectAddPropertyListenerBlock(
                kAudioObjectSystemObject,
                &dev_addr,
                h->queue,
                h->device_listener
            );
            h->has_device_listener = (listener_st == noErr);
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
    uint64_t mark,
    float *out_applied_rate,
    float *out_applied_volume
) {
    AASpeechHandle *h = (AASpeechHandle *)handle;
    if (!h || !text_utf8 || text_len == 0) return false;
    if (atomic_load(&h->suspended)) return false;
    NSString *text = [[NSString alloc] initWithBytes:text_utf8 length:text_len encoding:NSUTF8StringEncoding];
    if (!text) return false;
    NSString *voice_id = nil;
    if (voice_utf8 && voice_len > 0) {
        voice_id = [[NSString alloc] initWithBytes:voice_utf8 length:voice_len encoding:NSUTF8StringEncoding];
        if (!voice_id) return false;
    }
    __block bool ok = false;
    __block float applied_rate = 0.0f;
    __block float applied_volume = 0.0f;
    dispatch_sync(h->queue, ^{
        @autoreleasepool {
            @try {
                if (interrupt) {
                    [h->synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
                }
                AVSpeechUtterance *utt = [AVSpeechUtterance speechUtteranceWithString:text];
                if (!utt) return;
                if (voice_id) {
                    // Strict exact voice identifier match: never silently fall back
                    // to a language guess or system default voice.
                    AVSpeechSynthesisVoice *v = [AVSpeechSynthesisVoice voiceWithIdentifier:voice_id];
                    if (!v || ![v.identifier isEqualToString:voice_id]) {
                        ok = false;
                        return;
                    }
                    utt.voice = v;
                }
                if (rate >= AVSpeechUtteranceMinimumSpeechRate && rate <= AVSpeechUtteranceMaximumSpeechRate) {
                    utt.rate = rate;
                }
                if (volume >= 0.0f && volume <= 1.0f) utt.volume = volume;
                if (pitch >= 0.5f && pitch <= 2.0f) utt.pitchMultiplier = pitch;
                applied_rate = utt.rate;
                applied_volume = utt.volume;
                [h->delegate track:utt generation:generation mark:mark];
                [h->synth speakUtterance:utt];
                ok = true;
            } @catch (NSException *ex) {
                (void)ex;
                ok = false;
            }
        }
    });
    if (ok) {
        if (out_applied_rate) *out_applied_rate = applied_rate;
        if (out_applied_volume) *out_applied_volume = applied_volume;
    }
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
                if (h->active_buf_synth) {
                    [h->active_buf_synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
                }
                ok = true;
            } @catch (NSException *ex) {
                (void)ex;
                ok = false;
            }
        }
    });
    return ok;
}

uint64_t aa_macos_speech_device_epoch(void *handle) {
    AASpeechHandle *h = (AASpeechHandle *)handle;
    return h ? atomic_load(&h->device_epoch) : 0;
}

bool aa_macos_speech_notify_device_change(void *handle) {
    AASpeechHandle *h = (AASpeechHandle *)handle;
    if (!h) return false;
    atomic_fetch_add(&h->device_epoch, 1);
    return aa_macos_speech_stop(h);
}

bool aa_macos_speech_suspend(void *handle) {
    AASpeechHandle *h = (AASpeechHandle *)handle;
    if (!h) return false;
    atomic_store(&h->suspended, true);
    return aa_macos_speech_stop(h);
}

bool aa_macos_speech_resume(void *handle) {
    AASpeechHandle *h = (AASpeechHandle *)handle;
    if (!h) return false;
    atomic_store(&h->suspended, false);
    return true;
}

bool aa_macos_speech_recover(void *handle) {
    AASpeechHandle *h = (AASpeechHandle *)handle;
    if (!h) return false;
    __block bool ok = false;
    dispatch_sync(h->queue, ^{
        @autoreleasepool {
            @try {
                if (h->synth) {
                    [h->synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
                    h->synth.delegate = nil;
                }
                if (h->active_buf_synth) {
                    [h->active_buf_synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
                    h->active_buf_synth = nil;
                }
                AVSpeechSynthesizer *fresh = [AVSpeechSynthesizer new];
                if (fresh && h->delegate) {
                    fresh.delegate = h->delegate;
                    h->synth = fresh;
                    atomic_store(&h->suspended, false);
                    ok = true;
                }
            } @catch (NSException *ex) {
                (void)ex;
                ok = false;
            }
        }
    });
    return ok;
}

typedef struct {
    float applied_rate;
    float applied_volume;
    uint32_t sample_rate;
    uint64_t pcm_frames;
    uint64_t pcm_bytes;
    uint64_t submit_us;
    uint64_t first_pcm_us;
    uint64_t first_output_buffer_us;
    uint64_t synth_us;
    uint64_t non_silent_frames;
    uint32_t rms_energy_milli;
    uint32_t chunks_delivered;
    uint64_t device_epoch;
    bool completed;
    bool cancelled;
} AABufferSynthResult;

// Synthesize an utterance strictly into memory PCM buffers using Apple's
// native AVSpeechSynthesizer -writeUtterance:toBufferCallback:. Produces ZERO
// audio device playback while measuring separated 5-stage telemetry
// (submit -> first PCM -> first non-silent output buffer -> full synth) and
// verifying real voice resolution, rate/volume readback, and waveform energy.
bool aa_macos_speech_synthesize_buffer(
    void *handle,
    const uint8_t *text_utf8,
    size_t text_len,
    const uint8_t *voice_utf8,
    size_t voice_len,
    float rate,
    float volume,
    float pitch,
    bool interrupt,
    uint32_t timeout_ms,
    AABufferSynthResult *out_res
) {
    AASpeechHandle *h = (AASpeechHandle *)handle;
    if (!h || !text_utf8 || text_len == 0 || !out_res) return false;
    memset(out_res, 0, sizeof(*out_res));
    if (atomic_load(&h->suspended)) return false;
    NSString *text = [[NSString alloc] initWithBytes:text_utf8 length:text_len encoding:NSUTF8StringEncoding];
    if (!text) return false;
    NSString *voice_id = nil;
    if (voice_utf8 && voice_len > 0) {
        voice_id = [[NSString alloc] initWithBytes:voice_utf8 length:voice_len encoding:NSUTF8StringEncoding];
        if (!voice_id) return false;
    }

    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    __block bool started_ok = false;
    __block float applied_rate = 0.0f;
    __block float applied_volume = 0.0f;
    __block uint32_t sample_rate = 0;
    __block uint64_t pcm_frames = 0;
    __block uint64_t pcm_bytes = 0;
    __block uint64_t first_pcm_us = 0;
    __block uint64_t first_output_buffer_us = 0;
    __block uint64_t non_silent_frames = 0;
    __block double sum_sq = 0.0;
    __block uint64_t energy_samples = 0;
    __block uint32_t chunks_delivered = 0;
    __block _Atomic bool finished_flag = false;
    __block uint64_t submit_us = 0;
    uint64_t dev_epoch_start = atomic_load(&h->device_epoch);

    @synchronized(h->delegate) {
        h->delegate.bufferDoneSem = done;
    }

    NSTimeInterval t0 = NSProcessInfo.processInfo.systemUptime;
    __block AVSpeechSynthesizer *bufSynth = nil;
    dispatch_sync(h->queue, ^{
        @autoreleasepool {
            @try {
                if (interrupt && (h->synth.isSpeaking || h->synth.isPaused)) {
                    [h->synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
                }
                if (h->active_buf_synth) {
                    [h->active_buf_synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
                    h->active_buf_synth = nil;
                }
                bufSynth = [AVSpeechSynthesizer new];
                if (!bufSynth) return;
                bufSynth.delegate = h->delegate;
                AVSpeechUtterance *utt = [AVSpeechUtterance speechUtteranceWithString:text];
                if (!utt) return;
                if (voice_id) {
                    AVSpeechSynthesisVoice *v = [AVSpeechSynthesisVoice voiceWithIdentifier:voice_id];
                    if (!v || ![v.identifier isEqualToString:voice_id]) {
                        return;
                    }
                    utt.voice = v;
                }
                if (rate >= AVSpeechUtteranceMinimumSpeechRate && rate <= AVSpeechUtteranceMaximumSpeechRate) {
                    utt.rate = rate;
                }
                if (volume >= 0.0f && volume <= 1.0f) utt.volume = volume;
                if (pitch >= 0.5f && pitch <= 2.0f) utt.pitchMultiplier = pitch;
                applied_rate = utt.rate;
                applied_volume = utt.volume;
                h->active_buf_synth = bufSynth;

                [bufSynth writeUtterance:utt toBufferCallback:^(AVAudioBuffer *buffer) {
                    if ([buffer isKindOfClass:AVAudioPCMBuffer.class]) {
                        AVAudioPCMBuffer *pcm = (AVAudioPCMBuffer *)buffer;
                        AVAudioFrameCount frames = pcm.frameLength;
                        if (frames == 0) {
                            atomic_store(&finished_flag, true);
                            dispatch_semaphore_signal(done);
                            return;
                        }
                        NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
                        uint64_t elapsed_us = now >= t0 ? (uint64_t)((now - t0) * 1e6) : 0;
                        if (first_pcm_us == 0) {
                            first_pcm_us = elapsed_us > 0 ? elapsed_us : 1;
                        }
                        if (sample_rate == 0 && pcm.format) {
                            sample_rate = (uint32_t)pcm.format.sampleRate;
                        }
                        const AudioStreamBasicDescription *asbd = pcm.format.streamDescription;
                        uint32_t bpf = (asbd && asbd->mBytesPerFrame > 0) ? asbd->mBytesPerFrame : 4;
                        uint64_t chunk_loud = 0;
                        if (pcm.floatChannelData && pcm.floatChannelData[0]) {
                            const float *ch0 = pcm.floatChannelData[0];
                            for (AVAudioFrameCount i = 0; i < frames; i++) {
                                float s = ch0[i];
                                float abs_s = fabsf(s);
                                if (abs_s >= 0.004f) chunk_loud++;
                                sum_sq += (double)s * (double)s;
                            }
                            energy_samples += (uint64_t)frames;
                        } else if (pcm.int16ChannelData && pcm.int16ChannelData[0]) {
                            const int16_t *ch0 = pcm.int16ChannelData[0];
                            for (AVAudioFrameCount i = 0; i < frames; i++) {
                                float s = (float)ch0[i] / 32768.0f;
                                float abs_s = fabsf(s);
                                if (abs_s >= 0.004f) chunk_loud++;
                                sum_sq += (double)s * (double)s;
                            }
                            energy_samples += (uint64_t)frames;
                        }
                        if (chunk_loud > 0) {
                            non_silent_frames += chunk_loud;
                            if (first_output_buffer_us == 0) {
                                first_output_buffer_us = elapsed_us > 0 ? elapsed_us : 1;
                            }
                        }
                        chunks_delivered += 1;
                        pcm_frames += (uint64_t)frames;
                        pcm_bytes += (uint64_t)frames * (uint64_t)bpf;
                    } else {
                        atomic_store(&finished_flag, true);
                        dispatch_semaphore_signal(done);
                    }
                }];
                NSTimeInterval t_sub = NSProcessInfo.processInfo.systemUptime;
                submit_us = t_sub >= t0 ? (uint64_t)((t_sub - t0) * 1e6) : 0;
                started_ok = true;
            } @catch (NSException *ex) {
                (void)ex;
                started_ok = false;
            }
        }
    });

    if (!started_ok) {
        @synchronized(h->delegate) {
            h->delegate.bufferDoneSem = nil;
        }
        return false;
    }

    uint32_t bounded_ms = timeout_ms == 0 ? 4000 : timeout_ms;
    if (bounded_ms > 8000) bounded_ms = 8000;
    NSTimeInterval end_time = NSProcessInfo.processInfo.systemUptime + ((double)bounded_ms / 1000.0);
    bool got_signal = false;
    while (NSProcessInfo.processInfo.systemUptime < end_time) {
        if (dispatch_semaphore_wait(done, DISPATCH_TIME_NOW) == 0 || atomic_load(&finished_flag)) {
            got_signal = true;
            break;
        }
        aa_macos_pump_runloop_ms(10);
    }
    @synchronized(h->delegate) {
        h->delegate.bufferDoneSem = nil;
    }
    dispatch_sync(h->queue, ^{
        if (bufSynth) {
            bufSynth.delegate = nil;
        }
        if (h->active_buf_synth == bufSynth) {
            h->active_buf_synth = nil;
        }
    });
    NSTimeInterval t1 = NSProcessInfo.processInfo.systemUptime;
    uint64_t synth_us = t1 >= t0 ? (uint64_t)((t1 - t0) * 1e6) : 0;
    uint32_t rms_milli = 0;
    if (energy_samples > 0 && sum_sq > 0.0) {
        double rms = sqrt(sum_sq / (double)energy_samples);
        rms_milli = (uint32_t)(rms * 1000.0);
    }
    if (first_output_buffer_us == 0 && first_pcm_us > 0) {
        first_output_buffer_us = first_pcm_us;
    }

    if (!got_signal && pcm_frames == 0) {
        (void)aa_macos_speech_stop(h);
        out_res->applied_rate = applied_rate;
        out_res->applied_volume = applied_volume;
        out_res->sample_rate = sample_rate;
        out_res->pcm_frames = pcm_frames;
        out_res->pcm_bytes = pcm_bytes;
        out_res->submit_us = submit_us;
        out_res->first_pcm_us = first_pcm_us;
        out_res->first_output_buffer_us = first_output_buffer_us;
        out_res->synth_us = synth_us;
        out_res->non_silent_frames = non_silent_frames;
        out_res->rms_energy_milli = rms_milli;
        out_res->chunks_delivered = chunks_delivered;
        out_res->device_epoch = dev_epoch_start;
        out_res->completed = false;
        out_res->cancelled = true;
        return false;
    }

    out_res->applied_rate = applied_rate;
    out_res->applied_volume = applied_volume;
    out_res->sample_rate = sample_rate;
    out_res->pcm_frames = pcm_frames;
    out_res->pcm_bytes = pcm_bytes;
    out_res->submit_us = submit_us;
    out_res->first_pcm_us = first_pcm_us;
    out_res->first_output_buffer_us = first_output_buffer_us;
    out_res->synth_us = synth_us;
    out_res->non_silent_frames = non_silent_frames;
    out_res->rms_energy_milli = rms_milli;
    out_res->chunks_delivered = chunks_delivered;
    out_res->device_epoch = dev_epoch_start;
    out_res->completed = (pcm_frames > 0 && pcm_bytes > 0);
    out_res->cancelled = false;
    return out_res->completed;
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

void aa_macos_pump_runloop_ms(uint32_t ms) {
    @autoreleasepool {
        NSTimeInterval sec = (double)ms / 1000.0;
        BOOL serviced = [NSRunLoop.currentRunLoop
            runMode:NSDefaultRunLoopMode
         beforeDate:[NSDate dateWithTimeIntervalSinceNow:sec]];
        if (!serviced) {
            [NSThread sleepForTimeInterval:sec];
        }
    }
}

bool aa_macos_speech_destroy(void *handle) {
    AASpeechHandle *h = (AASpeechHandle *)handle;
    if (!h) return true;
    if (h->has_device_listener && h->device_listener) {
        AudioObjectPropertyAddress dev_addr = {
            kAudioHardwarePropertyDefaultOutputDevice,
            kAudioObjectPropertyScopeGlobal,
            kAudioObjectPropertyElementMain
        };
        (void)AudioObjectRemovePropertyListenerBlock(
            kAudioObjectSystemObject,
            &dev_addr,
            h->queue,
            h->device_listener
        );
        h->has_device_listener = false;
        h->device_listener = nil;
    }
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

typedef void (*AAVoiceEnumCallback)(
    const char *id_utf8,
    const char *name_utf8,
    const char *lang_utf8,
    uint8_t quality_code,
    bool verified_local,
    bool is_novelty,
    bool is_personal,
    void *ctx
);

void aa_macos_list_voices(AAVoiceEnumCallback cb, void *ctx) {
    if (!cb) return;
    @autoreleasepool {
        @try {
            NSArray<AVSpeechSynthesisVoice *> *voices = [AVSpeechSynthesisVoice speechVoices];
            for (AVSpeechSynthesisVoice *v in voices) {
                const char *vid = v.identifier.UTF8String;
                const char *vname = v.name.UTF8String;
                const char *vlang = v.language.UTF8String;
                if (!vid || !vname || !vlang) continue;
                uint8_t quality_code = 1;
                if (v.quality == AVSpeechSynthesisVoiceQualityEnhanced) {
                    quality_code = 2;
                } else if (@available(macOS 13.0, *)) {
                    if (v.quality == AVSpeechSynthesisVoiceQualityPremium) {
                        quality_code = 3;
                    }
                }
                AVSpeechSynthesisVoice *roundtrip = [AVSpeechSynthesisVoice voiceWithIdentifier:v.identifier];
                bool verified_local = (roundtrip != nil && [roundtrip.identifier isEqualToString:v.identifier]);
                bool is_novelty = false;
                bool is_personal = false;
                if (@available(macOS 14.0, *)) {
                    AVSpeechSynthesisVoiceTraits traits = v.voiceTraits;
                    is_novelty = (traits & AVSpeechSynthesisVoiceTraitIsNoveltyVoice) != 0;
                    is_personal = (traits & AVSpeechSynthesisVoiceTraitIsPersonalVoice) != 0;
                }
                cb(vid, vname, vlang, quality_code, verified_local, is_novelty, is_personal, ctx);
            }
        } @catch (NSException *ex) {
            (void)ex;
        }
    }
}

// ---------------------------------------------------------------------------
// Race-free opt-in fail-open CGEventTap
// ---------------------------------------------------------------------------

typedef bool (*AATapKeyCallback)(
    uint16_t keycode,
    uint64_t flags,
    bool is_down,
    bool is_repeat,
    uint32_t unicode_char,
    void *ctx
);

typedef struct {
    AATapKeyCallback cb;
    AACtxDropCallback ctx_drop;
    void *ctx;
    atomic_bool enabled;
    atomic_bool alive;
    atomic_int refcount;
    pthread_t thread;
    pthread_mutex_t lock;
    pthread_cond_t ready_cond;
    pthread_cond_t exited_cond;
    bool ready;
    bool started_ok;
    bool stopping;
    bool exited;
    CFMachPortRef tap;
    CFRunLoopRef run_loop;
} AATapHandle;

static void aar_tap_release(AATapHandle *h) {
    if (!h) return;
    if (atomic_fetch_sub(&h->refcount, 1) == 1) {
        if (h->run_loop) CFRelease(h->run_loop);
        if (h->ctx_drop && h->ctx) h->ctx_drop(h->ctx);
        pthread_cond_destroy(&h->exited_cond);
        pthread_cond_destroy(&h->ready_cond);
        pthread_mutex_destroy(&h->lock);
        free(h);
    }
}

static CGEventRef aar_tap_callback(CGEventTapProxy proxy, CGEventType type, CGEventRef event, void *userInfo) {
    (void)proxy;
    AATapHandle *h = (AATapHandle *)userInfo;
    if (!h) return event;
    if (type == kCGEventTapDisabledByTimeout || type == kCGEventTapDisabledByUserInput) {
        if (atomic_load(&h->enabled) && atomic_load(&h->alive)) {
            pthread_mutex_lock(&h->lock);
            if (h->tap && !h->stopping) {
                CGEventTapEnable(h->tap, true);
            }
            pthread_mutex_unlock(&h->lock);
        }
        return event;
    }
    if (!atomic_load(&h->enabled) || !atomic_load(&h->alive)) return event;
    if (IsSecureEventInputEnabled()) return event;
    if (type == kCGEventFlagsChanged) {
        int64_t keycode = CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode);
        uint64_t flags = (uint64_t)CGEventGetFlags(event);
        bool ctrl_only = (keycode == 59 || keycode == 62) &&
                         ((flags & kCGEventFlagMaskControl) != 0) &&
                         ((flags & (kCGEventFlagMaskShift | kCGEventFlagMaskAlternate | kCGEventFlagMaskCommand)) == 0);
        if (ctrl_only) {
            pthread_mutex_lock(&h->lock);
            AATapKeyCallback cb = h->stopping ? NULL : h->cb;
            void *ctx = h->ctx;
            pthread_mutex_unlock(&h->lock);
            if (cb) {
                (void)cb((uint16_t)keycode, flags, true, false, 0, ctx);
            }
        }
        return event;
    }
    if (type != kCGEventKeyDown && type != kCGEventKeyUp) return event;
    int64_t keycode = CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode);
    if (keycode < 0 || keycode > 65535) return event;
    uint64_t flags = (uint64_t)CGEventGetFlags(event);
    bool is_down = (type == kCGEventKeyDown);
    bool is_repeat = CGEventGetIntegerValueField(event, kCGKeyboardEventAutorepeat) != 0;
    uint32_t uchar = 0;
    if (is_down && ((flags & (kCGEventFlagMaskCommand | kCGEventFlagMaskControl)) == 0)) {
        UniChar ubuf[4] = {0};
        UniCharCount ulen = 0;
        CGEventKeyboardGetUnicodeString(event, 4, &ulen, ubuf);
        if (ulen == 1 && ubuf[0] >= 0x20 && ubuf[0] != 0x7F) {
            uchar = (uint32_t)ubuf[0];
        } else if (ulen == 2 && ubuf[0] >= 0xD800 && ubuf[0] <= 0xDBFF &&
                   ubuf[1] >= 0xDC00 && ubuf[1] <= 0xDFFF) {
            uchar = 0x10000U + (((uint32_t)(ubuf[0] - 0xD800) << 10) | (uint32_t)(ubuf[1] - 0xDC00));
        }
    }
    pthread_mutex_lock(&h->lock);
    AATapKeyCallback cb = h->stopping ? NULL : h->cb;
    void *ctx = h->ctx;
    pthread_mutex_unlock(&h->lock);
    if (cb && cb((uint16_t)keycode, flags, is_down, is_repeat, uchar, ctx)) {
        return NULL;
    }
    return event;
}

static void *aar_tap_thread(void *arg) {
    AATapHandle *h = (AATapHandle *)arg;
    @autoreleasepool {
        CFRunLoopSourceRef source = NULL;
        CFMachPortRef tap = NULL;
        @try {
            if (!CGPreflightListenEventAccess()) goto done;
            CGEventMask mask = CGEventMaskBit(kCGEventKeyDown)
                             | CGEventMaskBit(kCGEventKeyUp)
                             | CGEventMaskBit(kCGEventFlagsChanged);
            tap = CGEventTapCreate(
                kCGSessionEventTap,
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
                tap = NULL;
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
            atomic_store(&h->alive, true);
            bool already_stopping = h->stopping;
            pthread_cond_signal(&h->ready_cond);
            pthread_mutex_unlock(&h->lock);

            if (!already_stopping) {
                CFRunLoopRun();
            }

            atomic_store(&h->alive, false);
            atomic_store(&h->enabled, false);
            pthread_mutex_lock(&h->lock);
            h->tap = NULL;
            pthread_mutex_unlock(&h->lock);

            CGEventTapEnable(tap, false);
            CFRunLoopRemoveSource(rl, source, kCFRunLoopCommonModes);
            CFMachPortInvalidate(tap);
            CFRelease(source);
            CFRelease(tap);
            tap = NULL;
            source = NULL;
        } @catch (NSException *ex) {
            (void)ex;
            atomic_store(&h->alive, false);
            pthread_mutex_lock(&h->lock);
            h->tap = NULL;
            pthread_mutex_unlock(&h->lock);
            if (source) CFRelease(source);
            if (tap) {
                CFMachPortInvalidate(tap);
                CFRelease(tap);
            }
        }
    done:
        atomic_store(&h->alive, false);
        pthread_mutex_lock(&h->lock);
        if (!h->ready) {
            h->ready = true;
            h->started_ok = false;
            pthread_cond_signal(&h->ready_cond);
        }
        h->exited = true;
        pthread_cond_signal(&h->exited_cond);
        pthread_mutex_unlock(&h->lock);
        aar_tap_release(h);
    }
    return NULL;
}

void *aa_macos_tap_start(AATapKeyCallback cb, AACtxDropCallback ctx_drop, void *ctx) {
    if (!cb || !CGPreflightListenEventAccess()) return NULL;
    AATapHandle *h = (AATapHandle *)calloc(1, sizeof(AATapHandle));
    if (!h) return NULL;
    h->cb = cb;
    h->ctx_drop = ctx_drop;
    h->ctx = ctx;
    atomic_init(&h->enabled, true);
    atomic_init(&h->alive, false);
    atomic_init(&h->refcount, 2);
    pthread_mutex_init(&h->lock, NULL);
    pthread_cond_init(&h->ready_cond, NULL);
    pthread_cond_init(&h->exited_cond, NULL);
    if (pthread_create(&h->thread, NULL, aar_tap_thread, h) != 0) {
        atomic_store(&h->refcount, 1);
        h->ctx_drop = NULL;
        aar_tap_release(h);
        return NULL;
    }
    struct timespec ts = aar_deadline_from_now(2);
    pthread_mutex_lock(&h->lock);
    int wait_rc = 0;
    while (!h->ready && wait_rc == 0) {
        wait_rc = pthread_cond_timedwait(&h->ready_cond, &h->lock, &ts);
    }
    bool ok = h->ready && h->started_ok;
    if (!ok) {
        h->stopping = true;
        h->cb = NULL;
        atomic_store(&h->enabled, false);
        atomic_store(&h->alive, false);
        if (h->tap) CGEventTapEnable(h->tap, false);
        if (h->run_loop) CFRunLoopStop(h->run_loop);
        struct timespec stop_ts = aar_deadline_from_now(1);
        int exit_rc = 0;
        while (!h->exited && exit_rc == 0) {
            exit_rc = pthread_cond_timedwait(&h->exited_cond, &h->lock, &stop_ts);
        }
        bool did_exit = h->exited;
        pthread_mutex_unlock(&h->lock);
        if (did_exit) {
            pthread_join(h->thread, NULL);
        } else {
            pthread_detach(h->thread);
        }
        aar_tap_release(h);
        return NULL;
    }
    pthread_mutex_unlock(&h->lock);
    return h;
}

bool aa_macos_tap_is_alive(void *handle) {
    AATapHandle *h = (AATapHandle *)handle;
    return h && atomic_load(&h->alive);
}

void aa_macos_tap_disable(void *handle) {
    AATapHandle *h = (AATapHandle *)handle;
    if (!h) return;
    atomic_store(&h->enabled, false);
    pthread_mutex_lock(&h->lock);
    if (h->tap) {
        CGEventTapEnable(h->tap, false);
    }
    pthread_mutex_unlock(&h->lock);
}

// Bounded retirement: waits at most 2s for tap worker exit. Returns true iff
// cleanly joined; returns false on timeout without blocking forever or UAF.
bool aa_macos_tap_stop(void *handle) {
    AATapHandle *h = (AATapHandle *)handle;
    if (!h) return true;
    atomic_store(&h->enabled, false);
    atomic_store(&h->alive, false);
    pthread_mutex_lock(&h->lock);
    h->stopping = true;
    h->cb = NULL;
    if (h->tap) {
        CGEventTapEnable(h->tap, false);
    }
    if (h->run_loop) CFRunLoopStop(h->run_loop);
    struct timespec stop_ts = aar_deadline_from_now(2);
    int wait_rc = 0;
    while (!h->exited && wait_rc == 0) {
        wait_rc = pthread_cond_timedwait(&h->exited_cond, &h->lock, &stop_ts);
    }
    bool did_exit = h->exited;
    pthread_mutex_unlock(&h->lock);
    if (did_exit) {
        pthread_join(h->thread, NULL);
    } else {
        pthread_detach(h->thread);
    }
    aar_tap_release(h);
    return did_exit;
}

// ---------------------------------------------------------------------------
// Scoped macOS AXWebArea bounded tree acquisition, Chromium AX activation,
// scoped AXPress / AXFocused, and bounded single-step AX object review
// ---------------------------------------------------------------------------

bool aa_macos_enable_browser_ax(pid_t pid) {
    if (pid <= 0) return false;
    @autoreleasepool {
        AXUIElementRef app_el = NULL;
        @try {
            if (!AXIsProcessTrusted()) return false;
            app_el = AXUIElementCreateApplication(pid);
            if (!app_el || AXUIElementSetMessagingTimeout(app_el, 0.1f) != kAXErrorSuccess) {
                return false;
            }
            // Opt-in Chromium/Electron accessibility activation without altering
            // system-wide VoiceOver settings.
            AXError e1 = AXUIElementSetAttributeValue(app_el, CFSTR("AXManualAccessibility"), kCFBooleanTrue);
            if (e1 == kAXErrorSuccess) return true;
            AXError e2 = AXUIElementSetAttributeValue(app_el, CFSTR("AXEnhancedUserInterface"), kCFBooleanTrue);
            return e2 == kAXErrorSuccess;
        } @catch (NSException *ex) {
            (void)ex;
            return false;
        } @finally {
            if (app_el) CFRelease(app_el);
        }
    }
}

typedef struct {
    int32_t parent_idx;
    uint64_t element_hash;
    uint8_t heading_level;
    bool is_protected;
    bool focused;
    bool enabled;
    int8_t checked;
    int8_t selected;
    int8_t expanded;
    bool pressed;
    bool is_modal;
    uint8_t live_politeness; // 0 off, 1 polite, 2 assertive
    uint32_t row_index;      // 1-based row index (or 0 if unavailable)
    uint32_t col_index;      // 1-based col index (or 0 if unavailable)
    uint16_t row_span;       // >= 1 when present, 0 if unavailable
    uint16_t col_span;       // >= 1 when present, 0 if unavailable
    uint32_t row_count;      // declared/actual table row count (or 0)
    uint32_t col_count;      // declared/actual table col count (or 0)
    uint16_t role[128];
    size_t role_len;
    uint16_t subrole[128];
    size_t subrole_len;
    uint16_t dom_id[128];
    size_t dom_id_len;
    uint16_t url[256];
    size_t url_len;
    uint16_t name[AAR_MAX_META];
    size_t name_len;
    uint16_t value[AAR_MAX_META];
    size_t value_len;
} AAWebNode;

static uint32_t aar_ax_u32(AXUIElementRef el, CFStringRef attr) {
    CFTypeRef v = aar_attr(el, attr);
    if (!v) return 0;
    uint32_t out = 0;
    if (CFGetTypeID(v) == CFNumberGetTypeID()) {
        int64_t n = 0;
        if (CFNumberGetValue((CFNumberRef)v, kCFNumberSInt64Type, &n) && n > 0 && n <= UINT32_MAX) {
            out = (uint32_t)n;
        }
    }
    CFRelease(v);
    return out;
}

static bool aar_ax_cfrange(AXUIElementRef el, CFStringRef attr, uint32_t *out_loc_1based, uint16_t *out_len) {
    CFTypeRef v = aar_attr(el, attr);
    if (!v) return false;
    bool ok = false;
    if (CFGetTypeID(v) == AXValueGetTypeID() && AXValueGetType((AXValueRef)v) == kAXValueTypeCFRange) {
        CFRange r = CFRangeMake(0, 0);
        if (AXValueGetValue((AXValueRef)v, kAXValueTypeCFRange, &r) && r.location >= 0 && r.length > 0) {
            if (out_loc_1based) *out_loc_1based = (uint32_t)(r.location + 1);
            if (out_len) *out_len = (uint16_t)(r.length > 64 ? 64 : r.length);
            ok = true;
        }
    }
    CFRelease(v);
    return ok;
}

static uint64_t aar_hash_cfstr(uint64_t seed, CFTypeRef val) {
    if (!val || CFGetTypeID(val) != CFStringGetTypeID()) return seed;
    CFHashCode h = CFHash(val);
    return (seed ^ (uint64_t)h) * 1099511628211ULL;
}

static double aar_ax_element_area(AXUIElementRef el) {
    CFTypeRef sz = aar_attr(el, kAXSizeAttribute);
    if (!sz) return 0.0;
    double area = 0.0;
    if (CFGetTypeID(sz) == AXValueGetTypeID() && AXValueGetType((AXValueRef)sz) == kAXValueTypeCGSize) {
        CGSize cg = CGSizeZero;
        if (AXValueGetValue((AXValueRef)sz, kAXValueTypeCGSize, &cg) && cg.width > 0.0 && cg.height > 0.0) {
            area = (double)cg.width * (double)cg.height;
        }
    }
    CFRelease(sz);
    return area;
}

static bool aar_ax_web_area_has_url(AXUIElementRef el) {
    CFTypeRef u = aar_attr(el, kAXURLAttribute);
    if (!u) return false;
    bool ok = false;
    if (CFGetTypeID(u) == CFURLGetTypeID()) {
        CFStringRef s = CFURLGetString((CFURLRef)u);
        ok = s && CFStringGetLength(s) > 0 && !CFStringHasPrefix(s, CFSTR("about:blank"));
    } else if (CFGetTypeID(u) == CFStringGetTypeID()) {
        ok = CFStringGetLength((CFStringRef)u) > 0 && !CFStringHasPrefix((CFStringRef)u, CFSTR("about:blank"));
    }
    CFRelease(u);
    return ok;
}

static AXUIElementRef aar_find_web_area(AXUIElementRef app_el, pid_t pid, NSTimeInterval deadline) {
    // 1. Climb from focused element to the OUTERMOST non-protected AXWebArea
    // inside the active window so focus inside an embedded <iframe> selects
    // the enclosing top-level web document rather than a tiny child frame,
    // while avoiding unrelated popups/DevTools/sidebars.
    AXUIElementRef outermost_focused_web = NULL;
    AXUIElementRef cur = (AXUIElementRef)aar_attr(app_el, kAXFocusedUIElementAttribute);
    for (int depth = 0; depth < 48 && cur && NSProcessInfo.processInfo.systemUptime < deadline; depth++) {
        if (!aar_owner(cur, pid)) {
            CFRelease(cur);
            cur = NULL;
            break;
        }
        CFTypeRef r = aar_attr(cur, kAXRoleAttribute);
        bool is_web = aar_cfstr_eq(r, CFSTR("AXWebArea"));
        bool is_stop = aar_cfstr_eq(r, CFSTR("AXWindow")) || aar_cfstr_eq(r, CFSTR("AXApplication"));
        bool is_prot = is_web && aar_element_is_protected(cur, r, NULL);
        if (r) CFRelease(r);
        if (is_web && !is_prot) {
            if (outermost_focused_web) CFRelease(outermost_focused_web);
            outermost_focused_web = (AXUIElementRef)CFRetain(cur);
        }
        if (is_stop) {
            CFRelease(cur);
            cur = NULL;
            break;
        }
        AXUIElementRef parent = (AXUIElementRef)aar_attr(cur, kAXParentAttribute);
        CFRelease(cur);
        cur = parent;
    }
    if (cur) CFRelease(cur);
    if (outermost_focused_web) {
        return outermost_focused_web; // caller owns
    }

    // 2. Bounded container-only BFS from focused/main window collecting top-level
    // non-protected AXWebArea candidates (skipping AXToolbar/leaf controls and not
    // descending inside an AXWebArea). Score candidates by visible AXSize area,
    // non-empty URL, and non-empty children so main page content wins over
    // DevTools panes, sidebars, and WebUI popup bubbles.
    AXUIElementRef win = (AXUIElementRef)aar_attr(app_el, kAXFocusedWindowAttribute);
    if (!aar_owner(win, pid)) {
        if (win) CFRelease(win);
        win = (AXUIElementRef)aar_attr(app_el, kAXMainWindowAttribute);
    }
    if (!aar_owner(win, pid)) {
        if (win) CFRelease(win);
        return NULL;
    }
    AXUIElementRef queue[1024];
    size_t head = 0, tail = 0;
    queue[tail++] = win;

    AXUIElementRef best = NULL;
    double best_score = -1.0;
    size_t candidates_seen = 0;

    while (head < tail && candidates_seen < 16 && NSProcessInfo.processInfo.systemUptime < deadline) {
        AXUIElementRef el = queue[head++];
        CFTypeRef r = aar_attr(el, kAXRoleAttribute);
        bool is_web = aar_cfstr_eq(r, CFSTR("AXWebArea"));
        bool is_container = !is_web && (
               aar_cfstr_eq(r, CFSTR("AXWindow"))
            || aar_cfstr_eq(r, CFSTR("AXSplitGroup"))
            || aar_cfstr_eq(r, CFSTR("AXTabGroup"))
            || aar_cfstr_eq(r, CFSTR("AXGroup"))
            || aar_cfstr_eq(r, CFSTR("AXScrollArea"))
            || aar_cfstr_eq(r, CFSTR("AXLayoutArea"))
            || aar_cfstr_eq(r, CFSTR("AXUnknown")));
        bool is_prot = is_web && aar_element_is_protected(el, r, NULL);
        if (r) CFRelease(r);
        if (is_web) {
            if (!is_prot) {
                candidates_seen++;
                double area = aar_ax_element_area(el);
                double score = area;
                if (aar_ax_web_area_has_url(el)) score += 50000.0;
                CFIndex child_count = 0;
                if (AXUIElementGetAttributeValueCount(el, kAXChildrenAttribute, &child_count) == kAXErrorSuccess && child_count > 0) {
                    score += 10000.0;
                }
                if (best == NULL || score > best_score) {
                    if (best) CFRelease(best);
                    best = (AXUIElementRef)CFRetain(el);
                    best_score = score;
                }
            }
            // Do not descend into child iframes of an already-found top-level AXWebArea.
            CFRelease(el);
            continue;
        }
        if (!is_container) {
            CFRelease(el);
            continue;
        }
        CFTypeRef kids = aar_attr(el, kAXChildrenAttribute);
        CFRelease(el);
        if (kids && CFGetTypeID(kids) == CFArrayGetTypeID()) {
            CFIndex n = CFArrayGetCount((CFArrayRef)kids);
            for (CFIndex i = 0; i < n && tail < 1024; i++) {
                AXUIElementRef c = (AXUIElementRef)CFArrayGetValueAtIndex((CFArrayRef)kids, i);
                if (aar_owner(c, pid)) {
                    queue[tail++] = (AXUIElementRef)CFRetain(c);
                }
            }
        }
        if (kids) CFRelease(kids);
    }
    while (head < tail) {
        CFRelease(queue[head++]);
    }
    return best;
}

static void aar_walk_web_node(
    AXUIElementRef el,
    pid_t pid,
    int32_t parent_idx,
    int depth,
    NSTimeInterval deadline,
    AAWebNode *out_nodes,
    size_t max_nodes,
    size_t *out_count
) {
    if (!el || depth > 16 || *out_count >= max_nodes || NSProcessInfo.processInfo.systemUptime >= deadline) {
        return;
    }
    if (!aar_owner(el, pid)) return;

    size_t my_idx = *out_count;
    AAWebNode *dst = &out_nodes[my_idx];
    memset(dst, 0, sizeof(*dst));
    dst->parent_idx = parent_idx;
    dst->element_hash = (uint64_t)CFHash(el);
    dst->checked = -1;
    dst->selected = -1;
    dst->expanded = -1;
    dst->enabled = true;

    CFTypeRef role = aar_attr(el, kAXRoleAttribute);
    CFTypeRef subrole = NULL;
    bool is_protected = aar_element_is_protected(el, role, &subrole);
    dst->is_protected = is_protected;

    if (role && CFGetTypeID(role) == CFStringGetTypeID()) {
        dst->role_len = aar_copy_cfstring((CFStringRef)role, dst->role, 128);
    }
    if (subrole && CFGetTypeID(subrole) == CFStringGetTypeID()) {
        dst->subrole_len = aar_copy_cfstring((CFStringRef)subrole, dst->subrole, 128);
    }

    CFTypeRef en = aar_attr(el, kAXEnabledAttribute);
    dst->enabled = aar_cfbool(en, true);
    if (en) CFRelease(en);

    CFTypeRef foc = aar_attr(el, kAXFocusedAttribute);
    dst->focused = aar_cfbool(foc, false);
    if (foc) CFRelease(foc);

    CFTypeRef sel = aar_attr(el, kAXSelectedAttribute);
    dst->selected = aar_cfbool_tri(sel);
    if (sel) CFRelease(sel);

    CFTypeRef exp = aar_attr(el, kAXExpandedAttribute);
    dst->expanded = aar_cfbool_tri(exp);
    if (exp) CFRelease(exp);

    if (!is_protected) {
        if (aar_cfstr_eq(role, CFSTR("AXDialog")) ||
            aar_cfstr_eq(role, CFSTR("AXWebDialog")) ||
            aar_cfstr_eq(role, CFSTR("AXSheet")) ||
            aar_cfstr_eq(subrole, CFSTR("AXApplicationDialog")) ||
            aar_cfstr_eq(subrole, CFSTR("AXWebDialog")) ||
            aar_cfstr_eq(subrole, CFSTR("AXApplicationAlertDialog"))) {
            dst->is_modal = true;
        }

        CFTypeRef live_attr = aar_attr(el, CFSTR("AXARIALive"));
        if (live_attr && CFGetTypeID(live_attr) == CFStringGetTypeID()) {
            NSString *ls = [(__bridge NSString *)live_attr lowercaseString];
            if ([ls isEqualToString:@"assertive"]) {
                dst->live_politeness = 2;
            } else if ([ls isEqualToString:@"polite"]) {
                dst->live_politeness = 1;
            }
        }
        if (live_attr) CFRelease(live_attr);
        if (dst->live_politeness == 0) {
            if (aar_cfstr_eq(subrole, CFSTR("AXApplicationAlert")) ||
                aar_cfstr_eq(subrole, CFSTR("AXApplicationAlertDialog"))) {
                dst->live_politeness = 2;
            } else if (aar_cfstr_eq(subrole, CFSTR("AXApplicationStatus")) ||
                       aar_cfstr_eq(subrole, CFSTR("AXApplicationLog"))) {
                dst->live_politeness = 1;
            }
        }

        CFTypeRef dom_attr = aar_attr(el, CFSTR("AXDOMIdentifier"));
        if (dom_attr && CFGetTypeID(dom_attr) == CFStringGetTypeID()) {
            dst->dom_id_len = aar_copy_cfstring((CFStringRef)dom_attr, dst->dom_id, 128);
        }
        if (dom_attr) CFRelease(dom_attr);

        if (aar_cfstr_eq(role, CFSTR("AXLink")) || aar_cfstr_eq(role, CFSTR("AXWebArea"))) {
            CFTypeRef u = aar_attr(el, kAXURLAttribute);
            if (u) {
                if (CFGetTypeID(u) == CFURLGetTypeID()) {
                    CFStringRef ustr = CFURLGetString((CFURLRef)u);
                    if (ustr) dst->url_len = aar_copy_cfstring(ustr, dst->url, 256);
                } else if (CFGetTypeID(u) == CFStringGetTypeID()) {
                    dst->url_len = aar_copy_cfstring((CFStringRef)u, dst->url, 256);
                }
                CFRelease(u);
            }
        }

        if (aar_cfstr_eq(role, CFSTR("AXButton"))) {
            CFTypeRef pv = aar_attr(el, kAXValueAttribute);
            if (pv && CFGetTypeID(pv) == CFNumberGetTypeID()) {
                int v = 0;
                if (CFNumberGetValue((CFNumberRef)pv, kCFNumberIntType, &v) && v != 0) {
                    dst->pressed = true;
                }
            } else if (pv && CFGetTypeID(pv) == CFBooleanGetTypeID()) {
                dst->pressed = CFBooleanGetValue((CFBooleanRef)pv) ? true : false;
            }
            if (pv) CFRelease(pv);
        }

        if (aar_cfstr_eq(role, CFSTR("AXHeading"))) {
            CFTypeRef lvl = aar_attr(el, kAXValueAttribute);
            if (lvl && CFGetTypeID(lvl) == CFNumberGetTypeID()) {
                int v = 0;
                if (CFNumberGetValue((CFNumberRef)lvl, kCFNumberIntType, &v) && v >= 1 && v <= 6) {
                    dst->heading_level = (uint8_t)v;
                }
            }
            if (lvl) CFRelease(lvl);
        } else if (aar_cfstr_eq(role, CFSTR("AXTable")) || aar_cfstr_eq(role, CFSTR("AXGrid"))) {
            uint32_t rc = aar_ax_u32(el, CFSTR("AXARIARowCount"));
            if (rc == 0) rc = aar_ax_u32(el, CFSTR("AXRowCount"));
            uint32_t cc = aar_ax_u32(el, CFSTR("AXARIAColumnCount"));
            if (cc == 0) cc = aar_ax_u32(el, CFSTR("AXColumnCount"));
            dst->row_count = rc;
            dst->col_count = cc;
        } else if (aar_cfstr_eq(role, CFSTR("AXRow"))) {
            uint32_t ri = aar_ax_u32(el, CFSTR("AXARIARowIndex"));
            if (ri > 0) dst->row_index = ri;
        } else if (aar_cfstr_eq(role, CFSTR("AXCell")) ||
                   aar_cfstr_eq(role, CFSTR("AXColumnHeader")) ||
                   aar_cfstr_eq(role, CFSTR("AXRowHeader"))) {
            uint32_t rloc = 0, cloc = 0;
            uint16_t rlen = 0, clen = 0;
            if (aar_ax_cfrange(el, CFSTR("AXRowIndexRange"), &rloc, &rlen)) {
                dst->row_index = rloc;
                dst->row_span = rlen;
            }
            if (aar_ax_cfrange(el, CFSTR("AXColumnIndexRange"), &cloc, &clen)) {
                dst->col_index = cloc;
                dst->col_span = clen;
            }
            uint32_t ari = aar_ax_u32(el, CFSTR("AXARIARowIndex"));
            if (ari > 0) dst->row_index = ari;
            uint32_t aci = aar_ax_u32(el, CFSTR("AXARIAColumnIndex"));
            if (aci > 0) dst->col_index = aci;
        }

        CFTypeRef name = aar_attr(el, kAXTitleAttribute);
        if (!name || CFGetTypeID(name) != CFStringGetTypeID() || CFStringGetLength((CFStringRef)name) == 0) {
            if (name) CFRelease(name);
            name = aar_attr(el, kAXDescriptionAttribute);
        }
        if ((!name || CFGetTypeID(name) != CFStringGetTypeID() || CFStringGetLength((CFStringRef)name) == 0) &&
            aar_cfstr_eq(role, CFSTR("AXStaticText"))) {
            if (name) CFRelease(name);
            name = aar_attr(el, kAXValueAttribute);
        }
        if (name && CFGetTypeID(name) == CFStringGetTypeID()) {
            dst->name_len = aar_copy_cfstring((CFStringRef)name, dst->name, AAR_MAX_META);
        }
        if (name) CFRelease(name);

        if (aar_cfstr_eq(role, CFSTR("AXTextField")) ||
            aar_cfstr_eq(role, CFSTR("AXTextArea")) ||
            aar_cfstr_eq(role, CFSTR("AXSearchField"))) {
            CFTypeRef val = aar_attr(el, kAXValueAttribute);
            if (val && CFGetTypeID(val) == CFStringGetTypeID()) {
                dst->value_len = aar_copy_cfstring((CFStringRef)val, dst->value, AAR_MAX_META);
            }
            if (val) CFRelease(val);
        } else if (aar_cfstr_eq(role, CFSTR("AXCheckBox")) || aar_cfstr_eq(role, CFSTR("AXRadioButton"))) {
            CFTypeRef val = aar_attr(el, kAXValueAttribute);
            if (val && CFGetTypeID(val) == CFNumberGetTypeID()) {
                int v = 0;
                if (CFNumberGetValue((CFNumberRef)val, kCFNumberIntType, &v)) {
                    dst->checked = (v != 0) ? 1 : 0;
                }
            }
            if (val) CFRelease(val);
        }
    }

    if (role) CFRelease(role);
    if (subrole) CFRelease(subrole);

    *out_count = my_idx + 1;

    // Never descend into protected elements.
    if (is_protected) return;

    CFTypeRef kids = aar_attr(el, kAXChildrenAttribute);
    if (kids && CFGetTypeID(kids) == CFArrayGetTypeID()) {
        CFIndex n = CFArrayGetCount((CFArrayRef)kids);
        for (CFIndex i = 0; i < n && *out_count < max_nodes && NSProcessInfo.processInfo.systemUptime < deadline; i++) {
            AXUIElementRef child = (AXUIElementRef)CFArrayGetValueAtIndex((CFArrayRef)kids, i);
            aar_walk_web_node(child, pid, (int32_t)my_idx, depth + 1, deadline, out_nodes, max_nodes, out_count);
        }
    }
    if (kids) CFRelease(kids);
}

int aa_macos_scoped_web_tree(
    pid_t pid,
    uint64_t expected_launch_ms,
    bool require_foreground,
    AAWebNode *out_nodes,
    size_t max_nodes,
    size_t *out_count,
    uint64_t *out_doc_hash
) {
    if (out_count) *out_count = 0;
    if (out_doc_hash) *out_doc_hash = 0;
    if (pid <= 0 || !out_nodes || max_nodes == 0 || !out_count || !out_doc_hash) return AAR_MALFORMED;
    @autoreleasepool {
        AXUIElementRef app_el = NULL;
        AXUIElementRef web_area = NULL;
        @try {
            if (!AXIsProcessTrusted()) return AAR_PERMISSION;
            if (IsSecureEventInputEnabled()) return AAR_PROTECTED;
            uint64_t actual_launch = aa_macos_app_launch_epoch_ms(pid);
            if (actual_launch == 0) return AAR_WRONG_TARGET;
            if (expected_launch_ms != 0 && actual_launch != expected_launch_ms) return AAR_STALE;
            if (require_foreground && !aa_macos_is_pid_frontmost(pid)) {
                return AAR_WRONG_TARGET;
            }
            NSTimeInterval deadline = NSProcessInfo.processInfo.systemUptime + 1.5;
            app_el = AXUIElementCreateApplication(pid);
            if (!app_el || AXUIElementSetMessagingTimeout(app_el, 0.15f) != kAXErrorSuccess) {
                return AAR_UNAVAILABLE;
            }
            web_area = aar_find_web_area(app_el, pid, deadline);
            if (!web_area) return AAR_UNAVAILABLE;

            uint64_t doc_hash = 14695981039346656037ULL ^ (uint64_t)CFHash(web_area);
            CFTypeRef url = aar_attr(web_area, kAXURLAttribute);
            CFTypeRef title = aar_attr(web_area, kAXTitleAttribute);
            doc_hash = aar_hash_cfstr(doc_hash, url);
            doc_hash = aar_hash_cfstr(doc_hash, title);
            if (url) CFRelease(url);
            if (title) CFRelease(title);

            size_t count = 0;
            aar_walk_web_node(web_area, pid, -1, 0, deadline, out_nodes, max_nodes, &count);

            // Mix walked node count and non-protected node hashes/lengths into doc_hash
            // so DOM load completion (e.g. 1 -> 23 nodes) and DOM mutations always
            // invalidate stale virtual buffers even when URL and title are unchanged.
            doc_hash = (doc_hash ^ (uint64_t)count) * 1099511628211ULL;
            for (size_t i = 0; i < count && i < 128; ++i) {
                doc_hash = (doc_hash ^ out_nodes[i].element_hash
                                     ^ (uint64_t)out_nodes[i].name_len
                                     ^ ((uint64_t)out_nodes[i].is_modal << 16)
                                     ^ ((uint64_t)out_nodes[i].live_politeness << 24)) * 1099511628211ULL;
                if (!out_nodes[i].is_protected && out_nodes[i].live_politeness > 0 && out_nodes[i].name_len > 0) {
                    doc_hash = aar_mix_u16_hash(doc_hash, out_nodes[i].name, out_nodes[i].name_len);
                }
            }

            // Post-walk authority revalidation: reject stale results if target changed.
            if (!AXIsProcessTrusted()) {
                *out_count = 0;
                return AAR_PERMISSION;
            }
            if (IsSecureEventInputEnabled()) {
                *out_count = 0;
                return AAR_PROTECTED;
            }
            if (aa_macos_app_launch_epoch_ms(pid) != actual_launch) {
                *out_count = 0;
                return AAR_STALE;
            }
            if (require_foreground && !aa_macos_is_pid_frontmost(pid)) {
                *out_count = 0;
                return AAR_WRONG_TARGET;
            }
            *out_count = count;
            *out_doc_hash = doc_hash;
            return count > 0 ? AAR_OK : AAR_UNAVAILABLE;
        } @catch (NSException *ex) {
            (void)ex;
            *out_count = 0;
            return AAR_UNAVAILABLE;
        } @finally {
            if (web_area) CFRelease(web_area);
            if (app_el) CFRelease(app_el);
        }
    }
}


bool aa_macos_scoped_focus_element(pid_t pid, uint64_t expected_launch_ms, uint64_t target_element_hash) {
    if (pid <= 0 || expected_launch_ms == 0 || target_element_hash == 0) return false;
    @autoreleasepool {
        AXUIElementRef app_el = NULL;
        AXUIElementRef web_area = NULL;
        @try {
            if (!AXIsProcessTrusted()) return false;
            if (IsSecureEventInputEnabled()) return false;
            if (!aa_macos_is_pid_frontmost(pid)) return false;
            if (aa_macos_app_launch_epoch_ms(pid) != expected_launch_ms) return false;
            NSTimeInterval deadline = NSProcessInfo.processInfo.systemUptime + 0.5;
            app_el = AXUIElementCreateApplication(pid);
            if (!app_el || AXUIElementSetMessagingTimeout(app_el, 0.1f) != kAXErrorSuccess) return false;
            web_area = aar_find_web_area(app_el, pid, deadline);
            if (!web_area) return false;

            AXUIElementRef queue[1024];
            size_t head = 0, tail = 0;
            queue[tail++] = (AXUIElementRef)CFRetain(web_area);
            bool focused = false;
            while (head < tail && NSProcessInfo.processInfo.systemUptime < deadline) {
                AXUIElementRef el = queue[head++];
                if ((uint64_t)CFHash(el) == target_element_hash) {
                    CFTypeRef role = aar_attr(el, kAXRoleAttribute);
                    bool prot = aar_element_is_protected(el, role, NULL);
                    if (role) CFRelease(role);
                    if (!prot && aa_macos_is_pid_frontmost(pid) &&
                        aa_macos_app_launch_epoch_ms(pid) == expected_launch_ms) {
                        focused = (AXUIElementSetAttributeValue(el, kAXFocusedAttribute, kCFBooleanTrue) == kAXErrorSuccess);
                    }
                    CFRelease(el);
                    break;
                }
                CFTypeRef kids = aar_attr(el, kAXChildrenAttribute);
                CFRelease(el);
                if (kids && CFGetTypeID(kids) == CFArrayGetTypeID()) {
                    CFIndex n = CFArrayGetCount((CFArrayRef)kids);
                    for (CFIndex i = 0; i < n && tail < 1024; i++) {
                        AXUIElementRef c = (AXUIElementRef)CFArrayGetValueAtIndex((CFArrayRef)kids, i);
                        if (aar_owner(c, pid)) {
                            queue[tail++] = (AXUIElementRef)CFRetain(c);
                        }
                    }
                }
                if (kids) CFRelease(kids);
            }
            while (head < tail) {
                CFRelease(queue[head++]);
            }
            return focused;
        } @catch (NSException *ex) {
            (void)ex;
            return false;
        } @finally {
            if (web_area) CFRelease(web_area);
            if (app_el) CFRelease(app_el);
        }
    }
}


// ---------------------------------------------------------------------------
// Bounded single-step AX Object Review (separate from system keyboard focus)
// ---------------------------------------------------------------------------

typedef struct {
    uint64_t element_hash;
    bool is_protected;
    bool enabled;
    bool focused;
    bool actionable;
    bool has_children;
    int8_t checked;
    int8_t selected;
    int8_t expanded;
    bool pressed;
    uint32_t pos_in_set;
    uint32_t size_of_set;
    uint16_t role[128];
    size_t role_len;
    uint16_t subrole[128];
    size_t subrole_len;
    uint16_t name[AAR_MAX_META];
    size_t name_len;
    uint16_t value[AAR_MAX_META];
    size_t value_len;
    uint16_t description[AAR_MAX_META];
    size_t description_len;
} AAReviewNode;

static pthread_mutex_t g_review_lock = PTHREAD_MUTEX_INITIALIZER;
static pid_t g_review_pid = 0;
static uint64_t g_review_launch = 0;
static uint64_t g_review_hash = 0;
static AXUIElementRef g_review_el = NULL;

void aa_macos_review_clear(void) {
    pthread_mutex_lock(&g_review_lock);
    if (g_review_el) {
        CFRelease(g_review_el);
        g_review_el = NULL;
    }
    g_review_pid = 0;
    g_review_launch = 0;
    g_review_hash = 0;
    pthread_mutex_unlock(&g_review_lock);
}

static void aar_review_cache_store(pid_t pid, uint64_t launch, uint64_t hash, AXUIElementRef el) {
    pthread_mutex_lock(&g_review_lock);
    if (g_review_el) CFRelease(g_review_el);
    g_review_el = el ? (AXUIElementRef)CFRetain(el) : NULL;
    g_review_pid = el ? pid : 0;
    g_review_launch = el ? launch : 0;
    g_review_hash = el ? hash : 0;
    pthread_mutex_unlock(&g_review_lock);
}

static AXUIElementRef aar_review_cache_load(pid_t pid, uint64_t launch, uint64_t hash) {
    AXUIElementRef out = NULL;
    pthread_mutex_lock(&g_review_lock);
    if (g_review_el && g_review_pid == pid && g_review_launch == launch && g_review_hash == hash) {
        out = (AXUIElementRef)CFRetain(g_review_el);
    }
    pthread_mutex_unlock(&g_review_lock);
    return out;
}

static int aar_fill_review_node(AXUIElementRef el, pid_t pid, uint32_t pos, uint32_t total, AAReviewNode *out) {
    memset(out, 0, sizeof(*out));
    out->checked = -1;
    out->selected = -1;
    out->expanded = -1;
    out->enabled = true;
    out->pos_in_set = pos;
    out->size_of_set = total;
    if (!el || !aar_owner(el, pid)) return AAR_STALE;

    CFTypeRef role = NULL;
    AXError r_err = AXUIElementCopyAttributeValue(el, kAXRoleAttribute, &role);
    if (r_err == kAXErrorInvalidUIElement) {
        if (role) CFRelease(role);
        return AAR_STALE;
    }
    if (r_err != kAXErrorSuccess || !role || CFGetTypeID(role) != CFStringGetTypeID()) {
        if (role) CFRelease(role);
        return AAR_UNAVAILABLE;
    }

    CFTypeRef subrole = NULL;
    bool is_protected = aar_element_is_protected(el, role, &subrole);
    out->element_hash = (uint64_t)CFHash(el);
    if (out->element_hash == 0) out->element_hash = 1;
    out->is_protected = is_protected;
    out->role_len = aar_copy_cfstring((CFStringRef)role, out->role, 128);
    if (subrole && CFGetTypeID(subrole) == CFStringGetTypeID()) {
        out->subrole_len = aar_copy_cfstring((CFStringRef)subrole, out->subrole, 128);
    }
    if (is_protected) {
        if (subrole) CFRelease(subrole);
        CFRelease(role);
        return AAR_OK;
    }

    CFTypeRef en = aar_attr(el, kAXEnabledAttribute);
    out->enabled = aar_cfbool(en, true);
    if (en) CFRelease(en);

    CFTypeRef foc = aar_attr(el, kAXFocusedAttribute);
    out->focused = aar_cfbool(foc, false);
    if (foc) CFRelease(foc);

    CFTypeRef sel = aar_attr(el, kAXSelectedAttribute);
    out->selected = aar_cfbool_tri(sel);
    if (sel) CFRelease(sel);

    CFTypeRef exp = aar_attr(el, kAXExpandedAttribute);
    out->expanded = aar_cfbool_tri(exp);
    if (exp) CFRelease(exp);

    CFTypeRef name = aar_attr(el, kAXTitleAttribute);
    if (!name || CFGetTypeID(name) != CFStringGetTypeID() || CFStringGetLength((CFStringRef)name) == 0) {
        if (name) CFRelease(name);
        name = aar_attr(el, kAXDescriptionAttribute);
    }
    if ((!name || CFGetTypeID(name) != CFStringGetTypeID() || CFStringGetLength((CFStringRef)name) == 0) &&
        aar_cfstr_eq(role, CFSTR("AXStaticText"))) {
        if (name) CFRelease(name);
        name = aar_attr(el, kAXValueAttribute);
    }
    if (name && CFGetTypeID(name) == CFStringGetTypeID()) {
        out->name_len = aar_copy_cfstring((CFStringRef)name, out->name, AAR_MAX_META);
    }
    if (name) CFRelease(name);

    CFTypeRef desc = aar_attr(el, kAXHelpAttribute);
    if (desc && CFGetTypeID(desc) == CFStringGetTypeID()) {
        out->description_len = aar_copy_cfstring((CFStringRef)desc, out->description, AAR_MAX_META);
    }
    if (desc) CFRelease(desc);

    if (aar_cfstr_eq(role, CFSTR("AXCheckBox")) || aar_cfstr_eq(role, CFSTR("AXRadioButton"))) {
        CFTypeRef v = aar_attr(el, kAXValueAttribute);
        if (v && CFGetTypeID(v) == CFNumberGetTypeID()) {
            int n = 0;
            if (CFNumberGetValue((CFNumberRef)v, kCFNumberIntType, &n)) out->checked = n != 0 ? 1 : 0;
        }
        if (v) CFRelease(v);
    } else if (aar_cfstr_eq(role, CFSTR("AXButton"))) {
        CFTypeRef v = aar_attr(el, kAXValueAttribute);
        if (v && CFGetTypeID(v) == CFNumberGetTypeID()) {
            int n = 0;
            if (CFNumberGetValue((CFNumberRef)v, kCFNumberIntType, &n) && n != 0) out->pressed = true;
        }
        if (v) CFRelease(v);
    } else if (aar_is_text_bearing_role(role) || aar_cfstr_eq(role, CFSTR("AXPopUpButton")) || aar_cfstr_eq(role, CFSTR("AXSlider"))) {
        CFTypeRef v = aar_attr(el, kAXValueAttribute);
        if (v && CFGetTypeID(v) == CFStringGetTypeID()) {
            out->value_len = aar_copy_cfstring((CFStringRef)v, out->value, AAR_MAX_META);
        } else if (v && CFGetTypeID(v) == CFNumberGetTypeID()) {
            NSString *ns = [(__bridge NSNumber *)v stringValue];
            out->value_len = aar_copy_nsstring(ns, out->value, AAR_MAX_META);
        }
        if (v) CFRelease(v);
    }

    CFArrayRef actions = NULL;
    if (AXUIElementCopyActionNames(el, &actions) == kAXErrorSuccess && actions) {
        CFIndex an = CFArrayGetCount(actions);
        for (CFIndex i = 0; i < an && i < 16; ++i) {
            CFTypeRef act = CFArrayGetValueAtIndex(actions, i);
            if (aar_cfstr_eq(act, kAXPressAction)) {
                out->actionable = true;
                break;
            }
        }
        CFRelease(actions);
    }

    CFIndex child_count = 0;
    if (AXUIElementGetAttributeValueCount(el, kAXChildrenAttribute, &child_count) == kAXErrorSuccess && child_count > 0) {
        out->has_children = true;
    }

    if (subrole) CFRelease(subrole);
    CFRelease(role);
    return AAR_OK;
}

static AXUIElementRef aar_sibling_of(AXUIElementRef el, pid_t pid, int delta, uint32_t *out_pos, uint32_t *out_total) {
    if (out_pos) *out_pos = 0;
    if (out_total) *out_total = 0;
    AXUIElementRef parent = (AXUIElementRef)aar_attr(el, kAXParentAttribute);
    if (!parent || !aar_owner(parent, pid)) {
        if (parent) CFRelease(parent);
        return NULL;
    }
    CFTypeRef kids = aar_attr(parent, kAXChildrenAttribute);
    CFRelease(parent);
    if (!kids || CFGetTypeID(kids) != CFArrayGetTypeID()) {
        if (kids) CFRelease(kids);
        return NULL;
    }
    CFIndex n = CFArrayGetCount((CFArrayRef)kids);
    CFIndex found = -1;
    for (CFIndex i = 0; i < n && i < 256; ++i) {
        AXUIElementRef cand = (AXUIElementRef)CFArrayGetValueAtIndex((CFArrayRef)kids, i);
        if (cand && CFGetTypeID(cand) == AXUIElementGetTypeID() && CFEqual(cand, el)) {
            found = i;
            break;
        }
    }
    AXUIElementRef result = NULL;
    if (found >= 0) {
        CFIndex next = found + delta;
        if (next >= 0 && next < n) {
            AXUIElementRef target = (AXUIElementRef)CFArrayGetValueAtIndex((CFArrayRef)kids, next);
            if (aar_owner(target, pid)) {
                result = (AXUIElementRef)CFRetain(target);
                if (out_pos) *out_pos = (uint32_t)(next + 1);
                if (out_total) *out_total = (uint32_t)n;
            }
        }
    }
    CFRelease(kids);
    return result;
}

static AXUIElementRef aar_first_or_last_child(AXUIElementRef el, pid_t pid, bool last, uint32_t *out_pos, uint32_t *out_total) {
    if (out_pos) *out_pos = 0;
    if (out_total) *out_total = 0;
    CFTypeRef kids = aar_attr(el, kAXChildrenAttribute);
    if (!kids || CFGetTypeID(kids) != CFArrayGetTypeID()) {
        if (kids) CFRelease(kids);
        return NULL;
    }
    CFIndex n = CFArrayGetCount((CFArrayRef)kids);
    AXUIElementRef result = NULL;
    if (n > 0) {
        CFIndex idx = last ? (n - 1) : 0;
        AXUIElementRef target = (AXUIElementRef)CFArrayGetValueAtIndex((CFArrayRef)kids, idx);
        if (aar_owner(target, pid)) {
            result = (AXUIElementRef)CFRetain(target);
            if (out_pos) *out_pos = (uint32_t)(idx + 1);
            if (out_total) *out_total = (uint32_t)n;
        }
    }
    CFRelease(kids);
    return result;
}

int aa_macos_review_focused(pid_t pid, uint64_t expected_launch_ms, bool require_foreground, AAReviewNode *out) {
    if (!out || pid <= 0) return AAR_MALFORMED;
    memset(out, 0, sizeof(*out));
    @autoreleasepool {
        AXUIElementRef app_el = NULL;
        AXUIElementRef focus_el = NULL;
        @try {
            if (!AXIsProcessTrusted()) return AAR_PERMISSION;
            if (IsSecureEventInputEnabled()) return AAR_PROTECTED;
            uint64_t actual = aa_macos_app_launch_epoch_ms(pid);
            if (actual == 0 || (expected_launch_ms != 0 && actual != expected_launch_ms)) return AAR_STALE;
            if (require_foreground && !aa_macos_is_pid_frontmost(pid)) return AAR_WRONG_TARGET;
            app_el = AXUIElementCreateApplication(pid);
            if (!app_el || AXUIElementSetMessagingTimeout(app_el, 0.12f) != kAXErrorSuccess) return AAR_UNAVAILABLE;
            focus_el = (AXUIElementRef)aar_attr(app_el, kAXFocusedUIElementAttribute);
            if (!focus_el || !aar_owner(focus_el, pid)) {
                if (focus_el) CFRelease(focus_el);
                focus_el = (AXUIElementRef)aar_attr(app_el, kAXFocusedWindowAttribute);
            }
            if (!focus_el || !aar_owner(focus_el, pid)) return AAR_UNAVAILABLE;
            int rc = aar_fill_review_node(focus_el, pid, 0, 0, out);
            if (rc == AAR_OK && !out->is_protected) {
                aar_review_cache_store(pid, actual, out->element_hash, focus_el);
            }
            return rc;
        } @catch (NSException *ex) {
            (void)ex;
            return AAR_UNAVAILABLE;
        } @finally {
            if (focus_el) CFRelease(focus_el);
            if (app_el) CFRelease(app_el);
        }
    }
}

// dir: 0=Current, 1=Parent, 2=FirstChild, 3=NextSibling, 4=PrevSibling, 5=NextObject, 6=PrevObject
int aa_macos_review_step(pid_t pid, uint64_t expected_launch_ms, bool require_foreground, uint64_t from_hash, uint32_t dir, AAReviewNode *out) {
    if (!out || pid <= 0 || from_hash == 0) return AAR_MALFORMED;
    memset(out, 0, sizeof(*out));
    @autoreleasepool {
        AXUIElementRef cur = NULL;
        AXUIElementRef next = NULL;
        @try {
            if (!AXIsProcessTrusted()) return AAR_PERMISSION;
            if (IsSecureEventInputEnabled()) return AAR_PROTECTED;
            uint64_t actual = aa_macos_app_launch_epoch_ms(pid);
            if (actual == 0 || (expected_launch_ms != 0 && actual != expected_launch_ms)) return AAR_STALE;
            if (require_foreground && !aa_macos_is_pid_frontmost(pid)) return AAR_WRONG_TARGET;
            cur = aar_review_cache_load(pid, actual, from_hash);
            if (!cur) return AAR_STALE;
            (void)AXUIElementSetMessagingTimeout(cur, 0.12f);

            // Validate `cur` is still alive in the app before stepping.
            CFTypeRef alive_role = NULL;
            if (AXUIElementCopyAttributeValue(cur, kAXRoleAttribute, &alive_role) != kAXErrorSuccess || !alive_role) {
                if (alive_role) CFRelease(alive_role);
                aa_macos_review_clear();
                return AAR_STALE;
            }
            bool cur_protected = aar_element_is_protected(cur, alive_role, NULL);
            CFRelease(alive_role);

            uint32_t pos = 0, total = 0;
            if (dir == 0) {
                next = (AXUIElementRef)CFRetain(cur);
            } else if (dir == 1) {
                AXUIElementRef p = (AXUIElementRef)aar_attr(cur, kAXParentAttribute);
                if (p && aar_owner(p, pid)) {
                    CFTypeRef pr = aar_attr(p, kAXRoleAttribute);
                    bool is_app = aar_cfstr_eq(pr, CFSTR("AXApplication"));
                    if (pr) CFRelease(pr);
                    if (!is_app) next = p;
                    else CFRelease(p);
                } else if (p) {
                    CFRelease(p);
                }
            } else if (dir == 2) {
                if (cur_protected) return AAR_PROTECTED;
                next = aar_first_or_last_child(cur, pid, false, &pos, &total);
            } else if (dir == 3) {
                next = aar_sibling_of(cur, pid, 1, &pos, &total);
            } else if (dir == 4) {
                next = aar_sibling_of(cur, pid, -1, &pos, &total);
            } else if (dir == 5) {
                // Bounded single-step preorder NextObject: first child (never descending
                // into a protected control) -> next sibling -> climb parent.
                if (!cur_protected) {
                    next = aar_first_or_last_child(cur, pid, false, &pos, &total);
                }
                if (!next) {
                    AXUIElementRef walker = (AXUIElementRef)CFRetain(cur);
                    for (int climb = 0; climb < 16 && walker && !next; ++climb) {
                        next = aar_sibling_of(walker, pid, 1, &pos, &total);
                        if (!next) {
                            AXUIElementRef p = (AXUIElementRef)aar_attr(walker, kAXParentAttribute);
                            CFRelease(walker);
                            walker = NULL;
                            if (p && aar_owner(p, pid)) {
                                CFTypeRef pr = aar_attr(p, kAXRoleAttribute);
                                bool is_app = aar_cfstr_eq(pr, CFSTR("AXApplication"));
                                if (pr) CFRelease(pr);
                                if (!is_app) walker = p;
                                else CFRelease(p);
                            } else if (p) {
                                CFRelease(p);
                            }
                        }
                    }
                    if (walker) CFRelease(walker);
                }
            } else if (dir == 6) {
                // Bounded single-step reverse-preorder PrevObject: prev sibling's deepest last child -> parent.
                AXUIElementRef prev = aar_sibling_of(cur, pid, -1, &pos, &total);
                if (prev) {
                    for (int down = 0; down < 12; ++down) {
                        CFTypeRef pr = aar_attr(prev, kAXRoleAttribute);
                        bool prot = aar_element_is_protected(prev, pr, NULL);
                        if (pr) CFRelease(pr);
                        if (prot) break;
                        uint32_t cpos = 0, ctot = 0;
                        AXUIElementRef lc = aar_first_or_last_child(prev, pid, true, &cpos, &ctot);
                        if (!lc) break;
                        CFRelease(prev);
                        prev = lc;
                        pos = cpos;
                        total = ctot;
                    }
                    next = prev;
                } else {
                    AXUIElementRef p = (AXUIElementRef)aar_attr(cur, kAXParentAttribute);
                    if (p && aar_owner(p, pid)) {
                        CFTypeRef pr = aar_attr(p, kAXRoleAttribute);
                        bool is_app = aar_cfstr_eq(pr, CFSTR("AXApplication"));
                        if (pr) CFRelease(pr);
                        if (!is_app) next = p;
                        else CFRelease(p);
                    } else if (p) {
                        CFRelease(p);
                    }
                }
            }

            if (!next) return AAR_BOUNDARY;
            int rc = aar_fill_review_node(next, pid, pos, total, out);
            if (rc == AAR_OK) {
                // Cache opaque handle even for a redacted protected placeholder so
                // NextSibling/PrevSibling/Parent can step past passwords without
                // trapping the user. Zero protected content is read, and activation
                // and FirstChild strictly refuse protected handles.
                aar_review_cache_store(pid, actual, out->element_hash, next);
            }
            return rc;
        } @catch (NSException *ex) {
            (void)ex;
            return AAR_UNAVAILABLE;
        } @finally {
            if (next) CFRelease(next);
            if (cur) CFRelease(cur);
        }
    }
}

int aa_macos_review_activate(pid_t pid, uint64_t expected_launch_ms, bool require_foreground, uint64_t target_hash) {
    if (pid <= 0 || target_hash == 0) return AAR_MALFORMED;
    @autoreleasepool {
        AXUIElementRef el = NULL;
        @try {
            if (!AXIsProcessTrusted()) return AAR_PERMISSION;
            if (IsSecureEventInputEnabled()) return AAR_PROTECTED;
            uint64_t actual = aa_macos_app_launch_epoch_ms(pid);
            if (actual == 0 || (expected_launch_ms != 0 && actual != expected_launch_ms)) return AAR_STALE;
            if (require_foreground && !aa_macos_is_pid_frontmost(pid)) return AAR_WRONG_TARGET;
            el = aar_review_cache_load(pid, actual, target_hash);
            if (!el) return AAR_STALE;
            CFTypeRef role = NULL;
            if (AXUIElementCopyAttributeValue(el, kAXRoleAttribute, &role) != kAXErrorSuccess || !role) {
                if (role) CFRelease(role);
                aa_macos_review_clear();
                return AAR_STALE;
            }
            bool prot = aar_element_is_protected(el, role, NULL);
            CFRelease(role);
            if (prot) return AAR_PROTECTED;
            if (require_foreground && !aa_macos_is_pid_frontmost(pid)) return AAR_WRONG_TARGET;
            AXError act = AXUIElementPerformAction(el, kAXPressAction);
            if (act == kAXErrorSuccess) return AAR_OK;
            if (act == kAXErrorInvalidUIElement) {
                aa_macos_review_clear();
                return AAR_STALE;
            }
            return AAR_UNAVAILABLE;
        } @catch (NSException *ex) {
            (void)ex;
            return AAR_UNAVAILABLE;
        } @finally {
            if (el) CFRelease(el);
        }
    }
}

bool aa_macos_scoped_press(pid_t pid, uint64_t expected_launch_ms, uint64_t target_element_hash) {
    if (pid <= 0 || expected_launch_ms == 0 || target_element_hash == 0) return false;
    @autoreleasepool {
        AXUIElementRef app_el = NULL;
        AXUIElementRef web_area = NULL;
        @try {
            if (!AXIsProcessTrusted()) return false;
            if (IsSecureEventInputEnabled()) return false;
            if (!aa_macos_is_pid_frontmost(pid)) return false;
            if (aa_macos_app_launch_epoch_ms(pid) != expected_launch_ms) return false;
            NSTimeInterval deadline = NSProcessInfo.processInfo.systemUptime + 0.5;
            app_el = AXUIElementCreateApplication(pid);
            if (!app_el || AXUIElementSetMessagingTimeout(app_el, 0.1f) != kAXErrorSuccess) return false;
            web_area = aar_find_web_area(app_el, pid, deadline);
            if (!web_area) return false;

            AXUIElementRef queue[1024];
            size_t head = 0, tail = 0;
            queue[tail++] = (AXUIElementRef)CFRetain(web_area);
            bool pressed = false;
            while (head < tail && NSProcessInfo.processInfo.systemUptime < deadline) {
                AXUIElementRef el = queue[head++];
                if ((uint64_t)CFHash(el) == target_element_hash) {
                    CFTypeRef role = aar_attr(el, kAXRoleAttribute);
                    bool prot = aar_element_is_protected(el, role, NULL);
                    if (role) CFRelease(role);
                    if (!prot && aa_macos_is_pid_frontmost(pid) &&
                        aa_macos_app_launch_epoch_ms(pid) == expected_launch_ms) {
                        pressed = (AXUIElementPerformAction(el, kAXPressAction) == kAXErrorSuccess);
                    }
                    CFRelease(el);
                    break;
                }
                CFTypeRef kids = aar_attr(el, kAXChildrenAttribute);
                CFRelease(el);
                if (kids && CFGetTypeID(kids) == CFArrayGetTypeID()) {
                    CFIndex n = CFArrayGetCount((CFArrayRef)kids);
                    for (CFIndex i = 0; i < n && tail < 1024; i++) {
                        AXUIElementRef c = (AXUIElementRef)CFArrayGetValueAtIndex((CFArrayRef)kids, i);
                        if (aar_owner(c, pid)) {
                            queue[tail++] = (AXUIElementRef)CFRetain(c);
                        }
                    }
                }
                if (kids) CFRelease(kids);
            }
            while (head < tail) {
                CFRelease(queue[head++]);
            }
            return pressed;
        } @catch (NSException *ex) {
            (void)ex;
            return false;
        } @finally {
            if (web_area) CFRelease(web_area);
            if (app_el) CFRelease(app_el);
        }
    }
}

bool aa_macos_local_time(
    int32_t *year_out,
    uint32_t *month_out,
    uint32_t *day_out,
    uint32_t *hour_out,
    uint32_t *minute_out,
    uint32_t *second_out
) {
    time_t now = time(NULL);
    struct tm local_tm;
    if (!localtime_r(&now, &local_tm)) return false;
    if (year_out) *year_out = (int32_t)(local_tm.tm_year + 1900);
    if (month_out) *month_out = (uint32_t)(local_tm.tm_mon + 1);
    if (day_out) *day_out = (uint32_t)local_tm.tm_mday;
    if (hour_out) *hour_out = (uint32_t)local_tm.tm_hour;
    if (minute_out) *minute_out = (uint32_t)local_tm.tm_min;
    if (second_out) *second_out = (uint32_t)local_tm.tm_sec;
    return true;
}
