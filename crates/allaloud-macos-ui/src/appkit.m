// Native flat dialog renderer. Presentation only: settings decisions and
// shared JSON protocol admission belong to Rust. No accessibility/input
// acquisition, speech, private settings files or permission changes.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <AVFoundation/AVFoundation.h>
#import <Foundation/Foundation.h>
#import <dispatch/dispatch.h>
#include <stdbool.h>
#include <stdint.h>

extern bool aa_ui_ready(void);
extern bool aa_ui_receive(const uint8_t *, size_t);
extern bool aa_ui_event(const uint8_t *, size_t);
static const NSUInteger AAMaxFrame = 256 * 1024;

@class AAUIShell;
static AAUIShell *g_shell;

static NSString *aa_text(id value) {
    return [value isKindOfClass:NSString.class] ? value : @"";
}
static NSNumber *aa_number(id value) {
    return [value isKindOfClass:NSNumber.class] ? value : nil;
}

static NSTextField *aa_label(NSString *text, CGFloat size, NSFontWeight weight) {
    NSTextField *label = [NSTextField wrappingLabelWithString:text];
    if (@available(macOS 11.0, *)) {
        if (size >= 18.0) {
            label.font = [NSFont preferredFontForTextStyle:NSFontTextStyleTitle2 options:@{}];
        } else if (size >= 14.0 && weight >= NSFontWeightSemibold) {
            label.font = [NSFont preferredFontForTextStyle:NSFontTextStyleHeadline options:@{}];
        } else {
            label.font = [NSFont preferredFontForTextStyle:NSFontTextStyleBody options:@{}];
        }
    } else {
        label.font = [NSFont systemFontOfSize:size weight:weight];
    }
    label.textColor = NSColor.labelColor;
    label.selectable = NO;
    return label;
}

static NSStackView *aa_stack(NSUserInterfaceLayoutOrientation orientation, CGFloat spacing) {
    NSStackView *stack = [NSStackView new];
    stack.orientation = orientation;
    stack.spacing = spacing;
    stack.alignment = orientation == NSUserInterfaceLayoutOrientationVertical
        ? NSLayoutAttributeLeading : NSLayoutAttributeCenterY;
    stack.distribution = NSStackViewDistributionFill;
    stack.translatesAutoresizingMaskIntoConstraints = NO;
    return stack;
}

static bool aa_emit(NSDictionary *event) {
    @try {
        NSData *data = [NSJSONSerialization dataWithJSONObject:event options:0 error:NULL];
        if (!data || data.length == 0 || data.length > AAMaxFrame) return false;
        return aa_ui_event(data.bytes, data.length);
    } @catch (NSException *exception) {
        (void)exception;
        return false;
    }
}

@interface AADialog : NSObject <NSWindowDelegate, NSTextFieldDelegate>
@property(nonatomic,weak) AAUIShell *shell;
@property(nonatomic,strong) NSNumber *dialogId;
@property(nonatomic,strong) NSWindow *window;
@property(nonatomic,strong) NSMutableDictionary<NSString *, NSView *> *controls;
@property(nonatomic,strong) NSMutableDictionary<NSString *, NSTextField *> *labels;
@property(nonatomic,strong) NSMutableDictionary<NSString *, NSTextField *> *sliderValues;
@property(nonatomic,strong) NSMutableDictionary<NSString *, NSString *> *kinds;
@property(nonatomic,strong) NSMutableArray<NSString *> *focusOrder;
@property(nonatomic) BOOL programmaticClose;
@property(nonatomic) BOOL sentShown;
- (BOOL)build:(NSDictionary *)dialog;
- (BOOL)apply:(NSDictionary *)message;
- (void)show;
- (void)retire;
@end

@interface AAUIShell : NSObject <NSApplicationDelegate, NSWindowDelegate>
@property(nonatomic) BOOL preview;
@property(nonatomic,strong) AADialog *dialog;
@property(nonatomic,strong) NSWindow *mainWindow;
- (BOOL)apply:(NSDictionary *)message;
- (void)releaseDialog:(AADialog *)dialog;
- (void)settings:(id)sender;
- (void)quit:(id)sender;
@end

@implementation AADialog
- (void)emitValue:(NSString *)control kind:(NSString *)kind value:(id)value {
    if (!control.length || !value || self.programmaticClose) return;
    (void)aa_emit(@{
        @"type": @"dialog_changed", @"id": self.dialogId, @"control": control,
        @"value": @{@"kind": kind, @"value": value}
    });
}
- (void)changed:(NSControl *)sender {
    @try {
        NSString *identifier = sender.identifier;
        NSString *kind = self.kinds[identifier];
        if (!sender.enabled || !identifier.length) return;
        if ([kind isEqualToString:@"check_box"] && [sender isKindOfClass:NSButton.class]) {
            [self emitValue:identifier kind:@"checked" value:@(((NSButton *)sender).state == NSControlStateValueOn)];
        } else if ([kind isEqualToString:@"choice"] && [sender isKindOfClass:NSPopUpButton.class]) {
            NSInteger selected = ((NSPopUpButton *)sender).indexOfSelectedItem;
            if (selected >= 0) [self emitValue:identifier kind:@"selected" value:@(selected)];
        } else if ([kind isEqualToString:@"slider"] && [sender isKindOfClass:NSSlider.class]) {
            int value = sender.intValue;
            sender.intValue = value;
            self.sliderValues[identifier].stringValue = [NSString stringWithFormat:@"%d", value];
            [self emitValue:identifier kind:@"number" value:@(value)];
        } else if ([kind isEqualToString:@"edit"] && [sender isKindOfClass:NSTextField.class]) {
            [self emitValue:identifier kind:@"text" value:sender.stringValue];
        }
    } @catch (NSException *exception) {
        (void)exception;
    }
}
- (void)controlTextDidChange:(NSNotification *)notification {
    if ([notification.object isKindOfClass:NSTextField.class]) [self changed:notification.object];
}
- (void)pressed:(NSButton *)sender {
    __attribute__((objc_precise_lifetime)) AADialog *keepAlive = self;
    (void)keepAlive;
    @try {
        NSString *identifier = sender.identifier;
        if (!sender.enabled || !identifier.length || self.programmaticClose) return;
        if ([identifier isEqualToString:@"cancel"]) {
            [self.window performClose:nil];
            return;
        }
        (void)aa_emit(@{@"type": @"dialog_pressed", @"id": self.dialogId, @"control": identifier});
    } @catch (NSException *exception) {
        (void)exception;
    }
}
- (void)remember:(NSView *)view identifier:(NSString *)identifier kind:(NSString *)kind
          label:(NSString *)label enabled:(BOOL)enabled focusable:(BOOL)focusable {
    self.controls[identifier] = view;
    self.kinds[identifier] = kind;
    view.identifier = identifier;
    if (label.length) [view setAccessibilityLabel:label];
    if ([view isKindOfClass:NSControl.class]) ((NSControl *)view).enabled = enabled;
    if (focusable) [self.focusOrder addObject:identifier];
}
- (void)addFullWidth:(NSView *)view to:(NSStackView *)stack {
    view.translatesAutoresizingMaskIntoConstraints = NO;
    [stack addArrangedSubview:view];
    [view.widthAnchor constraintEqualToAnchor:stack.widthAnchor].active = YES;
}
- (NSStackView *)labeledRow:(NSString *)label control:(NSView *)control
                  identifier:(NSString *)identifier trailing:(NSView *)trailing {
    NSStackView *row = aa_stack(NSUserInterfaceLayoutOrientationHorizontal, 12);
    NSTextField *caption = aa_label(label, 13, NSFontWeightRegular);
    caption.alignment = NSTextAlignmentLeft;
    // The associated native control carries the same accessibility label.
    // Avoid presenting unassociated decorative labels as extra controls.
    [caption setAccessibilityElement:NO];
    self.labels[identifier] = caption;
    [row addArrangedSubview:caption];
    [caption.widthAnchor constraintEqualToConstant:176].active = YES;
    control.translatesAutoresizingMaskIntoConstraints = NO;
    [row addArrangedSubview:control];
    [control.widthAnchor constraintGreaterThanOrEqualToConstant:120].active = YES;
    if (trailing) {
        trailing.translatesAutoresizingMaskIntoConstraints = NO;
        [row addArrangedSubview:trailing];
        [trailing.widthAnchor constraintEqualToConstant:42].active = YES;
    }
    return row;
}
- (BOOL)build:(NSDictionary *)dialog {
    self.dialogId = aa_number(dialog[@"id"]);
    if (!self.dialogId) return NO;
    self.controls = [NSMutableDictionary new];
    self.labels = [NSMutableDictionary new];
    self.sliderValues = [NSMutableDictionary new];
    self.kinds = [NSMutableDictionary new];
    self.focusOrder = [NSMutableArray new];
    self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 590, 570)
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                  NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
        backing:NSBackingStoreBuffered defer:NO];
    self.window.title = aa_text(dialog[@"title"]);
    self.window.minSize = NSMakeSize(490, 400);
    self.window.releasedWhenClosed = NO;
    self.window.delegate = self;

    NSView *content = self.window.contentView;
    NSStackView *root = aa_stack(NSUserInterfaceLayoutOrientationVertical, 14);
    [content addSubview:root];
    [NSLayoutConstraint activateConstraints:@[
        [root.leadingAnchor constraintEqualToAnchor:content.leadingAnchor constant:24],
        [root.trailingAnchor constraintEqualToAnchor:content.trailingAnchor constant:-24],
        [root.topAnchor constraintEqualToAnchor:content.topAnchor constant:20],
        [root.bottomAnchor constraintEqualToAnchor:content.bottomAnchor constant:-20],
    ]];
    NSTextField *heading = aa_label(self.window.title, 20, NSFontWeightSemibold);
    [self addFullWidth:heading to:root];

    NSScrollView *scroll = [NSScrollView new];
    scroll.hasVerticalScroller = YES;
    scroll.autohidesScrollers = YES;
    scroll.drawsBackground = NO;
    scroll.borderType = NSNoBorder;
    NSView *document = [NSView new];
    document.translatesAutoresizingMaskIntoConstraints = NO;
    scroll.documentView = document;
    NSStackView *form = aa_stack(NSUserInterfaceLayoutOrientationVertical, 11);
    [document addSubview:form];
    [NSLayoutConstraint activateConstraints:@[
        [document.widthAnchor constraintEqualToAnchor:scroll.contentView.widthAnchor],
        [form.leadingAnchor constraintEqualToAnchor:document.leadingAnchor],
        [form.trailingAnchor constraintEqualToAnchor:document.trailingAnchor constant:-10],
        [form.topAnchor constraintEqualToAnchor:document.topAnchor constant:2],
        [form.bottomAnchor constraintEqualToAnchor:document.bottomAnchor constant:-8],
    ]];
    [self addFullWidth:scroll to:root];
    [scroll.heightAnchor constraintGreaterThanOrEqualToConstant:150].active = YES;
    [scroll setContentHuggingPriority:NSLayoutPriorityDefaultLow forOrientation:NSLayoutConstraintOrientationVertical];

    NSStackView *footer = aa_stack(NSUserInterfaceLayoutOrientationHorizontal, 12);
    footer.alignment = NSLayoutAttributeCenterY;
    NSView *spacer = [NSView new];
    [spacer setContentHuggingPriority:NSLayoutPriorityDefaultLow forOrientation:NSLayoutConstraintOrientationHorizontal];
    [footer addArrangedSubview:spacer];
    NSMutableArray<NSDictionary *> *buttons = [NSMutableArray new];
    for (NSDictionary *entry in dialog[@"controls"]) {
        NSString *identifier = aa_text(entry[@"id"]);
        NSString *label = aa_text(entry[@"label"]);
        NSDictionary *kindData = entry[@"kind"];
        NSString *kind = aa_text(kindData[@"kind"]);
        BOOL enabled = [entry[@"enabled"] boolValue];
        if (!identifier.length || self.controls[identifier]) return NO;
        BOOL isFooterButton = [identifier isEqualToString:@"reset_defaults"] ||
                              [identifier isEqualToString:@"apply"] ||
                              [identifier isEqualToString:@"cancel"] ||
                              [identifier isEqualToString:@"ok"];
        if ([kind isEqualToString:@"button"] && isFooterButton) {
            [buttons addObject:entry];
            continue;
        }
        if ([kind isEqualToString:@"button"]) {
            NSButton *actionBtn = [NSButton buttonWithTitle:label target:self action:@selector(pressed:)];
            actionBtn.bezelStyle = NSBezelStyleRounded;
            [self remember:actionBtn identifier:identifier kind:kind label:label enabled:enabled focusable:YES];
            [form addArrangedSubview:actionBtn];
        } else if ([kind isEqualToString:@"group"]) {
            NSTextField *group = aa_label(label, 14, NSFontWeightSemibold);
            [self remember:group identifier:identifier kind:kind label:label enabled:YES focusable:NO];
            [self addFullWidth:group to:form];
        } else if ([kind isEqualToString:@"check_box"]) {
            NSButton *check = [NSButton checkboxWithTitle:label target:self action:@selector(changed:)];
            check.state = [kindData[@"checked"] boolValue] ? NSControlStateValueOn : NSControlStateValueOff;
            [self remember:check identifier:identifier kind:kind label:label enabled:enabled focusable:YES];
            [self addFullWidth:check to:form];
        } else if ([kind isEqualToString:@"choice"]) {
            NSPopUpButton *choice = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
            [choice addItemsWithTitles:kindData[@"options"]];
            [choice selectItemAtIndex:[kindData[@"selected"] integerValue]];
            choice.target = self;
            choice.action = @selector(changed:);
            [self remember:choice identifier:identifier kind:kind label:label enabled:enabled focusable:YES];
            NSStackView *row = [self labeledRow:label control:choice identifier:identifier trailing:nil];
            [self addFullWidth:row to:form];
        } else if ([kind isEqualToString:@"slider"]) {
            NSSlider *slider = [NSSlider sliderWithValue:[kindData[@"value"] doubleValue]
                minValue:[kindData[@"min"] doubleValue] maxValue:[kindData[@"max"] doubleValue]
                target:self action:@selector(changed:)];
            slider.continuous = NO;
            NSTextField *number = aa_label([NSString stringWithFormat:@"%d", slider.intValue], 12, NSFontWeightRegular);
            number.alignment = NSTextAlignmentRight;
            [number setAccessibilityElement:NO];
            self.sliderValues[identifier] = number;
            [self remember:slider identifier:identifier kind:kind label:label enabled:enabled focusable:YES];
            NSStackView *row = [self labeledRow:label control:slider identifier:identifier trailing:number];
            [self addFullWidth:row to:form];
        } else if ([kind isEqualToString:@"edit"]) {
            NSTextField *edit = [NSTextField textFieldWithString:aa_text(kindData[@"text"])];
            edit.delegate = self;
            [self remember:edit identifier:identifier kind:kind label:label enabled:enabled focusable:YES];
            NSStackView *row = [self labeledRow:label control:edit identifier:identifier trailing:nil];
            [self addFullWidth:row to:form];
        } else if ([kind isEqualToString:@"text"] || [kind isEqualToString:@"message"] ||
                   [kind isEqualToString:@"note"]) {
            BOOL prominent = [identifier isEqualToString:@"runtime.session_state"] ||
                             [identifier isEqualToString:@"preview.status"] ||
                             [identifier isEqualToString:@"onboarding.commands"];
            NSTextField *text = aa_label(
                aa_text(kindData[@"text"]),
                prominent ? 13 : 12,
                prominent ? NSFontWeightMedium : NSFontWeightRegular
            );
            text.textColor = NSColor.labelColor;
            if (label.length) text.accessibilityLabel = label;
            [self remember:text identifier:identifier kind:kind label:label enabled:YES focusable:NO];
            [self addFullWidth:text to:form];
        } else {
            return NO;
        }
    }
    for (NSDictionary *entry in buttons) {
        NSString *identifier = aa_text(entry[@"id"]);
        NSString *label = aa_text(entry[@"label"]);
        BOOL enabled = [entry[@"enabled"] boolValue];
        NSButton *button = [NSButton buttonWithTitle:label target:self action:@selector(pressed:)];
        button.bezelStyle = NSBezelStyleRounded;
        if ([identifier isEqualToString:@"cancel"]) button.keyEquivalent = @"\033";
        if ([entry[@"kind"][@"default"] boolValue]) {
            button.keyEquivalent = @"\r";
            self.window.defaultButtonCell = (NSButtonCell *)button.cell;
        }
        [self remember:button identifier:identifier kind:@"button" label:label enabled:enabled focusable:YES];
        [footer addArrangedSubview:button];
    }
    if (buttons.count) [self addFullWidth:footer to:root];
    [self rebuildFocus];
    return YES;
}
- (void)rebuildFocus {
    NSMutableArray<NSView *> *enabled = [NSMutableArray new];
    for (NSString *identifier in self.focusOrder) {
        NSView *view = self.controls[identifier];
        if ([view isKindOfClass:NSControl.class] && ((NSControl *)view).enabled) {
            [enabled addObject:view];
        } else {
            view.nextKeyView = nil;
        }
    }
    for (NSUInteger i = 0; i < enabled.count; ++i)
        enabled[i].nextKeyView = enabled[(i + 1) % enabled.count];
    self.window.initialFirstResponder = enabled.firstObject;
}
- (BOOL)apply:(NSDictionary *)message {
    NSString *type = aa_text(message[@"type"]);
    NSString *identifier = aa_text(message[@"control"]);
    NSView *view = self.controls[identifier];
    if (!view || ![self.dialogId isEqual:message[@"id"]]) return NO;
    if ([type isEqualToString:@"dialog_enable"] && [view isKindOfClass:NSControl.class]) {
        ((NSControl *)view).enabled = [message[@"enabled"] boolValue];
        [self rebuildFocus];
        return YES;
    }
    if ([type isEqualToString:@"dialog_focus"]) {
        return [self.window makeFirstResponder:view];
    }
    if ([type isEqualToString:@"dialog_default"] && [view isKindOfClass:NSButton.class]) {
        for (NSString *key in self.controls) {
            NSView *candidate = self.controls[key];
            if ([self.kinds[key] isEqualToString:@"button"]) {
                ((NSButton *)candidate).keyEquivalent = [key isEqualToString:@"cancel"] ? @"\033" : @"";
            }
        }
        NSButton *button = (NSButton *)view;
        button.keyEquivalent = @"\r";
        self.window.defaultButtonCell = (NSButtonCell *)button.cell;
        return YES;
    }
    if ([type isEqualToString:@"dialog_label"]) {
        NSString *label = aa_text(message[@"label"]);
        self.labels[identifier].stringValue = label;
        [view setAccessibilityLabel:label];
        if ([view isKindOfClass:NSButton.class]) ((NSButton *)view).title = label;
        return YES;
    }
    if ([type isEqualToString:@"dialog_items"] && [view isKindOfClass:NSPopUpButton.class]) {
        NSPopUpButton *choice = (NSPopUpButton *)view;
        [choice removeAllItems];
        [choice addItemsWithTitles:message[@"items"]];
        [choice selectItemAtIndex:[message[@"selected"] integerValue]];
        return YES;
    }
    if (![type isEqualToString:@"dialog_set"]) return NO;
    NSDictionary *value = message[@"value"];
    NSString *valueKind = aa_text(value[@"kind"]);
    if ([valueKind isEqualToString:@"checked"] && [view isKindOfClass:NSButton.class]) {
        ((NSButton *)view).state = [value[@"value"] boolValue] ? NSControlStateValueOn : NSControlStateValueOff;
    } else if ([valueKind isEqualToString:@"selected"] && [view isKindOfClass:NSPopUpButton.class]) {
        [((NSPopUpButton *)view) selectItemAtIndex:[value[@"value"] integerValue]];
    } else if ([valueKind isEqualToString:@"number"] && [view isKindOfClass:NSSlider.class]) {
        ((NSSlider *)view).intValue = [value[@"value"] intValue];
        self.sliderValues[identifier].stringValue = [NSString stringWithFormat:@"%d", ((NSSlider *)view).intValue];
    } else if ([valueKind isEqualToString:@"text"] && [view isKindOfClass:NSTextField.class]) {
        NSString *nextText = aa_text(value[@"value"]);
        ((NSTextField *)view).stringValue = nextText;
        if (([identifier isEqualToString:@"runtime.session_state"] ||
             [identifier isEqualToString:@"preview.status"]) &&
            nextText.length > 0 && self.window.isVisible) {
            NSDictionary *info = @{
                NSAccessibilityAnnouncementKey: nextText,
                NSAccessibilityPriorityKey: @(NSAccessibilityPriorityHigh),
            };
            NSAccessibilityPostNotificationWithUserInfo(
                self.window,
                NSAccessibilityAnnouncementRequestedNotification,
                info
            );
        }
    } else return NO;
    return YES;
}
- (void)show {
    [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
    if (!self.window.isVisible) [self.window center];
    [self.window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
}
- (void)windowDidBecomeKey:(NSNotification *)notification {
    (void)notification;
    if (self.sentShown || self.programmaticClose) return;
    // AppKit can report key-window arrival synchronously during the Rust
    // apply call. Deliver after that call returns; avoid reentering Rust state.
    __weak AADialog *weakSelf = self;
    dispatch_async(dispatch_get_main_queue(), ^{
        AADialog *dialog = weakSelf;
        if (dialog && !dialog.sentShown && !dialog.programmaticClose && dialog.window.isKeyWindow) {
            dialog.sentShown = YES;
            (void)aa_emit(@{@"type": @"dialog_shown", @"id": dialog.dialogId});
        }
    });
}
- (BOOL)windowShouldClose:(NSWindow *)sender {
    (void)sender;
    if (!self.programmaticClose) {
        self.programmaticClose = YES;
        (void)aa_emit(@{@"type": @"dialog_closed", @"id": self.dialogId});
    }
    return YES;
}
- (void)windowWillClose:(NSNotification *)notification {
    (void)notification;
    __attribute__((objc_precise_lifetime)) AADialog *keepAlive = self;
    [self.shell releaseDialog:keepAlive];
}
- (void)retire {
    self.programmaticClose = YES;
    self.window.delegate = nil;
    [self.window close];
}
@end

@implementation AAUIShell
- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    (void)notification;
    NSMenu *bar = [NSMenu new];
    NSMenuItem *app = [NSMenuItem new];
    [bar addItem:app];
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@"AllAloud"];
    NSMenuItem *settings = [[NSMenuItem alloc] initWithTitle:@"Settings…" action:@selector(settings:) keyEquivalent:@","];
    settings.target = self;
    [menu addItem:settings];
    [menu addItem:NSMenuItem.separatorItem];
    NSMenuItem *quit = [[NSMenuItem alloc] initWithTitle:@"Quit AllAloud" action:@selector(quit:) keyEquivalent:@"q"];
    quit.target = self;
    [menu addItem:quit];
    app.submenu = menu;
    NSApp.mainMenu = bar;
    if (!aa_ui_ready()) [NSApp terminate:nil];
}
- (void)settings:(id)sender {
    (void)sender;
    if (self.dialog) {
        [self.dialog show];
    } else {
        (void)aa_emit(@{@"type": @"main_menu_command", @"id": @"settings_center"});
    }
}
- (void)quit:(id)sender {
    (void)sender;
    (void)aa_emit(@{@"type": @"main_menu_command", @"id": @"exit"});
}
- (void)releaseDialog:(AADialog *)dialog {
    if (self.dialog == dialog) self.dialog = nil;
}
- (BOOL)apply:(NSDictionary *)message {
    NSString *type = aa_text(message[@"type"]);
    if ([type isEqualToString:@"dialog_show"]) {
        NSDictionary *spec = message[@"dialog"];
        if (self.dialog) {
            if (![self.dialog.dialogId isEqual:spec[@"id"]]) return NO;
            [self.dialog show];
            return YES;
        }
        AADialog *dialog = [AADialog new];
        dialog.shell = self;
        if (![dialog build:spec]) return NO;
        self.dialog = dialog;
        [dialog show];
        return YES;
    }
    if ([type isEqualToString:@"dialog_close"]) {
        if (!self.dialog || ![self.dialog.dialogId isEqual:message[@"id"]]) return NO;
        AADialog *dialog = self.dialog;
        self.dialog = nil;
        [dialog retire];
        return YES;
    }
    if ([type isEqualToString:@"main_window_show"]) {
        if (self.dialog) {
            [self.dialog show];
            return YES;
        }
        NSDictionary *spec = message[@"window"];
        if (!self.mainWindow) {
            self.mainWindow = [[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,420,220)
                styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable
                backing:NSBackingStoreBuffered defer:NO];
            self.mainWindow.releasedWhenClosed = NO;
            self.mainWindow.delegate = self;
        }
        self.mainWindow.title = aa_text(spec[@"title"]);
        NSView *content = [[NSView alloc] initWithFrame:NSZeroRect];
        NSStackView *stack = aa_stack(NSUserInterfaceLayoutOrientationVertical, 14);
        [content addSubview:stack];
        [NSLayoutConstraint activateConstraints:@[
            [stack.leadingAnchor constraintEqualToAnchor:content.leadingAnchor constant:24],
            [stack.trailingAnchor constraintEqualToAnchor:content.trailingAnchor constant:-24],
            [stack.topAnchor constraintEqualToAnchor:content.topAnchor constant:24],
        ]];
        NSTextField *summary = aa_label([spec[@"lines"] componentsJoinedByString:@"\n"], 14, NSFontWeightRegular);
        [stack addArrangedSubview:summary];
        NSButton *settings = [NSButton buttonWithTitle:@"Settings…" target:self action:@selector(settings:)];
        [stack addArrangedSubview:settings];
        self.mainWindow.contentView = content;
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        [self.mainWindow center];
        [self.mainWindow makeKeyAndOrderFront:nil];
        [NSApp activateIgnoringOtherApps:YES];
        return YES;
    }
    return self.dialog && [self.dialog apply:message];
}
- (BOOL)windowShouldClose:(NSWindow *)sender {
    // Closing the informational shell is not an implicit reader shutdown.
    (void)sender;
    return YES;
}
@end

bool aa_ui_apply(const uint8_t *bytes, size_t len) {
    if (![NSThread isMainThread] || !g_shell || !bytes || len == 0 || len > AAMaxFrame) return false;
    @autoreleasepool {
        @try {
            NSData *data = [NSData dataWithBytes:bytes length:len];
            id object = [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
            return [object isKindOfClass:NSDictionary.class] && [g_shell apply:object];
        } @catch (NSException *exception) {
            (void)exception;
            return false;
        }
    }
}

bool aa_ui_post(const uint8_t *bytes, size_t len) {
    if (!bytes || len == 0 || len > AAMaxFrame) return false;
    @autoreleasepool {
        @try {
            // Synchronous main-queue handoff provides natural pipe backpressure
            // without a growing asynchronous UI message queue.
            NSData *data = [NSData dataWithBytes:bytes length:len];
            __block bool accepted = false;
            void (^apply)(void) = ^{
                accepted = aa_ui_receive(data.bytes, data.length);
            };
            if ([NSThread isMainThread]) apply();
            else dispatch_sync(dispatch_get_main_queue(), apply);
            return accepted;
        } @catch (NSException *exception) {
            (void)exception;
            return false;
        }
    }
}

void aa_ui_stop(void) {
    if ([NSThread isMainThread]) [NSApp terminate:nil];
}

void aa_ui_eof(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        [NSApp terminate:nil];
    });
}

typedef void (*aa_ui_voice_cb)(
    const char *id_utf8,
    const char *name_utf8,
    const char *lang_utf8,
    bool verified_local,
    bool is_novelty,
    void *ctx
);

void aa_ui_list_voices(aa_ui_voice_cb cb, void *ctx) {
    if (!cb) return;
    @autoreleasepool {
        @try {
            NSArray<AVSpeechSynthesisVoice *> *voices = [AVSpeechSynthesisVoice speechVoices];
            for (AVSpeechSynthesisVoice *v in voices) {
                NSString *vid = v.identifier ?: @"";
                NSString *name = v.name ?: @"";
                NSString *lang = v.language ?: @"";
                AVSpeechSynthesisVoice *roundTrip = vid.length > 0
                    ? [AVSpeechSynthesisVoice voiceWithIdentifier:vid]
                    : nil;
                bool verifiedLocal = (roundTrip != nil && [roundTrip.identifier isEqualToString:vid]);
                bool isNovelty = false;
                if (@available(macOS 14.0, *)) {
                    isNovelty = (v.voiceTraits & AVSpeechSynthesisVoiceTraitIsNoveltyVoice) != 0;
                }
                cb(vid.UTF8String ?: "", name.UTF8String ?: "", lang.UTF8String ?: "", verifiedLocal, isNovelty, ctx);
            }
        } @catch (NSException *exception) {
            (void)exception;
        }
    }
}

bool aa_ui_ax_is_trusted(void) {
    // Strictly read-only query; never prompts or alters TCC permissions.
    return AXIsProcessTrusted() ? true : false;
}

typedef struct {
    uint32_t total_controls;
    uint32_t focusable_controls;
    uint32_t unlabeled_focusable;
    bool has_required_beta_controls;
    bool title_is_allaloud;
    bool passed;
} AAA11yAuditResult;

// Offscreen native AppKit accessibility audit: constructs the real NSWindow
// and real NSControl hierarchy from `dialog_show` JSON without showing the
// window or stealing focus, inspects real accessibilityLabel / key-view loop /
// required AllAloud Control Center controls, and retires cleanly.
bool aa_ui_audit_dialog_a11y(const uint8_t *bytes, size_t len, AAA11yAuditResult *out) {
    if (!bytes || len == 0 || len > AAMaxFrame || !out) return false;
    memset(out, 0, sizeof(*out));
    @autoreleasepool {
        @try {
            NSData *data = [NSData dataWithBytes:bytes length:len];
            id obj = [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
            if (![obj isKindOfClass:NSDictionary.class]) return false;
            NSDictionary *spec = obj[@"dialog"];
            if (![spec isKindOfClass:NSDictionary.class]) return false;
            AADialog *dialog = [AADialog new];
            if (![dialog build:spec]) return false;

            out->total_controls = (uint32_t)dialog.controls.count;
            out->focusable_controls = (uint32_t)dialog.focusOrder.count;
            out->title_is_allaloud = [dialog.window.title containsString:@"AllAloud"];

            uint32_t unlabeled = 0;
            for (NSString *ident in dialog.focusOrder) {
                NSView *v = dialog.controls[ident];
                NSString *lbl = v ? [v accessibilityLabel] : nil;
                if (!lbl || lbl.length == 0) {
                    unlabeled++;
                }
            }
            out->unlabeled_focusable = unlabeled;

            NSArray<NSString *> *required = @[
                @"runtime.start_test_session",
                @"runtime.stop_session",
                @"runtime.emergency_stop",
                @"runtime.recheck_readiness",
                @"runtime.test_voice",
                @"runtime.command_reference",
                @"voice.default_local",
                @"voice.rate",
                @"voice.volume",
                @"apply",
                @"cancel",
                @"ok",
            ];
            BOOL allReq = YES;
            for (NSString *reqId in required) {
                NSView *v = dialog.controls[reqId];
                if (!v || ![v isKindOfClass:NSControl.class]) {
                    allReq = NO;
                    break;
                }
            }
            out->has_required_beta_controls = allReq;
            out->passed = out->title_is_allaloud
                && out->focusable_controls >= 10
                && out->unlabeled_focusable == 0
                && out->has_required_beta_controls;
            [dialog retire];
            return out->passed;
        } @catch (NSException *exception) {
            (void)exception;
            return false;
        }
    }
}

int aa_ui_run(bool preview) {
    if (![NSThread isMainThread]) return 1;
    @autoreleasepool {
        @try {
            NSApplication *app = NSApplication.sharedApplication;
            [app setActivationPolicy:preview ? NSApplicationActivationPolicyRegular : NSApplicationActivationPolicyAccessory];
            g_shell = [AAUIShell new];
            g_shell.preview = preview;
            app.delegate = g_shell;
            [app run];
            g_shell = nil;
            return 0;
        } @catch (NSException *exception) {
            (void)exception;
            return 1;
        }
    }
}
